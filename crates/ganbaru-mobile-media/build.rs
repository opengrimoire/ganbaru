fn main() {
    tauri_plugin::Builder::new(&[
        "probe",
        "attachSession",
        "pickMediaTree",
        "scanMediaTree",
        "pickArtworkFile",
        "artworkDataUrl",
        "pickAudioDocument",
        "copyAudioDocument",
        "releaseAudioDocument",
        "attachSoundscape",
        "updateSoundscape",
        "viewSnapshot",
    ])
    .android_path("android")
    .build();
}
