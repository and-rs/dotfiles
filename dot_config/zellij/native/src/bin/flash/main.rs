mod search;
mod view;

use std::collections::{BTreeMap, HashMap};
use std::io::{self, Write as _};
use zellij_tile::prelude::*;

use crate::view::{Outcome, View, DEFAULT_SCROLL_DURATION_SECS};

const LAZY_LOAD_DELAY_SECS: f64 = 0.02;
const SCROLL_TICK_SECS: f64 = 1.0 / 60.0;
const STATUS_CLEAR_DELAY_SECS: f64 = 1.0;
/// Boundary separating short lazy-load / animation timers from 1-second status-clear timers.
const STATUS_TIMER_MIN_SECS: f64 = 0.5;

#[derive(Default)]
struct Flash {
    own_plugin_id: Option<u32>,
    permission: Option<PermissionStatus>,
    pending_open: Option<bool>,
    active_tab: Option<usize>,
    pane_manifest: Option<PaneManifest>,
    last_focused_terminal: HashMap<usize, u32>,
    source_pane: Option<u32>,
    overlay_coords: Option<FloatingPaneCoordinates>,
    full_loaded: bool,
    needs_geometry: bool,
    seen_visible: bool,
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

register_plugin!(Flash);

impl ZellijPlugin for Flash {
    fn load(&mut self, configuration: BTreeMap<String, String>) {
        self.apply_config(&configuration);
        subscribe(&[
            EventType::PermissionRequestResult,
            EventType::PaneUpdate,
            EventType::TabUpdate,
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
                if status == PermissionStatus::Granted {
                    if let Some(start_search) = self.pending_open.take() {
                        return self.open(start_search);
                    }
                    // Stay hidden if reloaded in the background via `start-or-reload-plugin`.
                    if self.view.is_none() && self.error.is_none() {
                        hide_self();
                    }
                } else {
                    self.pending_open = None;
                }
                false
            }
            Event::TabUpdate(tabs) => {
                self.active_tab = tabs.iter().find(|tab| tab.active).map(|tab| tab.position);
                false
            }
            Event::Visible(visible) => {
                if visible {
                    if self.permission == Some(PermissionStatus::Granted)
                        && self.view.is_none()
                        && self.error.is_none()
                    {
                        hide_self();
                    } else {
                        self.seen_visible = true;
                    }
                } else if self.seen_visible {
                    self.close();
                }
                false
            }
            Event::PaneUpdate(manifest) => {
                for (&tab_position, panes) in &manifest.panes {
                    if let Some(focused) = panes
                        .iter()
                        .find(|pane| !pane.is_plugin && pane.is_focused && !pane.is_suppressed)
                    {
                        self.last_focused_terminal.insert(tab_position, focused.id);
                    }
                    let on_active_tab = self.active_tab.is_none_or(|tab| tab == tab_position);
                    if self.needs_geometry && on_active_tab {
                        if let Some(own_id) = self.own_plugin_id {
                            if panes.iter().any(|pane| {
                                pane.is_plugin && pane.id == own_id && !pane.is_suppressed
                            }) {
                                self.needs_geometry = false;
                                self.apply_overlay_geometry();
                            }
                        }
                    }
                }
                self.pane_manifest = Some(manifest);
                false
            }
            Event::Timer(elapsed) => self.handle_timer(elapsed),
            Event::Key(key) => self.handle_key(key),
            _ => false,
        }
    }

    fn pipe(&mut self, message: PipeMessage) -> bool {
        let Some(start_search) = parse_message(&message) else {
            return false;
        };
        match self.permission {
            Some(PermissionStatus::Granted) => self.open(start_search),
            Some(PermissionStatus::Denied) => {
                self.error = Some("Flash plugin permissions were denied.".to_owned());
                true
            }
            None => {
                self.pending_open = Some(start_search);
                false
            }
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
        let mut stdout = io::stdout().lock();
        let _ = stdout.write_all(frame.as_bytes());
        let _ = stdout.flush();
    }
}

impl Flash {
    fn apply_config(&mut self, config: &BTreeMap<String, String>) {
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

    fn open(&mut self, start_search: bool) -> bool {
        self.reset_session_state();
        self.needs_geometry = true;
        self.own_plugin_id = Some(get_plugin_ids().plugin_id);

        let Some(source) = self.resolve_source_pane() else {
            self.overlay_coords = fullscreen_borderless_coords();
            self.apply_overlay_geometry();
            self.error = Some("No terminal pane found to capture.".to_owned());
            return true;
        };

        self.overlay_coords = self
            .resolve_source_pane_info(source)
            .and_then(|pane| pane_overlay_coords(&pane))
            .or_else(fullscreen_borderless_coords);
        self.apply_overlay_geometry();

        // Phase 1: grab viewport-only scrollback synchronously for instant first paint.
        match get_pane_scrollback(PaneId::Terminal(source), false) {
            Ok(contents) => {
                self.source_pane = Some(source);
                self.view = Some(
                    View::new(contents, start_search)
                        .with_smooth_scroll(self.scroll_duration_secs()),
                );
                self.pending_lazy_load = true;
                set_timeout(LAZY_LOAD_DELAY_SECS);
                true
            }
            Err(err) => {
                self.error = Some(format!("Failed to read pane viewport: {err}"));
                true
            }
        }
    }

    fn handle_timer(&mut self, elapsed: f64) -> bool {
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

    fn handle_key(&mut self, key: KeyWithModifier) -> bool {
        if self.error.is_some() || self.view.is_none() {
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
        let Some(source) = self.source_pane else {
            return false;
        };
        if let Ok(contents) = get_pane_scrollback(PaneId::Terminal(source), true) {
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
        self.source_pane = None;
        self.overlay_coords = None;
        self.full_loaded = false;
        self.needs_geometry = false;
        self.seen_visible = false;
    }

    fn close(&mut self) {
        self.reset_session_state();
        hide_self();
    }

    fn apply_overlay_geometry(&self) {
        let plugin_id = self
            .own_plugin_id
            .unwrap_or_else(|| get_plugin_ids().plugin_id);
        let coords = self
            .overlay_coords
            .clone()
            .or_else(fullscreen_borderless_coords);
        if let Some(coords) = coords {
            set_pane_borderless(PaneId::Plugin(plugin_id), true);
            change_floating_panes_coordinates(vec![(PaneId::Plugin(plugin_id), coords)]);
        }
    }

    fn resolve_source_pane(&self) -> Option<u32> {
        if let Ok((_, PaneId::Terminal(id))) = get_focused_pane_info() {
            return Some(id);
        }
        let manifest = self.pane_manifest.as_ref()?;
        pick_source_pane(manifest, &self.last_focused_terminal, self.active_tab)
    }

    fn resolve_source_pane_info(&self, source: u32) -> Option<PaneInfo> {
        if let Some(info) = get_pane_info(PaneId::Terminal(source)) {
            return Some(info);
        }
        let manifest = self.pane_manifest.as_ref()?;
        find_pane_in_manifest(manifest, source, self.active_tab).cloned()
    }
}

fn fullscreen_borderless_coords() -> Option<FloatingPaneCoordinates> {
    FloatingPaneCoordinates::new(
        Some("0%".to_owned()),
        Some("0%".to_owned()),
        Some("100%".to_owned()),
        Some("100%".to_owned()),
        None,
        Some(true),
    )
}

/// Exact borderless floating coordinates matching `pane`'s content rectangle.
fn pane_overlay_coords(pane: &PaneInfo) -> Option<FloatingPaneCoordinates> {
    let use_content = pane.pane_content_columns > 0 && pane.pane_content_rows > 0;
    let (x, y, width, height) = if use_content {
        (
            pane.pane_content_x,
            pane.pane_content_y,
            pane.pane_content_columns,
            pane.pane_content_rows,
        )
    } else {
        (pane.pane_x, pane.pane_y, pane.pane_columns, pane.pane_rows)
    };
    if width == 0 || height == 0 {
        return None;
    }
    FloatingPaneCoordinates::new(
        Some(x.to_string()),
        Some(y.to_string()),
        Some(width.to_string()),
        Some(height.to_string()),
        None,
        Some(true),
    )
}

fn find_pane_in_manifest(
    manifest: &PaneManifest,
    source: u32,
    active_tab: Option<usize>,
) -> Option<&PaneInfo> {
    if let Some(tab_panes) = active_tab.and_then(|tab| manifest.panes.get(&tab)) {
        if let Some(pane) = tab_panes
            .iter()
            .find(|pane| !pane.is_plugin && pane.id == source)
        {
            return Some(pane);
        }
    }
    manifest
        .panes
        .values()
        .flatten()
        .find(|pane| !pane.is_plugin && pane.id == source)
}

fn parse_message(message: &PipeMessage) -> Option<bool> {
    if message.name != "flash" {
        return None;
    }
    match message.payload.as_deref() {
        Some("browse") => Some(false),
        Some("search") => Some(true),
        _ => None,
    }
}

/// Picks the terminal pane to capture when the plugin pane is already focused.
fn pick_source_pane(
    manifest: &PaneManifest,
    last_focused: &HashMap<usize, u32>,
    active_tab: Option<usize>,
) -> Option<u32> {
    let hint = active_tab.and_then(|tab| last_focused.get(&tab).copied());
    let panes: Vec<&PaneInfo> = match active_tab.and_then(|tab| manifest.panes.get(&tab)) {
        Some(tab_panes) => tab_panes.iter().collect(),
        None => manifest.panes.values().flatten().collect(),
    };

    let mut focused = None;
    let mut hint_alive = false;
    let mut first_tiled = None;
    let mut first_any = None;

    for pane in panes {
        if pane.is_plugin {
            continue;
        }
        if pane.is_focused && !pane.is_suppressed {
            focused = Some(pane.id);
        }
        if Some(pane.id) == hint && !pane.is_suppressed {
            hint_alive = true;
        }
        if first_tiled.is_none() && !pane.is_floating && !pane.is_suppressed {
            first_tiled = Some(pane.id);
        }
        if first_any.is_none() && !pane.is_suppressed {
            first_any = Some(pane.id);
        }
    }

    focused
        .or(if hint_alive { hint } else { None })
        .or(first_tiled)
        .or(first_any)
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
mod tests {
    use super::*;

    fn message(name: &str, payload: Option<&str>) -> PipeMessage {
        PipeMessage::new(
            PipeSource::Keybind,
            name,
            &payload.map(str::to_owned),
            &None,
            true,
        )
    }

    fn pane(id: u32, is_plugin: bool, is_focused: bool, is_floating: bool) -> PaneInfo {
        PaneInfo {
            id,
            is_plugin,
            is_focused,
            is_floating,
            ..Default::default()
        }
    }

    #[test]
    fn parses_flash_pipe_messages() {
        assert_eq!(
            parse_message(&message("flash", Some("browse"))),
            Some(false)
        );
        assert_eq!(parse_message(&message("flash", Some("search"))), Some(true));
        assert_eq!(parse_message(&message("flash", Some("other"))), None);
        assert_eq!(parse_message(&message("flash", None)), None);
        assert_eq!(parse_message(&message("pane_keys", Some("search"))), None);
    }

    #[test]
    fn picks_focused_then_hint_then_tiled_terminal_pane() {
        let mut manifest = PaneManifest::default();
        manifest.panes.insert(
            0,
            vec![
                pane(1, true, true, true),
                pane(2, false, false, false),
                pane(3, false, false, false),
            ],
        );
        let mut hints = HashMap::new();
        assert_eq!(pick_source_pane(&manifest, &hints, Some(0)), Some(2));
        hints.insert(0, 3);
        assert_eq!(pick_source_pane(&manifest, &hints, Some(0)), Some(3));

        manifest.panes.get_mut(&0).unwrap()[1].is_focused = true;
        assert_eq!(pick_source_pane(&manifest, &hints, Some(0)), Some(2));
    }

    #[test]
    fn overlays_source_pane_exact_content_bounds() {
        let pane = PaneInfo {
            id: 7,
            pane_x: 40,
            pane_y: 0,
            pane_columns: 80,
            pane_rows: 30,
            pane_content_x: 41,
            pane_content_y: 1,
            pane_content_columns: 78,
            pane_content_rows: 28,
            ..Default::default()
        };
        let coords = pane_overlay_coords(&pane).expect("valid pane bounds");
        let expected = FloatingPaneCoordinates::new(
            Some("41".to_owned()),
            Some("1".to_owned()),
            Some("78".to_owned()),
            Some("28".to_owned()),
            None,
            Some(true),
        )
        .unwrap();
        assert_eq!(coords, expected);

        assert!(pane_overlay_coords(&PaneInfo::default()).is_none());
    }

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

    #[test]
    fn smooth_scroll_config_mirrors_zellij_options() {
        let mut flash = Flash::default();
        assert!((flash.scroll_duration_secs() - 0.100).abs() < 1e-9);

        flash.apply_config(&BTreeMap::from([(
            "scroll_animation_duration".to_owned(),
            "250".to_owned(),
        )]));
        assert!((flash.scroll_duration_secs() - 0.250).abs() < 1e-9);

        flash.apply_config(&BTreeMap::from([(
            "smooth_scrolling".to_owned(),
            "false".to_owned(),
        )]));
        assert_eq!(flash.scroll_duration_secs(), 0.0);
    }
}
