use serde::{Deserialize, Serialize};
use zellij_tile::prelude::{PaneContents, PaneInfo};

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

    /// Zellij adds the caller's content origin, then narrows to i32 rows and u16 columns.
    /// Encode negative offsets in those widths so panes above or left of the caller still align.
    pub fn popup_offset(self, caller: &PaneInfo) -> (usize, usize) {
        let row = (self.y as u32).wrapping_sub(caller.pane_content_y as u32);
        let column = (self.x as u16).wrapping_sub(caller.pane_content_x as u16);
        (row as usize, column as usize)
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
    fn popup_offsets_recover_screen_positions_on_either_side_of_the_caller() {
        let caller = PaneInfo {
            pane_content_x: 40,
            pane_content_y: 9,
            ..Default::default()
        };
        for (x, y) in [(0, 0), (1, 2), (70, 18)] {
            let bounds = PaneBounds {
                x,
                y,
                width: 20,
                height: 6,
            };
            let (row, column) = bounds.popup_offset(&caller);
            assert_eq!(
                ((row as u64 + 9) as i32, (column + 40) as u16),
                (y as i32, x as u16)
            );
        }
    }
}
