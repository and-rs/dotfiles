use super::test_support::{contents, ctrl, key, padded, plain, typed, with_right_hud};
use super::*;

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
