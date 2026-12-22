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
        Flash::apply_config(&mut self.flash, &configuration);
    }

    fn update(&mut self, event: Event) -> bool {
        match event {
            Event::Key(key) => self.flash.handle_key(key),
            event => {
                let flash_update = match &event {
                    Event::TabUpdate(tabs) => {
                        self.flash.handle_tab_update(tabs);
                        false
                    }
                    Event::PaneUpdate(panes) => {
                        self.flash.sync_overlay_geometry(panes);
                        false
                    }
                    Event::Timer(elapsed) => self.flash.handle_timer(*elapsed),
                    Event::Visible(state) => self.flash.update(Event::Visible(*state)),
                    Event::PermissionRequestResult(status) => {
                        self.flash.update(Event::PermissionRequestResult(*status))
                    }
                    _ => false,
                };
                let pane_update = self.pane_keys.update(event);
                if let Some(request) = self.pane_keys.take_flash_request() {
                    self.open_flash(request);
                }
                flash_update || pane_update
            }
        }
    }

    fn pipe(&mut self, message: PipeMessage) -> bool {
        let pane_update = self.pane_keys.pipe(message);
        if let Some(request) = self.pane_keys.take_flash_request() {
            self.open_flash(request);
        }

        pane_update
    }

    fn render(&mut self, rows: usize, cols: usize) {
        self.flash.render(rows, cols);
    }
}

impl Plugin {
    pub(crate) fn open_flash(&mut self, request: FlashLaunch) -> Option<PaneBounds> {
        let bounds = request.bounds;
        self.flash.open_session(request);
        Some(bounds)
    }
}
