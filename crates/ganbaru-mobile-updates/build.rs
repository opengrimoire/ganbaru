fn main() {
    // The release repository names the GitHub release the updater downloads from, like the
    // frontend's build-time value.
    println!("cargo:rerun-if-env-changed=GANBARU_RELEASE_REPOSITORY");
    tauri_plugin::Builder::new(&[
        "status",
        "openInstallPermissionSettings",
        "prepareDownloads",
        "fetch",
        "install",
        "postNotice",
        "clearNotice",
        "takeNoticeTap",
    ])
    .android_path("android")
    .build();
}
