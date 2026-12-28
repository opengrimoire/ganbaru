use ganbaru_music_services::youtube::metadata::{self, MusicYouTubeVideoMetadata};

/// Reads the public title and channel of one video.
#[tauri::command]
pub async fn music_youtube_metadata(video_id: String) -> Result<MusicYouTubeVideoMetadata, String> {
    metadata::music_youtube_metadata(&video_id).await
}
