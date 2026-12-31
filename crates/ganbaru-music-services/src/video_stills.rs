//! Pictures of local videos, for the pages that cannot copy a frame themselves.

use crate::artwork_files::image_data_url;
use crate::picture_cache::PictureCache;
use ganbaru_music_player::video_still::{VideoStillSize, read_video_still};
use sha2::{Digest, Sha256};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::time::UNIX_EPOCH;

/// Lists show many videos at once, and each picture takes a process of its own to make.
static SMALL_STILLS: PictureCache =
    PictureCache::new("video still", "music-video-stills", is_cache_stem, 1);

/// Reads one frame of the video at `path` as an image data URL, or `None` when it shows no
/// picture. Small pictures stay in a bounded, device-local cache under `cache_dir`.
///
/// # Errors
///
/// Fails when the video or the cache cannot be read, or the picture takes too long to make.
pub async fn video_still(
    cache_dir: &Path,
    path: &Path,
    size: VideoStillSize,
) -> Result<Option<String>, String> {
    match size {
        VideoStillSize::Small => {
            let stem = cache_stem(path).await?;
            SMALL_STILLS
                .data_url_or_load(cache_dir, &stem, read_video_still(path, size))
                .await
        }
        VideoStillSize::Large => Ok(read_video_still(path, size)
            .await?
            .map(|jpeg| image_data_url("image/jpeg", &jpeg))),
    }
}

/// Names the picture of a video as it is now, so a changed file gets a new one.
async fn cache_stem(path: &Path) -> Result<String, String> {
    let metadata = tokio::fs::metadata(path)
        .await
        .map_err(|error| format!("inspect the video: {error}"))?;
    let modified = metadata
        .modified()
        .ok()
        .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
        .unwrap_or_default();
    let mut hasher = Sha256::new();
    hasher.update(metadata.len().to_le_bytes());
    hasher.update(modified.as_nanos().to_le_bytes());
    hasher.update(path.as_os_str().as_bytes());
    Ok(format!("{:x}", hasher.finalize()))
}

/// Whether a name is one that [`cache_stem`] gives.
fn is_cache_stem(stem: &str) -> bool {
    stem.len() == 64
        && stem
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_changed_video_gets_a_name_of_its_own() {
        let path = std::env::temp_dir().join(format!("ganbaru-still-{}.webm", std::process::id()));
        std::fs::write(&path, b"one").unwrap();
        let first = cache_stem(&path).await.unwrap();
        assert!(is_cache_stem(&first));
        assert_eq!(cache_stem(&path).await.unwrap(), first);
        std::fs::write(&path, b"longer").unwrap();
        assert_ne!(cache_stem(&path).await.unwrap(), first);
        std::fs::remove_file(&path).unwrap();
        assert!(cache_stem(&path).await.is_err());
        assert!(!is_cache_stem("../../private"));
    }
}
