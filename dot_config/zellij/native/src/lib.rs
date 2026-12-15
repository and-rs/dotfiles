use serde::{Deserialize, Serialize};
use zellij_tile::prelude::{FloatingPaneCoordinates, PaneContents, PaneInfo};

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
mod tests {
    use super::*;

    #[test]
    fn pane_bounds_use_content_instead_of_the_frame() {
        let pane = PaneInfo {
            pane_x: 40,
            pane_y: 1,
            pane_columns: 80,
            pane_rows: 30,
            pane_content_x: 41,
            pane_content_y: 2,
            pane_content_columns: 78,
            pane_content_rows: 28,
            ..Default::default()
        };
        assert_eq!(
            PaneBounds::from_pane(&pane),
            Some(PaneBounds {
                x: 41,
                y: 2,
                width: 78,
                height: 28
            })
        );
        assert_eq!(PaneBounds::from_pane(&PaneInfo::default()), None);
    }

    #[test]
    fn floating_coordinates_match_bounds_without_a_frame() {
        let bounds = PaneBounds {
            x: 12,
            y: 3,
            width: 80,
            height: 24,
        };
        let coords = bounds.floating_coordinates();
        assert_eq!(coords.borderless, Some(true));
        assert_eq!(
            coords,
            FloatingPaneCoordinates {
                borderless: Some(true),
                ..FloatingPaneCoordinates::default()
                    .with_x_fixed(12)
                    .with_y_fixed(3)
                    .with_width_fixed(80)
                    .with_height_fixed(24)
            }
        );
    }
}
