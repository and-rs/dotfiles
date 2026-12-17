//! Labelled incremental search over the visible pane, following flash.tmux (`flash.zig`) with
//! its default options: labels `asdfghjklqwertyuiopzxcvbnm` and their uppercase, nearest
//! matches labelled first, lowercase labels remembered per position, and Enter taking the
//! first match after the cursor.

use std::collections::HashMap;

use zellij_tile::graphemes;

const LABELS: &str = "asdfghjklqwertyuiopzxcvbnm";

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
    /// Index of the match Enter jumps to: the first one starting after the cursor,
    /// wrapping to the first.
    pub(crate) target: Option<usize>,
    /// Labels remembered per start position, so matches keep theirs while the pattern grows.
    used: HashMap<Position, char>,
}

impl Search {
    /// Recomputes matches for `pattern` over the sanitized visible rows starting at `row_offset`.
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
        self.target = Some(target);
    }

    /// Carries remembered labels into the next snapshot before recomputing matches.
    pub(crate) fn rebase_labels(&mut self, old_start: usize, new_start: usize) {
        self.used = self
            .used
            .drain()
            .filter_map(|((row, col), label)| {
                (row + new_start)
                    .checked_sub(old_start)
                    .map(|row| ((row, col), label))
            })
            .collect();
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
    cluster: &'a str,
}

/// Display cells of one sanitized row; zero-width clusters take no cell.
fn parse_row(line: &str) -> Vec<Cell<'_>> {
    let mut col = 0;
    let mut cells = Vec::new();
    for (cluster, width) in graphemes::clusters(line) {
        if width == 0 {
            continue;
        }
        cells.push(Cell {
            col,
            width,
            cluster,
        });
        col += width;
    }
    cells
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
            if let Some(next) = cells
                .get(index + len)
                .and_then(|cell| cell.cluster.chars().next())
            {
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
    let cluster = cell.cluster;
    if cluster == want {
        return true;
    }
    let mut chars = want.chars();
    let Some(single) = chars.next() else {
        return false;
    };
    chars.next().is_none() && cluster.starts_with(single)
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
#[path = "../../../tests/search/matching.rs"]
mod matching_tests;

#[cfg(test)]
#[path = "../../../tests/search/labels.rs"]
mod labels_tests;

#[cfg(test)]
#[path = "../../../tests/search/state.rs"]
mod state_tests;

#[cfg(test)]
#[path = "../../../tests/search/support.rs"]
mod test_support;
