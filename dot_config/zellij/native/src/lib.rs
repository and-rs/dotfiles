use serde::{Deserialize, Serialize};
use zellij_tile::prelude::{FloatingPaneCoordinates, PaneContents, PaneInfo};

// TODO(ex4): Remove the serialized handoff and move the bounds code into Flash.
pub const FLASH_LAUNCH: &str = "flash_launch";

#[derive(Serialize, Deserialize)]
pub struct FlashLaunch {
    pub tab_id: usize,
    pub source_pane: u32,
    pub start_search: bool,
    pub bounds: PaneBounds,
    pub viewport: PaneContents,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaneBounds {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
}

impl PaneBounds {
    pub fn from_pane(pane: &PaneInfo) -> Option<Self> {
        let bounds = if pane.pane_content_columns > 0 && pane.pane_content_rows > 0 {
            Self {
                x: pane.pane_content_x,
                y: pane.pane_content_y,
                width: pane.pane_content_columns,
                height: pane.pane_content_rows,
            }
        } else {
            Self {
                x: pane.pane_x,
                y: pane.pane_y,
                width: pane.pane_columns,
                height: pane.pane_rows,
            }
        };
        (bounds.width > 0 && bounds.height > 0).then_some(bounds)
    }

    pub fn floating_coordinates(self) -> FloatingPaneCoordinates {
        FloatingPaneCoordinates {
            borderless: Some(true),
            ..FloatingPaneCoordinates::default()
                .with_x_fixed(self.x)
                .with_y_fixed(self.y)
                .with_width_fixed(self.width)
                .with_height_fixed(self.height)
        }
    }
}

#[cfg(test)]
#[path = "../tests/library/pane_bounds.rs"]
mod pane_bounds_tests;
