//! The folder of media files that a person picks or that the system names.

#[cfg(desktop)]
use ganbaru_music_library::{
    artwork::{ArtworkFolderCache, find_track_artwork},
    media::is_supported_media_path,
};
use serde::{Deserialize, Serialize};
#[cfg(desktop)]
use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
};

/// Most tracks that one picked folder lists.
pub const MAX_MEDIA_FOLDER_FILES: usize = 5_000;

/// One media file of a picked folder.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaFolderTrack {
    pub path: String,
    pub title: String,
    pub artwork_path: Option<String>,
}

/// A picked folder and the media files found in it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaFolderSelection {
    pub folder_path: String,
    pub display_name: Option<String>,
    pub tracks: Vec<MediaFolderTrack>,
    pub truncated: bool,
}

#[cfg(desktop)]
/// Reports `folder` with its first supported file, or `None` when it holds no media.
pub fn detect_non_empty_media_folder(
    folder: &Path,
) -> Result<Option<MediaFolderSelection>, String> {
    require_absolute_directory(folder)?;
    let mut queue = VecDeque::from([folder.to_path_buf()]);
    while let Some(directory) = queue.pop_front() {
        let entries = fs::read_dir(&directory).map_err(|error| {
            format!(
                "failed to read media folder '{}': {error}",
                directory.display()
            )
        })?;
        for entry in entries {
            let entry =
                entry.map_err(|error| format!("failed to read media folder entry: {error}"))?;
            let path = entry.path();
            let file_type = entry
                .file_type()
                .map_err(|error| format!("failed to inspect '{}': {error}", path.display()))?;
            if file_type.is_symlink() {
                continue;
            }
            if file_type.is_dir() {
                queue.push_back(path);
            } else if file_type.is_file() && is_supported_media_path(&path) {
                return Ok(Some(MediaFolderSelection {
                    folder_path: folder.to_string_lossy().into_owned(),
                    display_name: folder
                        .file_name()
                        .and_then(|name| name.to_str())
                        .map(str::to_string),
                    tracks: vec![MediaFolderTrack {
                        title: media_title_from_path(&path),
                        path: path.to_string_lossy().into_owned(),
                        artwork_path: None,
                    }],
                    truncated: true,
                }));
            }
        }
    }
    Ok(None)
}

#[cfg(test)]
fn scan_media_folder(folder: &Path) -> Result<MediaFolderSelection, String> {
    scan_media_folder_with_cancel(folder, || false)
}

#[cfg(desktop)]
/// Lists the media files under `folder` in path order, without following links. A cancellation or
/// the file limit returns the tracks found so far, marked as truncated.
pub fn scan_media_folder_with_cancel(
    folder: &Path,
    is_cancelled: impl Fn() -> bool,
) -> Result<MediaFolderSelection, String> {
    require_absolute_directory(folder)?;
    let mut queue = VecDeque::from([folder.to_path_buf()]);
    let mut tracks = Vec::new();
    let mut truncated = false;
    let mut artwork_cache = ArtworkFolderCache::default();

    while let Some(directory) = queue.pop_front() {
        if is_cancelled() {
            truncated = true;
            break;
        }
        let mut entries = fs::read_dir(&directory)
            .map_err(|e| format!("failed to read media folder '{}': {e}", directory.display()))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("failed to read media folder entry: {e}"))?;
        entries.sort_by_key(|entry| entry.path());
        for entry in entries {
            if is_cancelled() {
                truncated = true;
                break;
            }
            let path = entry.path();
            let file_type = entry
                .file_type()
                .map_err(|e| format!("failed to inspect '{}': {e}", path.display()))?;
            if file_type.is_symlink() {
                continue;
            }
            if file_type.is_dir() {
                queue.push_back(path);
                continue;
            }
            if !file_type.is_file() || !is_supported_media_path(&path) {
                continue;
            }
            let artwork_path = find_track_artwork(&path, folder, &mut artwork_cache);
            tracks.push(MediaFolderTrack {
                title: media_title_from_path(&path),
                path: path.to_string_lossy().to_string(),
                artwork_path: artwork_path.map(|path| path.to_string_lossy().to_string()),
            });
            if tracks.len() >= MAX_MEDIA_FOLDER_FILES {
                truncated = true;
                break;
            }
        }
        if truncated {
            break;
        }
    }

    tracks.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(MediaFolderSelection {
        folder_path: folder.to_string_lossy().to_string(),
        display_name: folder
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_string),
        tracks,
        truncated,
    })
}

#[cfg(desktop)]
/// The folder where a music picker opens, when it exists.
pub fn existing_music_start_directory(candidate: Option<PathBuf>) -> Option<PathBuf> {
    candidate.filter(|path| path.is_dir())
}

#[cfg(desktop)]
fn require_absolute_directory(path: &Path) -> Result<(), String> {
    if !path.is_absolute() {
        return Err("media folder path must be absolute".to_string());
    }
    let metadata =
        fs::metadata(path).map_err(|e| format!("failed to inspect media folder: {e}"))?;
    if metadata.is_dir() {
        Ok(())
    } else {
        Err("selected media path must be a folder".to_string())
    }
}

#[cfg(desktop)]
fn media_title_from_path(path: &Path) -> String {
    path.file_stem()
        .and_then(|value| value.to_str())
        .filter(|value| !value.is_empty())
        .unwrap_or("Untitled media")
        .to_string()
}

#[cfg(all(test, desktop))]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn media_title_omits_file_extension() {
        assert_eq!(
            media_title_from_path(Path::new("/music/focus.flac")),
            "focus"
        );
    }

    #[test]
    fn music_folder_start_directory_uses_only_existing_directories() {
        let root = unique_temporary_dir("ganbaru-music-start-dir");
        let music_dir = root.join("localized-audio");
        let file_path = root.join("not-a-directory");
        fs::create_dir_all(&music_dir).unwrap();
        fs::write(&file_path, []).unwrap();

        assert_eq!(
            existing_music_start_directory(Some(music_dir.clone())),
            Some(music_dir)
        );
        assert_eq!(existing_music_start_directory(Some(file_path)), None);
        assert_eq!(existing_music_start_directory(None), None);

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn automatic_music_folder_detection_stops_after_the_first_supported_file() {
        let root = unique_temporary_dir("ganbaru-music-detection");
        fs::create_dir_all(root.join("album")).unwrap();
        fs::write(root.join("notes.txt"), []).unwrap();
        assert!(detect_non_empty_media_folder(&root).unwrap().is_none());
        fs::write(root.join("album/track.flac"), []).unwrap();
        fs::write(root.join("album/second.mp3"), []).unwrap();

        let detected = detect_non_empty_media_folder(&root).unwrap().unwrap();
        assert_eq!(detected.tracks.len(), 1);
        assert!(detected.truncated);
        assert!(detected.tracks[0].artwork_path.is_none());

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn media_folder_scan_returns_deterministic_partial_results_on_cancellation() {
        use std::cell::Cell;

        let root = unique_temporary_dir("ganbaru-music-cancel");
        fs::create_dir_all(&root).unwrap();
        for name in ["c.mp3", "a.mp3", "b.mp3"] {
            fs::write(root.join(name), []).unwrap();
        }
        let checks = Cell::new(0usize);
        let result = scan_media_folder_with_cancel(&root, || {
            let next = checks.get() + 1;
            checks.set(next);
            next > 3
        })
        .unwrap();

        assert!(result.truncated);
        assert_eq!(result.tracks.len(), 2);
        assert!(result.tracks[0].path.ends_with("a.mp3"));
        assert!(result.tracks[1].path.ends_with("b.mp3"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn media_folder_scan_handles_deep_trees_without_recursion() {
        let root = unique_temporary_dir("ganbaru-music-deep");
        let mut directory = root.clone();
        for index in 0..128 {
            directory = directory.join(format!("d{index}"));
            fs::create_dir_all(&directory).unwrap();
        }
        fs::write(directory.join("deep.mp3"), []).unwrap();

        let result = scan_media_folder(&root).unwrap();
        assert_eq!(result.tracks.len(), 1);
        assert!(!result.truncated);
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn media_folder_scan_does_not_follow_symlinks() {
        use std::os::unix::fs::symlink;

        let root = unique_temporary_dir("ganbaru-music-symlink");
        let outside = unique_temporary_dir("ganbaru-music-outside");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("outside.mp3"), []).unwrap();
        symlink(&outside, root.join("linked")).unwrap();

        let result = scan_media_folder(&root).unwrap();
        assert!(result.tracks.is_empty());
        fs::remove_dir_all(root).unwrap();
        fs::remove_dir_all(outside).unwrap();
    }

    #[test]
    fn media_folder_scan_stops_at_five_thousand_tracks() {
        let root = unique_temporary_dir("ganbaru-music-cap");
        fs::create_dir_all(&root).unwrap();
        for index in 0..=MAX_MEDIA_FOLDER_FILES {
            fs::write(root.join(format!("{index:05}.mp3")), []).unwrap();
        }

        let result = scan_media_folder(&root).unwrap();
        assert_eq!(result.tracks.len(), MAX_MEDIA_FOLDER_FILES);
        assert!(result.truncated);
        fs::remove_dir_all(root).unwrap();
    }

    fn unique_temporary_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("{name}-{nanos}"))
    }
}
