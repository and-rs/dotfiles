use super::{display_width, prefix_within, BareKey, KeyWithModifier, PaneContents, View};

pub(super) fn contents(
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

pub(super) fn key(character: char) -> KeyWithModifier {
    KeyWithModifier::new(BareKey::Char(character))
}

pub(super) fn ctrl(character: char) -> KeyWithModifier {
    KeyWithModifier::new(BareKey::Char(character)).with_ctrl_modifier()
}

pub(super) fn shift(character: char) -> KeyWithModifier {
    KeyWithModifier::new(BareKey::Char(character)).with_shift_modifier()
}

pub(super) fn named(bare_key: BareKey) -> KeyWithModifier {
    KeyWithModifier::new(bare_key)
}

pub(super) fn typed(view: &mut View, characters: &str) {
    for character in characters.chars() {
        view.key(key(character));
    }
}

/// Frame text with the SGR styles removed, one entry per display row.
pub(super) fn plain(frame: &str) -> Vec<String> {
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

pub(super) fn padded(text: &str, cols: usize) -> String {
    format!("{text}{}", " ".repeat(cols - display_width(text)))
}

pub(super) fn with_right_hud(left: &str, hud: &str, cols: usize) -> String {
    let hud_w = display_width(hud);
    let body_cols = cols.saturating_sub(hud_w);
    let (left_vis, left_w) = prefix_within(left, body_cols);
    format!(
        "{left_vis}{}{hud}",
        " ".repeat(body_cols.saturating_sub(left_w))
    )
}
