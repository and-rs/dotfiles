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
