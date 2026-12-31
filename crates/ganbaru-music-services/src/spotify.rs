//! Spotify cover images and short links.

#[cfg(desktop)]
pub mod short_link;

use crate::picture_cache::PictureCache;
use ganbaru_music_library::spotify::medium_cover_id;
use ganbaru_sync::domains::music::is_spotify_image_id;
use reqwest::Url;
use std::path::Path;

static COVERS: PictureCache = PictureCache::new(
    "Spotify cover",
    "music-spotify-covers",
    is_spotify_image_id,
    3,
);

fn cover_url(image_id: &str) -> Result<Url, String> {
    Url::parse(&format!("https://i.scdn.co/image/{image_id}"))
        .map_err(|error| format!("name Spotify cover: {error}"))
}

/// Loads a cover that Spotify's own page showed, from a bounded, device-local cache. Album covers
/// load in their medium size, because some of their other sizes are not JPEG.
pub async fn music_spotify_cover(
    cache_dir: &Path,
    image_id: &str,
) -> Result<Option<String>, String> {
    if !is_spotify_image_id(image_id) {
        return Err("The Spotify image id is invalid.".to_string());
    }
    let image_id = medium_cover_id(image_id);
    COVERS
        .data_url(cache_dir, &image_id, vec![cover_url(&image_id)?])
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_picture_that_the_page_showed() {
        assert_eq!(
            cover_url("ab67616d00001e0215ebbedaacef61af244262a8")
                .unwrap()
                .as_str(),
            "https://i.scdn.co/image/ab67616d00001e0215ebbedaacef61af244262a8"
        );
    }
}
