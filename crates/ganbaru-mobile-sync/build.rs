fn main() {
    tauri_plugin::Builder::new(&[
        "configure",
        "connectivityStatus",
        "setSecureWindow",
        "takePhoneNotices",
    ])
    .android_path("android")
    .build();
}
