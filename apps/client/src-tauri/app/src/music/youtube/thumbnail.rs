use ganbaru_music_services::picture_cache::PictureCache;
use reqwest::Url;
use serde::Deserialize;
use tauri::{AppHandle, Runtime};

static THUMBNAILS: PictureCache = PictureCache::new(
    "YouTube thumbnail",
    "music-youtube-thumbnails",
    is_cache_stem,
    6,
);

/// Which of YouTube's own 16:9 pictures a view needs.
///
/// YouTube pads its 4:3 pictures with black bands, and its rules forbid altering a thumbnail, so
/// the app shows a file YouTube publishes without the bands instead of cropping one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum YouTubeThumbnailSize {
    /// 320 by 180, for lists and previews.
    Small,
    /// 1280 by 720 where YouTube has it, for the player.
    Large,
}

impl YouTubeThumbnailSize {
    fn cache_label(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Large => "large",
        }
    }

    fn from_cache_label(label: &str) -> Option<Self> {
        [Self::Small, Self::Large]
            .into_iter()
            .find(|size| size.cache_label() == label)
    }

    /// The published file names to try, best first. The last one has bands but always exists.
    fn file_names(self) -> &'static [&'static str] {
        match self {
            Self::Small => &["mqdefault.jpg", "hqdefault.jpg"],
            Self::Large => &["maxresdefault.jpg", "mqdefault.jpg", "hqdefault.jpg"],
        }
    }
}

fn is_valid_video_id(video_id: &str) -> bool {
    video_id.len() == 11
        && video_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

/// The addresses to try for a valid video ID, best first.
///
/// They are built from the ID because YouTube's metadata surface names no picture for a video
/// whose owner blocks embedding, although the picture exists.
fn thumbnail_urls(video_id: &str, size: YouTubeThumbnailSize) -> Result<Vec<Url>, String> {
    size.file_names()
        .iter()
        .map(|name| {
            Url::parse(&format!("https://i.ytimg.com/vi/{video_id}/{name}"))
                .map_err(|error| format!("name YouTube thumbnail: {error}"))
        })
        .collect()
}

fn cache_stem(video_id: &str, size: YouTubeThumbnailSize) -> String {
    format!("{video_id}.{}", size.cache_label())
}

/// Whether a name is one that [`cache_stem`] gives.
fn is_cache_stem(stem: &str) -> bool {
    stem.split_once('.').is_some_and(|(video_id, label)| {
        is_valid_video_id(video_id) && YouTubeThumbnailSize::from_cache_label(label).is_some()
    })
}

/// Loads one of YouTube's own thumbnails from a bounded, device-local cache.
#[tauri::command]
pub async fn music_youtube_thumbnail<R: Runtime>(
    app: AppHandle<R>,
    video_id: String,
    size: YouTubeThumbnailSize,
) -> Result<Option<String>, String> {
    if !is_valid_video_id(&video_id) {
        return Err("The YouTube video id is invalid.".to_string());
    }
    THUMBNAILS
        .data_url(
            &crate::music::handles::cache_dir(&app)?,
            &cache_stem(&video_id, size),
            thumbnail_urls(&video_id, size)?,
        )
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_for_the_pictures_without_bands_first() {
        let names = |size| {
            thumbnail_urls("01L4CFQdrWA", size)
                .unwrap()
                .into_iter()
                .map(String::from)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(YouTubeThumbnailSize::Small),
            [
                "https://i.ytimg.com/vi/01L4CFQdrWA/mqdefault.jpg",
                "https://i.ytimg.com/vi/01L4CFQdrWA/hqdefault.jpg",
            ]
        );
        assert_eq!(
            names(YouTubeThumbnailSize::Large),
            [
                "https://i.ytimg.com/vi/01L4CFQdrWA/maxresdefault.jpg",
                "https://i.ytimg.com/vi/01L4CFQdrWA/mqdefault.jpg",
                "https://i.ytimg.com/vi/01L4CFQdrWA/hqdefault.jpg",
            ]
        );
    }

    #[test]
    fn rejects_ids_that_could_change_the_address() {
        assert!(is_valid_video_id("01L4CFQdrWA"));
        for id in ["../../private", "../../abcde", "01L4CFQdrW?", "01L4CFQdrW"] {
            assert!(!is_valid_video_id(id), "{id}");
        }
    }

    #[test]
    fn recognizes_only_the_names_of_its_own_pictures() {
        for size in [YouTubeThumbnailSize::Small, YouTubeThumbnailSize::Large] {
            assert!(is_cache_stem(&cache_stem("abcDEF_1234", size)));
        }
        for stem in ["abcDEF_1234", "abcDEF_1234.huge", "abc.small"] {
            assert!(!is_cache_stem(stem), "{stem}");
        }
    }
}
