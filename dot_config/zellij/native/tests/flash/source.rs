use super::*;

#[test]
fn source_lookup_never_follows_the_terminal_to_another_tab() {
    let source = SourcePane {
        id: 7,
        tab_id: 42,
        bounds: PaneBounds {
            x: 1,
            y: 2,
            width: 80,
            height: 24,
        },
    };
    let terminal = PaneInfo {
        id: 7,
        ..Default::default()
    };
    let plugin = PaneInfo {
        id: 7,
        is_plugin: true,
        ..Default::default()
    };
    let mut manifest = PaneManifest::default();
    manifest.panes.insert(0, vec![plugin, terminal.clone()]);
    assert_eq!(source.in_tab(&manifest, 0), Some(&terminal));

    manifest.panes.get_mut(&0).unwrap().pop();
    manifest.panes.insert(1, vec![terminal]);
    assert_eq!(source.in_tab(&manifest, 0), None);
}
