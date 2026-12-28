//! Spotify cover images and short links.

#[cfg(desktop)]
pub(crate) mod short_link;

use ganbaru_music_services::spotify;
use tauri::{AppHandle, Runtime};

/// Loads a cover that Spotify's own page showed, from a bounded, device-local cache.
#[tauri::command]
pub async fn music_spotify_cover<R: Runtime>(
    app: AppHandle<R>,
    image_id: String,
) -> Result<Option<String>, String> {
    spotify::music_spotify_cover(&super::handles::cache_dir(&app)?, &image_id).await
}
