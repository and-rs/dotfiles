use super::*;
use crate::plugin::{Plugin, EVENTS, PERMISSIONS};

fn snapshot(source_pane: u32) -> FlashLaunch {
    FlashLaunch {
        tab_id: 1,
        source_pane,
        start_search: false,
        bounds: PaneBounds {
            x: 2,
            y: 3,
            width: 40,
            height: 12,
        },
        viewport: PaneContents {
            viewport: vec!["hello".to_owned()],
            ..Default::default()
        },
    }
}

#[test]
#[ignore = "run with just zellij_ex 1"]
fn ex1_opening_again_resets_per_session_state() {
    let mut flash = Flash::default();
    flash.open_session(snapshot(10));
    flash.full_loaded = true;
    flash.seen_visible = true;
    flash.seen_focused = true;
    flash.error = Some("old session error".to_owned());

    flash.open_session(snapshot(20));

    assert!(!flash.full_loaded, "reopening must reload scrollback");
    assert!(!flash.seen_visible && !flash.seen_focused);
    assert!(flash.error.is_none());
    assert_eq!(flash.source.as_ref().map(|source| source.id), Some(20));
    assert!(flash.view.is_some());
}

#[test]
#[ignore = "run with just zellij_ex 1"]
fn ex1_reopening_retires_old_timers_and_preserves_settings() {
    let mut flash = Flash::default();
    flash.open_session(snapshot(10));
    flash.permission = Some(PermissionStatus::Granted);
    flash.scroll_duration_ms = Some(250);
    flash.pending_lazy_load = true;
    flash.pending_status_timers = 1;

    flash.open_session(snapshot(20));

    assert!(!flash.pending_lazy_load, "the old lazy load is still armed");
    assert_eq!(flash.stale_short_timers, 1);
    assert_eq!(flash.pending_status_timers, 1);
    assert_eq!(flash.permission, Some(PermissionStatus::Granted));
    assert_eq!(flash.scroll_duration_ms, Some(250));
}

#[test]
#[ignore = "run with just zellij_ex 2"]
fn ex2_resident_subscribes_and_requests_permissions_for_flash() {
    for event in [EventType::Visible, EventType::Key, EventType::Timer] {
        assert!(EVENTS.contains(&event), "missing subscription: {event:?}");
    }
    assert!(PERMISSIONS.contains(&PermissionType::WriteToClipboard));
}

#[test]
#[ignore = "run with just zellij_ex 2"]
fn ex2_flash_receives_permissions_before_its_first_session() {
    let mut plugin = Plugin::default();
    plugin.update(Event::PermissionRequestResult(PermissionStatus::Granted));
    assert_eq!(plugin.flash.permission, Some(PermissionStatus::Granted));
}

#[test]
#[ignore = "run with just zellij_ex 2"]
fn ex2_resident_routes_visibility_to_active_flash() {
    let mut plugin = Plugin::default();
    plugin.flash.open_session(snapshot(10));

    assert!(!plugin.update(Event::Visible(true)));
    assert!(plugin.flash.seen_visible, "Flash missed the Visible event");
}

#[test]
#[ignore = "run with just zellij_ex 2"]
fn ex2_resident_propagates_flash_redraws() {
    let mut plugin = Plugin::default();
    plugin.flash.open_session(snapshot(10));
    plugin.flash.pending_status_timers = 1;
    let view = plugin.flash.view.as_mut().unwrap();
    let _ = view.key(KeyWithModifier::new(BareKey::Char('y')));

    assert!(plugin.update(Event::Timer(1.0)), "Flash requested a redraw");
    assert_eq!(plugin.flash.pending_status_timers, 0);
}

#[test]
#[ignore = "run with just zellij_ex 2"]
fn ex2_resident_delivers_late_timers_even_when_flash_is_hidden() {
    let mut plugin = Plugin::default();
    plugin.flash.stale_short_timers = 1;

    assert!(!plugin.update(Event::Timer(0.02)));
    assert_eq!(plugin.flash.stale_short_timers, 0);
}

#[test]
#[ignore = "run with just zellij_ex 2"]
fn ex2_resident_render_starts_loading_full_scrollback() {
    let mut plugin = Plugin::default();
    plugin.flash.open_session(snapshot(10));
    plugin.flash.permission = Some(PermissionStatus::Granted);

    plugin.render(12, 40);
    assert!(plugin.flash.pending_lazy_load, "Flash was not rendered");
}

#[test]
#[ignore = "run with just zellij_ex 3"]
fn ex3_open_uses_the_resident_flash_session_and_returns_source_bounds() {
    let mut plugin = Plugin::default();
    let request = snapshot(10);
    let bounds = request.bounds;

    assert_eq!(plugin.open_flash(request), Some(bounds));
    assert_eq!(
        plugin.flash.source.as_ref().map(|source| source.id),
        Some(10)
    );
    assert!(plugin.flash.view.is_some());
}

#[test]
#[ignore = "run with just zellij_ex 3"]
fn ex3_dismissed_flash_can_reopen_in_the_same_plugin() {
    let mut plugin = Plugin::default();
    assert!(plugin.open_flash(snapshot(10)).is_some());

    assert!(!plugin.update(Event::Key(KeyWithModifier::new(BareKey::Esc))));
    assert!(plugin.flash.source.is_none(), "Flash stayed open after Esc");

    assert!(plugin.open_flash(snapshot(20)).is_some());
    assert_eq!(
        plugin.flash.source.as_ref().map(|source| source.id),
        Some(20)
    );
}

#[test]
#[ignore = "run with just zellij_ex 4"]
fn ex4_old_flash_entry_point_and_artifact_are_removed() {
    let native = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    for path in ["src/flash_main.rs", "../plugins/bin/flash.wasm"] {
        assert!(!native.join(path).exists(), "remove {path}");
    }
}

#[test]
#[ignore = "run with just zellij_ex 4"]
fn ex4_build_recipes_only_reference_the_resident_artifact() {
    let justfile = include_str!("../../../../../justfile");
    for line in justfile
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
    {
        assert!(
            !line.contains("flash.wasm"),
            "outdated build recipe: {}",
            line.trim()
        );
    }
}
