use super::*;

#[test]
fn focus_loss_closes_only_after_initial_focus_and_permissions() {
    let mut flash = Flash::default();
    assert!(!flash.track_focus(Some(false)));
    assert!(!flash.track_focus(Some(true)));
    assert!(flash.seen_focused);

    // Do not close before the permission result arrives.
    assert!(!flash.track_focus(Some(false)));

    flash.permission = Some(PermissionStatus::Granted);
    assert!(!flash.track_focus(None));
    assert!(!flash.track_focus(Some(true)));
    assert!(flash.track_focus(Some(false)));
}
