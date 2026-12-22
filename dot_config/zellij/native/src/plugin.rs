use crate::{flash::Flash, pane_keys::PaneKeys};
use dotfiles_zellij_plugins::{FlashLaunch, PaneBounds};
use std::collections::BTreeMap;
use zellij_tile::prelude::*;

pub(crate) const EVENTS: &[EventType] = &[
    EventType::Key,
    EventType::Timer,
    EventType::Visible,
    EventType::PermissionRequestResult,
    EventType::TabUpdate,
    EventType::PaneUpdate,
    EventType::ActionComplete,
    EventType::ConfigWasWrittenToDisk,
    EventType::FailedToWriteConfigToDisk,
    EventType::PromptResult,
];
pub(crate) const PERMISSIONS: &[PermissionType] = &[
    PermissionType::WriteToClipboard,
    PermissionType::ReadApplicationState,
    PermissionType::ReadPaneContents,
    PermissionType::ChangeApplicationState,
    PermissionType::WriteToStdin,
    PermissionType::RunActionsAsUser,
    PermissionType::Reconfigure,
    PermissionType::ReadCliPipes,
    PermissionType::MessageAndLaunchOtherPlugins,
    PermissionType::OpenTerminalsOrPlugins,
];

#[derive(Default)]
pub(crate) struct Plugin {
    pane_keys: PaneKeys,
    pub(crate) flash: Flash,
}

impl ZellijPlugin for Plugin {
    fn load(&mut self, configuration: BTreeMap<String, String>) {
        subscribe(EVENTS);
        request_permission(PERMISSIONS);
        self.flash.apply_config(&configuration);
    }

    fn update(&mut self, event: Event) -> bool {
        match event {
            Event::Key(key) => return self.flash.handle_key(key),
            Event::Timer(elapsed) => return self.flash.handle_timer(elapsed),
            Event::Visible(visible) => self.flash.handle_visibility(visible),
            Event::PermissionRequestResult(status) => {
                self.flash.handle_permission(status);
                set_selectable(false);
                hide_self();
                self.pane_keys.handle_permission(status);
                self.open_requested_flash();
                return true;
            }
            Event::TabUpdate(tabs) => {
                self.flash.handle_tab_update(&tabs);
                self.pane_keys.handle_tab_update(&tabs);
            }
            Event::PaneUpdate(panes) => {
                self.flash.sync_overlay_geometry(&panes);
                self.pane_keys.handle_pane_update(panes);
            }
            Event::ActionComplete(_, _, context) => self.pane_keys.complete_swap(&context),
            // Zellij also emits this event when reloading leaves the config unchanged.
            Event::ConfigWasWrittenToDisk => self.pane_keys.handle_config_write(true),
            Event::FailedToWriteConfigToDisk(_) => self.pane_keys.handle_config_write(false),
            Event::PromptResult(id, result) => self.pane_keys.finish_close_prompt(id, result),
            _ => {}
        }
        false
    }

    fn pipe(&mut self, message: PipeMessage) -> bool {
        self.pane_keys.handle_pipe(&message);
        self.open_requested_flash();
        false
    }

    fn render(&mut self, rows: usize, cols: usize) {
        self.flash.render(rows, cols);
    }
}

impl Plugin {
    fn open_requested_flash(&mut self) {
        if let Some(request) = self.pane_keys.take_flash_request() {
            self.open_flash(request);
        }
    }

    pub(crate) fn open_flash(&mut self, request: FlashLaunch) -> Option<PaneBounds> {
        let bounds = request.bounds;
        self.flash.open_session(request);
        Some(bounds)
    }
}
