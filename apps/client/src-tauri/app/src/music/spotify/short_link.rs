use ganbaru_music_services::spotify::short_link;

/// Reads the address on `open.spotify.com` that a short link leads to, or `None` when Spotify names none.
#[tauri::command]
pub async fn music_spotify_short_link(code: String) -> Result<Option<String>, String> {
    short_link::music_spotify_short_link(&code).await
}
