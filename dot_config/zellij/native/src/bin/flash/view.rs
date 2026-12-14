//! A pane replica with tmux copy-mode-vi motions, visual selections, lazy scrollback,
//! and flash incremental search, rendered directly as ANSI text without external TUI crates.
//!
//! Browse: `h/j/k/l` (and arrows), `w/W/b/B/e/E`, `f/F/t/T` + `;`/`,`, `%`, `{`/`}`, `0/^/$`, `g/G`,
//! `H/M/L`, `Ctrl-u/d`, `Ctrl-b/f`, `PageUp/PageDown`, and numeric count prefixes move;
//! `v`/`V`/`Ctrl-v` start or switch char/line/block selection; `vip` selects an inner paragraph;
//! `o` swaps cursor and anchor;
//! `s` starts flash search; `y` copies and stays; `Alt-y` copies wrapped in Markdown fences and
//! stays; `Enter` copies and closes; `Esc` clears pending motion/count or selection or closes;
//! `q`/`Ctrl-c` closes immediately.
//!
//! Search: typing extends the pattern over all visible rows (non-matching text is dimmed), a
//! visible label jumps to its match, `Enter` jumps to the default match, `Backspace` steps
//! back and leaves an empty search, `Esc` leaves search (or closes immediately if flash opened
//! directly into search before any jump), `Ctrl-c` closes. A jump keeps the selection anchor so
//! an active selection extends to the match.

use std::collections::HashSet;

use zellij_tile::graphemes::{self, display_width, prefix_within, suffix_within};
use zellij_tile::prelude::{BareKey, KeyModifier, KeyWithModifier, PaneContents};

use crate::search::{self, Position, Search};

const RESET: &str = "\x1b[0m";
const TABSTOP: usize = 8;
const MAX_COUNT: usize = 100_000;
/// Matches Zellij's default `scroll_animation_duration 100` (100ms).
pub(crate) const DEFAULT_SCROLL_DURATION_SECS: f64 = 0.100;
const INITIAL_SCROLL_PROGRESS: f64 = 0.12;

// Cell styles, emitted as `\x1b[0` + parameters + `m`.
const SELECTED: u8 = 1 << 0;
const MATCH: u8 = 1 << 1;
const TARGET: u8 = 1 << 2;
const CURSOR: u8 = 1 << 3;

// Theme ANSI HUD and label styles (matches bar.rs / dot_tmux.conf 16-color palette).
const STYLE_LABEL_PRIMARY: &str = "\x1b[0;1;30;45m"; // bold black on magenta
const STYLE_LABEL_SECONDARY: &str = "\x1b[0;1;30;43m"; // bold black on yellow
const STYLE_HUD_INFO: &str = "\x1b[0;30;44m"; // black on blue (tmux mode-style)
const STYLE_HUD_MODE: &str = "\x1b[0;1;30;45m"; // bold black on magenta
const STYLE_HUD_ACCENT: &str = "\x1b[0;1;30;46m"; // bold black on cyan
const STYLE_PROMPT_BASE: &str = "\x1b[0;1;36;40m"; // bold cyan on black
const STYLE_PROMPT_CURSOR: &str = "\x1b[0;7m"; // reverse cursor cell
const STYLE_PROMPT_COUNT: &str = "\x1b[0;90;40m"; // muted gray on black
const STYLE_PROMPT_MISS: &str = "\x1b[0;1;31;40m"; // bold red on black

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    Unchanged,
    Redraw,
    Copy { text: String, close: bool },
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Browse,
    Search,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SelectionKind {
    Char,
    Line,
    Block,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Anchor {
    at: Position,
    kind: SelectionKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PendingFind {
    forward: bool,
    till: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CharFind {
    forward: bool,
    till: bool,
    target: char,
}

struct HudSegment {
    ansi: &'static str,
    text: String,
}

#[derive(Debug, Clone, Copy)]
struct ScrollAnim {
    from: f64,
    to: f64,
    cursor_row_from: f64,
    cursor_row_to: f64,
    elapsed: f64,
    duration: f64,
}

impl ScrollAnim {
    fn eased(self) -> f64 {
        let t = (self.elapsed / self.duration).clamp(0.0, 1.0);
        // Quadratic ease-out: immediate launch with smooth deceleration onto the landing row.
        1.0 - (1.0 - t) * (1.0 - t)
    }

    fn current_row(self) -> usize {
        (self.from + (self.to - self.from) * self.eased())
            .round()
            .max(0.0) as usize
    }

    fn current_cursor_screen_row(self) -> usize {
        (self.cursor_row_from + (self.cursor_row_to - self.cursor_row_from) * self.eased())
            .round()
            .max(0.0) as usize
    }
}

pub(crate) struct View {
    lines: Vec<String>,
    /// Index in `lines` of the first snapshot viewport row.
    viewport_start: usize,
    viewport_rows: usize,
    width: usize,
    /// Target top row in `lines` for logical cursor/viewport operations.
    top: usize,
    /// Currently displayed top row (glides smoothly toward `top` during scroll animations).
    render_top: usize,
    /// Currently displayed cursor row (stays pinned to center while `render_top` glides).
    render_cursor_row: usize,
    scroll_anim: Option<ScrollAnim>,
    smooth_scroll_duration: f64,
    rows: usize,
    cols: usize,
    cursor: Position,
    anchor: Option<Anchor>,
    mode: Mode,
    /// True when flash opened directly into Search mode and has not yet jumped or left search.
    direct_search: bool,
    pattern: String,
    search: Search,
    status: Option<&'static str>,
    count: Option<usize>,
    pending_find: Option<PendingFind>,
    pending_inner_object: bool,
    last_find: Option<CharFind>,
}

struct Snapshot {
    lines: Vec<String>,
    viewport_start: usize,
    viewport_rows: usize,
    width: usize,
}

impl Snapshot {
    fn new(contents: PaneContents) -> Self {
        let PaneContents {
            lines_above_viewport,
            viewport,
            lines_below_viewport,
            ..
        } = contents;
        let viewport_start = lines_above_viewport.len();
        let viewport_rows = viewport.len();
        let mut lines: Vec<String> = lines_above_viewport
            .into_iter()
            .chain(viewport)
            .chain(lines_below_viewport)
            .map(|line| sanitize(&line))
            .collect();
        if lines.is_empty() {
            lines.push(String::new());
        }
        let width = lines
            .iter()
            .fold(1, |width, line| width.max(display_width(line)));
        Self {
            lines,
            viewport_start,
            viewport_rows,
            width,
        }
    }
}

impl View {
    pub(crate) fn new(contents: PaneContents, start_search: bool) -> Self {
        let cursor = contents.cursor;
        let Snapshot {
            lines,
            viewport_start,
            viewport_rows,
            width,
        } = Snapshot::new(contents);
        // The SDK reports the cursor as (column, row) inside the viewport. Without one, start
        // where a prompt usually is: the last viewport row that has text.
        let prompt_row = (viewport_start..viewport_start + viewport_rows)
            .rev()
            .find(|row| !lines[*row].trim().is_empty())
            .unwrap_or(viewport_start)
            .min(lines.len() - 1);
        let cursor = match cursor {
            Some((column, row)) if row < viewport_rows => (viewport_start + row, column),
            _ => (prompt_row, 0),
        };
        let cursor = (
            cursor.0,
            cluster_start(&lines[cursor.0], cursor.1.min(width - 1)),
        );
        let mut view = Self {
            lines,
            viewport_start,
            viewport_rows,
            width,
            top: viewport_start,
            render_top: viewport_start,
            render_cursor_row: cursor.0,
            scroll_anim: None,
            smooth_scroll_duration: DEFAULT_SCROLL_DURATION_SECS,
            rows: 0,
            cols: 0,
            cursor,
            anchor: None,
            mode: Mode::Browse,
            direct_search: start_search,
            pattern: String::new(),
            search: Search::default(),
            status: None,
            count: None,
            pending_find: None,
            pending_inner_object: false,
            last_find: None,
        };
        view.clamp_viewport(viewport_rows.max(1));
        if start_search {
            view.open_search(true);
        }
        view
    }

    pub(crate) fn with_smooth_scroll(mut self, duration_secs: f64) -> Self {
        self.smooth_scroll_duration = duration_secs.max(0.0);
        self
    }

    pub(crate) fn is_animating(&self) -> bool {
        self.scroll_anim.is_some()
    }

    /// Advances the active smooth scroll animation by `dt_secs`. Returns true when the displayed
    /// top row or cursor row changed and a redraw is needed.
    pub(crate) fn tick_scroll(&mut self, dt_secs: f64) -> bool {
        let Some(mut anim) = self.scroll_anim else {
            return false;
        };
        let before_top = self.render_top;
        let before_cursor = self.render_cursor_row;
        let rows = self.page_rows();
        let max_top = self.lines.len().saturating_sub(rows);
        let last = self.lines.len() - 1;
        let target = self.top.min(max_top);
        let target_screen_row = self
            .cursor
            .0
            .saturating_sub(target)
            .min(rows.saturating_sub(1));
        anim.elapsed += dt_secs.max(0.0);
        if anim.elapsed >= anim.duration {
            self.render_top = target;
            self.render_cursor_row = self.cursor.0;
            self.scroll_anim = None;
        } else {
            let next_top = anim.current_row().min(max_top);
            let next_screen_row = anim.current_cursor_screen_row();
            self.render_top = next_top;
            if next_top == target && next_screen_row == target_screen_row {
                self.render_cursor_row = self.cursor.0;
                self.scroll_anim = None;
            } else {
                self.render_cursor_row = (next_top + next_screen_row).min(last);
                self.scroll_anim = Some(anim);
            }
        }
        self.render_top != before_top || self.render_cursor_row != before_cursor
    }

    fn finish_scroll_animation(&mut self) {
        self.render_top = self.top;
        self.render_cursor_row = self.cursor.0;
        self.scroll_anim = None;
    }

    /// Returns true if `key` may move outside the initially captured viewport and therefore needs
    /// full scrollback loaded first.
    pub(crate) fn needs_full_scrollback(&self, key: &KeyWithModifier) -> bool {
        if self.mode != Mode::Browse || self.pending_find.is_some() {
            return false;
        }
        if self.pending_inner_object && is_plain(key) && key.bare_key == BareKey::Char('p') {
            return true;
        }
        let ctrl = is_ctrl_only(key);
        if ctrl {
            return matches!(key.bare_key, BareKey::Char('u' | 'd' | 'b' | 'f'));
        }
        let has_count = self.count.is_some();
        match key.bare_key {
            BareKey::PageUp | BareKey::PageDown => is_plain(key),
            BareKey::Up if is_plain(key) => has_count || self.cursor.0 == 0,
            BareKey::Down if is_plain(key) => has_count || self.cursor.0 + 1 >= self.lines.len(),
            _ => match plain_or_shift_char(key) {
                Some('g' | 'G' | '%' | 'w' | 'W' | 'b' | 'B' | 'e' | 'E' | '{' | '}') => true,
                Some('k') => has_count || self.cursor.0 == 0,
                Some('j') => has_count || self.cursor.0 + 1 >= self.lines.len(),
                _ => false,
            },
        }
    }

    /// Replaces the quick viewport snapshot with one coherent full scrollback snapshot.
    /// Returns true when a redraw is needed.
    pub(crate) fn replace_scrollback(&mut self, contents: PaneContents) -> bool {
        let Snapshot {
            lines,
            viewport_start,
            viewport_rows,
            width,
        } = Snapshot::new(contents);
        let old_start = self.viewport_start;
        if self.lines == lines && old_start == viewport_start && self.viewport_rows == viewport_rows
        {
            return false;
        }

        self.lines = lines;
        self.viewport_start = viewport_start;
        self.viewport_rows = viewport_rows;
        self.width = self.width.max(width);

        let rows = self.page_rows();
        let last = self.lines.len() - 1;
        let max_top = self.lines.len().saturating_sub(rows);
        let rebase_row = |row: usize| (row + viewport_start).saturating_sub(old_start);
        let rebase_position = |(row, col): Position| {
            let row = rebase_row(row).min(last);
            (row, cluster_start(&self.lines[row], col))
        };
        self.cursor = rebase_position(self.cursor);
        if let Some(anchor) = &mut self.anchor {
            anchor.at = rebase_position(anchor.at);
        }
        self.top = rebase_row(self.top).min(max_top);
        self.render_top = rebase_row(self.render_top).min(max_top);
        self.render_cursor_row = rebase_row(self.render_cursor_row).min(last);
        if self.cursor.0 < self.top || self.cursor.0 >= self.top + rows {
            self.clamp_viewport(rows);
        } else if let Some(anim) = &mut self.scroll_anim {
            let delta = viewport_start as f64 - old_start as f64;
            anim.from = (anim.from + delta).clamp(0.0, max_top as f64);
            anim.to = self.top as f64;
        }

        if self.mode == Mode::Search {
            if old_start != viewport_start {
                self.search.rebase_labels(old_start, viewport_start);
            }
            self.refresh_search();
        }
        true
    }

    pub(crate) fn clear_status(&mut self) -> bool {
        self.status.take().is_some()
    }

    pub(crate) fn key(&mut self, key: KeyWithModifier) -> Outcome {
        match self.mode {
            Mode::Browse => self.browse_key(key),
            Mode::Search => self.search_key(key),
        }
    }

    /// A full frame: every row holds exactly `cols` cells, so it overwrites the previous frame.
    pub(crate) fn render(&mut self, rows: usize, cols: usize) -> String {
        if rows == 0 || cols == 0 {
            return String::new();
        }
        let size_changed = self.rows != rows || self.cols != cols;
        self.rows = rows;
        self.cols = cols;
        self.width = self.width.max(cols);
        if size_changed {
            self.clamp_viewport(rows);
        }
        if self.mode == Mode::Search && size_changed && !self.pattern.is_empty() {
            self.refresh_search();
        }
        let hud = self.top_right_hud(cols);
        let hud_width: usize = hud.iter().map(|seg| display_width(&seg.text)).sum();
        let hud_start = cols.saturating_sub(hud_width);
        let display_top = self.render_top;

        // The reset keeps the frame self-contained whatever was printed before it.
        let mut painter = Painter {
            out: String::from(RESET),
            style: 0,
        };
        for row in 0..rows {
            if row > 0 {
                painter.out.push_str("\r\n");
            }
            let line_index = display_top + row;
            if row == 0 && hud_width > 0 {
                if hud_start > 0 {
                    self.render_line(line_index, hud_start, cols, Some(hud_start), &mut painter);
                }
                for seg in &hud {
                    painter.raw(seg.ansi, &seg.text);
                }
                painter.push(0, "");
            } else {
                self.render_line(line_index, cols, cols, None, &mut painter);
            }
        }
        painter.out
    }

    fn browse_key(&mut self, key: KeyWithModifier) -> Outcome {
        if let Some(pending) = self.pending_find.take() {
            return self.finish_char_find(pending, key);
        }
        if self.pending_inner_object {
            self.pending_inner_object = false;
            if is_plain(&key) && key.bare_key == BareKey::Char('p') {
                return self.select_inner_paragraph();
            }
        }

        let had_status = self.status.is_some();
        let had_count = self.count.is_some();
        let plain = is_plain(&key);
        let ctrl = is_ctrl_only(&key);
        let alt = is_alt_only(&key);

        if ctrl {
            self.status = None;
            return match key.bare_key {
                BareKey::Char('c') => Outcome::Close,
                BareKey::Char('v') => {
                    self.count = None;
                    self.toggle_anchor(SelectionKind::Block)
                }
                BareKey::Char('u') => {
                    let n = self.take_count();
                    self.move_and_clear(had_status || had_count, |v| v.half_page(true, n))
                }
                BareKey::Char('d') => {
                    let n = self.take_count();
                    self.move_and_clear(had_status || had_count, |v| v.half_page(false, n))
                }
                BareKey::Char('b') => {
                    let n = self.take_count();
                    self.move_and_clear(had_status || had_count, |v| v.page(true, n))
                }
                BareKey::Char('f') => {
                    let n = self.take_count();
                    self.move_and_clear(had_status || had_count, |v| v.page(false, n))
                }
                _ => {
                    self.count = None;
                    self.unchanged_or_cleared(had_status || had_count)
                }
            };
        }

        if alt {
            self.count = None;
            return match key.bare_key {
                BareKey::Char('y') => self.copy(false, true),
                _ => self.unchanged_or_cleared(had_count),
            };
        }

        match key.bare_key {
            BareKey::Esc if plain => {
                self.status = None;
                if self.count.take().is_some() || self.anchor.take().is_some() {
                    Outcome::Redraw
                } else {
                    Outcome::Close
                }
            }
            BareKey::Enter if plain => {
                self.count = None;
                self.copy(true, false)
            }
            BareKey::Up if plain => {
                let n = self.take_count();
                self.move_and_clear(had_status || had_count, |v| v.step_n(Step::Up, n))
            }
            BareKey::Down if plain => {
                let n = self.take_count();
                self.move_and_clear(had_status || had_count, |v| v.step_n(Step::Down, n))
            }
            BareKey::Left if plain => {
                let n = self.take_count();
                self.move_and_clear(had_status || had_count, |v| v.step_n(Step::Left, n))
            }
            BareKey::Right if plain => {
                let n = self.take_count();
                self.move_and_clear(had_status || had_count, |v| v.step_n(Step::Right, n))
            }
            BareKey::PageUp if plain => {
                let n = self.take_count();
                self.move_and_clear(had_status || had_count, |v| v.page(true, n))
            }
            BareKey::PageDown if plain => {
                let n = self.take_count();
                self.move_and_clear(had_status || had_count, |v| v.page(false, n))
            }
            BareKey::Home if plain => {
                self.count = None;
                self.move_and_clear(had_status || had_count, |v| v.move_line_start())
            }
            BareKey::End if plain => {
                self.count = None;
                self.move_and_clear(had_status || had_count, |v| v.move_line_end())
            }
            _ => match plain_or_shift_char(&key) {
                Some(digit @ '1'..='9') => {
                    self.status = None;
                    self.push_count_digit(digit);
                    Outcome::Redraw
                }
                Some('0') if self.count.is_some() => {
                    self.status = None;
                    self.push_count_digit('0');
                    Outcome::Redraw
                }
                Some('0') => self.move_and_clear(had_status, |v| v.move_line_start()),
                Some('q') => Outcome::Close,
                Some('j') => {
                    let n = self.take_count();
                    self.move_and_clear(had_status || had_count, |v| v.step_n(Step::Down, n))
                }
                Some('k') => {
                    let n = self.take_count();
                    self.move_and_clear(had_status || had_count, |v| v.step_n(Step::Up, n))
                }
                Some('h') => {
                    let n = self.take_count();
                    self.move_and_clear(had_status || had_count, |v| v.step_n(Step::Left, n))
                }
                Some('l') => {
                    let n = self.take_count();
                    self.move_and_clear(had_status || had_count, |v| v.step_n(Step::Right, n))
                }
                Some('w') => {
                    let n = self.take_count();
                    self.move_and_clear(had_status || had_count, |v| {
                        v.repeat_motion(n, |v| v.motion_word_next(false))
                    })
                }
                Some('W') => {
                    let n = self.take_count();
                    self.move_and_clear(had_status || had_count, |v| {
                        v.repeat_motion(n, |v| v.motion_word_next(true))
                    })
                }
                Some('b') => {
                    let n = self.take_count();
                    self.move_and_clear(had_status || had_count, |v| {
                        v.repeat_motion(n, |v| v.motion_word_prev(false))
                    })
                }
                Some('B') => {
                    let n = self.take_count();
                    self.move_and_clear(had_status || had_count, |v| {
                        v.repeat_motion(n, |v| v.motion_word_prev(true))
                    })
                }
                Some('e') => {
                    let n = self.take_count();
                    self.move_and_clear(had_status || had_count, |v| {
                        v.repeat_motion(n, |v| v.motion_word_end(false))
                    })
                }
                Some('E') => {
                    let n = self.take_count();
                    self.move_and_clear(had_status || had_count, |v| {
                        v.repeat_motion(n, |v| v.motion_word_end(true))
                    })
                }
                Some('{') | Some('}') => {
                    let forward = plain_or_shift_char(&key) == Some('}');
                    let n = self.take_count();
                    self.move_and_clear(had_status || had_count, |v| {
                        v.repeat_motion(n, |v| v.motion_paragraph(forward))
                    })
                }
                Some('f') => self.start_char_find(true, false),
                Some('F') => self.start_char_find(false, false),
                Some('t') => self.start_char_find(true, true),
                Some('T') => self.start_char_find(false, true),
                Some(';') => {
                    let n = self.take_count();
                    self.move_and_clear(had_status || had_count, |v| v.repeat_char_find(false, n))
                }
                Some(',') => {
                    let n = self.take_count();
                    self.move_and_clear(had_status || had_count, |v| v.repeat_char_find(true, n))
                }
                Some('%') => {
                    self.count = None;
                    self.move_and_clear(had_status || had_count, |v| v.motion_matching_bracket())
                }
                Some('^') => {
                    self.count = None;
                    self.move_and_clear(had_status || had_count, |v| v.move_first_non_blank())
                }
                Some('$') => {
                    self.count = None;
                    self.move_and_clear(had_status || had_count, |v| v.move_line_end())
                }
                Some('g') => {
                    let row = self.count.take().map_or(0, |n| n.saturating_sub(1));
                    self.move_and_clear(had_status || had_count, |v| v.move_to_row(row))
                }
                Some('G') => {
                    let last = self.lines.len() - 1;
                    let row = self.count.take().map_or(last, |n| n.saturating_sub(1));
                    self.move_and_clear(had_status || had_count, |v| v.move_to_row(row))
                }
                Some('H') => {
                    let n = self.take_count();
                    self.move_and_clear(had_status || had_count, |v| {
                        v.finish_scroll_animation();
                        let visible = v.visible_line_count();
                        let offset = n.saturating_sub(1).min(visible.saturating_sub(1));
                        v.move_to_visible_row(v.top + offset)
                    })
                }
                Some('M') => {
                    self.count = None;
                    self.move_and_clear(had_status || had_count, |v| {
                        v.finish_scroll_animation();
                        let visible = v.visible_line_count();
                        v.move_to_visible_row(v.top + visible / 2)
                    })
                }
                Some('L') => {
                    let n = self.take_count();
                    self.move_and_clear(had_status || had_count, |v| {
                        v.finish_scroll_animation();
                        let visible = v.visible_line_count();
                        let row = (v.top + visible.saturating_sub(n)).max(v.top);
                        v.move_to_visible_row(row)
                    })
                }
                Some('v') => {
                    self.status = None;
                    self.count = None;
                    self.toggle_anchor(SelectionKind::Char)
                }
                Some('i') if self.anchor.is_some() => {
                    self.pending_inner_object = true;
                    Outcome::Unchanged
                }
                Some('V') => {
                    self.status = None;
                    self.count = None;
                    self.toggle_anchor(SelectionKind::Line)
                }
                Some('o') => {
                    self.status = None;
                    self.count = None;
                    self.swap_anchor()
                }
                Some('s') => {
                    self.status = None;
                    self.count = None;
                    self.open_search(false);
                    Outcome::Redraw
                }
                Some('y') => {
                    self.count = None;
                    self.copy(false, false)
                }
                _ => {
                    self.count = None;
                    self.unchanged_or_cleared(had_count)
                }
            },
        }
    }

    fn push_count_digit(&mut self, digit: char) {
        let d = (digit as u8 - b'0') as usize;
        let next = self
            .count
            .unwrap_or(0)
            .saturating_mul(10)
            .saturating_add(d)
            .min(MAX_COUNT);
        self.count = Some(next);
    }

    fn take_count(&mut self) -> usize {
        self.count.take().unwrap_or(1).max(1)
    }

    fn start_char_find(&mut self, forward: bool, till: bool) -> Outcome {
        self.status = None;
        self.pending_find = Some(PendingFind { forward, till });
        Outcome::Redraw
    }

    fn finish_char_find(&mut self, pending: PendingFind, key: KeyWithModifier) -> Outcome {
        if is_ctrl_only(&key) && key.bare_key == BareKey::Char('c') {
            return Outcome::Close;
        }
        if is_plain(&key) && key.bare_key == BareKey::Esc {
            self.count = None;
            return Outcome::Redraw;
        }
        let n = self.take_count();
        let Some(target) = plain_or_shift_char(&key).filter(|ch| !ch.is_control()) else {
            return Outcome::Redraw;
        };
        let find = CharFind {
            forward: pending.forward,
            till: pending.till,
            target,
        };
        self.last_find = Some(find);
        let _ = self.apply_char_find(find, n, false);
        // Always redraw so the pending operator badge in the HUD clears.
        Outcome::Redraw
    }

    fn repeat_char_find(&mut self, reverse: bool, count: usize) -> Outcome {
        let Some(mut find) = self.last_find else {
            return Outcome::Unchanged;
        };
        if reverse {
            find.forward = !find.forward;
        }
        self.apply_char_find(find, count, true)
    }

    fn apply_char_find(&mut self, find: CharFind, count: usize, is_repeat: bool) -> Outcome {
        let before = self.cursor;
        let line_cells = line_clusters(&self.lines[self.cursor.0]);
        if line_cells.is_empty() {
            return Outcome::Unchanged;
        }
        let mut remaining = count;
        if find.forward {
            let mut idx = line_cells.partition_point(|(col, _)| *col <= self.cursor.1);
            // When repeating `t`, skip a match sitting right next to the cursor so `;` advances.
            if is_repeat
                && find.till
                && idx < line_cells.len()
                && line_cells[idx].1.starts_with(find.target)
            {
                idx += 1;
            }
            while idx < line_cells.len() {
                if line_cells[idx].1.starts_with(find.target) {
                    remaining -= 1;
                    if remaining == 0 {
                        let landing = if find.till {
                            idx.checked_sub(1).map(|i| line_cells[i].0)
                        } else {
                            Some(line_cells[idx].0)
                        };
                        if let Some(col) = landing {
                            self.cursor.1 = col;
                        }
                        break;
                    }
                }
                idx += 1;
            }
        } else {
            let mut pos = line_cells.partition_point(|(col, _)| *col < self.cursor.1);
            if is_repeat && find.till && pos > 0 && line_cells[pos - 1].1.starts_with(find.target) {
                pos -= 1;
            }
            while pos > 0 {
                pos -= 1;
                if line_cells[pos].1.starts_with(find.target) {
                    remaining -= 1;
                    if remaining == 0 {
                        let landing = if find.till {
                            line_cells.get(pos + 1).map(|(col, _)| *col)
                        } else {
                            Some(line_cells[pos].0)
                        };
                        if let Some(col) = landing {
                            self.cursor.1 = col;
                        }
                        break;
                    }
                }
            }
        }
        self.changed(before)
    }

    fn motion_matching_bracket(&mut self) -> Outcome {
        let before = self.cursor;
        let current_cells = line_clusters(&self.lines[self.cursor.0]);
        let start_idx = current_cells.partition_point(|(col, _)| *col < self.cursor.1);
        let on_cursor = current_cells
            .get(start_idx)
            .filter(|(col, _)| *col == self.cursor.1)
            .and_then(|(_, cluster)| bracket_pair(cluster, true))
            .map(|pair| (start_idx, pair));

        let found = on_cursor.or_else(|| {
            current_cells
                .iter()
                .enumerate()
                .skip(start_idx)
                .find_map(|(idx, (_, cluster))| {
                    bracket_pair(cluster, false).map(|pair| (idx, pair))
                })
        });

        let Some((idx, (open, close, is_open))) = found else {
            return Outcome::Unchanged;
        };

        if is_open {
            let mut depth = 1usize;
            for row in self.cursor.0..self.lines.len() {
                let row_cells = if row == self.cursor.0 {
                    &current_cells
                } else {
                    &line_clusters(&self.lines[row])
                };
                let begin = if row == self.cursor.0 { idx + 1 } else { 0 };
                for &(col, cluster) in &row_cells[begin..] {
                    let ch = cluster.chars().next();
                    if ch == Some(open) {
                        depth += 1;
                    } else if ch == Some(close) {
                        depth -= 1;
                        if depth == 0 {
                            self.cursor = (row, col);
                            self.fit(self.page_rows());
                            return self.changed(before);
                        }
                    }
                }
            }
        } else {
            let mut depth = 1usize;
            for row in (0..=self.cursor.0).rev() {
                let row_cells = if row == self.cursor.0 {
                    &current_cells
                } else {
                    &line_clusters(&self.lines[row])
                };
                let end = if row == self.cursor.0 {
                    idx
                } else {
                    row_cells.len()
                };
                for &(col, cluster) in row_cells[..end].iter().rev() {
                    let ch = cluster.chars().next();
                    if ch == Some(close) {
                        depth += 1;
                    } else if ch == Some(open) {
                        depth -= 1;
                        if depth == 0 {
                            self.cursor = (row, col);
                            self.fit(self.page_rows());
                            return self.changed(before);
                        }
                    }
                }
            }
        }
        self.changed(before)
    }

    fn repeat_motion<F: Fn(&mut Self) -> Outcome>(&mut self, count: usize, f: F) -> Outcome {
        let mut changed = false;
        for _ in 0..count {
            match f(self) {
                Outcome::Redraw => changed = true,
                Outcome::Unchanged => break,
                other => return other,
            }
        }
        if changed {
            Outcome::Redraw
        } else {
            Outcome::Unchanged
        }
    }

    fn move_and_clear<F: FnOnce(&mut Self) -> Outcome>(
        &mut self,
        had_visual_change: bool,
        f: F,
    ) -> Outcome {
        self.status = None;
        let outcome = f(self);
        if outcome == Outcome::Unchanged && had_visual_change {
            Outcome::Redraw
        } else {
            outcome
        }
    }

    fn unchanged_or_cleared(&self, had_visual_change: bool) -> Outcome {
        if had_visual_change {
            Outcome::Redraw
        } else {
            Outcome::Unchanged
        }
    }

    fn search_key(&mut self, key: KeyWithModifier) -> Outcome {
        if is_ctrl_only(&key) && key.bare_key == BareKey::Char('c') {
            return Outcome::Close;
        }
        // Shift only changes the typed character.
        let typed = key
            .key_modifiers
            .iter()
            .all(|modifier| *modifier == KeyModifier::Shift);
        match key.bare_key {
            BareKey::Esc if typed => {
                if self.direct_search {
                    Outcome::Close
                } else {
                    self.close_search();
                    Outcome::Redraw
                }
            }
            BareKey::Enter if typed => {
                let target = self
                    .search
                    .target
                    .and_then(|index| self.search.matches.get(index))
                    .map(|target| target.start);
                self.direct_search = false;
                self.close_search();
                if let Some(start) = target {
                    self.jump(start);
                }
                Outcome::Redraw
            }
            BareKey::Backspace if typed => {
                if graphemes::pop_cluster(&mut self.pattern).is_none() {
                    self.direct_search = false;
                    self.close_search();
                } else {
                    self.refresh_search();
                }
                Outcome::Redraw
            }
            BareKey::Char(character) if typed && !character.is_control() => {
                let character = apply_shift_char(character, &key.key_modifiers);
                match self.find_visible_label(character) {
                    Some(start) => {
                        self.direct_search = false;
                        self.close_search();
                        self.jump(start);
                    }
                    None => {
                        self.pattern.push(character);
                        self.refresh_search();
                    }
                }
                Outcome::Redraw
            }
            _ => Outcome::Unchanged,
        }
    }

    fn open_search(&mut self, direct: bool) {
        self.finish_scroll_animation();
        self.mode = Mode::Search;
        self.direct_search = direct;
        self.pattern.clear();
        self.refresh_search();
    }

    fn close_search(&mut self) {
        self.mode = Mode::Browse;
        self.pattern.clear();
        self.search = Search::default();
    }

    /// Searches all currently visible display rows (including the last line).
    fn search_window(&self) -> (usize, usize) {
        let visible = self.page_rows();
        let start = self.top.min(self.lines.len());
        let end = (start + visible).min(self.lines.len());
        (start, end)
    }

    fn refresh_search(&mut self) {
        let (start, end) = self.search_window();
        let search_width = if self.cols > 0 { self.cols } else { self.width };
        self.search.update(
            &self.lines[start..end],
            start,
            self.cursor,
            search_width,
            &self.pattern,
        );
    }

    fn hud_start_col(&self, cols: usize) -> Option<usize> {
        let hud = self.top_right_hud(cols);
        let width: usize = hud.iter().map(|seg| display_width(&seg.text)).sum();
        (width > 0).then(|| cols.saturating_sub(width))
    }

    /// Non-colliding, visible labels on `row` for a pane of width `cols`.
    /// Shared by rendering and key handling so a label claims its key if and only if it is drawn.
    fn visible_row_labels(&self, row: usize, cols: usize) -> Vec<(usize, char, Position)> {
        if self.mode != Mode::Search || cols == 0 {
            return Vec::new();
        }
        let max_col = if row == self.top {
            self.hud_start_col(cols).unwrap_or(cols)
        } else {
            cols
        };
        let line = self.lines.get(row).map_or("", String::as_str);
        let mut occupied = HashSet::new();
        let mut out = Vec::new();
        for m in &self.search.matches {
            if m.start.0 != row || m.start.1 >= cols {
                continue;
            }
            let Some(label) = m.label else {
                continue;
            };
            let cell = search::label_column(m, cols);
            if cell >= max_col {
                continue;
            }
            // A wide cluster can only host one label; deduplicate by cluster start cell.
            let slot = cluster_start(line, cell);
            if occupied.insert(slot) {
                out.push((cell, label, m.start));
            }
        }
        out
    }

    fn find_visible_label(&self, character: char) -> Option<Position> {
        if self.cols == 0 || self.rows == 0 {
            return None;
        }
        let (start, end) = self.search_window();
        for row in start..end {
            if let Some((_, _, pos)) = self
                .visible_row_labels(row, self.cols)
                .into_iter()
                .find(|&(_, label, _)| label == character)
            {
                return Some(pos);
            }
        }
        None
    }

    fn step_n(&mut self, step: Step, count: usize) -> Outcome {
        let before = self.cursor;
        let last = self.lines.len() - 1;
        match step {
            Step::Up => {
                self.cursor.0 = self.cursor.0.saturating_sub(count);
                let line = &self.lines[self.cursor.0];
                self.cursor.1 = cluster_start(line, self.cursor.1);
            }
            Step::Down => {
                self.cursor.0 = self.cursor.0.saturating_add(count).min(last);
                let line = &self.lines[self.cursor.0];
                self.cursor.1 = cluster_start(line, self.cursor.1);
            }
            Step::Left => {
                let line = &self.lines[self.cursor.0];
                for _ in 0..count {
                    let next = previous_column(line, self.cursor.1);
                    if next == self.cursor.1 {
                        break;
                    }
                    self.cursor.1 = next;
                }
            }
            Step::Right => {
                let line = &self.lines[self.cursor.0];
                for _ in 0..count {
                    let next = next_column(line, self.cursor.1, self.width);
                    if next == self.cursor.1 {
                        break;
                    }
                    self.cursor.1 = next;
                }
            }
        }
        if self.cursor.0 != before.0 {
            self.fit(self.page_rows());
        }
        self.changed(before)
    }

    fn move_line_start(&mut self) -> Outcome {
        let before = self.cursor;
        self.cursor.1 = 0;
        self.changed(before)
    }

    fn move_first_non_blank(&mut self) -> Outcome {
        let before = self.cursor;
        let col = cells(&self.lines[self.cursor.0])
            .find(|(_, w, cluster)| *w > 0 && !is_blank_cluster(cluster))
            .map_or(0, |(start, _, _)| start);
        self.cursor.1 = col;
        self.changed(before)
    }

    fn move_line_end(&mut self) -> Outcome {
        let before = self.cursor;
        let col = cells(&self.lines[self.cursor.0])
            .filter(|(_, w, cluster)| *w > 0 && !is_blank_cluster(cluster))
            .last()
            .map_or(0, |(start, _, _)| start);
        self.cursor.1 = col;
        self.changed(before)
    }

    fn move_to_row(&mut self, row: usize) -> Outcome {
        let before = self.cursor;
        let row = row.min(self.lines.len() - 1);
        self.cursor = (row, cluster_start(&self.lines[row], self.cursor.1));
        if self.cursor.0 != before.0 {
            self.fit(self.page_rows());
        }
        self.changed(before)
    }

    fn motion_paragraph(&mut self, forward: bool) -> Outcome {
        let current = self.cursor.0;
        let target = if forward {
            let mut row = current;
            if self.is_blank_line(row) {
                while row + 1 < self.lines.len() && self.is_blank_line(row + 1) {
                    row += 1;
                }
            }
            (row + 1..self.lines.len())
                .find(|&row| self.is_blank_line(row))
                .unwrap_or(self.lines.len() - 1)
        } else {
            let mut row = current;
            if self.is_blank_line(row) {
                while row > 0 && self.is_blank_line(row - 1) {
                    row -= 1;
                }
            }
            (0..row)
                .rev()
                .find(|&row| self.is_blank_line(row))
                .unwrap_or(0)
        };
        self.move_to_row(target)
    }

    fn is_blank_line(&self, row: usize) -> bool {
        self.lines[row].trim().is_empty()
    }

    fn select_inner_paragraph(&mut self) -> Outcome {
        self.status = None;
        self.count = None;
        let current = self.cursor.0;
        let blank = self.is_blank_line(current);
        let mut start = current;
        while start > 0 && self.is_blank_line(start - 1) == blank {
            start -= 1;
        }
        let mut end = current;
        while end + 1 < self.lines.len() && self.is_blank_line(end + 1) == blank {
            end += 1;
        }
        self.anchor = Some(Anchor {
            at: (start, 0),
            kind: SelectionKind::Line,
        });
        self.cursor = (end, self.cursor.1);
        if end != current {
            self.fit(self.page_rows());
        }
        Outcome::Redraw
    }

    fn move_to_visible_row(&mut self, row: usize) -> Outcome {
        let before = self.cursor;
        let row = row.min(self.lines.len() - 1);
        self.cursor = (row, cluster_start(&self.lines[row], self.cursor.1));
        self.render_cursor_row = self.cursor.0;
        self.changed(before)
    }

    fn half_page(&mut self, up: bool, count: usize) -> Outcome {
        let delta = (self.page_rows() / 2).max(1).saturating_mul(count);
        self.scroll_by(delta, up)
    }

    /// Vi paging: the cursor moves a page and the display follows it.
    fn page(&mut self, up: bool, count: usize) -> Outcome {
        let delta = self.page_rows().saturating_mul(count);
        self.scroll_by(delta, up)
    }

    fn scroll_by(&mut self, delta: usize, up: bool) -> Outcome {
        let before = self.cursor;
        let page = self.page_rows();
        let last = self.lines.len() - 1;
        let max_top = self.lines.len().saturating_sub(page);
        let half = page / 2;

        self.cursor.0 = if up {
            if self.top > 0 {
                let target_top = self.top.saturating_sub(delta);
                if target_top == 0 {
                    self.cursor.0.saturating_sub(delta).min(half)
                } else {
                    (target_top + half).min(last)
                }
            } else {
                self.cursor.0.saturating_sub(delta)
            }
        } else if self.top < max_top {
            let target_top = self.top.saturating_add(delta).min(max_top);
            if target_top == max_top {
                self.cursor
                    .0
                    .saturating_add(delta)
                    .max(max_top + half)
                    .min(last)
            } else {
                (target_top + half).min(last)
            }
        } else {
            self.cursor.0.saturating_add(delta).min(last)
        };
        self.cursor.1 = cluster_start(&self.lines[self.cursor.0], self.cursor.1);
        self.fit(page);
        self.changed(before)
    }

    fn motion_word_next(&mut self, wide: bool) -> Outcome {
        let before = self.cursor;
        let mut row = self.cursor.0;
        let mut line_cells = line_clusters(&self.lines[row]);
        let mut idx = index_at_or_after(&line_cells, self.cursor.1);

        if idx < line_cells.len() {
            let start_class = cluster_class(line_cells[idx].1, wide);
            if start_class != 0 {
                while idx < line_cells.len()
                    && cluster_class(line_cells[idx].1, wide) == start_class
                {
                    idx += 1;
                }
            }
            while idx < line_cells.len() && cluster_class(line_cells[idx].1, wide) == 0 {
                idx += 1;
            }
            if idx < line_cells.len() {
                self.cursor = (row, line_cells[idx].0);
                self.fit(self.page_rows());
                return self.changed(before);
            }
        }

        // Cross onto subsequent lines to find the first non-blank cluster.
        while row + 1 < self.lines.len() {
            row += 1;
            line_cells = line_clusters(&self.lines[row]);
            if let Some((col, _)) = line_cells
                .iter()
                .find(|(_, cluster)| cluster_class(cluster, wide) != 0)
            {
                self.cursor = (row, *col);
                self.fit(self.page_rows());
                return self.changed(before);
            }
        }
        self.changed(before)
    }

    fn motion_word_prev(&mut self, wide: bool) -> Outcome {
        let before = self.cursor;
        let mut row = self.cursor.0;
        let mut line_cells = line_clusters(&self.lines[row]);
        let mut pos = line_cells.partition_point(|(col, _)| *col < self.cursor.1);

        loop {
            while pos > 0 && cluster_class(line_cells[pos - 1].1, wide) == 0 {
                pos -= 1;
            }
            if pos > 0 {
                let target_class = cluster_class(line_cells[pos - 1].1, wide);
                while pos > 0 && cluster_class(line_cells[pos - 1].1, wide) == target_class {
                    pos -= 1;
                }
                self.cursor = (row, line_cells[pos].0);
                self.fit(self.page_rows());
                return self.changed(before);
            }
            if row == 0 {
                return self.changed(before);
            }
            row -= 1;
            line_cells = line_clusters(&self.lines[row]);
            pos = line_cells.len();
        }
    }

    fn motion_word_end(&mut self, wide: bool) -> Outcome {
        let before = self.cursor;
        let mut row = self.cursor.0;
        let mut line_cells = line_clusters(&self.lines[row]);
        let mut idx = line_cells.partition_point(|(col, _)| *col <= self.cursor.1);

        loop {
            while idx < line_cells.len() && cluster_class(line_cells[idx].1, wide) == 0 {
                idx += 1;
            }
            if idx < line_cells.len() {
                let target_class = cluster_class(line_cells[idx].1, wide);
                while idx + 1 < line_cells.len()
                    && cluster_class(line_cells[idx + 1].1, wide) == target_class
                {
                    idx += 1;
                }
                self.cursor = (row, line_cells[idx].0);
                self.fit(self.page_rows());
                return self.changed(before);
            }
            if row + 1 >= self.lines.len() {
                return self.changed(before);
            }
            row += 1;
            line_cells = line_clusters(&self.lines[row]);
            idx = 0;
        }
    }

    fn toggle_anchor(&mut self, kind: SelectionKind) -> Outcome {
        self.anchor = match self.anchor {
            Some(anchor) if anchor.kind == kind => None,
            Some(anchor) => Some(Anchor { kind, ..anchor }),
            None => Some(Anchor {
                at: self.cursor,
                kind,
            }),
        };
        Outcome::Redraw
    }

    fn swap_anchor(&mut self) -> Outcome {
        let Some(anchor) = &mut self.anchor else {
            return Outcome::Unchanged;
        };
        std::mem::swap(&mut self.cursor, &mut anchor.at);
        self.fit(self.page_rows());
        Outcome::Redraw
    }

    /// Moves to a match start. The anchor is kept, so an active selection extends to the match.
    fn jump(&mut self, to: Position) {
        let Some(line) = self.lines.get(to.0) else {
            return;
        };
        let column = cluster_start(line, to.1.min(self.width - 1));
        self.cursor = (to.0, column);
        self.fit(self.page_rows());
    }

    fn copy(&mut self, close: bool, markdown: bool) -> Outcome {
        match self.selected_text() {
            Some(text) => {
                let text = if markdown {
                    format!("```\n{text}\n```\n")
                } else {
                    text
                };
                if !close {
                    self.status = Some(if markdown {
                        " [yanked md] "
                    } else {
                        " [yanked] "
                    });
                }
                Outcome::Copy { text, close }
            }
            None if close => Outcome::Close,
            None => Outcome::Unchanged,
        }
    }

    /// The selection, or the cursor row when nothing is selected. `None` when that is blank.
    fn selected_text(&self) -> Option<String> {
        let mut rows: Vec<String> = match self.anchor {
            None => vec![slice(&self.lines[self.cursor.0], 0, usize::MAX)],
            Some(_) => (0..self.lines.len())
                .filter_map(|row| Some((row, self.selection_columns(row, self.cursor)?)))
                .map(|(row, (from, to))| slice(&self.lines[row], from, to))
                .collect(),
        };
        while rows.last().is_some_and(|row| row.is_empty()) {
            rows.pop();
        }
        let text = rows.join("\n");
        (!text.is_empty()).then_some(text)
    }

    fn display_cursor(&self) -> Position {
        if self.scroll_anim.is_some() {
            let row = self.render_cursor_row.min(self.lines.len() - 1);
            (row, cluster_start(&self.lines[row], self.cursor.1))
        } else {
            self.cursor
        }
    }

    /// Inclusive cell range selected on `row`.
    fn selection_columns(&self, row: usize, cursor: Position) -> Option<(usize, usize)> {
        let anchor = self.anchor?;
        let (start, end) = ordered(cursor, anchor.at);
        if !(start.0..=end.0).contains(&row) {
            return None;
        }
        Some(match anchor.kind {
            SelectionKind::Line => (0, usize::MAX),
            SelectionKind::Block => (start.1.min(end.1), start.1.max(end.1)),
            SelectionKind::Char => (
                if row == start.0 { start.1 } else { 0 },
                if row == end.0 { end.1 } else { usize::MAX },
            ),
        })
    }

    /// Pins the cursor to the middle row of `rows` (clamped at the very top and bottom of the
    /// buffer), easing smoothly across multi-row jumps.
    fn fit(&mut self, rows: usize) {
        let max_top = self.lines.len().saturating_sub(rows);
        let new_top = self.cursor.0.saturating_sub(rows / 2).min(max_top);
        self.apply_top(new_top, rows, true);
    }

    /// Minimal clamp used on initial open and resize so the live viewport does not jump.
    fn clamp_viewport(&mut self, rows: usize) {
        let max_top = self.lines.len().saturating_sub(rows);
        let mut new_top = self.top.min(max_top);
        if self.cursor.0 < new_top {
            new_top = self.cursor.0;
        } else if self.cursor.0 >= new_top + rows {
            new_top = self.cursor.0 + 1 - rows;
        }
        self.apply_top(new_top, rows, false);
    }

    fn apply_top(&mut self, new_top: usize, rows: usize, animate: bool) {
        let max_top = self.lines.len().saturating_sub(rows);
        let last = self.lines.len() - 1;
        let prev_screen_row = self
            .render_cursor_row
            .saturating_sub(self.render_top)
            .min(rows.saturating_sub(1));
        self.top = new_top;

        if !animate || self.smooth_scroll_duration <= 0.0 || self.mode == Mode::Search {
            self.render_top = new_top;
            self.render_cursor_row = self.cursor.0;
            self.scroll_anim = None;
            return;
        }

        let current = self.render_top.min(max_top);
        let distance = current.abs_diff(new_top);
        if distance <= 1 {
            self.render_top = new_top;
            self.render_cursor_row = self.cursor.0;
            self.scroll_anim = None;
            return;
        }

        // Clamp huge jumps (e.g. `g`/`G` over thousands of lines) to a smooth 2-page slide.
        let max_slide = rows.saturating_mul(2).max(24);
        let start = if distance > max_slide {
            if new_top < current {
                new_top + max_slide
            } else {
                new_top.saturating_sub(max_slide)
            }
        } else {
            current
        };
        let target_screen_row = self
            .cursor
            .0
            .saturating_sub(new_top)
            .min(rows.saturating_sub(1));
        let anim = ScrollAnim {
            from: start as f64,
            to: new_top as f64,
            cursor_row_from: prev_screen_row as f64,
            cursor_row_to: target_screen_row as f64,
            elapsed: self.smooth_scroll_duration * INITIAL_SCROLL_PROGRESS,
            duration: self.smooth_scroll_duration,
        };
        self.render_top = anim.current_row().min(max_top);
        let cursor_screen_row = anim.current_cursor_screen_row();
        if self.render_top == new_top && cursor_screen_row == target_screen_row {
            self.render_cursor_row = self.cursor.0;
            self.scroll_anim = None;
        } else {
            self.render_cursor_row = (self.render_top + cursor_screen_row).min(last);
            self.scroll_anim = Some(anim);
        }
    }

    fn visible_line_count(&self) -> usize {
        self.page_rows()
            .min(self.lines.len().saturating_sub(self.top))
    }

    fn page_rows(&self) -> usize {
        if self.rows > 0 {
            self.rows
        } else {
            self.viewport_rows.max(1)
        }
    }

    fn changed(&self, before: Position) -> Outcome {
        if self.cursor == before {
            Outcome::Unchanged
        } else {
            Outcome::Redraw
        }
    }

    /// Top-right HUD badge: search prompt pill in Search mode, or subtle tmux-style
    /// scrollback/mode/status badge in Browse mode.
    fn top_right_hud(&self, cols: usize) -> Vec<HudSegment> {
        if cols == 0 {
            return Vec::new();
        }
        match self.mode {
            Mode::Search => self.search_hud(cols),
            Mode::Browse => self.browse_hud(cols),
        }
    }

    fn search_hud(&self, cols: usize) -> Vec<HudSegment> {
        // Reserve room for leading ` /`, cursor block ` `, optional count suffix, and trailing ` `.
        let count_text = if self.pattern.is_empty() {
            None
        } else {
            Some(format!(" {} ", self.search.matches.len()))
        };
        let count_width = count_text.as_deref().map_or(0, display_width);
        let max_pill = cols.min(cols.div_ceil(2).max(20));
        let fixed_width = 2 + 1 + if count_text.is_some() { count_width } else { 1 };
        if max_pill < fixed_width {
            let (head, _) = prefix_within("/", cols);
            return vec![HudSegment {
                ansi: STYLE_PROMPT_BASE,
                text: head.to_owned(),
            }];
        }

        let pat_room = max_pill - fixed_width;
        let pat_width = display_width(&self.pattern);
        let head = if pat_width <= pat_room {
            format!(" /{}", self.pattern)
        } else if pat_room == 0 {
            " /".to_owned()
        } else {
            let (tail, _) = suffix_within(&self.pattern, pat_room - 1);
            format!(" /…{tail}")
        };
        let mut segments = vec![
            HudSegment {
                ansi: STYLE_PROMPT_BASE,
                text: head,
            },
            HudSegment {
                ansi: STYLE_PROMPT_CURSOR,
                text: " ".to_owned(),
            },
        ];
        if let Some(count) = count_text {
            let ansi = if self.search.matches.is_empty() {
                STYLE_PROMPT_MISS
            } else {
                STYLE_PROMPT_COUNT
            };
            segments.push(HudSegment { ansi, text: count });
        } else {
            segments.push(HudSegment {
                ansi: STYLE_PROMPT_BASE,
                text: " ".to_owned(),
            });
        }
        segments
    }

    fn browse_hud(&self, cols: usize) -> Vec<HudSegment> {
        if let Some(status) = self.status {
            if display_width(status) <= cols {
                return vec![HudSegment {
                    ansi: STYLE_HUD_ACCENT,
                    text: status.to_owned(),
                }];
            }
            return Vec::new();
        }

        let total = self.lines.len().saturating_sub(self.page_rows());
        let offset = total.saturating_sub(self.render_top);
        let scroll = format!("[{offset}/{total}]");

        let mut segments = Vec::new();
        let mut used = 0usize;

        if self.count.is_some() || self.pending_find.is_some() {
            let mut op = String::from(" ");
            if let Some(n) = self.count {
                op.push_str(&n.to_string());
            }
            if let Some(find) = self.pending_find {
                op.push(match (find.forward, find.till) {
                    (true, false) => 'f',
                    (false, false) => 'F',
                    (true, true) => 't',
                    (false, true) => 'T',
                });
            }
            op.push(' ');
            let w = display_width(&op);
            if used + w <= cols {
                used += w;
                segments.push(HudSegment {
                    ansi: STYLE_HUD_ACCENT,
                    text: op,
                });
            }
        }

        if let Some(anchor) = self.anchor {
            let badge = match anchor.kind {
                SelectionKind::Char => " VISUAL ",
                SelectionKind::Line => " V-LINE ",
                SelectionKind::Block => " V-BLOCK ",
            };
            let w = display_width(badge);
            if used + w <= cols {
                used += w;
                segments.push(HudSegment {
                    ansi: STYLE_HUD_MODE,
                    text: badge.to_owned(),
                });
            }
        }

        let scroll_width = display_width(&scroll);
        if used + scroll_width <= cols {
            segments.push(HudSegment {
                ansi: STYLE_HUD_INFO,
                text: scroll,
            });
        }
        segments
    }

    fn render_line(
        &self,
        index: usize,
        draw_cols: usize,
        full_cols: usize,
        hud_start: Option<usize>,
        painter: &mut Painter,
    ) {
        if draw_cols == 0 {
            return;
        }
        let mut flags = vec![0; draw_cols];
        let cursor = self.display_cursor();
        if let Some((from, to)) = self.selection_columns(index, cursor) {
            if from < draw_cols {
                for flag in &mut flags[from..=to.min(draw_cols - 1)] {
                    *flag = SELECTED;
                }
            }
        }
        if self.mode == Mode::Search {
            let target = self.search.target;
            for (match_index, m) in self.search.matches.iter().enumerate() {
                if m.start.0 != index || m.start.1 >= draw_cols {
                    continue;
                }
                let flag = if Some(match_index) == target {
                    TARGET
                } else {
                    MATCH
                };
                for cell in &mut flags[m.start.1..=m.end.1.max(m.start.1).min(draw_cols - 1)] {
                    *cell |= flag;
                }
            }
        }
        if cursor.0 == index && cursor.1 < draw_cols && flags[cursor.1] & TARGET == 0 {
            flags[cursor.1] |= CURSOR;
        }

        let labels: Vec<(usize, char)> = if self.mode == Mode::Search {
            let limit = hud_start.unwrap_or(draw_cols).min(draw_cols);
            self.visible_row_labels(index, full_cols)
                .into_iter()
                .filter(|&(cell, _, _)| cell < limit)
                .map(|(cell, label, _)| (cell, label))
                .collect()
        } else {
            Vec::new()
        };

        let line = self.lines.get(index).map_or("", String::as_str);
        let style = |cell: usize| flags[cell.min(draw_cols - 1)];
        let mut col = 0;
        for (start, width, cluster) in cells(line) {
            if start + width > draw_cols {
                break;
            }
            match labels
                .iter()
                .find(|(cell, _)| (start..start + width).contains(cell))
            {
                // A label inside a wide cluster replaces it: blank the cells it does not cover.
                Some((cell, label)) => {
                    painter.pad(style(start), cell - start);
                    painter.label(*label);
                    for half in cell + 1..start + width {
                        painter.pad(style(half), 1);
                    }
                }
                None => painter.push(style(start), cluster),
            }
            col = start + width;
        }
        while col < draw_cols {
            // A label may sit on a blank cell right after a match that ends the text.
            if let Some((_, label)) = labels.iter().find(|(cell, _)| *cell == col) {
                painter.label(*label);
                col += 1;
                continue;
            }
            let limit = labels
                .iter()
                .map(|(cell, _)| *cell)
                .filter(|cell| *cell > col)
                .min()
                .unwrap_or(draw_cols);
            let run = flags[col..limit]
                .iter()
                .take_while(|flag| *flag == &flags[col])
                .count();
            painter.pad(flags[col], run);
            col += run;
        }
        painter.push(0, "");
    }
}

/// Appends styled text, emitting SGR only when the style changes.
struct Painter {
    out: String,
    style: u8,
}

impl Painter {
    fn push(&mut self, flags: u8, text: &str) {
        if flags != self.style {
            if flags == 0 {
                self.out.push_str(RESET);
            } else {
                self.out.push_str(&style(flags));
            }
            self.style = flags;
        }
        self.out.push_str(text);
    }

    fn pad(&mut self, flags: u8, cells: usize) {
        if cells > 0 {
            self.push(flags, &" ".repeat(cells));
        }
    }

    fn raw(&mut self, ansi: &str, text: &str) {
        self.out.push_str(ansi);
        self.out.push_str(text);
        self.style = u8::MAX;
    }

    fn label(&mut self, label: char) {
        let ansi = if label.is_ascii_uppercase() {
            STYLE_LABEL_SECONDARY
        } else {
            STYLE_LABEL_PRIMARY
        };
        self.out.push_str(ansi);
        self.out.push(label);
        self.style = u8::MAX;
    }
}

fn style(flags: u8) -> String {
    let mut params = String::from("\x1b[0");
    if flags & TARGET != 0 {
        params.push_str(";1;30;46");
    } else if flags & SELECTED != 0 {
        params.push_str(";30;44");
        if flags & MATCH != 0 {
            params.push_str(";1;4");
        }
    } else if flags & MATCH != 0 {
        params.push_str(";1;4;36");
    }
    if flags & CURSOR != 0 && flags & TARGET == 0 {
        params.push_str(";7");
    }
    params.push('m');
    params
}

fn bracket_pair(cluster: &str, include_angle: bool) -> Option<(char, char, bool)> {
    let mut chars = cluster.chars();
    let ch = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    match ch {
        '(' => Some(('(', ')', true)),
        ')' => Some(('(', ')', false)),
        '[' => Some(('[', ']', true)),
        ']' => Some(('[', ']', false)),
        '{' => Some(('{', '}', true)),
        '}' => Some(('{', '}', false)),
        '<' if include_angle => Some(('<', '>', true)),
        '>' if include_angle => Some(('<', '>', false)),
        _ => None,
    }
}

fn is_plain(key: &KeyWithModifier) -> bool {
    key.key_modifiers.is_empty()
}

fn is_ctrl_only(key: &KeyWithModifier) -> bool {
    key.key_modifiers.iter().eq([KeyModifier::Ctrl].iter())
}

fn is_alt_only(key: &KeyWithModifier) -> bool {
    key.key_modifiers.iter().eq([KeyModifier::Alt].iter())
}

fn apply_shift_char(ch: char, modifiers: &std::collections::BTreeSet<KeyModifier>) -> char {
    if modifiers.contains(&KeyModifier::Shift) && ch.is_ascii_lowercase() {
        ch.to_ascii_uppercase()
    } else {
        ch
    }
}

fn plain_or_shift_char(key: &KeyWithModifier) -> Option<char> {
    let BareKey::Char(ch) = key.bare_key else {
        return None;
    };
    if key.key_modifiers.is_empty() {
        Some(ch)
    } else if key.key_modifiers.iter().eq([KeyModifier::Shift].iter()) {
        Some(apply_shift_char(ch, &key.key_modifiers))
    } else {
        None
    }
}

/// Grapheme clusters of `line` with their first cell and their width in cells.
fn cells(line: &str) -> impl Iterator<Item = (usize, usize, &str)> {
    let mut col = 0;
    graphemes::clusters(line).map(move |(cluster, width)| {
        let start = col;
        col += width;
        (start, width, cluster)
    })
}

fn line_clusters(line: &str) -> Vec<(usize, &str)> {
    cells(line)
        .filter(|(_, w, _)| *w > 0)
        .map(|(col, _, cluster)| (col, cluster))
        .collect()
}

fn index_at_or_after(line_cells: &[(usize, &str)], col: usize) -> usize {
    line_cells.partition_point(|(start, _)| *start < col)
}

fn is_blank_cluster(cluster: &str) -> bool {
    cluster.chars().all(char::is_whitespace)
}

/// Vi word class: 0 = whitespace, 1 = keyword (`alphanumeric | '_'`), 2 = punctuation.
/// For WORD motions (`wide = true`), all non-whitespace belongs to class 1.
fn cluster_class(cluster: &str, wide: bool) -> u8 {
    if is_blank_cluster(cluster) {
        0
    } else if wide
        || cluster
            .chars()
            .next()
            .is_some_and(|ch| ch.is_alphanumeric() || ch == '_')
    {
        1
    } else {
        2
    }
}

/// First cell of the cluster covering `col`, so the cursor never sits inside a wide character.
/// Columns past the text are ordinary blank cells and stay where they are.
fn cluster_start(line: &str, col: usize) -> usize {
    cells(line)
        .find(|(start, width, _)| *start < col && col < *start + *width)
        .map_or(col, |(start, _, _)| start)
}

/// One cell left, landing on the start when that cell belongs to a wide cluster.
fn previous_column(line: &str, col: usize) -> usize {
    cluster_start(line, col.saturating_sub(1))
}

/// One cluster right. Blank cells past the text are ordinary cells: the cursor may move into
/// them.
fn next_column(line: &str, col: usize, width: usize) -> usize {
    for (start, cluster_width, _) in cells(line) {
        if cluster_width > 0 && start > col {
            return start;
        }
    }
    (col + 1).min(width - 1)
}

/// Text of the clusters that start inside the inclusive cell range, without trailing blanks.
fn slice(line: &str, from: usize, to: usize) -> String {
    let mut text: String = cells(line)
        .filter(|(start, _, _)| *start >= from && *start <= to)
        .map(|(_, _, cluster)| cluster)
        .collect();
    text.truncate(text.trim_end_matches(' ').len());
    text
}

fn ordered(a: Position, b: Position) -> (Position, Position) {
    if a <= b {
        (a, b)
    } else {
        (b, a)
    }
}

/// Pane text must not carry controls, bidi overrides, or box/block glyphs into Flash.
/// Tabs and box/block glyphs become spaces so column alignment stays intact.
fn sanitize(line: &str) -> String {
    if line.bytes().all(|b| (0x20..0x7f).contains(&b)) {
        return line.to_owned();
    }
    let mut out = String::with_capacity(line.len());
    let mut col = 0;
    for (cluster, width) in graphemes::clusters(line) {
        if cluster == "\t" {
            let spaces = TABSTOP - col % TABSTOP;
            for _ in 0..spaces {
                out.push(' ');
            }
            col += spaces;
            continue;
        }
        if cluster
            .chars()
            .any(|ch| matches!(ch, '\u{2500}'..='\u{259F}'))
        {
            for _ in 0..width {
                out.push(' ');
            }
            col += width;
            continue;
        }
        let filtered: String = cluster
            .chars()
            .filter(|c| {
                !c.is_control() && !matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
            })
            .collect();
        if !filtered.is_empty() {
            col += if filtered == cluster {
                width
            } else {
                display_width(&filtered)
            };
            out.push_str(&filtered);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contents(
        above: &[&str],
        viewport: &[&str],
        below: &[&str],
        cursor: Option<(usize, usize)>,
    ) -> PaneContents {
        let lines = |lines: &[&str]| lines.iter().map(|line| line.to_string()).collect();
        PaneContents {
            lines_above_viewport: lines(above),
            viewport: lines(viewport),
            lines_below_viewport: lines(below),
            selected_text: None,
            cursor,
        }
    }

    fn key(character: char) -> KeyWithModifier {
        KeyWithModifier::new(BareKey::Char(character))
    }

    fn ctrl(character: char) -> KeyWithModifier {
        KeyWithModifier::new(BareKey::Char(character)).with_ctrl_modifier()
    }

    fn alt(character: char) -> KeyWithModifier {
        KeyWithModifier::new(BareKey::Char(character)).with_alt_modifier()
    }

    fn shift(character: char) -> KeyWithModifier {
        KeyWithModifier::new(BareKey::Char(character)).with_shift_modifier()
    }

    fn named(bare_key: BareKey) -> KeyWithModifier {
        KeyWithModifier::new(bare_key)
    }

    fn typed(view: &mut View, characters: &str) {
        for character in characters.chars() {
            view.key(key(character));
        }
    }

    /// Frame text with the SGR styles removed, one entry per display row.
    fn plain(frame: &str) -> Vec<String> {
        let mut text = String::new();
        let mut ansi = false;
        for c in frame.chars() {
            match c {
                '\x1b' => ansi = true,
                'm' if ansi => ansi = false,
                _ if !ansi => text.push(c),
                _ => {}
            }
        }
        text.split("\r\n").map(str::to_owned).collect()
    }

    fn padded(text: &str, cols: usize) -> String {
        format!("{text}{}", " ".repeat(cols - display_width(text)))
    }

    fn with_right_hud(left: &str, hud: &str, cols: usize) -> String {
        let hud_w = display_width(hud);
        let body_cols = cols.saturating_sub(hud_w);
        let (left_vis, left_w) = prefix_within(left, body_cols);
        format!(
            "{left_vis}{}{hud}",
            " ".repeat(body_cols.saturating_sub(left_w))
        )
    }

    fn label_style(label: char) -> String {
        let ansi = if label.is_ascii_uppercase() {
            STYLE_LABEL_SECONDARY
        } else {
            STYLE_LABEL_PRIMARY
        };
        format!("{ansi}{label}")
    }

    #[test]
    fn starts_on_the_snapshot_viewport_at_the_pane_cursor() {
        let mut view = View::new(
            contents(&["above"], &["v0", "v1", "v2"], &["below"], Some((2, 1))),
            false,
        );
        assert_eq!(view.cursor, (2, 2));
        assert_eq!(view.top, 1);
        assert_eq!(
            plain(&view.render(3, 12)),
            [
                with_right_hud("v0", "[1/2]", 12),
                padded("v1", 12),
                padded("v2", 12),
            ]
        );
        assert_eq!(view.key(key('k')), Outcome::Redraw);
        assert_eq!(view.cursor, (1, 2));
        // Cursor stays pinned to the middle row as we step up from row 2 to row 1.
        assert_eq!(
            plain(&view.render(3, 12)),
            [
                with_right_hud("above", "[2/2]", 12),
                padded("v0", 12),
                padded("v1", 12),
            ]
        );
        view.key(key('k'));
        assert_eq!(view.cursor, (0, 2));
        // At the very top of the buffer, `top` clamps at 0 and the cursor moves to row 0.
        assert_eq!(
            plain(&view.render(3, 12)),
            [
                with_right_hud("above", "[2/2]", 12),
                padded("v0", 12),
                padded("v1", 12),
            ]
        );
        assert_eq!(
            plain(&view.render(4, 12)),
            [
                with_right_hud("above", "[1/1]", 12),
                padded("v0", 12),
                padded("v1", 12),
                padded("v2", 12),
            ]
        );
    }

    #[test]
    fn falls_back_to_the_prompt_row_without_a_usable_cursor() {
        let view = View::new(contents(&[], &["", "  ", "$ "], &[], None), false);
        assert_eq!(view.cursor, (2, 0));
        let view = View::new(contents(&[], &["$ "], &[], Some((9, 7))), false);
        assert_eq!(view.cursor, (0, 0));
        let mut view = View::new(contents(&[], &[], &[], None), false);
        assert_eq!(plain(&view.render(2, 3)), vec![padded("", 3); 2]);
        assert_eq!(view.key(key('j')), Outcome::Unchanged);
    }

    #[test]
    fn motions_step_over_whole_clusters_and_reach_blank_cells() {
        let mut view = View::new(
            contents(
                &[],
                &["a界bc", "e\u{301}f", "0123456789"],
                &[],
                Some((3, 0)),
            ),
            false,
        );
        assert_eq!(view.cursor, (0, 3));
        view.key(key('h'));
        view.key(key('h'));
        assert_eq!(view.cursor, (0, 0));
        assert_eq!(view.key(key('h')), Outcome::Unchanged);
        typed(&mut view, "llllllllll");
        assert_eq!(view.cursor, (0, 9));
        assert_eq!(view.key(key('l')), Outcome::Unchanged);
        assert_eq!(view.key(key('k')), Outcome::Unchanged);
        typed(&mut view, "jjj");
        assert_eq!(view.cursor, (2, 9));
        assert_eq!(view.key(key('j')), Outcome::Unchanged);
        typed(&mut view, "hhh");
        view.key(key('k'));
        assert_eq!(view.cursor, (1, 6));
        typed(&mut view, "hhhhh");
        assert_eq!(view.cursor, (1, 1));
        view.key(key('h'));
        assert_eq!(view.cursor, (1, 0));
        view.key(key('l'));
        assert_eq!(view.cursor, (1, 1));
    }

    #[test]
    fn vi_word_line_and_screen_motions_work() {
        let mut view = View::new(
            contents(
                &[],
                &["  foo.bar baz", "next_word end", "last"],
                &[],
                Some((0, 0)),
            ),
            false,
        );
        view.render(3, 20);
        view.key(key('^'));
        assert_eq!(view.cursor, (0, 2));
        view.key(key('w'));
        assert_eq!(view.cursor, (0, 5)); // '.'
        view.key(key('w'));
        assert_eq!(view.cursor, (0, 6)); // 'bar'
        view.key(key('e'));
        assert_eq!(view.cursor, (0, 8)); // 'r'
        view.key(key('w'));
        assert_eq!(view.cursor, (0, 10)); // 'baz'
        view.key(key('w'));
        assert_eq!(view.cursor, (1, 0)); // 'next_word'
        view.key(key('b'));
        assert_eq!(view.cursor, (0, 10)); // 'baz'
        view.key(key('B'));
        assert_eq!(view.cursor, (0, 2)); // 'foo.bar'
        view.key(key('W'));
        assert_eq!(view.cursor, (0, 10)); // 'baz'
        view.key(key('0'));
        assert_eq!(view.cursor, (0, 0));
        view.key(key('$'));
        assert_eq!(view.cursor, (0, 12));
        view.key(key('G'));
        assert_eq!(view.cursor.0, 2);
        view.key(key('g'));
        assert_eq!(view.cursor.0, 0);
        view.key(key('L'));
        assert_eq!(view.cursor.0, 2);
        view.key(key('M'));
        assert_eq!(view.cursor.0, 1);
        view.key(key('H'));
        assert_eq!(view.cursor.0, 0);
    }

    #[test]
    fn paragraph_motions_jump_between_blank_line_boundaries_and_repeat() {
        let lines = ["one", "two", "", "", "three", "four", "", "five", "six"];
        let mut view = View::new(contents(&[], &lines, &[], Some((0, 0))), false);

        assert_eq!(view.key(key('}')), Outcome::Redraw);
        assert_eq!(view.cursor.0, 2);
        assert_eq!(view.key(key('}')), Outcome::Redraw);
        assert_eq!(view.cursor.0, 6);
        assert_eq!(view.key(key('{')), Outcome::Redraw);
        assert_eq!(view.cursor.0, 3);
        assert_eq!(view.key(key('2')), Outcome::Redraw);
        assert_eq!(view.key(key('}')), Outcome::Redraw);
        assert_eq!(view.cursor.0, 8);
        assert_eq!(view.key(key('}')), Outcome::Unchanged);
    }

    #[test]
    fn vip_selects_the_current_paragraph_linewise() {
        let mut view = View::new(
            contents(
                &[],
                &["first", "", "second", "third", "  ", "fourth"],
                &[],
                Some((1, 2)),
            ),
            false,
        );

        assert_eq!(view.key(key('v')), Outcome::Redraw);
        assert_eq!(view.key(key('i')), Outcome::Unchanged);
        assert_eq!(view.key(key('p')), Outcome::Redraw);
        assert_eq!(
            view.anchor.map(|anchor| anchor.kind),
            Some(SelectionKind::Line)
        );
        assert_eq!(view.anchor.map(|anchor| anchor.at.0), Some(2));
        assert_eq!(view.cursor.0, 3);
        assert_eq!(view.selected_text().as_deref(), Some("second\nthird"));

        view.key(key('j'));
        view.key(key('v'));
        view.key(key('i'));
        view.key(key('p'));
        assert_eq!(
            view.anchor.map(|anchor| anchor.kind),
            Some(SelectionKind::Line)
        );
        assert_eq!(view.anchor.map(|anchor| anchor.at.0), Some(4));
        assert_eq!(view.cursor.0, 4);
    }

    #[test]
    fn char_find_repeat_bracket_match_and_count_prefixes_work() {
        let mut view = View::new(
            contents(
                &[],
                &[
                    "alpha:beta:gamma",
                    "fn call(a, [1, 2]) {",
                    "    let x = (a + 1);",
                    "}",
                    "line 5",
                ],
                &[],
                Some((0, 0)),
            ),
            false,
        );
        view.render(5, 30);

        // f / ; / , / F / t / T
        typed(&mut view, "f:");
        assert_eq!(view.cursor, (0, 5));
        view.key(key(';'));
        assert_eq!(view.cursor, (0, 10));
        view.key(key(','));
        assert_eq!(view.cursor, (0, 5));
        typed(&mut view, "ta");
        assert_eq!(view.cursor, (0, 8)); // before 'a' in beta
        view.key(key(';'));
        assert_eq!(view.cursor, (0, 11)); // before first 'a' in gamma
        typed(&mut view, "Tb");
        assert_eq!(view.cursor, (0, 7)); // after 'b' in beta
        typed(&mut view, "Fa");
        assert_eq!(view.cursor, (0, 4)); // second 'a' in alpha

        // Count prefixes: 2f: from col 0, 2j, 3G, 2w
        view.key(key('0'));
        typed(&mut view, "2f:");
        assert_eq!(view.cursor, (0, 10));
        typed(&mut view, "3G");
        assert_eq!(view.cursor.0, 2);
        typed(&mut view, "1G");
        assert_eq!(view.cursor.0, 0);
        typed(&mut view, "2j");
        assert_eq!(view.cursor.0, 2);

        // Matching brackets across lines and on-line forward scan
        view.key(key('k'));
        view.key(key('0'));
        view.key(key('%')); // scans forward to '(' at col 7, jumps to ')' at col 17
        assert_eq!(view.cursor, (1, 17));
        view.key(key('%')); // back to '('
        assert_eq!(view.cursor, (1, 7));
        typed(&mut view, "f{");
        assert_eq!(view.cursor, (1, 19));
        view.key(key('%')); // jumps across lines to '}' on row 3
        assert_eq!(view.cursor, (3, 0));
        view.key(key('%')); // back to '{'
        assert_eq!(view.cursor, (1, 19));
    }

    #[test]
    fn paging_and_half_page_motions_follow_cursor() {
        let above: Vec<String> = (0..30).map(|i| format!("a{i:02}")).collect();
        let above: Vec<&str> = above.iter().map(String::as_str).collect();
        let viewport: Vec<String> = (0..5).map(|i| format!("v{i}")).collect();
        let viewport: Vec<&str> = viewport.iter().map(String::as_str).collect();
        let mut view = View::new(contents(&above, &viewport, &[], Some((0, 0))), false);
        assert_eq!(view.cursor, (30, 0));
        view.key(key('k'));
        view.tick_scroll(DEFAULT_SCROLL_DURATION_SECS);
        let page = |rows: [&str; 5], hud: &str| {
            [
                with_right_hud(rows[0], hud, 12),
                padded(rows[1], 12),
                padded(rows[2], 12),
                padded(rows[3], 12),
                padded(rows[4], 12),
            ]
        };
        assert_eq!(
            plain(&view.render(5, 12)),
            page(["a27", "a28", "a29", "v0", "v1"], "[3/30]")
        );
        assert_eq!(view.key(ctrl('u')), Outcome::Redraw);
        assert_eq!(view.cursor, (27, 0));
        assert_eq!(view.key(ctrl('d')), Outcome::Redraw);
        assert_eq!(view.cursor, (29, 0));
        assert_eq!(view.key(named(BareKey::PageUp)), Outcome::Redraw);
        assert_eq!(view.cursor, (24, 0));
        assert!(view.is_animating());
        view.tick_scroll(DEFAULT_SCROLL_DURATION_SECS);
        assert!(!view.is_animating());
        assert_eq!(
            plain(&view.render(5, 12)),
            page(["a22", "a23", "a24", "a25", "a26"], "[8/30]")
        );
        for _ in 0..5 {
            view.key(ctrl('b'));
        }
        assert_eq!(view.cursor, (0, 0));
        assert_eq!(view.key(named(BareKey::PageUp)), Outcome::Unchanged);
        for _ in 0..7 {
            view.key(ctrl('f'));
        }
        assert_eq!(view.cursor, (34, 0));
        assert_eq!(view.top, 30);
        assert_eq!(view.key(named(BareKey::PageDown)), Outcome::Unchanged);
    }

    #[test]
    fn lazy_scrollback_rebases_indices_without_moving_viewport() {
        let mut view = View::new(contents(&[], &["v0", "v1", "v2"], &[], Some((1, 1))), false);
        assert!(view.needs_full_scrollback(&key('g')));
        assert!(view.needs_full_scrollback(&key('%')));
        assert!(view.needs_full_scrollback(&key('b')));
        assert!(view.needs_full_scrollback(&key('}')));
        assert!(view.needs_full_scrollback(&ctrl('u')));
        assert!(!view.needs_full_scrollback(&key('l')));

        view.key(key('v'));
        view.key(key('i'));
        assert!(view.needs_full_scrollback(&key('p')));
        view.key(key('j'));
        let before_frame = plain(&view.render(3, 20));
        assert_eq!(
            before_frame,
            [
                with_right_hud("v0", " VISUAL [0/0]", 20),
                padded("v1", 20),
                padded("v2", 20),
            ]
        );

        assert!(view.replace_scrollback(contents(
            &["old0", "old1", "old2"],
            &["v0", "v1", "v2"],
            &["below0"],
            Some((1, 1)),
        )));
        assert_eq!(view.top, 3);
        assert_eq!(view.cursor, (5, 1));
        assert_eq!(
            view.anchor,
            Some(Anchor {
                at: (4, 1),
                kind: SelectionKind::Char,
            })
        );
        // Body rows stay anchored while the top-right scroll counter updates to [1/4].
        assert_eq!(
            plain(&view.render(3, 20)),
            [
                with_right_hud("v0", " VISUAL [1/4]", 20),
                padded("v1", 20),
                padded("v2", 20),
            ]
        );

        // Now scrolling up reaches the lazily loaded lines.
        view.key(key('g'));
        assert_eq!(view.cursor.0, 0);
        view.tick_scroll(DEFAULT_SCROLL_DURATION_SECS);
        assert_eq!(
            plain(&view.render(3, 20)),
            [
                with_right_hud("old0", " VISUAL [4/4]", 20),
                padded("old1", 20),
                padded("old2", 20),
            ]
        );
    }

    #[test]
    fn full_scrollback_replaces_a_viewport_rewritten_between_snapshots() {
        let mut view = View::new(
            contents(&[], &["old0", "old1", "old2"], &[], Some((1, 1))),
            false,
        );
        view.render(3, 20);
        view.key(key('v'));
        view.key(key('j'));

        assert!(view.replace_scrollback(contents(
            &["history"],
            &["live0", "live1", "live2"],
            &["tail"],
            Some((1, 1)),
        )));

        assert_eq!(view.lines, ["history", "live0", "live1", "live2", "tail"]);
        assert_eq!(view.viewport_start, 1);
        assert_eq!(view.top, 1);
        assert_eq!(view.cursor, (3, 1));
        assert_eq!(
            view.anchor,
            Some(Anchor {
                at: (2, 1),
                kind: SelectionKind::Char,
            })
        );
        assert_eq!(
            plain(&view.render(3, 20)),
            [
                with_right_hud("live0", " VISUAL [1/2]", 20),
                padded("live1", 20),
                padded("live2", 20)
            ]
        );
    }

    #[test]
    fn shorter_snapshot_clamps_selection_and_refreshes_active_search() {
        let mut view = View::new(
            contents(&[], &["top", "middle", " x"], &[], Some((1, 2))),
            false,
        );
        view.render(3, 20);
        view.key(key('v'));
        view.key(key('s'));
        view.key(key('x'));
        assert_eq!(view.search.matches[0].start, (2, 1));

        assert!(view.replace_scrollback(contents(&[], &["界 x"], &[], None)));

        assert_eq!(view.cursor, (0, 0));
        assert_eq!(view.anchor.unwrap().at, (0, 0));
        assert_eq!(view.search.matches[0].start, (0, 3));
        assert_eq!(view.search.matches.len(), 1);
    }

    #[test]
    fn smooth_scroll_glides_eased_frames_retargets_and_snaps_on_search() {
        let above: Vec<String> = (0..60).map(|i| format!("row{i:02}")).collect();
        let above: Vec<&str> = above.iter().map(String::as_str).collect();
        let viewport: Vec<String> = (60..80).map(|i| format!("row{i:02}")).collect();
        let viewport: Vec<&str> = viewport.iter().map(String::as_str).collect();
        let mut view = View::new(contents(&above, &viewport, &[], Some((0, 10))), false);
        view.render(20, 20);
        assert_eq!(view.cursor, (70, 0));
        assert_eq!(view.top, 60);
        assert!(!view.is_animating());

        // Single-row centered step stays instant (no animation).
        view.key(key('k'));
        assert_eq!(view.cursor, (69, 0));
        assert_eq!(view.top, 59);
        assert_eq!(view.render_top, 59);
        assert!(!view.is_animating());

        // Half-page scroll animates smoothly from 59 down to 49 over ~100ms while keeping
        // the rendered cursor pinned to the exact center screen row (10) on every frame.
        view.key(ctrl('u'));
        assert_eq!(view.cursor, (59, 0));
        assert_eq!(view.top, 49);
        assert!(view.is_animating());
        assert!(view.render_top < 59 && view.render_top > 49);
        assert_eq!(view.display_cursor().0 - view.render_top, 10);

        let mut seen = vec![view.render_top];
        while view.is_animating() {
            if view.tick_scroll(0.016) {
                assert_eq!(view.display_cursor().0 - view.render_top, 10);
                seen.push(view.render_top);
            }
        }
        assert!(seen.len() >= 3, "expected multi-frame glide: {seen:?}");
        assert!(seen.windows(2).all(|pair| pair[0] > pair[1]));
        assert_eq!(*seen.last().unwrap(), 49);
        assert_eq!(view.display_cursor(), (59, 0));

        // Retargeting mid-animation continues from current render_top without jumping the cursor.
        view.key(ctrl('u'));
        let mid = view.render_top;
        assert!(view.is_animating());
        assert_eq!(view.display_cursor().0 - view.render_top, 10);
        view.key(ctrl('u'));
        assert_eq!(view.top, 29);
        assert!(view.render_top <= mid);
        assert_eq!(view.display_cursor().0 - view.render_top, 10);

        // Entering Search snaps immediately to `top` so labels align with the settled viewport.
        view.key(key('s'));
        assert!(!view.is_animating());
        assert_eq!(view.render_top, 29);
        assert_eq!(view.display_cursor(), (39, 0));
    }

    #[test]
    fn screen_motions_stay_within_viewport_and_narrow_search_hud_never_overflows() {
        let above: Vec<String> = (0..30).map(|i| format!("row{i:02}")).collect();
        let above: Vec<&str> = above.iter().map(String::as_str).collect();
        let viewport: Vec<String> = (30..40).map(|i| format!("row{i:02}")).collect();
        let viewport: Vec<&str> = viewport.iter().map(String::as_str).collect();
        let mut view = View::new(contents(&above, &viewport, &[], Some((0, 5))), false);
        view.render(10, 20);
        assert_eq!(view.top, 30);

        // H / M / L move the cursor within the current viewport without scrolling `top`.
        view.key(shift('h'));
        assert_eq!(view.top, 30);
        assert_eq!(view.cursor.0, 30);
        view.key(shift('h'));
        assert_eq!(view.top, 30);
        assert_eq!(view.cursor.0, 30);
        view.key(shift('l'));
        assert_eq!(view.top, 30);
        assert_eq!(view.cursor.0, 39);
        view.key(shift('m'));
        assert_eq!(view.top, 30);
        assert_eq!(view.cursor.0, 35);

        // Narrow search HUD never exceeds `cols` cells for any width or pattern.
        view.key(key('s'));
        for pattern in ["", "a", "abcdef", "界界界"] {
            view.pattern = pattern.to_owned();
            view.refresh_search();
            for cols in 1..=25 {
                let frame = plain(&view.render(2, cols));
                assert_eq!(frame.len(), 2, "cols={cols} pattern={pattern:?}");
                assert_eq!(
                    display_width(&frame[0]),
                    cols,
                    "row 0 overflow for cols={cols} pattern={pattern:?}: {:?}",
                    frame[0]
                );
            }
        }
    }

    #[test]
    fn pins_cursor_to_middle_except_near_top_and_bottom_of_buffer() {
        let above: Vec<String> = (0..60).map(|i| format!("row{i:02}")).collect();
        let above: Vec<&str> = above.iter().map(String::as_str).collect();
        let viewport: Vec<String> = (60..80).map(|i| format!("row{i:02}")).collect();
        let viewport: Vec<&str> = viewport.iter().map(String::as_str).collect();
        let mut view = View::new(contents(&above, &viewport, &[], Some((0, 19))), false);
        view.render(20, 20);

        // Bottom of buffer: cursor sits below middle with top clamped at max_top (60).
        view.key(key('k'));
        assert_eq!(view.cursor.0, 78);
        assert_eq!(view.top, 60);

        // Ctrl-u from the bottom immediately scrolls a full half-page and centers the cursor.
        view.key(ctrl('u'));
        assert_eq!(view.top, 50);
        assert_eq!(view.cursor.0, 60);
        assert_eq!(view.cursor.0 - view.top, 10);

        // Middle of buffer: cursor stays pinned at display row `rows / 2` (10).
        view.key(key('4'));
        view.key(key('0'));
        view.key(key('G'));
        assert_eq!(view.cursor.0, 39);
        assert_eq!(view.top, 29);
        assert_eq!(view.cursor.0 - view.top, 10);

        // Top of buffer: top clamps at 0 while cursor moves into rows 0..10.
        view.key(key('5'));
        view.key(key('G'));
        assert_eq!(view.cursor.0, 4);
        assert_eq!(view.top, 0);

        // Ctrl-d from the top immediately scrolls a full half-page and centers the cursor.
        view.key(ctrl('d'));
        assert_eq!(view.top, 10);
        assert_eq!(view.cursor.0, 20);
        assert_eq!(view.cursor.0 - view.top, 10);
    }

    #[test]
    fn visual_modes_swap_anchor_and_esc_cancel_chain() {
        let mut view = View::new(contents(&[], &["abc", "def"], &[], Some((1, 0))), false);
        assert_eq!(view.key(key('v')), Outcome::Redraw);
        assert_eq!(
            view.anchor,
            Some(Anchor {
                at: (0, 1),
                kind: SelectionKind::Char,
            })
        );
        assert!(plain(&view.render(2, 20))[0].ends_with(" VISUAL [0/0]"));
        view.key(key('j'));
        assert_eq!(view.key(ctrl('v')), Outcome::Redraw);
        assert_eq!(view.anchor.map(|a| a.kind), Some(SelectionKind::Block));
        assert!(plain(&view.render(2, 20))[0].ends_with(" V-BLOCK [0/0]"));
        assert_eq!(view.key(shift('v')), Outcome::Redraw);
        assert_eq!(view.anchor.map(|a| a.kind), Some(SelectionKind::Line));
        assert!(plain(&view.render(2, 20))[0].ends_with(" V-LINE [0/0]"));
        // Swap anchor and cursor with `o`.
        assert_eq!(view.key(key('o')), Outcome::Redraw);
        assert_eq!(view.cursor, (0, 1));
        assert_eq!(view.anchor.map(|a| a.at), Some((1, 1)));
        // Pending count clears on first Esc, selection on second, close on third.
        assert_eq!(view.key(key('3')), Outcome::Redraw);
        assert_eq!(view.key(named(BareKey::Esc)), Outcome::Redraw);
        assert!(view.anchor.is_some());
        assert_eq!(view.key(named(BareKey::Esc)), Outcome::Redraw);
        assert_eq!(view.anchor, None);
        assert_eq!(view.key(named(BareKey::Esc)), Outcome::Close);
    }

    #[test]
    fn yank_and_markdown_yank_copy_selection_and_keep_anchor() {
        let mut view = View::new(
            contents(&[], &["abcde  ", "fgh", "  "], &[], Some((1, 0))),
            false,
        );
        assert_eq!(
            view.key(key('y')),
            Outcome::Copy {
                text: "abcde".to_owned(),
                close: false,
            }
        );
        assert_eq!(view.status, Some(" [yanked] "));
        assert!(plain(&view.render(3, 20))[0].ends_with(" [yanked] "));
        assert_eq!(
            view.key(alt('y')),
            Outcome::Copy {
                text: "```\nabcde\n```\n".to_owned(),
                close: false,
            }
        );
        assert_eq!(view.status, Some(" [yanked md] "));

        view.key(shift('v'));
        view.key(key('j'));
        assert_eq!(
            view.key(key('y')),
            Outcome::Copy {
                text: "abcde\nfgh".to_owned(),
                close: false,
            }
        );
        assert_eq!(
            view.key(named(BareKey::Enter)),
            Outcome::Copy {
                text: "abcde\nfgh".to_owned(),
                close: true,
            }
        );
    }

    #[test]
    fn blank_yanks_copy_nothing_and_q_or_ctrl_c_close() {
        let mut view = View::new(contents(&[], &["", "abc"], &[], Some((0, 0))), false);
        assert_eq!(view.key(key('y')), Outcome::Unchanged);
        assert_eq!(view.key(named(BareKey::Enter)), Outcome::Close);
        assert_eq!(view.key(key('q')), Outcome::Close);
        assert_eq!(view.key(ctrl('c')), Outcome::Close);
    }

    #[test]
    fn search_scans_all_visible_rows_without_dimming_backdrop() {
        let mut view = View::new(
            contents(
                &["hidden match"],
                &["hello world", "other line", "bottom prompt"],
                &["below match"],
                Some((0, 2)),
            ),
            false,
        );
        view.render(3, 30);
        view.key(key('s'));

        // Empty prompt does not claim "no match".
        let empty_frame = plain(&view.render(3, 30));
        assert!(empty_frame[0].ends_with(" /  "));
        assert!(!empty_frame[0].contains("no match"));

        // Bottom line is visible and searchable.
        typed(&mut view, "bottom");
        assert_eq!(view.search.matches.len(), 1);
        assert_eq!(view.search.matches[0].start, (3, 0));

        // The backdrop stays at normal brightness; target uses cyan and labels use magenta.
        let frame = view.render(3, 30);
        assert!(frame.contains("\x1b[0;1;30;46mbottom"));
        assert!(!frame.contains("\x1b[0;2m"));
        assert!(frame.contains("other line"));
        assert!(frame.contains(&label_style('a')));
    }

    #[test]
    fn overlapping_matches_keep_the_whole_search_target_highlighted() {
        let mut view = View::new(contents(&[], &["", "x aaaa"], &[], Some((0, 1))), true);
        view.render(2, 24);
        typed(&mut view, "aa");

        let frame = view.render(2, 24);
        let target_style = "\x1b[0;1;30;46m";
        let (_, highlighted) = frame.split_once(target_style).unwrap();
        let after_first = highlighted.strip_prefix('a').unwrap();
        assert!(after_first
            .trim_start_matches(target_style)
            .starts_with('a'));
    }

    #[test]
    fn direct_search_closes_on_single_esc_before_jump_but_stays_in_browse_after_jump() {
        let mut view = View::new(contents(&[], &["alpha beta"], &[], Some((0, 0))), true);
        view.render(1, 20);
        assert_eq!(view.key(named(BareKey::Esc)), Outcome::Close);

        // Once the user jumps to a match, subsequent `s` -> `Esc` returns to Browse mode.
        let mut view = View::new(contents(&[], &["alpha beta"], &[], Some((0, 0))), true);
        view.render(1, 20);
        typed(&mut view, "beta");
        assert_eq!(view.key(named(BareKey::Enter)), Outcome::Redraw);
        assert_eq!(view.mode, Mode::Browse);
        assert_eq!(view.cursor, (0, 6));
        view.key(key('s'));
        assert_eq!(view.key(named(BareKey::Esc)), Outcome::Redraw);
        assert_eq!(view.mode, Mode::Browse);
    }

    #[test]
    fn overlapping_right_edge_labels_do_not_claim_hidden_keys() {
        // Two matches at cols 6 and 7 in an 8-col pane both map to label_column 7.
        let mut view = View::new(contents(&[], &["", "      xx"], &[], Some((0, 0))), false);
        view.render(2, 8);
        view.key(key('s'));
        view.key(key('x'));
        let drawn = view.visible_row_labels(1, 8);
        assert_eq!(drawn.len(), 1);
        let visible_label = drawn[0].1;
        let hidden_label = view
            .search
            .matches
            .iter()
            .filter_map(|m| m.label)
            .find(|&l| l != visible_label)
            .unwrap();
        // Pressing the hidden label extends the pattern instead of jumping.
        view.key(key(hidden_label));
        assert_eq!(view.mode, Mode::Search);
        assert_eq!(view.pattern, format!("x{hidden_label}"));
    }

    #[test]
    fn enter_and_labels_jump_and_keep_the_anchor() {
        let mut view = View::new(
            contents(
                &["scroll"],
                &["alpha beta", "gamma", "delta"],
                &[],
                Some((0, 0)),
            ),
            false,
        );
        view.render(4, 24);
        view.key(key('v'));
        view.key(key('s'));
        typed(&mut view, "gam");
        assert_eq!(view.key(named(BareKey::Enter)), Outcome::Redraw);
        assert_eq!(view.mode, Mode::Browse);
        assert_eq!(view.cursor, (2, 0));
        assert_eq!(
            view.anchor,
            Some(Anchor {
                at: (1, 0),
                kind: SelectionKind::Char,
            })
        );
        assert_eq!(
            view.key(key('y')),
            Outcome::Copy {
                text: "alpha beta\ng".to_owned(),
                close: false,
            }
        );
    }

    #[test]
    fn renders_every_row_at_full_width_with_sanitized_text_and_expanded_tabs() {
        let mut view = View::new(
            contents(
                &[],
                &["a界界", "red\x1b\t\u{202E}x", "e\u{301}f"],
                &[],
                Some((0, 2)),
            ),
            false,
        );
        let frame = view.render(3, 12);
        assert_eq!(
            plain(&frame),
            [
                with_right_hud("a界界", "[0/0]", 12),
                padded("red     x", 12),
                padded("e\u{301}f", 12),
            ]
        );
        assert!(frame.contains("\x1b[0;7me\u{301}\x1b[0mf"));
        assert_eq!(view.render(0, 20), "");
        assert_eq!(view.render(3, 0), "");

        view.render(3, 12);
        view.key(key('s'));
        typed(&mut view, "x");
        assert_eq!(view.search.matches[0].start, (1, 8));
    }

    #[test]
    fn box_and_block_glyphs_become_spaces_in_display_and_copied_text() {
        let mut view = View::new(contents(&[], &["keep ╹▀ text"], &[], Some((0, 0))), false);
        assert_eq!(view.lines[0], "keep    text");
        assert_eq!(
            view.key(key('y')),
            Outcome::Copy {
                text: "keep    text".to_owned(),
                close: false,
            }
        );
        assert_eq!(sanitize("é界e\u{301}"), "é界e\u{301}");
    }

    #[test]
    fn search_uses_the_same_spaces_in_place_of_box_and_block_glyphs() {
        let mut view = View::new(contents(&[], &["a─b", "╹▀abc"], &[], None), true);
        for pattern in ["─", "▀"] {
            view.pattern = pattern.into();
            view.refresh_search();
            assert!(view.search.matches.is_empty());
        }
        view.pattern = "ab".into();
        view.refresh_search();
        assert_eq!(view.search.matches.len(), 1);
        assert_eq!(view.search.matches[0].start, (1, 2));
    }
}
