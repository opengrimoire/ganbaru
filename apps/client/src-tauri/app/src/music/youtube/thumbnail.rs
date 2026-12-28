use ganbaru_music_services::youtube::thumbnail::{self, YouTubeThumbnailSize};
use tauri::{AppHandle, Runtime};

/// Loads one of YouTube's own thumbnails from a bounded, device-local cache.
#[tauri::command]
pub async fn music_youtube_thumbnail<R: Runtime>(
    app: AppHandle<R>,
    video_id: String,
    size: YouTubeThumbnailSize,
) -> Result<Option<String>, String> {
    thumbnail::music_youtube_thumbnail(&crate::music::handles::cache_dir(&app)?, &video_id, size)
        .await
}
