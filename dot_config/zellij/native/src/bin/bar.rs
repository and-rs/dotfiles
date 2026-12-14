use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{self, Write as _};
use zellij_tile::graphemes::{display_width, prefix_within, strip_control_characters};
use zellij_tile::prelude::*;

const RESET: &str = "\x1b[0m";
const BASE: &str = "\x1b[36;40m"; // cyan on black
const RESET_BASE: &str = "\x1b[0m\x1b[36;40m";
const ZOOM: &str = "\x1b[30;44m";
const PREFIX: &str = "\x1b[1;30;41m";
const ACTIVE: &str = "\x1b[1;30;45m";
const INDEX: &str = "\x1b[90m";

#[derive(PartialEq, Eq)]
enum PaneBadge {
    Count(usize),
    Fullscreen,
}

impl Default for PaneBadge {
    fn default() -> Self {
        Self::Count(0)
    }
}

#[derive(PartialEq, Eq)]
struct Tab {
    position: usize,
    name: String,
    active: bool,
}

#[derive(Default)]
struct Bar {
    mode: InputMode,
    tabs: Vec<Tab>,
    pane_badge: PaneBadge,
    user: String,
    host: String,
}

register_plugin!(Bar);

impl ZellijPlugin for Bar {
    fn load(&mut self, mut configuration: BTreeMap<String, String>) {
        let user = configuration.remove("user").unwrap_or_default();
        let host = configuration.remove("host").unwrap_or_default();
        self.user = strip_control_characters(&user).into_owned();
        self.host = strip_control_characters(&host).into_owned();

        subscribe(&[
            EventType::PermissionRequestResult,
            EventType::ModeUpdate,
            EventType::TabUpdate,
        ]);
        request_permission(&[PermissionType::ReadApplicationState]);
    }

    fn update(&mut self, event: Event) -> bool {
        match event {
            Event::PermissionRequestResult(_) => {
                // The permission prompt needs a selectable pane until it is dismissed.
                set_selectable(false);
                false
            }
            Event::ModeUpdate(info) => {
                let changed = self.mode != info.mode;
                self.mode = info.mode;
                changed
            }
            Event::TabUpdate(tabs) => self.update_tabs(tabs),
            _ => false,
        }
    }

    fn render(&mut self, rows: usize, cols: usize) {
        if rows > 0 && cols > 0 {
            let row = self.render_bar(cols);
            let mut stdout = io::stdout().lock();
            stdout.write_all(row.as_bytes()).unwrap();
            stdout.flush().unwrap();
        }
    }
}

impl Bar {
    fn update_tabs(&mut self, tabs: Vec<TabInfo>) -> bool {
        let pane_badge = match tabs.iter().rfind(|tab| tab.active) {
            Some(tab) if tab.is_fullscreen_active => PaneBadge::Fullscreen,
            Some(tab) => PaneBadge::Count(
                tab.selectable_tiled_panes_count + tab.selectable_floating_panes_count,
            ),
            None => PaneBadge::default(),
        };
        let tabs = tabs
            .into_iter()
            .map(|tab| Tab {
                position: tab.position,
                name: strip_control_characters(&tab.name).into_owned(),
                active: tab.active,
            })
            .collect();
        let changed = self.tabs != tabs || self.pane_badge != pane_badge;
        self.tabs = tabs;
        self.pane_badge = pane_badge;
        changed
    }

    fn render_bar(&self, cols: usize) -> String {
        let mut output = String::from(RESET_BASE);
        let mut remaining = cols;
        let count;
        let pane_badge = match self.pane_badge {
            PaneBadge::Count(panes) => {
                count = format!("[{panes}]");
                ("", count.as_str(), "")
            }
            PaneBadge::Fullscreen => (ZOOM, "[+]", BASE),
        };
        let mode_label = mode_label(self.mode);
        let mode_badge = if self.mode == InputMode::Normal {
            ("", mode_label, "")
        } else {
            (PREFIX, mode_label, RESET_BASE)
        };
        for (style, text, after_style) in [("", " ", ""), pane_badge, mode_badge, ("", " ┃", "")]
        {
            let (visible, width) = prefix_within(text, remaining);
            output.push_str(style);
            output.push_str(visible);
            output.push_str(after_style);
            if visible != text {
                output.push_str(RESET);
                return output;
            }
            remaining -= width;
        }

        let right = format!(" ┃ {} on {} ", self.user, self.host);
        let (right, right_width) = prefix_within(&right, remaining);
        let mut tab_room = remaining - right_width;

        // Keep the right segment anchored and include only whole tabs.
        for (i, tab) in self.tabs.iter().enumerate() {
            let index = (tab.position + 1).to_string();
            let width = usize::from(i > 0) + index.len() + 3 + display_width(&tab.name);
            if width > tab_room {
                break;
            }
            if i > 0 {
                output.push('┇');
            }
            if tab.active {
                write!(output, "{ACTIVE} {index} {} {RESET_BASE}", tab.name).unwrap();
            } else {
                write!(output, " {INDEX}{index}{BASE} {} ", tab.name).unwrap();
            }
            tab_room -= width;
        }
        write!(output, "{:tab_room$}{BASE}{right}{RESET}", "").unwrap();
        output
    }
}

fn mode_label(mode: InputMode) -> &'static str {
    match mode {
        InputMode::Normal => "[NOR]",
        InputMode::Locked => "[LCK]",
        InputMode::Resize => "[RES]",
        InputMode::Pane => "[PAN]",
        InputMode::Tab => "[TAB]",
        InputMode::Scroll => "[SCR]",
        InputMode::EnterSearch => "[ENT]",
        InputMode::Search => "[SRC]",
        InputMode::RenameTab => "[RNT]",
        InputMode::RenamePane => "[RNP]",
        InputMode::Session => "[SES]",
        InputMode::Move => "[MOV]",
        InputMode::Prompt => "[PRM]",
        InputMode::Tmux => "[TMX]",
        InputMode::RenameSession => "[RNS]",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redraw_depends_on_displayed_mode_and_tab_state() {
        let mut bar = Bar::default();
        let mut mode = ModeInfo {
            base_mode: Some(InputMode::Locked),
            ..Default::default()
        };
        assert!(!bar.update(Event::ModeUpdate(mode.clone())));
        mode.mode = InputMode::Tmux;
        assert!(bar.update(Event::ModeUpdate(mode.clone())));
        assert!(!bar.update(Event::ModeUpdate(mode)));

        let mut tab = TabInfo {
            name: "work".into(),
            active: true,
            selectable_tiled_panes_count: 2,
            selectable_floating_panes_count: 1,
            ..Default::default()
        };
        assert!(bar.update(Event::TabUpdate(vec![tab.clone()])));
        assert!(bar.render_bar(40).contains("[3]"));
        tab.viewport_columns = 80;
        assert!(!bar.update(Event::TabUpdate(vec![tab.clone()])));
        tab.is_fullscreen_active = true;
        assert!(bar.update(Event::TabUpdate(vec![tab.clone()])));
        tab.selectable_floating_panes_count = 0;
        assert!(!bar.update(Event::TabUpdate(vec![tab])));
        assert!(bar
            .render_bar(40)
            .contains(&format!("{ZOOM}[+]{BASE}{PREFIX}[TMX]")));
    }

    #[test]
    fn unicode_tabs_fit_by_cell_width_and_keep_the_right_edge() {
        let mut bar = Bar {
            user: "u".into(),
            host: "h".into(),
            ..Default::default()
        };
        bar.update(Event::TabUpdate(vec![
            TabInfo {
                position: 9,
                name: "界e\u{301}\n".into(),
                active: true,
                ..Default::default()
            },
            TabInfo {
                position: 10,
                name: "x".into(),
                ..Default::default()
            },
        ]));

        let plain = |cols| {
            [RESET, BASE, ZOOM, PREFIX, ACTIVE, INDEX]
                .iter()
                .fold(bar.render_bar(cols), |row, ansi| row.replace(ansi, ""))
        };
        assert_eq!(plain(24), " [0][NOR] ┃    ┃ u on h ");
        assert_eq!(plain(29), " [0][NOR] ┃ 10 界e\u{301}  ┃ u on h ");
        assert_eq!(plain(36), " [0][NOR] ┃ 10 界e\u{301} ┇ 11 x  ┃ u on h ");
        assert!(bar.render_bar(36).contains(&format!(
            "{ACTIVE} 10 界e\u{301} {RESET_BASE}┇ {INDEX}11{BASE} x "
        )));
        for cols in 0..=36 {
            assert_eq!(display_width(&plain(cols)), cols);
        }
    }
}
