//! Media inspection and native playback.
//!
//! Desktop decodes local files with the native engine in `ganbaru-music-player`. Android
//! delegates inspection to the platform media plugin, and playback belongs to the native Music
//! session there.

#[cfg(desktop)]
use ganbaru_music_player::MediaPlayerError;

/// Inspect a local media file without mutating decoder or session state.
#[cfg(desktop)]
#[tauri::command]
pub(crate) async fn media_player_probe(
    app: tauri::AppHandle,
    path: String,
) -> Result<ganbaru_music_player::MediaProbe, MediaPlayerError> {
    tauri::async_runtime::spawn_blocking(move || {
        super::handles::authorize(
            &app,
            &path,
            ganbaru_music_services::path_authority::MusicPathKind::File,
        )
        .map_err(|error| MediaPlayerError {
            code: "invalidSource".to_string(),
            message: error.message().to_string(),
        })?;
        ganbaru_music_player::probe_local_file(&path)
    })
    .await
    .map_err(|error| MediaPlayerError {
        code: "backendUnavailable".to_string(),
        message: format!("media probe task failed: {error}"),
    })?
}

/// Reads one frame of a local video as an image data URL, or nothing when it shows no picture.
/// Linux only, because a page there cannot copy a frame that a graphics card decoded.
#[cfg(target_os = "linux")]
#[tauri::command]
pub(crate) async fn music_video_still(
    app: tauri::AppHandle,
    path: String,
    size: ganbaru_music_player::video_still::VideoStillSize,
) -> Result<Option<String>, String> {
    let cache_dir = super::handles::cache_dir(&app)?;
    let video = tauri::async_runtime::spawn_blocking(move || {
        super::handles::authorize(
            &app,
            &path,
            ganbaru_music_services::path_authority::MusicPathKind::File,
        )
        .map_err(|error| error.message().to_string())
    })
    .await
    .map_err(|error| format!("video still task failed: {error}"))??;
    ganbaru_music_services::video_stills::video_still(&cache_dir, &video, size).await
}

/// Inspect a selected document without mutating decoder or session state.
#[cfg(target_os = "android")]
#[tauri::command]
pub(crate) async fn media_player_probe(
    app: tauri::AppHandle,
    path: String,
) -> Result<ganbaru_mobile_media::MobileMediaProbe, String> {
    use ganbaru_mobile_media::MobileMediaExt;

    app.mobile_media().probe(&path).await
}
