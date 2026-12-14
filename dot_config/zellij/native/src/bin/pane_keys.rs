use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use zellij_tile::prelude::actions::Action;
use zellij_tile::prelude::*;

const SWAP_TAG: &str = "tab_swap";

#[derive(Default)]
struct PaneKeys {
    permission: Option<PermissionStatus>,
    pending: Vec<KeyAction>,
    tabs: Vec<Tab>,
    panes: PaneManifest,
    pending_plugin_reload: bool,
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
        ]);
        request_permission(&[
            PermissionType::ReadApplicationState,
            PermissionType::ChangeApplicationState,
            PermissionType::WriteToStdin,
            PermissionType::RunActionsAsUser,
            PermissionType::Reconfigure,
            PermissionType::ReadCliPipes,
            PermissionType::MessageAndLaunchOtherPlugins,
        ]);
    }

    fn update(&mut self, event: Event) -> bool {
        match event {
            Event::PermissionRequestResult(status) => {
                self.permission = Some(status);
                set_selectable(false);
                hide_self();
                let pending = std::mem::take(&mut self.pending);
                if status == PermissionStatus::Granted {
                    for action in pending {
                        self.apply(action);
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
                if self.pending_plugin_reload {
                    self.pending_plugin_reload = false;
                    self.reload_layout_plugins();
                }
            }
            Event::ActionComplete(_, _, context) => self.complete_swap(&context),
            _ => {}
        }
        false
    }

    fn pipe(&mut self, message: PipeMessage) -> bool {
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
            KeyAction::ToggleFullscreen => {
                if let Ok((tab_position, _)) = get_focused_pane_info() {
                    if self
                        .panes
                        .panes
                        .get(&tab_position)
                        .is_some_and(|panes| panes.len() > 1)
                    {
                        run_action(Action::ToggleFocusFullscreen, BTreeMap::new());
                    }
                }
            }
            KeyAction::Reload(config) => {
                if !config.trim().is_empty() {
                    reconfigure(config, false);
                }
                if self.panes.panes.is_empty() {
                    self.pending_plugin_reload = true;
                } else {
                    self.reload_layout_plugins();
                }
            }
        }
    }

    fn reload_layout_plugins(&self) {
        let own_id = get_plugin_ids().plugin_id;
        for plugin_id in reloadable_layout_plugin_ids(&self.panes, own_id) {
            reload_plugin_with_id(plugin_id);
        }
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

#[derive(Debug, PartialEq, Eq)]
enum KeyAction {
    Pane(PaneAction, Direction),
    ToggleFullscreen,
    /// A Move mode digit: the 1-based position of the tab to swap with.
    Swap(usize),
    /// Reapply `config.kdl` live and reload layout plugins (such as `bar.wasm`) across all tabs.
    Reload(String),
}

#[derive(Debug, PartialEq, Eq)]
enum PaneAction {
    Focus,
    Resize,
}

impl PaneAction {
    fn apply(self, direction: Direction) {
        let Ok((_, pane @ PaneId::Terminal(_))) = get_focused_pane_info() else {
            return;
        };

        let in_editor = get_pane_running_command(pane)
            .ok()
            .and_then(|args| args.into_iter().next())
            .is_some_and(|command| is_editor(&command));

        if in_editor {
            write_to_pane_id(self.editor_bytes(direction), pane);
        } else {
            match self {
                Self::Focus => move_focus(direction),
                Self::Resize => {
                    resize_pane_with_id(
                        ResizeStrategy::new(Resize::Increase, Some(direction)),
                        pane,
                    );
                }
            }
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
    if message.name == "pane_keys_reload" {
        return Some(KeyAction::Reload(
            message.payload.clone().unwrap_or_default(),
        ));
    }
    if message.name != "pane_keys" {
        return None;
    }
    let payload = message.payload.as_deref()?;
    if payload == "toggle_fullscreen" {
        return Some(KeyAction::ToggleFullscreen);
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
        _ => None,
    }
}

/// Unique plugin pane IDs for local `file:` layout plugins (such as `bar.wasm` in every tab),
/// excluding `pane_keys` itself and `flash.wasm` which are reloaded via `start-or-reload-plugin`.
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
            "pane_keys_reload",
            &Some("theme \"dotfiles\"".to_owned()),
            &None,
            false,
        );
        assert_eq!(
            parse_message(&reload),
            Some(KeyAction::Reload("theme \"dotfiles\"".to_owned()))
        );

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
                plugin_pane(4, Some("file:/cfg/bar.wasm")),
                plugin_pane(5, Some("zellij:status-bar")),
            ],
        );
        manifest
            .panes
            .insert(1, vec![plugin_pane(7, Some("file:/cfg/bar.wasm"))]);
        assert_eq!(reloadable_layout_plugin_ids(&manifest, 2), vec![4, 7]);
    }
}
