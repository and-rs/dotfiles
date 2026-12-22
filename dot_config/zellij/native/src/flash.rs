mod search;
mod view;

use dotfiles_zellij_plugins::{FlashLaunch, PaneBounds, FLASH_LAUNCH};
use std::collections::BTreeMap;
use std::io::{self, Write as _};
use zellij_tile::prelude::*;

use self::view::{Outcome, View, DEFAULT_SCROLL_DURATION_SECS};

const LAZY_LOAD_DELAY_SECS: f64 = 0.02;
const SCROLL_TICK_SECS: f64 = 1.0 / 60.0;
const STATUS_CLEAR_DELAY_SECS: f64 = 1.0;
const STATUS_TIMER_MIN_SECS: f64 = 0.5;

struct SourcePane {
    id: u32,
    tab_id: usize,
    bounds: PaneBounds,
}

impl SourcePane {
    fn in_tab<'a>(&self, manifest: &'a PaneManifest, position: usize) -> Option<&'a PaneInfo> {
        manifest
            .panes
            .get(&position)?
            .iter()
            .find(|pane| !pane.is_plugin && !pane.is_suppressed && pane.id == self.id)
    }
}

#[derive(Default)]
pub(crate) struct Flash {
    permission: Option<PermissionStatus>,
    source: Option<SourcePane>,
    full_loaded: bool,
    seen_visible: bool,
    seen_focused: bool,
    pending_lazy_load: bool,

    /// Short timers (lazy-load or scroll ticks) orphaned by eager scrollback loads or session resets.
    stale_short_timers: usize,
    scroll_timer_in_flight: bool,

    /// In-flight status-clear timers across open/close cycles so stale timers cannot clear a newer
    /// `[yanked]` badge early.
    pending_status_timers: usize,
    smooth_scroll_disabled: bool,
    scroll_duration_ms: Option<u64>,
    view: Option<View>,
    error: Option<String>,
}

impl ZellijPlugin for Flash {
    fn load(&mut self, configuration: BTreeMap<String, String>) {
        self.apply_config(&configuration);
        let Some(request) = configuration
            .get(FLASH_LAUNCH)
            .and_then(|snapshot| serde_json::from_str::<FlashLaunch>(snapshot).ok())
        else {
            close_self();
            return;
        };
        self.open_session(request);
        subscribe(&[
            EventType::PermissionRequestResult,
            EventType::TabUpdate,
            EventType::PaneUpdate,
            EventType::Visible,
            EventType::Key,
            EventType::Timer,
        ]);
        request_permission(&[
            PermissionType::ReadApplicationState,
            PermissionType::ChangeApplicationState,
            PermissionType::ReadPaneContents,
            PermissionType::WriteToClipboard,
        ]);
    }

    fn update(&mut self, event: Event) -> bool {
        match event {
            Event::PermissionRequestResult(status) => {
                self.permission = Some(status);
                if status == PermissionStatus::Denied {
                    self.view = None;
                    self.error = Some("Flash plugin permissions were denied.".to_owned());
                }
                true
            }
            Event::TabUpdate(tabs) => {
                if self.source.as_ref().is_some_and(|source| {
                    tabs.iter()
                        .any(|tab| tab.active && tab.tab_id != source.tab_id)
                }) {
                    self.close();
                }
                false
            }
            Event::Visible(visible) => {
                if visible {
                    self.seen_visible = true;
                } else if self.seen_visible && self.permission.is_some() {
                    self.close();
                }
                false
            }
            Event::PaneUpdate(manifest) => {
                self.sync_overlay_geometry(&manifest);
                false
            }
            Event::Timer(elapsed) => self.handle_timer(elapsed),
            Event::Key(key) => self.handle_key(key),
            _ => false,
        }
    }

    fn render(&mut self, rows: usize, cols: usize) {
        if rows == 0 || cols == 0 {
            return;
        }
        let frame = if let Some(view) = &mut self.view {
            view.render(rows, cols)
        } else if let Some(error) = &self.error {
            render_error(error, rows, cols)
        } else {
            return;
        };
        if self.permission == Some(PermissionStatus::Granted)
            && !self.pending_lazy_load
            && !self.full_loaded
        {
            // The timer is handled after this render returns to Zellij.
            self.pending_lazy_load = true;
            set_timeout(LAZY_LOAD_DELAY_SECS);
        }
        let mut stdout = io::stdout().lock();
        let _ = stdout.write_all(frame.as_bytes());
        let _ = stdout.flush();
    }
}

impl Flash {
    pub(crate) fn handle_tab_update(&mut self, tabs: &[TabInfo]) {
        if self.source.as_ref().is_some_and(|source| {
            tabs.iter()
                .any(|tab| tab.active && tab.tab_id != source.tab_id)
        }) {
            self.close();
        }
    }

    pub(crate) fn open_session(&mut self, request: FlashLaunch) {
        self.reset_session_state();
        self.source = Some(SourcePane {
            id: request.source_pane,
            tab_id: request.tab_id,
            bounds: request.bounds,
        });
        self.view = Some(
            View::new(request.viewport, request.start_search)
                .with_smooth_scroll(self.scroll_duration_secs()),
        );
    }

    pub(crate) fn apply_config(&mut self, config: &BTreeMap<String, String>) {
        if let Some(val) = config.get("smooth_scrolling") {
            self.smooth_scroll_disabled = val.eq_ignore_ascii_case("false");
        }
        if let Some(ms) = config
            .get("scroll_animation_duration")
            .and_then(|val| val.parse::<u64>().ok())
        {
            self.scroll_duration_ms = Some(ms.clamp(1, 1000));
        }
    }

    fn scroll_duration_secs(&self) -> f64 {
        if self.smooth_scroll_disabled {
            0.0
        } else {
            self.scroll_duration_ms
                .map_or(DEFAULT_SCROLL_DURATION_SECS, |ms| ms as f64 / 1000.0)
        }
    }

    pub fn handle_timer(&mut self, elapsed: f64) -> bool {
        if elapsed >= STATUS_TIMER_MIN_SECS && self.pending_status_timers > 0 {
            return self.consume_status_timer();
        }
        if self.stale_short_timers > 0 {
            self.stale_short_timers -= 1;
            return false;
        }
        if self.pending_lazy_load {
            self.pending_lazy_load = false;
            if !self.full_loaded && self.view.is_some() {
                return self.load_full_scrollback();
            }
            return false;
        }
        if self.scroll_timer_in_flight {
            self.scroll_timer_in_flight = false;
            let dt = elapsed.clamp(0.004, 0.05);
            if let Some(view) = &mut self.view {
                let redraw = view.tick_scroll(dt);
                if view.is_animating() {
                    self.schedule_scroll_tick();
                }
                return redraw;
            }
            return false;
        }
        if self.pending_status_timers > 0 {
            return self.consume_status_timer();
        }
        false
    }

    fn consume_status_timer(&mut self) -> bool {
        self.pending_status_timers -= 1;
        if self.pending_status_timers == 0 {
            if let Some(view) = &mut self.view {
                return view.clear_status();
            }
        }
        false
    }

    fn schedule_scroll_tick(&mut self) {
        if !self.scroll_timer_in_flight {
            self.scroll_timer_in_flight = true;
            set_timeout(SCROLL_TICK_SECS);
        }
    }

    pub fn handle_key(&mut self, key: KeyWithModifier) -> bool {
        if self.permission != Some(PermissionStatus::Granted) || self.view.is_none() {
            let dismiss = matches!(key.bare_key, BareKey::Esc | BareKey::Char('q'))
                || (key.bare_key == BareKey::Char('c')
                    && key.key_modifiers.iter().eq([KeyModifier::Ctrl].iter()));
            if dismiss {
                self.close();
            }
            return false;
        }

        let needs_full = !self.full_loaded
            && self
                .view
                .as_ref()
                .is_some_and(|view| view.needs_full_scrollback(&key));
        let snapshot_changed = if needs_full {
            if self.pending_lazy_load {
                self.pending_lazy_load = false;
                self.stale_short_timers += 1;
            }
            self.load_full_scrollback()
        } else {
            false
        };

        let Some(view) = &mut self.view else {
            return false;
        };
        let outcome = view.key(key);
        let animating = view.is_animating();
        match outcome {
            Outcome::Unchanged => snapshot_changed,
            Outcome::Redraw => {
                if animating {
                    self.schedule_scroll_tick();
                }
                true
            }
            Outcome::Copy { text, close } => {
                copy_to_clipboard(&text);
                if close {
                    self.close();
                    false
                } else {
                    if animating {
                        self.schedule_scroll_tick();
                    }
                    self.pending_status_timers += 1;
                    set_timeout(STATUS_CLEAR_DELAY_SECS);
                    true
                }
            }
            Outcome::Close => {
                self.close();
                false
            }
        }
    }

    /// Phase 2: replace the quick viewport snapshot with one coherent full scrollback snapshot.
    /// Returns true when a redraw is needed.
    fn load_full_scrollback(&mut self) -> bool {
        if self.full_loaded {
            return false;
        }
        self.full_loaded = true;
        let Some(source) = &self.source else {
            return false;
        };
        if let Ok(contents) = get_pane_scrollback(PaneId::Terminal(source.id), true) {
            if let Some(view) = &mut self.view {
                return view.replace_scrollback(contents);
            }
        }
        false
    }

    fn reset_session_state(&mut self) {
        if self.pending_lazy_load {
            self.pending_lazy_load = false;
            self.stale_short_timers += 1;
        }
        if self.scroll_timer_in_flight {
            self.scroll_timer_in_flight = false;
            self.stale_short_timers += 1;
        }
        self.view = None;
        self.error = None;
        self.source = None;
        self.full_loaded = false;
        self.seen_visible = false;
        self.seen_focused = false;
    }

    fn close(&mut self) {
        // TODO(ex3): Dismiss the overlay without destroying the resident plugin.
        self.reset_session_state();
        close_self();
    }

    fn track_focus(&mut self, focused: Option<bool>) -> bool {
        match focused {
            Some(true) => {
                self.seen_focused = true;
                false
            }
            Some(false) => self.seen_focused && self.permission.is_some(),
            None => false,
        }
    }

    pub(crate) fn sync_overlay_geometry(&mut self, manifest: &PaneManifest) {
        let Some(tab_id) = self.source.as_ref().map(|source| source.tab_id) else {
            return;
        };
        let Some(tab) = get_tab_info(tab_id) else {
            self.close();
            return;
        };
        let own_id = get_plugin_ids().plugin_id;
        let own_focused = manifest
            .panes
            .get(&tab.position)
            .and_then(|panes| {
                panes
                    .iter()
                    .find(|pane| pane.is_plugin && pane.id == own_id)
            })
            .map(|pane| pane.is_focused);
        if self.track_focus(own_focused) {
            self.close();
            return;
        }
        let Some(source) = &mut self.source else {
            return;
        };
        let Some(pane) = source.in_tab(manifest, tab.position) else {
            self.close();
            return;
        };
        let Some(bounds) = PaneBounds::from_pane(pane) else {
            return;
        };
        if bounds != source.bounds {
            source.bounds = bounds;
            change_floating_panes_coordinates(vec![(
                PaneId::Plugin(own_id),
                bounds.floating_coordinates(),
            )]);
        }
    }
}

fn render_error(message: &str, rows: usize, cols: usize) -> String {
    let mut out = String::from("\x1b[0m");
    for row in 0..rows {
        if row > 0 {
            out.push_str("\r\n");
        }
        if row == 0 {
            let badge = " flash error ";
            let (badge_vis, badge_w) = zellij_tile::graphemes::prefix_within(badge, cols);
            out.push_str("\x1b[1;30;41m");
            out.push_str(badge_vis);
            out.push_str("\x1b[0m");
            let rem = cols.saturating_sub(badge_w);
            if rem > 0 {
                let hint = " press Esc, q, or Ctrl-c to close";
                let (hint_vis, hint_w) = zellij_tile::graphemes::prefix_within(hint, rem);
                out.push_str("\x1b[90m");
                out.push_str(hint_vis);
                out.push_str("\x1b[0m");
                if hint_w < rem {
                    out.push_str(&" ".repeat(rem - hint_w));
                }
            }
        } else if row == 2 {
            let (visible, width) = zellij_tile::graphemes::prefix_within(message, cols);
            out.push_str(visible);
            if width < cols {
                out.push_str(&" ".repeat(cols - width));
            }
        } else {
            out.push_str(&" ".repeat(cols));
        }
    }
    out
}

#[cfg(test)]
#[path = "../tests/flash/source.rs"]
mod source_tests;

#[cfg(test)]
#[path = "../tests/flash/timers.rs"]
mod timers_tests;

#[cfg(test)]
#[path = "../tests/flash/config.rs"]
mod config_tests;

#[cfg(test)]
#[path = "../tests/flash/focus.rs"]
mod focus_tests;

#[cfg(test)]
#[path = "../tests/flash/unification.rs"]
mod unification_tests;
