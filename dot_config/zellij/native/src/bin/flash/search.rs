//! Labelled incremental search over the visible pane, following flash.tmux (`flash.zig`) with
//! its default options: labels `asdfghjklqwertyuiopzxcvbnm` and their uppercase, nearest
//! matches labelled first, lowercase labels remembered per position, box-drawing characters
//! skipped, and Enter taking the first match after the cursor.

use std::collections::HashMap;

use zellij_tile::graphemes;

const LABELS: &str = "asdfghjklqwertyuiopzxcvbnm";
const TABSTOP: usize = 8;

/// `(row, cell column)` in absolute buffer coordinates.
pub(crate) type Position = (usize, usize);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Match {
    pub(crate) start: Position,
    /// Last occupied cell, so a wide final character ends on its right half.
    pub(crate) end: Position,
    pub(crate) label: Option<char>,
}

/// Start from `Default` for each search and call [`Search::update`] as the pattern changes.
#[derive(Default, Debug)]
pub(crate) struct Search {
    /// Every occurrence in reading order, overlaps included. Only the nearest ones get a label.
    pub(crate) matches: Vec<Match>,
    /// The match Enter jumps to: the first one starting after the cursor, wrapping to the first.
    pub(crate) target: Option<Match>,
    /// Labels remembered per start position, so matches keep theirs while the pattern grows.
    used: HashMap<Position, char>,
}

impl Search {
    /// Recomputes everything for `pattern` over the visible `rows` starting at `row_offset`.
    ///
    /// A key that would continue the pattern is never handed out as a label, so the caller can
    /// treat a pressed label as a jump and any other key as more pattern.
    pub(crate) fn update(
        &mut self,
        rows: &[String],
        row_offset: usize,
        cursor: Position,
        width: usize,
        pattern: &str,
    ) {
        self.matches.clear();
        self.target = None;
        if pattern.is_empty() {
            return;
        }
        let needle: Vec<&str> = graphemes::clusters(pattern)
            .filter_map(|(cluster, width)| (width > 0).then_some(cluster))
            .collect();
        if needle.is_empty() {
            return;
        }
        let grid: Vec<Vec<Cell<'_>>> = rows.iter().map(|row| parse_row(row)).collect();
        let (matches, continuations) = find_matches(&grid, row_offset, &needle);
        self.matches = matches;
        if self.matches.is_empty() {
            return;
        }
        let stride = width.max(widest_column(&grid) + 1);
        let ranked = ranked(&self.matches, cursor, stride);
        self.assign_labels(&continuations, &ranked);
        let target = self
            .matches
            .iter()
            .position(|m| m.start > cursor)
            .unwrap_or(0);
        self.target = Some(self.matches[target]);
    }

    /// Shifts remembered label positions after prepending `delta` scrollback lines.
    pub(crate) fn shift_rows(&mut self, delta: usize) {
        if delta == 0 {
            return;
        }
        for m in &mut self.matches {
            m.start.0 += delta;
            m.end.0 += delta;
        }
        if let Some(target) = &mut self.target {
            target.start.0 += delta;
            target.end.0 += delta;
        }
        let shifted: HashMap<Position, char> = self
            .used
            .drain()
            .map(|((row, col), label)| ((row + delta, col), label))
            .collect();
        self.used = shifted;
    }

    fn assign_labels(&mut self, continuations: &[bool; 128], ranked: &[usize]) {
        let mut available: Vec<char> = LABELS
            .chars()
            .chain(LABELS.chars().map(|label| label.to_ascii_uppercase()))
            .filter(|&label| !continuations[label as usize])
            .collect();

        // Remembered labels go first, nearest matches first, so a contested one is kept by the
        // match the user is most likely aiming at.
        for &index in ranked {
            let remembered = self.used.get(&self.matches[index].start).copied();
            if let Some(label) = remembered.filter(|label| take(&mut available, *label)) {
                self.matches[index].label = Some(label);
            }
        }
        for &index in ranked {
            if self.matches[index].label.is_some() {
                continue;
            }
            let Some(label) = available.first().copied() else {
                break;
            };
            available.remove(0);
            self.matches[index].label = Some(label);
            if label.is_ascii_lowercase() {
                self.used.insert(self.matches[index].start, label);
            }
        }
    }
}

/// Column the label of `hit` is drawn on: right after the match, unless that would fall off a
/// `width` wide pane (0 for an unknown width), in which case it covers the last cell of the match.
pub(crate) fn label_column(hit: &Match, width: usize) -> usize {
    let after = hit.end.1 + 1;
    if width != 0 && after >= width {
        hit.end.1
    } else {
        after
    }
}

#[derive(Clone, Copy)]
struct Cell<'a> {
    col: usize,
    width: usize,
    cluster: Option<&'a str>,
    first_char: Option<char>,
}

/// Display cells of one row: tabs leave gaps, zero-width clusters take no cell, and
/// box-drawing glyphs occupy their column without matching patterns.
fn parse_row(line: &str) -> Vec<Cell<'_>> {
    let mut col = 0;
    let mut cells = Vec::new();
    for (cluster, width) in graphemes::clusters(line) {
        if cluster == "\t" {
            col += TABSTOP - col % TABSTOP;
            continue;
        }
        if width == 0 {
            continue;
        }
        let base = cluster.chars().next();
        let matchable = base.filter(|&ch| !is_box_drawing(ch)).map(|_| cluster);
        cells.push(Cell {
            col,
            width,
            cluster: matchable,
            first_char: matchable.and(base),
        });
        col += width;
    }
    cells
}

fn is_box_drawing(ch: char) -> bool {
    matches!(ch, '\u{2500}'..='\u{257F}')
}

fn widest_column(grid: &[Vec<Cell<'_>>]) -> usize {
    grid.iter()
        .filter_map(|cells| cells.last().map(|cell| cell.col + cell.width - 1))
        .max()
        .unwrap_or(0)
}

fn find_matches(
    grid: &[Vec<Cell<'_>>],
    row_offset: usize,
    needle: &[&str],
) -> (Vec<Match>, [bool; 128]) {
    let mut matches = Vec::new();
    let mut continuations = [false; 128];
    for (row, cells) in grid.iter().enumerate() {
        for (index, &first) in cells.iter().enumerate() {
            let Some(len) = match_len(cells, index, needle) else {
                continue;
            };
            let last = cells[index + len - 1];
            let abs_row = row_offset + row;
            matches.push(Match {
                start: (abs_row, first.col),
                end: (abs_row, last.col + last.width - 1),
                label: None,
            });
            if let Some(next) = cells.get(index + len).and_then(|cell| cell.first_char) {
                if next.is_ascii() {
                    continuations[next as usize] = true;
                }
            }
        }
    }
    (matches, continuations)
}

/// Cell length of a pattern occurrence starting at `cells[index]`, if there is one.
fn match_len(cells: &[Cell<'_>], index: usize, needle: &[&str]) -> Option<usize> {
    cells
        .get(index..index + needle.len())?
        .iter()
        .zip(needle.iter().copied())
        .all(|(cell, want)| cell_matches(*cell, want))
        .then_some(needle.len())
}

fn cell_matches(cell: Cell<'_>, want: &str) -> bool {
    let Some(cluster) = cell.cluster else {
        return false;
    };
    if cluster == want {
        return true;
    }
    let mut chars = want.chars();
    let Some(single) = chars.next() else {
        return false;
    };
    chars.next().is_none() && cell.first_char == Some(single)
}

/// Indices of `matches`, nearest to the cursor first. Reading order breaks ties.
///
/// Distance counts cells from the top left, which takes a `stride` at least as wide as the widest
/// row so that later cells always count as farther.
fn ranked(matches: &[Match], cursor: Position, stride: usize) -> Vec<usize> {
    let offset = |position: Position| position.0 * stride + position.1;
    let from = offset(cursor);
    let mut ranked: Vec<usize> = (0..matches.len()).collect();
    ranked.sort_by_key(|&index| {
        (
            offset(matches[index].start).abs_diff(from),
            matches[index].start,
        )
    });
    ranked
}

fn take(available: &mut Vec<char>, label: char) -> bool {
    match available.iter().position(|candidate| *candidate == label) {
        Some(index) => {
            available.remove(index);
            true
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: Position = (0, 0);
    const WIDE: usize = 80;

    /// A match as `(start, end, label)`.
    type Hit = (Position, Position, Option<char>);

    fn update(search: &mut Search, rows: &[&str], cursor: Position, width: usize, pattern: &str) {
        let rows: Vec<String> = rows.iter().map(|row| String::from(*row)).collect();
        search.update(&rows, 0, cursor, width, pattern);
    }

    /// Matches of one update in a `WIDE` pane searched from its top left.
    fn hit(rows: &[&str], pattern: &str) -> Vec<Hit> {
        let mut search = Search::default();
        update(&mut search, rows, HOME, WIDE, pattern);
        found(&search)
    }

    /// Matches in reading order.
    fn found(search: &Search) -> Vec<Hit> {
        search
            .matches
            .iter()
            .map(|m| (m.start, m.end, m.label))
            .collect()
    }

    /// Labels as a string, `_` for unlabelled, in reading order.
    fn labels(search: &Search) -> String {
        found(search)
            .iter()
            .map(|hit| hit.2.map_or('_', |label| label))
            .collect()
    }

    fn spans(hits: &[Hit]) -> Vec<(Position, Position)> {
        hits.iter().map(|hit| (hit.0, hit.1)).collect()
    }

    #[test]
    fn finds_every_occurrence_in_reading_order_including_overlaps() {
        assert_eq!(
            spans(&hit(&["abab", "ab"], "ab")),
            [((0, 0), (0, 1)), ((0, 2), (0, 3)), ((1, 0), (1, 1))]
        );
        assert_eq!(
            spans(&hit(&["aaa"], "a")),
            [((0, 0), (0, 0)), ((0, 1), (0, 1)), ((0, 2), (0, 2))]
        );
    }

    #[test]
    fn skips_box_drawing_characters_without_breaking_columns_or_joining_neighbors() {
        assert!(hit(&["╭───╮", "│abc│"], "─").is_empty());
        assert!(hit(&["a─b"], "ab").is_empty());
        assert_eq!(spans(&hit(&["│abc│"], "abc")), [((0, 1), (0, 3))]);
    }

    #[test]
    fn offsets_matches_by_visible_viewport_top_and_shifts_on_scrollback_load() {
        let mut search = Search::default();
        let rows: Vec<String> = ["foo", "bar foo"].into_iter().map(String::from).collect();
        search.update(&rows, 10, (10, 0), WIDE, "foo");
        assert_eq!(
            found(&search),
            [((10, 0), (10, 2), Some('a')), ((11, 4), (11, 6), Some('s')),]
        );
        assert_eq!(search.target.map(|m| m.start), Some((11, 4)));
        search.shift_rows(50);
        assert_eq!(
            found(&search),
            [((60, 0), (60, 2), Some('a')), ((61, 4), (61, 6), Some('s')),]
        );
        assert_eq!(search.target.map(|m| m.start), Some((61, 4)));
    }

    #[test]
    fn measures_display_cells_for_tabs_and_unicode() {
        let (tab, wide, marked) = (["\tmodified:"], ["あa"], ["e\u{301}x"]);
        assert_eq!(spans(&hit(&tab, "m")), [((0, 8), (0, 8))]);
        assert_eq!(spans(&hit(&tab, "mod")), [((0, 8), (0, 10))]);
        assert_eq!(spans(&hit(&wide, "a")), [((0, 2), (0, 2))]);
        assert_eq!(spans(&hit(&wide, "あ")), [((0, 0), (0, 1))]);
        assert_eq!(spans(&hit(&marked, "e")), [((0, 0), (0, 0))]);
        assert_eq!(spans(&hit(&marked, "x")), [((0, 1), (0, 1))]);
        assert_eq!(spans(&hit(&["🚀x"], "x")), [((0, 2), (0, 2))]);
        assert_eq!(spans(&hit(&["a\rb"], "b")), [((0, 1), (0, 1))]);
        // Multi-codepoint grapheme clusters (ZWJ sequences, flags) match cluster width.
        let zwj_width = graphemes::cluster_width("👨\u{200d}👩\u{200d}👧");
        assert_eq!(
            spans(&hit(&["👨\u{200d}👩\u{200d}👧x"], "x")),
            [((0, zwj_width), (0, zwj_width))]
        );
        let flag_width = graphemes::cluster_width("🇺🇸");
        assert_eq!(
            spans(&hit(&["🇺🇸x"], "x")),
            [((0, flag_width), (0, flag_width))]
        );
    }

    #[test]
    fn targets_the_first_match_after_the_cursor_wrapping_to_the_first() {
        let rows = ["x x", "x"];
        for (cursor, expected) in [
            ((0, 1), (0, 2)),
            ((0, 2), (1, 0)),
            ((1, 0), (0, 0)),
            ((5, 9), (0, 0)),
        ] {
            let mut search = Search::default();
            update(&mut search, &rows, cursor, WIDE, "x");
            assert_eq!(search.target.map(|target| target.start), Some(expected));
            assert!(search.matches.contains(&search.target.unwrap()));
        }
        let mut search = Search::default();
        update(&mut search, &rows, HOME, WIDE, "zz");
        assert_eq!(search.target, None);
    }

    #[test]
    fn labels_the_nearest_matches_first_breaking_ties_in_reading_order() {
        let mut search = Search::default();
        update(&mut search, &["7 7 7 7"], (0, 3), WIDE, "7");
        assert_eq!(labels(&search), "dasf");
    }

    #[test]
    fn measures_distance_across_rows_by_the_pane_width() {
        let rows = ["xxxx", "xxxx"];
        for (width, expected) in [(4, "hfsadgjk"), (40, "fdsaghjk")] {
            let mut search = Search::default();
            update(&mut search, &rows, (0, 3), width, "x");
            assert_eq!(labels(&search), expected, "width {width}");
        }
    }

    #[test]
    fn ranks_as_if_the_width_fitted_the_rows_when_it_does_not() {
        for width in [0, 2, 3] {
            let mut search = Search::default();
            update(&mut search, &["777", "7"], (0, 2), width, "7");
            assert_eq!(labels(&search), "fsad", "width {width}");
        }
    }

    #[test]
    fn hands_out_lowercase_labels_before_uppercase_and_only_52_in_total() {
        let row = format!("{}7", "7 ".repeat(53));
        let mut search = Search::default();
        update(&mut search, &[&row], HOME, 400, "7");
        let labels = labels(&search);
        assert_eq!(labels.len(), 54);
        assert_eq!(&labels[..26], "asdfghjklqwertyuiopzxcvbnm");
        assert_eq!(&labels[26..52], "ASDFGHJKLQWERTYUIOPZXCVBNM");
        assert_eq!(&labels[52..], "__");
    }

    #[test]
    fn never_labels_a_key_that_continues_the_pattern() {
        let rows = ["xaxs x"];
        let mut search = Search::default();
        update(&mut search, &rows, HOME, WIDE, "x");
        assert_eq!(labels(&search), "dfg");
        update(&mut search, &rows, HOME, WIDE, "xa");
        assert_eq!(spans(&found(&search)), [((0, 0), (0, 1))]);
    }

    #[test]
    fn keeps_labels_of_matches_that_survive_a_longer_pattern() {
        let rows = ["eb ec eb"];
        let mut search = Search::default();
        update(&mut search, &rows, HOME, WIDE, "e");
        assert_eq!(labels(&search), "asd");
        update(&mut search, &rows, HOME, WIDE, "eb");
        assert_eq!(
            found(&search),
            [((0, 0), (0, 1), Some('a')), ((0, 6), (0, 7), Some('d'))]
        );
    }

    #[test]
    fn offers_remembered_labels_to_the_nearest_match_first() {
        let rows = ["ab ac"];
        for (cursor, expected) in [((0, 0), "as"), ((0, 5), "sa")] {
            let mut search = Search::default();
            update(&mut search, &rows, cursor, WIDE, "ab");
            update(&mut search, &rows, cursor, WIDE, "ac");
            update(&mut search, &rows, cursor, WIDE, "a");
            assert_eq!(labels(&search), expected, "cursor {cursor:?}");
        }
    }

    #[test]
    fn clears_matches_and_target_for_an_empty_or_unmatched_pattern() {
        let rows = ["x x"];
        let mut search = Search::default();
        update(&mut search, &rows, HOME, WIDE, "x");
        assert_eq!(labels(&search), "as");
        assert!(search.target.is_some());
        for pattern in ["zz", ""] {
            update(&mut search, &rows, HOME, WIDE, pattern);
            assert!(search.matches.is_empty(), "{pattern:?}");
            assert_eq!(search.target, None, "{pattern:?}");
        }
        update(&mut search, &rows, HOME, WIDE, "x");
        assert_eq!(labels(&search), "as");
        assert!(search.target.is_some());
    }

    #[test]
    fn draws_the_label_after_the_match_unless_it_reaches_the_right_edge() {
        let single = |col| Match {
            start: (0, col),
            end: (0, col),
            label: None,
        };
        assert_eq!(label_column(&single(8), 80), 9);
        assert_eq!(label_column(&single(78), 80), 79);
        assert_eq!(label_column(&single(79), 80), 79);
        assert_eq!(label_column(&single(8), 0), 9);
    }

    #[test]
    fn tolerates_empty_rows_and_a_cursor_outside_the_viewport() {
        let mut search = Search::default();
        search.update(&[], 0, (3, 4), 0, "x");
        assert!(search.matches.is_empty());
        assert_eq!(search.target, None);
        update(&mut search, &["x"], (9, 9), 0, "x");
        assert_eq!(search.target.map(|target| target.start), Some((0, 0)));
    }
}
