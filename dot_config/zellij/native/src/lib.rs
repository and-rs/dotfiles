use zellij_tile::prelude::{FloatingPaneCoordinates, PaneInfo};

/// Exact borderless floating coordinates matching the pane's content rectangle.
pub fn pane_overlay_coords(pane: &PaneInfo) -> Option<FloatingPaneCoordinates> {
    let use_content = pane.pane_content_columns > 0 && pane.pane_content_rows > 0;
    let (x, y, width, height) = if use_content {
        (
            pane.pane_content_x,
            pane.pane_content_y,
            pane.pane_content_columns,
            pane.pane_content_rows,
        )
    } else {
        (pane.pane_x, pane.pane_y, pane.pane_columns, pane.pane_rows)
    };
    if width == 0 || height == 0 {
        return None;
    }
    FloatingPaneCoordinates::new(
        Some(x.to_string()),
        Some(y.to_string()),
        Some(width.to_string()),
        Some(height.to_string()),
        None,
        Some(true),
    )
}
