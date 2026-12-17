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
#[path = "../../tests/pane_keys/keybindings.rs"]
mod keybindings_tests;

#[cfg(test)]
#[path = "../../tests/pane_keys/actions.rs"]
mod actions_tests;

#[cfg(test)]
#[path = "../../tests/pane_keys/swaps.rs"]
mod swaps_tests;

#[cfg(test)]
#[path = "../../tests/pane_keys/plugin_management.rs"]
mod plugin_management_tests;
