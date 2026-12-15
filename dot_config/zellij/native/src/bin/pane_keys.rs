use dotfiles_zellij_plugins::{FlashLaunch, PaneBounds, FLASH_LAUNCH};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use zellij_tile::prelude::actions::Action;
use zellij_tile::prelude::*;

const SWAP_TAG: &str = "tab_swap";
const RELOAD_PIPE: &str = "pane_keys_reload_handshake";
const BUILD_ID: &str = concat!("PANE_KEYS_BUILD_ID=", env!("PANE_KEYS_BUILD_ID"));

#[derive(Default)]
struct PaneKeys {
    permission: Option<PermissionStatus>,
    pending: Vec<KeyAction>,
    tabs: Vec<Tab>,
    panes: PaneManifest,
    panes_received: bool,
    pending_reload: Option<ReloadRequest>,
    pending_close_prompts: BTreeMap<u64, PaneId>,
    swap: Option<Swap>,
    swap_generation: u64,
}

register_plugin!(PaneKeys);

impl ZellijPlugin for PaneKeys {
    fn load(&mut self, _: BTreeMap<String, String>) {
        subscribe(&[
            EventType::PermissionRequestResult,
            EventType::TabUpdate,
            EventType::PaneUpdate,
            EventType::ActionComplete,
            EventType::ConfigWasWrittenToDisk,
            EventType::FailedToWriteConfigToDisk,
            EventType::PromptResult,
        ]);
        request_permission(&[
            PermissionType::ReadApplicationState,
            PermissionType::ReadPaneContents,
            PermissionType::ChangeApplicationState,
            PermissionType::WriteToStdin,
            PermissionType::RunActionsAsUser,
            PermissionType::Reconfigure,
            PermissionType::ReadCliPipes,
            PermissionType::MessageAndLaunchOtherPlugins,
            PermissionType::OpenTerminalsOrPlugins,
        ]);
    }

    fn update(&mut self, event: Event) -> bool {
        match event {
            Event::PermissionRequestResult(status) => {
                self.permission = Some(status);
                set_selectable(false);
                hide_self();
                let pending = std::mem::take(&mut self.pending);
                for action in pending {
                    match status {
                        PermissionStatus::Granted => self.apply(action),
                        PermissionStatus::Denied => self.deny(action),
                    }
                }
            }
            Event::TabUpdate(tabs) => {
                self.tabs = tabs
                    .into_iter()
                    .map(|tab| Tab {
                        id: tab.tab_id,
                        position: tab.position,
                    })
                    .collect();
            }
            Event::PaneUpdate(panes) => {
                self.panes = panes;
                if !std::mem::replace(&mut self.panes_received, true)
                    && self.pending_reload.is_some()
                {
                    reload_config_file();
                }
            }
            // Zellij also emits this event when reloading leaves the config unchanged.
            Event::ConfigWasWrittenToDisk if self.panes_received => {
                if let Some(request) = self.pending_reload.take() {
                    self.finish_reload(request);
                }
            }
            Event::FailedToWriteConfigToDisk(_) if self.panes_received => {
                if let Some(request) = self.pending_reload.take() {
                    reply(&request.pipe_id, "config_reload_failed", 1);
                }
            }
            Event::PromptResult(request_id, result) => {
                self.finish_close_prompt(request_id, result);
            }
            Event::ActionComplete(_, _, context) => self.complete_swap(&context),
            _ => {}
        }
        false
    }

    fn pipe(&mut self, message: PipeMessage) -> bool {
        if message.name == RELOAD_PIPE {
            if message.payload.is_none() {
                return false;
            }
            let Some(request) = reload_request(&message) else {
                if let PipeSource::Cli(pipe_id) = &message.source {
                    reply(pipe_id, "invalid_reload_request", 2);
                }
                return false;
            };
            block_cli_pipe_input(&request.pipe_id);
            match self.permission {
                Some(PermissionStatus::Granted) => self.apply(KeyAction::Reload(request)),
                Some(PermissionStatus::Denied) => self.deny(KeyAction::Reload(request)),
                None => self.pending.push(KeyAction::Reload(request)),
            }
            return false;
        }
        let Some(action) = parse_message(&message) else {
            return false;
        };
        match self.permission {
            Some(PermissionStatus::Granted) => self.apply(action),
            Some(PermissionStatus::Denied) => {}
            // Zellij can replay cached keybind messages before the permission result.
            None => self.pending.push(action),
        }
        false
    }
}

impl PaneKeys {
    fn apply(&mut self, action: KeyAction) {
        match action {
            KeyAction::Pane(action, direction) => action.apply(direction),
            KeyAction::Swap(digit) => self.start_swap(digit),
            KeyAction::Flash(start_search) => self.launch_flash(start_search),
            KeyAction::ClosePane => self.request_close_pane(),
            KeyAction::ToggleFullscreen => {
                if let Ok((tab_id, _)) = get_focused_pane_info() {
                    if get_tab_info(tab_id).is_some_and(|tab| can_toggle_fullscreen(&tab)) {
                        run_action(Action::ToggleFocusFullscreen, BTreeMap::new());
                    }
                }
            }
            KeyAction::Reload(request) => self.reload(request),
        }
    }

    fn deny(&self, action: KeyAction) {
        if let KeyAction::Reload(request) = action {
            reply(&request.pipe_id, "permission_denied", 1);
        }
    }

    fn reload(&mut self, request: ReloadRequest) {
        if request.expected_build_id != BUILD_ID {
            reply(&request.pipe_id, "build_mismatch", 2);
            return;
        }
        if self.pending_reload.is_some() {
            reply(&request.pipe_id, "reload_in_progress", 1);
            return;
        }
        self.pending_reload = Some(request);
        if self.panes_received {
            reload_config_file();
        }
    }

    fn request_close_pane(&mut self) {
        let Ok((_, pane_id)) = get_focused_pane_info() else {
            self.notify("Could not identify the focused pane; nothing was closed.");
            return;
        };

        let request_id = prompt(
            PromptRequest::confirm("Close this pane?")
                .yes("Close")
                .no("Cancel")
                .placement(PromptPlacement::Center)
                .capture_all_keys(true),
        );
        self.pending_close_prompts.insert(request_id, pane_id);
    }

    fn finish_close_prompt(&mut self, request_id: u64, result: PromptResult) {
        if let Some(pane_id) =
            confirmed_close_target(&mut self.pending_close_prompts, request_id, result)
        {
            close_pane_with_id(pane_id);
        }
    }

    fn notify(&self, message: &str) {
        let _ = prompt(PromptRequest::notify(message.to_owned()));
    }

    fn finish_reload(&mut self, request: ReloadRequest) {
        let config = read_config();
        if config.config_file_path.as_deref() != Some(request.expected_config_path.as_str())
            || !has_live_reload_binding(&config)
        {
            reply(&request.pipe_id, "config_not_verified", 1);
            return;
        }

        let resident_plugins_requested = self.reload_layout_plugins();
        if let Some(flash_url) = self.flash_url() {
            for id in suppressed_flash_ids(&self.panes, &flash_url) {
                close_pane_with_id(PaneId::Plugin(id));
            }
        }
        reply(
            &request.pipe_id,
            &format!(
                "build_id = \"{BUILD_ID}\"\nresident_plugins_requested = {resident_plugins_requested}"
            ),
            0,
        );
    }

    /// Opens Flash at the focused terminal's content rectangle on the first frame.
    fn launch_flash(&self, start_search: bool) {
        let Ok((tab_id, source @ PaneId::Terminal(source_pane))) = get_focused_pane_info() else {
            return;
        };
        let Some(flash_url) = self.flash_url() else {
            self.notify("Flash could not locate its plugin.");
            return;
        };
        let Ok(mut viewport) = get_pane_scrollback(source, false) else {
            self.notify("Flash could not read the terminal viewport.");
            return;
        };
        let Some(bounds) = get_pane_info(source)
            .as_ref()
            .and_then(PaneBounds::from_pane)
        else {
            return;
        };
        if get_focused_pane_info().ok() != Some((tab_id, source)) {
            return;
        }
        viewport.selected_text = None;
        let request = FlashLaunch {
            tab_id,
            source_pane,
            start_search,
            bounds,
            viewport,
        };
        let Ok(snapshot) = serde_json::to_string(&request) else {
            self.notify("Flash could not prepare the terminal snapshot.");
            return;
        };

        open_plugin_pane_floating(
            &flash_url,
            BTreeMap::from([(FLASH_LAUNCH.to_owned(), snapshot)]),
            Some(bounds.floating_coordinates()),
            BTreeMap::new(),
        );
    }

    fn flash_url(&self) -> Option<String> {
        let own_id = get_plugin_ids().plugin_id;
        self.panes
            .panes
            .values()
            .flatten()
            .find(|pane| pane.is_plugin && pane.id == own_id)
            .and_then(|pane| pane.plugin_url.as_deref())
            .and_then(|url| url.strip_suffix("/pane_keys.wasm"))
            .map(|dir| format!("{dir}/flash.wasm"))
    }

    fn reload_layout_plugins(&self) -> usize {
        let own_id = get_plugin_ids().plugin_id;
        let plugin_ids = reloadable_layout_plugin_ids(&self.panes, own_id);
        for plugin_id in &plugin_ids {
            reload_plugin_with_id(*plugin_id);
        }
        plugin_ids.len()
    }

    fn start_swap(&mut self, digit: usize) {
        // Drop input while a swap is in flight so rapid digits cannot overwrite it.
        if self.swap.is_some() {
            return;
        }
        let Ok((source_id, _)) = get_focused_pane_info() else {
            return;
        };
        self.swap_generation += 1;
        let generation = self.swap_generation;
        let Some(swap) = Swap::plan(generation, &self.tabs, source_id, digit) else {
            return;
        };
        run_action(swap.source_move(), swap_context(generation));
        self.swap = Some(swap);
    }

    // The second move is chained on the first one's completion because run_action calls
    // are routed on independent threads and would race each other. The swap stays in
    // place until the final move completes so input cannot start a new swap on top of it.
    fn complete_swap(&mut self, context: &BTreeMap<String, String>) {
        let Some(mut swap) = self.swap.take() else {
            return;
        };
        if context
            .get(SWAP_TAG)
            .and_then(|tag| tag.parse::<u64>().ok())
            != Some(swap.generation)
        {
            self.swap = Some(swap);
            return;
        }
        if swap.finishing {
            return;
        }
        let source_position_now = get_tab_info(swap.source_id).map(|tab| tab.position);
        if let Some(action) = swap.target_move(source_position_now) {
            let generation = swap.generation;
            swap.finishing = true;
            self.swap = Some(swap);
            run_action(action, swap_context(generation));
        }
    }
}

fn reply(pipe_id: &str, output: &str, exit_code: i32) {
    cli_pipe_output(pipe_id, output);
    set_cli_pipe_exit_code(pipe_id, exit_code);
    unblock_cli_pipe_input(pipe_id);
}

fn reload_request(message: &PipeMessage) -> Option<ReloadRequest> {
    let PipeSource::Cli(pipe_id) = &message.source else {
        return None;
    };
    if message.payload.as_deref() != Some("reload") {
        return None;
    }
    let expected_build_id = message.args.get("build_id")?;
    let fingerprint = expected_build_id.strip_prefix("PANE_KEYS_BUILD_ID=")?;
    if fingerprint.len() != 32 || !fingerprint.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let expected_config_path = message.args.get("config_path")?;
    if expected_config_path.is_empty() {
        return None;
    }
    Some(ReloadRequest {
        pipe_id: pipe_id.clone(),
        expected_build_id: expected_build_id.clone(),
        expected_config_path: expected_config_path.clone(),
    })
}

fn has_live_reload_binding(config: &ConfigSnapshot) -> bool {
    config.keybindings.iter().any(|binding| {
        binding.mode == InputMode::Tmux
            && binding.key.bare_key == BareKey::Char('r')
            && binding.key.key_modifiers.is_empty()
            && !binding.unbound
            && binding
                .actions
                .iter()
                .any(|action| action.contains("reload") && action.contains("zellij_keys"))
    })
}

#[derive(Debug, PartialEq, Eq)]
enum KeyAction {
    Pane(PaneAction, Direction),
    ToggleFullscreen,
    /// A Move mode digit: the 1-based position of the tab to swap with.
    Swap(usize),
    /// Open Flash on the focused terminal; `true` starts in search mode.
    Flash(bool),
    ClosePane,
    /// Reload the deployed config and report verified runtime readiness to this CLI pipe.
    Reload(ReloadRequest),
}

#[derive(Debug, PartialEq, Eq)]
struct ReloadRequest {
    pipe_id: String,
    expected_build_id: String,
    expected_config_path: String,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum PaneAction {
    Focus,
    Resize,
}

impl PaneAction {
    fn apply(self, direction: Direction) {
        let Ok((tab_id, pane)) = get_focused_pane_info() else {
            return;
        };

        let in_editor = match pane {
            PaneId::Terminal(_) => get_pane_running_command(pane)
                .ok()
                .and_then(|args| args.into_iter().next())
                .is_some_and(|command| is_editor(&command)),
            PaneId::Plugin(_) => false,
        };
        let zoomed = get_tab_info(tab_id).is_some_and(|tab| tab.is_fullscreen_active);

        match self.route(pane, in_editor, zoomed) {
            PaneActionRoute::Editor => write_to_pane_id(self.editor_bytes(direction), pane),
            PaneActionRoute::Focus => move_focus(direction),
            PaneActionRoute::Resize => {
                resize_pane_with_id(ResizeStrategy::new(Resize::Increase, Some(direction)), pane);
            }
            PaneActionRoute::NoOp => {}
        }
    }

    fn route(self, pane: PaneId, in_editor: bool, zoomed: bool) -> PaneActionRoute {
        if in_editor && matches!(pane, PaneId::Terminal(_)) {
            return PaneActionRoute::Editor;
        }
        if zoomed {
            return PaneActionRoute::NoOp;
        }
        match (self, pane) {
            (Self::Focus, _) => PaneActionRoute::Focus,
            (Self::Resize, PaneId::Terminal(_)) => PaneActionRoute::Resize,
            (Self::Resize, PaneId::Plugin(_)) => PaneActionRoute::NoOp,
        }
    }

    fn editor_bytes(self, direction: Direction) -> Vec<u8> {
        let key = match direction {
            Direction::Left => b'h',
            Direction::Right => b'l',
            Direction::Up => b'k',
            Direction::Down => b'j',
        };
        match self {
            Self::Focus => vec![key - b'a' + 1],
            Self::Resize => vec![b'\x1b', key],
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum PaneActionRoute {
    Editor,
    Focus,
    Resize,
    NoOp,
}

fn can_toggle_fullscreen(tab: &TabInfo) -> bool {
    tab.is_fullscreen_active
        || tab.are_floating_panes_visible
        || tab.selectable_tiled_panes_count > 1
}

fn confirmed_close_target(
    pending: &mut BTreeMap<u64, PaneId>,
    request_id: u64,
    result: PromptResult,
) -> Option<PaneId> {
    let pane_id = pending.remove(&request_id)?;
    matches!(result, PromptResult::Confirmed(true)).then_some(pane_id)
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
struct Tab {
    id: usize,
    position: usize,
}

/// The two endpoints of a pending tab swap, resolved against one tab snapshot.
struct Swap {
    generation: u64,
    source_id: usize,
    source_position: usize,
    target_id: usize,
    target_position: usize,
    needs_target_move: bool,
    finishing: bool,
}

impl Swap {
    /// Takes a Move mode digit and resolves it to a swap with the tab at that position.
    fn plan(generation: u64, tabs: &[Tab], source_id: usize, digit: usize) -> Option<Swap> {
        let target_position = digit.checked_sub(1)?;
        let source = tabs.iter().find(|tab| tab.id == source_id)?;
        let target = tabs.iter().find(|tab| tab.position == target_position)?;
        if target.id == source_id {
            return None;
        }
        Some(Swap {
            generation,
            source_id,
            source_position: source.position,
            target_id: target.id,
            target_position,
            // MoveTabToPosition re-inserts at the target slot, so an adjacent
            // swap is already done once the source sits at the target's old slot.
            needs_target_move: source.position.abs_diff(target.position) > 1,
            finishing: false,
        })
    }

    fn source_move(&self) -> Action {
        Action::MoveTabToPosition {
            id: self.source_id as u64,
            position: self.target_position as u64,
        }
    }

    /// The move that finishes the swap once the first move completed, if still needed.
    fn target_move(&self, source_position_now: Option<usize>) -> Option<Action> {
        if !self.needs_target_move || source_position_now != Some(self.target_position) {
            return None;
        }
        Some(Action::MoveTabToPosition {
            id: self.target_id as u64,
            position: self.source_position as u64,
        })
    }
}

fn swap_context(generation: u64) -> BTreeMap<String, String> {
    BTreeMap::from([(SWAP_TAG.to_owned(), generation.to_string())])
}

fn parse_message(message: &PipeMessage) -> Option<KeyAction> {
    if message.name != "pane_keys" {
        return None;
    }
    let payload = message.payload.as_deref()?;
    if payload == "toggle_fullscreen" {
        return Some(KeyAction::ToggleFullscreen);
    }
    if payload == "close_pane" {
        return Some(KeyAction::ClosePane);
    }
    let (action, argument) = payload.split_once(' ')?;
    match action {
        "focus" => Some(KeyAction::Pane(
            PaneAction::Focus,
            parse_direction(argument)?,
        )),
        "resize" => Some(KeyAction::Pane(
            PaneAction::Resize,
            parse_direction(argument)?,
        )),
        "swap" => Some(KeyAction::Swap(parse_digit(argument)?)),
        "flash" => match argument {
            "browse" => Some(KeyAction::Flash(false)),
            "search" => Some(KeyAction::Flash(true)),
            _ => None,
        },
        _ => None,
    }
}

fn suppressed_flash_ids<'a>(
    manifest: &'a PaneManifest,
    flash_url: &'a str,
) -> impl Iterator<Item = u32> + 'a {
    manifest.panes.values().flatten().filter_map(move |pane| {
        (pane.is_plugin && pane.is_suppressed && pane.plugin_url.as_deref() == Some(flash_url))
            .then_some(pane.id)
    })
}

/// Unique plugin pane IDs for local `file:` layout plugins in tabs,
/// excluding `pane_keys` itself and ephemeral `flash.wasm` panes.
fn reloadable_layout_plugin_ids(manifest: &PaneManifest, own_id: u32) -> Vec<u32> {
    manifest
        .panes
        .values()
        .flatten()
        .filter(|pane| pane.is_plugin && pane.id != own_id)
        .filter(|pane| {
            pane.plugin_url
                .as_deref()
                .is_some_and(|url| url.starts_with("file:") && !url.ends_with("/flash.wasm"))
        })
        .map(|pane| pane.id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn parse_direction(direction: &str) -> Option<Direction> {
    match direction {
        "Left" => Some(Direction::Left),
        "Right" => Some(Direction::Right),
        "Up" => Some(Direction::Up),
        "Down" => Some(Direction::Down),
        _ => None,
    }
}

fn parse_digit(digit: &str) -> Option<usize> {
    match digit.parse::<usize>() {
        Ok(digit @ 1..=9) => Some(digit),
        _ => None,
    }
}

fn is_editor(command: &str) -> bool {
    matches!(
        Path::new(command)
            .file_name()
            .and_then(|name| name.to_str()),
        Some("nvim" | "vim" | "view")
    )
}

#[cfg(test)]
mod tests {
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

    fn apply_move(order: &mut Vec<usize>, moved_id: usize, position: usize) {
        // Mirrors the zellij server's move_tab_to_position: re-insert at the target slot.
        let current = order.iter().position(|id| *id == moved_id).unwrap();
        let target = position.min(order.len() - 1);
        let id = order.remove(current);
        order.insert(target, id);
    }

    fn snapshot(order: &[usize]) -> Vec<Tab> {
        order
            .iter()
            .enumerate()
            .map(|(position, id)| Tab { id: *id, position })
            .collect()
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

    #[test]
    fn swap_plan_rejects_self_and_unavailable_tabs() {
        let tabs = [
            Tab {
                id: 10,
                position: 0,
            },
            Tab {
                id: 20,
                position: 1,
            },
        ];
        assert!(Swap::plan(1, &tabs, 10, 1).is_none(), "swapping with self");
        assert!(
            Swap::plan(1, &tabs, 10, 3).is_none(),
            "no tab at that position"
        );
        assert!(Swap::plan(1, &tabs, 30, 2).is_none(), "unknown source tab");
        let swap = Swap::plan(1, &tabs, 10, 2).unwrap();
        assert_eq!((swap.target_id, swap.target_position), (20, 1));
        assert!(!swap.needs_target_move, "adjacent swap needs one move");
    }

    #[test]
    fn target_move_waits_for_the_source_move_to_land() {
        let tabs = [
            Tab {
                id: 10,
                position: 0,
            },
            Tab {
                id: 20,
                position: 1,
            },
            Tab {
                id: 30,
                position: 2,
            },
        ];
        let swap = Swap::plan(7, &tabs, 10, 3).unwrap();
        assert!(swap.needs_target_move);
        assert_eq!(
            swap.target_move(Some(2)),
            Some(Action::MoveTabToPosition {
                id: 30,
                position: 0
            })
        );
        assert!(swap.target_move(Some(0)).is_none(), "first move failed");
        let adjacent = Swap::plan(8, &tabs, 10, 2).unwrap();
        assert!(
            adjacent.target_move(Some(1)).is_none(),
            "adjacent swap completes with the first move"
        );
    }

    #[test]
    fn rapid_input_cannot_overwrite_an_in_flight_swap() {
        let tabs = [
            Tab {
                id: 10,
                position: 0,
            },
            Tab {
                id: 20,
                position: 1,
            },
            Tab {
                id: 30,
                position: 2,
            },
        ];
        let mut plugin = PaneKeys {
            swap: Some(Swap::plan(7, &tabs, 10, 3).unwrap()),
            ..Default::default()
        };
        plugin.start_swap(2);
        let swap = plugin.swap.expect("in-flight swap kept");
        assert_eq!(swap.generation, 7);
        assert_eq!((swap.source_id, swap.target_id), (10, 30));
    }

    #[test]
    fn finishing_swap_stays_guarded_until_its_own_completion() {
        let tabs = [
            Tab {
                id: 10,
                position: 0,
            },
            Tab {
                id: 20,
                position: 1,
            },
            Tab {
                id: 30,
                position: 2,
            },
        ];
        let mut swap = Swap::plan(7, &tabs, 10, 3).unwrap();
        swap.finishing = true;
        let mut plugin = PaneKeys {
            swap: Some(swap),
            ..Default::default()
        };
        plugin.complete_swap(&swap_context(8));
        assert!(
            plugin.swap.is_some(),
            "a stale completion must not release the in-flight guard"
        );
        plugin.complete_swap(&swap_context(7));
        assert!(
            plugin.swap.is_none(),
            "the final move's completion releases the guard"
        );
        plugin.complete_swap(&swap_context(7));
    }

    #[test]
    fn swaps_use_at_most_two_direct_moves_and_keep_the_intermediates() {
        for source_position in 0..4 {
            for target_position in 0..4 {
                if source_position == target_position {
                    continue;
                }
                let mut order = vec![0, 1, 2, 3];
                let source_id = order[source_position];
                let target_id = order[target_position];
                let swap = Swap::plan(1, &snapshot(&order), source_id, target_position + 1)
                    .expect("planned swap");
                let mut moves = 0;

                if let Action::MoveTabToPosition { id, position } = swap.source_move() {
                    assert_eq!((id, position), (source_id as u64, target_position as u64));
                    apply_move(&mut order, id as usize, position as usize);
                    moves += 1;
                }
                let source_position_now = order.iter().position(|id| *id == source_id);
                if let Some(Action::MoveTabToPosition { id, position }) =
                    swap.target_move(source_position_now)
                {
                    assert_eq!((id, position), (target_id as u64, source_position as u64));
                    apply_move(&mut order, id as usize, position as usize);
                    moves += 1;
                }

                let adjacent = source_position.abs_diff(target_position) == 1;
                assert_eq!(moves, if adjacent { 1 } else { 2 });
                let mut expected = vec![0, 1, 2, 3];
                expected.swap(source_position, target_position);
                assert_eq!(order, expected, "{source_position} <-> {target_position}");
            }
        }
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

    #[test]
    fn decodes_reload_messages_and_selects_layout_plugin_ids() {
        let reload = PipeMessage::new(
            PipeSource::Cli("1".to_owned()),
            RELOAD_PIPE,
            &Some("reload".to_owned()),
            &Some(BTreeMap::from([
                (
                    "build_id".to_owned(),
                    "PANE_KEYS_BUILD_ID=0123456789abcdef0123456789abcdef".to_owned(),
                ),
                ("config_path".to_owned(), "/tmp/config.kdl".to_owned()),
            ])),
            false,
        );
        assert_eq!(
            reload_request(&reload),
            Some(ReloadRequest {
                pipe_id: "1".to_owned(),
                expected_build_id: "PANE_KEYS_BUILD_ID=0123456789abcdef0123456789abcdef".to_owned(),
                expected_config_path: "/tmp/config.kdl".to_owned(),
            })
        );
        let malformed = PipeMessage::new(
            PipeSource::Cli("2".to_owned()),
            RELOAD_PIPE,
            &Some("reload".to_owned()),
            &Some(BTreeMap::from([(
                "build_id".to_owned(),
                "protocol-v1".to_owned(),
            )])),
            false,
        );
        assert_eq!(reload_request(&malformed), None);

        let mut config = ConfigSnapshot {
            config_file_path: Some("/tmp/config.kdl".to_owned()),
            ..Default::default()
        };
        assert!(!has_live_reload_binding(&config));
        config.keybindings.push(KeybindingEntry {
            mode: InputMode::Tmux,
            key: KeyWithModifier::new(BareKey::Char('r')),
            actions: vec!["Run /config/execs/&zellij_keys reload".to_owned()],
            source: KeybindingSource::User,
            unbound: false,
            preset_actions: None,
            unsaved: false,
        });
        assert!(has_live_reload_binding(&config));
        config.keybindings[0].actions = vec!["Run some_other_command".to_owned()];
        assert!(!has_live_reload_binding(&config));
        config.keybindings[0].actions = vec!["Run /config/execs/&zellij_keys reload".to_owned()];
        config.keybindings[0].unbound = true;
        assert!(!has_live_reload_binding(&config));

        let plugin_pane = |id: u32, url: Option<&str>| PaneInfo {
            id,
            is_plugin: true,
            plugin_url: url.map(str::to_owned),
            ..Default::default()
        };
        let mut manifest = PaneManifest::default();
        manifest.panes.insert(
            0,
            vec![
                PaneInfo {
                    id: 1,
                    is_plugin: false,
                    ..Default::default()
                },
                plugin_pane(2, Some("file:/cfg/pane_keys.wasm")),
                plugin_pane(3, Some("file:/cfg/flash.wasm")),
                plugin_pane(4, Some("file:/cfg/layout_plugin.wasm")),
                plugin_pane(5, Some("zellij:status-bar")),
            ],
        );
        manifest.panes.insert(
            1,
            vec![plugin_pane(7, Some("file:/cfg/layout_plugin.wasm"))],
        );
        assert_eq!(reloadable_layout_plugin_ids(&manifest, 2), vec![4, 7]);
    }

    #[test]
    fn flash_cleanup_only_targets_suppressed_panes_at_the_installed_url() {
        let flash_url = "file:/cfg/flash.wasm";
        let pane = |id, is_plugin, is_suppressed, url: &str| PaneInfo {
            id,
            is_plugin,
            is_suppressed,
            plugin_url: Some(url.to_owned()),
            ..Default::default()
        };
        let mut manifest = PaneManifest::default();
        manifest.panes.insert(
            0,
            vec![
                pane(1, true, true, flash_url),
                pane(2, true, false, flash_url),
                pane(3, false, true, flash_url),
                pane(4, true, true, "file:/other/flash.wasm"),
                pane(5, true, true, "file:/cfg/pane_keys.wasm"),
            ],
        );
        assert_eq!(
            suppressed_flash_ids(&manifest, flash_url).collect::<Vec<_>>(),
            vec![1]
        );
    }
}
