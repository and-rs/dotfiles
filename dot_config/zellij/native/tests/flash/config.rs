use super::*;

#[test]
fn smooth_scroll_config_mirrors_zellij_options() {
    let mut flash = Flash::default();
    assert!((flash.scroll_duration_secs() - 0.100).abs() < 1e-9);

    flash.apply_config(&BTreeMap::from([(
        "scroll_animation_duration".to_owned(),
        "250".to_owned(),
    )]));
    assert!((flash.scroll_duration_secs() - 0.250).abs() < 1e-9);

    flash.apply_config(&BTreeMap::from([(
        "smooth_scrolling".to_owned(),
        "false".to_owned(),
    )]));
    assert_eq!(flash.scroll_duration_secs(), 0.0);
}
