use super::test_support::{contents, key, named, plain, typed};
use super::*;

fn label_style(label: char) -> String {
    let ansi = if label.is_ascii_uppercase() {
        STYLE_LABEL_SECONDARY
    } else {
        STYLE_LABEL_PRIMARY
    };
    format!("{ansi}{label}")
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
