use crate::{flash::Flash, pane_keys::PaneKeys};
use dotfiles_zellij_plugins::{FlashLaunch, PaneBounds};
use std::collections::BTreeMap;
use zellij_tile::prelude::*;

// TODO(ex2): Include the events and permissions needed by the resident Flash viewer.
pub(crate) const EVENTS: &[EventType] = &[
    EventType::PermissionRequestResult,
    EventType::TabUpdate,
    EventType::PaneUpdate,
    EventType::ActionComplete,
    EventType::ConfigWasWrittenToDisk,
    EventType::FailedToWriteConfigToDisk,
    EventType::PromptResult,
];
pub(crate) const PERMISSIONS: &[PermissionType] = &[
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
    #[allow(dead_code)] // Used by the resident callbacks starting in exercise 2.
    pub(crate) flash: Flash,
}

impl ZellijPlugin for Plugin {
    // TODO(ex2): Apply the Flash settings when the resident instance loads.
    fn load(&mut self, _: BTreeMap<String, String>) {
        subscribe(EVENTS);
        request_permission(PERMISSIONS);
    }

    // TODO(ex2): Deliver Flash events, preserve pane-key events, and propagate redraw requests.
    fn update(&mut self, event: Event) -> bool {
        self.pane_keys.update(event)
    }

    fn pipe(&mut self, message: PipeMessage) -> bool {
        self.pane_keys.pipe(message)
    }

    // TODO(ex2): Render the active Flash session from the resident plugin.
}

impl Plugin {
    // TODO(ex3): Start Flash on this instance and return its overlay bounds.
    #[allow(dead_code)] // Called by the resident Flash launch path starting in exercise 3.
    pub(crate) fn open_flash(&mut self, _request: FlashLaunch) -> Option<PaneBounds> {
        None
    }
}
