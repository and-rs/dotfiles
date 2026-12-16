use super::test_support::{contents, ctrl, key, named, plain, shift};
use super::*;

fn alt(character: char) -> KeyWithModifier {
    KeyWithModifier::new(BareKey::Char(character)).with_alt_modifier()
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
