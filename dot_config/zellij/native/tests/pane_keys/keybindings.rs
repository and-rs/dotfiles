use super::*;

fn message(payload: &str) -> PipeMessage {
    PipeMessage::new(
        PipeSource::Keybind,
        "pane_keys",
        &Some(payload.to_owned()),
        &None,
        true,
    )
}

#[test]
fn decodes_keybinding_messages_and_forwards_the_exact_editor_keys() {
    for (name, direction, control, alt) in [
        ("Left", Direction::Left, b"\x08", b"\x1bh"),
        ("Right", Direction::Right, b"\x0c", b"\x1bl"),
        ("Up", Direction::Up, b"\x0b", b"\x1bk"),
        ("Down", Direction::Down, b"\x0a", b"\x1bj"),
    ] {
        for (payload, expected_action, expected_bytes) in [
            (
                format!("focus {name}"),
                PaneAction::Focus,
                control.as_slice(),
            ),
            (format!("resize {name}"), PaneAction::Resize, alt.as_slice()),
        ] {
            let Some(KeyAction::Pane(parsed_action, parsed_direction)) =
                parse_message(&message(&payload))
            else {
                panic!("unparsed payload: {payload}");
            };
            assert_eq!(parsed_action, expected_action);
            assert_eq!(parsed_direction, direction);
            assert_eq!(parsed_action.editor_bytes(parsed_direction), expected_bytes);
        }
    }
}

#[test]
fn decodes_move_mode_digits_and_rejects_invalid_payloads() {
    assert_eq!(
        parse_message(&message("toggle_fullscreen")),
        Some(KeyAction::ToggleFullscreen)
    );
    for (payload, expected) in [
        ("swap 1", Some(1)),
        ("swap 5", Some(5)),
        ("swap 9", Some(9)),
        ("swap 0", None),
        ("swap 10", None),
        ("swap ten", None),
        ("swap", None),
        ("swaps 1", None),
    ] {
        assert_eq!(
            parse_message(&message(payload)),
            expected.map(KeyAction::Swap),
            "{payload}"
        );
    }
    assert_eq!(parse_message(&message("focus Sideways")), None);
    assert_eq!(
        parse_message(&message("close_pane")),
        Some(KeyAction::ClosePane)
    );
    assert_eq!(
        parse_message(&message("flash browse")),
        Some(KeyAction::Flash(false))
    );
    assert_eq!(
        parse_message(&message("flash search")),
        Some(KeyAction::Flash(true))
    );
    assert_eq!(parse_message(&message("flash other")), None);
}
