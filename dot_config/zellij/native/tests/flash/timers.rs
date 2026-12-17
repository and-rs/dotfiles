use super::*;

#[test]
fn status_timer_ignores_stale_lazy_load_and_earlier_yank_timers() {
    let mut flash = Flash {
        full_loaded: true,
        stale_short_timers: 1,
        pending_status_timers: 2,
        view: Some(View::new(
            PaneContents {
                viewport: vec!["hello".to_owned()],
                ..Default::default()
            },
            false,
        )),
        ..Default::default()
    };
    let _ = flash
        .view
        .as_mut()
        .unwrap()
        .key(KeyWithModifier::new(BareKey::Char('y')));

    // Orphaned 20ms lazy-load timer drains cleanly without touching `[yanked]`.
    assert!(!flash.handle_timer(0.02));
    assert_eq!(flash.stale_short_timers, 0);
    assert_eq!(flash.pending_status_timers, 2);

    // First of two 1s timers decrements without clearing yet.
    assert!(!flash.handle_timer(1.0));
    assert_eq!(flash.pending_status_timers, 1);

    // Final 1s timer clears the status and requests redraw.
    assert!(flash.handle_timer(1.0));
    assert_eq!(flash.pending_status_timers, 0);
}

#[test]
fn delayed_scroll_timer_and_reset_do_not_wedge_scroll_state() {
    // A scroll tick delayed past 0.5s still drains when no status timer is pending.
    let mut flash = Flash {
        full_loaded: true,
        scroll_timer_in_flight: true,
        view: Some(View::new(
            PaneContents {
                viewport: vec!["hello".to_owned()],
                ..Default::default()
            },
            false,
        )),
        ..Default::default()
    };
    assert!(!flash.handle_timer(0.8));
    assert!(!flash.scroll_timer_in_flight);

    // Resetting a session while a scroll timer is in flight retires it into stale_short_timers.
    flash.scroll_timer_in_flight = true;
    flash.reset_session_state();
    assert!(!flash.scroll_timer_in_flight);
    assert_eq!(flash.stale_short_timers, 1);
    assert!(!flash.handle_timer(0.016));
    assert_eq!(flash.stale_short_timers, 0);
}
