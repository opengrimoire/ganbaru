#[test]
fn platform_foreground_modules_keep_explicit_cfg_boundaries() {
    let module = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/distractions/foreground.rs"
    ));
    assert!(module.contains("target_os = \"linux\""));
    assert!(module.contains("target_os = \"macos\""));
    assert!(module.contains("cfg(windows)"));
}
