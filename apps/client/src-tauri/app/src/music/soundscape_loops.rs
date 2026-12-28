//! Android copies of local soundscape loops.
//!
//! The soundscape engine decodes regular files, while Android hands out picked audio as content
//! documents. A picked loop is therefore copied, with a size cap, into this device's app
//! configuration folder under a folder named after a hash of the document URI, next to a file
//! that records that URI. The copy's path is what the device-local soundscape paths store, so
//! the rest of the soundscape flow treats it like a desktop file. A copy that is gone reads as a
//! missing file the listener repairs by picking the document again.

#[cfg(target_os = "android")]
use std::path::{Path, PathBuf};

#[cfg(target_os = "android")]
use tauri::Manager;

/// Folder inside the app configuration folder that holds loop copies.
#[cfg(target_os = "android")]
const LOOPS_FOLDER: &str = "soundscape-loops";
/// File inside a copy's folder that records the document URI it came from.
#[cfg(target_os = "android")]
const SOURCE_URI_FILE: &str = "source.uri";
/// Largest audio document copied as a loop.
#[cfg(target_os = "android")]
const MAX_LOOP_BYTES: u64 = 256 * 1024 * 1024;
/// Longest file name stem a copy keeps from the document's display name.
const MAX_STEM_CHARS: usize = 96;
/// Hex characters of the URI hash that name a copy's folder.
const URI_KEY_CHARS: usize = 32;
/// The stem a copy never takes, because its folder's URI record uses it.
const RESERVED_STEM: &str = "source";

/// Picks an audio document, copies it into the loop folder, and returns the copy's path, or
/// `None` when the picker is canceled.
#[cfg(target_os = "android")]
pub(crate) async fn pick(app: &tauri::AppHandle) -> Result<Option<String>, String> {
    use ganbaru_mobile_media::MobileMediaExt;

    let Some(document) = app.mobile_media().pick_audio_document().await? else {
        return Ok(None);
    };
    let copied = copy_document(app, &document).await;
    if copied.is_err() {
        release_unless_referenced(app, &document.uri).await;
    }
    copied.map(Some)
}

#[cfg(target_os = "android")]
async fn copy_document(
    app: &tauri::AppHandle,
    document: &ganbaru_mobile_media::MobileAudioDocument,
) -> Result<String, String> {
    use ganbaru_mobile_media::MobileMediaExt;

    if document
        .size_bytes
        .is_some_and(|size| size > MAX_LOOP_BYTES)
    {
        return Err("The selected audio file is too large for a background loop".into());
    }
    let extension = loop_extension(&document.display_name, document.mime_type.as_deref())
        .ok_or_else(|| "The selected file is not a supported audio file".to_string())?;
    let folder = loops_root(app)?.join(uri_key(&document.uri));
    std::fs::create_dir_all(&folder)
        .map_err(|error| format!("create background loop folder: {error}"))?;
    let target = folder.join(loop_file_name(&document.display_name, extension));
    let target = target
        .to_str()
        .ok_or_else(|| "The background loop path is not valid text".to_string())?
        .to_string();
    app.mobile_media()
        .copy_audio_document(&document.uri, &target, MAX_LOOP_BYTES)
        .await?;
    ganbaru_atomic_files::write_file_atomically(
        &folder.join(SOURCE_URI_FILE),
        document.uri.as_bytes(),
        ganbaru_atomic_files::FileAccess::OwnerOnly,
    )
    .map_err(|error| format!("record background loop source: {error}"))?;
    Ok(target)
}

/// Refuses a path that is not a regular file with a supported extension inside the loop folder,
/// and returns its canonical form.
#[cfg(target_os = "android")]
pub(crate) fn authorize(app: &tauri::AppHandle, path: &Path) -> Result<PathBuf, String> {
    if !path.is_absolute() || !ganbaru_music_services::soundscape::is_soundscape_audio_path(path) {
        return Err("The background loop is not a supported audio file".into());
    }
    let root = loops_root(app)?
        .canonicalize()
        .map_err(|_| "No background loops are stored on this device".to_string())?;
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|_| "The background loop file is missing".to_string())?;
    if !metadata.is_file() {
        return Err("The background loop is not a regular file".into());
    }
    let canonical = path
        .canonicalize()
        .map_err(|_| "The background loop file is missing".to_string())?;
    if canonical.parent().and_then(Path::parent) != Some(root.as_path()) {
        return Err("The background loop was not picked on this device".into());
    }
    Ok(canonical)
}

/// Deletes copies no device-local soundscape path refers to and releases the document access
/// they held. Copies stay when the paths cannot be read.
#[cfg(target_os = "android")]
pub(crate) async fn prune(app: &tauri::AppHandle) {
    let Ok(root) = loops_root(app) else { return };
    let Ok(state) = crate::vault::read_app_state(app) else {
        return;
    };
    let referenced: Vec<PathBuf> = state
        .music_soundscape_paths
        .values()
        .flat_map(|paths| paths.values())
        .map(PathBuf::from)
        .collect();
    let Ok(entries) = std::fs::read_dir(&root) else {
        return;
    };
    let mut released = Vec::new();
    for entry in entries.flatten() {
        let folder = entry.path();
        if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let used: Vec<&PathBuf> = referenced
            .iter()
            .filter(|path| path.parent() == Some(folder.as_path()))
            .collect();
        if used.is_empty() {
            if let Ok(uri) = std::fs::read_to_string(folder.join(SOURCE_URI_FILE)) {
                released.push(uri);
            }
            if let Err(error) = std::fs::remove_dir_all(&folder) {
                eprintln!("remove unused background loop: {error}");
            }
            continue;
        }
        // A document picked again under another name leaves its earlier copy behind.
        let Ok(files) = std::fs::read_dir(&folder) else {
            continue;
        };
        for file in files.flatten() {
            let path = file.path();
            if file.file_name() != SOURCE_URI_FILE && !used.contains(&&path) {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
    for uri in released {
        release_unless_referenced(app, &uri).await;
    }
}

/// Releases persisted access to a document unless a stored copy still came from it.
#[cfg(target_os = "android")]
async fn release_unless_referenced(app: &tauri::AppHandle, uri: &str) {
    use ganbaru_mobile_media::MobileMediaExt;

    let still_used = loops_root(app)
        .map(|root| root.join(uri_key(uri)).join(SOURCE_URI_FILE))
        .is_ok_and(|marker| std::fs::read_to_string(marker).is_ok_and(|stored| stored == uri));
    if still_used {
        return;
    }
    if let Err(error) = app.mobile_media().release_audio_document(uri).await {
        eprintln!("release background loop document: {error}");
    }
}

#[cfg(target_os = "android")]
fn loops_root(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_config_dir()
        .map(|folder| folder.join(LOOPS_FOLDER))
        .map_err(|error| error.to_string())
}

/// Names a copy's folder after the document URI, so picking the same document again reuses it.
fn uri_key(uri: &str) -> String {
    use sha2::{Digest, Sha256};

    let digest = Sha256::digest(uri.as_bytes());
    let mut key = String::with_capacity(URI_KEY_CHARS);
    for byte in digest.iter().take(URI_KEY_CHARS / 2) {
        key.push_str(&format!("{byte:02x}"));
    }
    key
}

/// The extension a copy uses: the display name's own when the engine accepts it, otherwise one
/// that matches the document's audio type.
fn loop_extension(display_name: &str, mime_type: Option<&str>) -> Option<&'static str> {
    let named = display_name.rsplit_once('.').and_then(|(_, extension)| {
        ganbaru_music_services::soundscape::SOUNDSCAPE_AUDIO_EXTENSIONS
            .iter()
            .copied()
            .find(|allowed| extension.eq_ignore_ascii_case(allowed))
    });
    named.or_else(|| {
        let mime_type = mime_type?.split(';').next()?.trim().to_ascii_lowercase();
        match mime_type.as_str() {
            "audio/mpeg" | "audio/mp3" => Some("mp3"),
            "audio/flac" | "audio/x-flac" => Some("flac"),
            "audio/ogg" | "audio/vorbis" | "application/ogg" => Some("ogg"),
            "audio/wav" | "audio/x-wav" | "audio/wave" | "audio/vnd.wave" => Some("wav"),
            "audio/mp4" | "audio/m4a" | "audio/x-m4a" => Some("m4a"),
            _ => None,
        }
    })
}

/// A copy's file name: the display name's stem without path or control characters, bounded,
/// with `extension`. The stem becomes the default name of a new sound.
fn loop_file_name(display_name: &str, extension: &str) -> String {
    // A display name is not a path, so separators in it stay part of the stem and are replaced.
    let stem = match display_name.rsplit_once('.') {
        Some((stem, named)) if named.eq_ignore_ascii_case(extension) => stem,
        _ => display_name,
    };
    let cleaned: String = stem
        .chars()
        .map(|character| match character {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            character if character.is_control() => '_',
            character => character,
        })
        .take(MAX_STEM_CHARS)
        .collect();
    let cleaned = cleaned.trim().trim_start_matches('.').trim();
    let stem = if cleaned.is_empty() || cleaned.eq_ignore_ascii_case(RESERVED_STEM) {
        "loop"
    } else {
        cleaned
    };
    format!("{stem}.{extension}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uri_keys_are_stable_hex_and_differ_between_documents() {
        let key = uri_key("content://media/document/audio%3A1");
        assert_eq!(key.len(), URI_KEY_CHARS);
        assert!(key.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert_eq!(key, uri_key("content://media/document/audio%3A1"));
        assert_ne!(key, uri_key("content://media/document/audio%3A2"));
    }

    #[test]
    fn loop_extensions_prefer_the_display_name_and_fall_back_to_the_audio_type() {
        assert_eq!(
            loop_extension("Rain.FLAC", Some("audio/mpeg")),
            Some("flac")
        );
        assert_eq!(loop_extension("Rain", Some("audio/mpeg")), Some("mp3"));
        assert_eq!(loop_extension("Rain.aac", Some("audio/x-m4a")), Some("m4a"));
        assert_eq!(
            loop_extension("Rain", Some("audio/x-wav; codecs=1")),
            Some("wav")
        );
        assert_eq!(loop_extension("Rain", Some("audio/aac")), None);
        assert_eq!(loop_extension("Rain.txt", None), None);
    }

    #[test]
    fn loop_file_names_keep_a_safe_bounded_stem() {
        assert_eq!(loop_file_name("Rain on tin.mp3", "mp3"), "Rain on tin.mp3");
        assert_eq!(loop_file_name("Rain", "ogg"), "Rain.ogg");
        assert_eq!(loop_file_name("../a/b:c.wav", "wav"), "_a_b_c.wav");
        assert_eq!(loop_file_name("..wav", "wav"), "loop.wav");
        assert_eq!(loop_file_name("   .mp3", "mp3"), "loop.mp3");
        assert_eq!(loop_file_name("source.mp3", "mp3"), "loop.mp3");
        assert_eq!(loop_file_name("Rain.aac", "m4a"), "Rain.aac.m4a");
        let long = "a".repeat(400);
        assert_eq!(
            loop_file_name(&format!("{long}.flac"), "flac"),
            format!("{}.flac", "a".repeat(MAX_STEM_CHARS))
        );
    }
}
