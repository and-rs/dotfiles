use super::*;

#[test]
fn focus_from_plugin_panes_uses_zellij_while_resize_stays_terminal_only() {
    assert_eq!(
        PaneAction::Focus.route(PaneId::Plugin(33), false, false),
        PaneActionRoute::Focus
    );
    assert_eq!(
        PaneAction::Resize.route(PaneId::Plugin(33), false, false),
        PaneActionRoute::NoOp
    );
    assert_eq!(
        PaneAction::Focus.route(PaneId::Terminal(7), true, false),
        PaneActionRoute::Editor
    );
    assert_eq!(
        PaneAction::Resize.route(PaneId::Terminal(7), false, false),
        PaneActionRoute::Resize
    );
    assert_eq!(
        PaneAction::Focus.route(PaneId::Terminal(7), false, true),
        PaneActionRoute::NoOp
    );
    assert_eq!(
        PaneAction::Focus.route(PaneId::Plugin(33), false, true),
        PaneActionRoute::NoOp
    );
    assert_eq!(
        PaneAction::Resize.route(PaneId::Terminal(7), false, true),
        PaneActionRoute::NoOp
    );
    assert_eq!(
        PaneAction::Focus.route(PaneId::Terminal(7), true, true),
        PaneActionRoute::Editor
    );
    assert_eq!(
        PaneAction::Resize.route(PaneId::Terminal(7), true, true),
        PaneActionRoute::Editor
    );
}

#[test]
fn fullscreen_toggle_uses_tab_state_instead_of_raw_pane_count() {
    assert!(!can_toggle_fullscreen(&TabInfo {
        selectable_tiled_panes_count: 1,
        ..Default::default()
    }));
    assert!(can_toggle_fullscreen(&TabInfo {
        selectable_tiled_panes_count: 2,
        ..Default::default()
    }));
    assert!(can_toggle_fullscreen(&TabInfo {
        selectable_tiled_panes_count: 1,
        is_fullscreen_active: true,
        ..Default::default()
    }));
    assert!(can_toggle_fullscreen(&TabInfo {
        selectable_tiled_panes_count: 1,
        are_floating_panes_visible: true,
        ..Default::default()
    }));
}

#[test]
fn close_prompt_results_are_bound_to_their_request_ids() {
    let mut pending = BTreeMap::from([(41, PaneId::Terminal(2)), (42, PaneId::Plugin(33))]);
    assert_eq!(
        confirmed_close_target(&mut pending, 42, PromptResult::Confirmed(true)),
        Some(PaneId::Plugin(33))
    );
    assert_eq!(
        confirmed_close_target(&mut pending, 41, PromptResult::Cancelled),
        None
    );
    assert!(pending.is_empty());
}

#[test]
fn identifies_editors_by_executable_basename() {
    for command in ["nvim", "/usr/bin/vim", "./view"] {
        assert!(is_editor(command), "{command}");
    }
    for command in ["", "bash", "vimdiff", "/usr/bin/nvim-wrapper"] {
        assert!(!is_editor(command), "{command}");
    }
}
