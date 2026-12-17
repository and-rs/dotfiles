use super::*;

#[test]
fn decodes_reload_messages_and_selects_layout_plugin_ids() {
    let reload = PipeMessage::new(
        PipeSource::Cli("1".to_owned()),
        RELOAD_PIPE,
        &Some("reload".to_owned()),
        &Some(BTreeMap::from([
            (
                "build_id".to_owned(),
                "PANE_KEYS_BUILD_ID=0123456789abcdef0123456789abcdef".to_owned(),
            ),
            ("config_path".to_owned(), "/tmp/config.kdl".to_owned()),
        ])),
        false,
    );
    assert_eq!(
        reload_request(&reload),
        Some(ReloadRequest {
            pipe_id: "1".to_owned(),
            expected_build_id: "PANE_KEYS_BUILD_ID=0123456789abcdef0123456789abcdef".to_owned(),
            expected_config_path: "/tmp/config.kdl".to_owned(),
        })
    );
    let malformed = PipeMessage::new(
        PipeSource::Cli("2".to_owned()),
        RELOAD_PIPE,
        &Some("reload".to_owned()),
        &Some(BTreeMap::from([(
            "build_id".to_owned(),
            "protocol-v1".to_owned(),
        )])),
        false,
    );
    assert_eq!(reload_request(&malformed), None);

    let mut config = ConfigSnapshot {
        config_file_path: Some("/tmp/config.kdl".to_owned()),
        ..Default::default()
    };
    assert!(!has_live_reload_binding(&config));
    config.keybindings.push(KeybindingEntry {
        mode: InputMode::Tmux,
        key: KeyWithModifier::new(BareKey::Char('r')),
        actions: vec!["Run /config/execs/&zellij_keys reload".to_owned()],
        source: KeybindingSource::User,
        unbound: false,
        preset_actions: None,
        unsaved: false,
    });
    assert!(has_live_reload_binding(&config));
    config.keybindings[0].actions = vec!["Run some_other_command".to_owned()];
    assert!(!has_live_reload_binding(&config));
    config.keybindings[0].actions = vec!["Run /config/execs/&zellij_keys reload".to_owned()];
    config.keybindings[0].unbound = true;
    assert!(!has_live_reload_binding(&config));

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
            plugin_pane(4, Some("file:/cfg/layout_plugin.wasm")),
            plugin_pane(5, Some("zellij:status-bar")),
        ],
    );
    manifest.panes.insert(
        1,
        vec![plugin_pane(7, Some("file:/cfg/layout_plugin.wasm"))],
    );
    assert_eq!(reloadable_layout_plugin_ids(&manifest, 2), vec![4, 7]);
}

#[test]
fn flash_cleanup_only_targets_suppressed_panes_at_the_installed_url() {
    let flash_url = "file:/cfg/flash.wasm";
    let pane = |id, is_plugin, is_suppressed, url: &str| PaneInfo {
        id,
        is_plugin,
        is_suppressed,
        plugin_url: Some(url.to_owned()),
        ..Default::default()
    };
    let mut manifest = PaneManifest::default();
    manifest.panes.insert(
        0,
        vec![
            pane(1, true, true, flash_url),
            pane(2, true, false, flash_url),
            pane(3, false, true, flash_url),
            pane(4, true, true, "file:/other/flash.wasm"),
            pane(5, true, true, "file:/cfg/pane_keys.wasm"),
        ],
    );
    assert_eq!(
        suppressed_flash_ids(&manifest, flash_url).collect::<Vec<_>>(),
        vec![1]
    );
}
