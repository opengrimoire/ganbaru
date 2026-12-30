#[cfg(desktop)]
use crate::native_dialogs::with_file_dialog;
#[cfg(desktop)]
use ganbaru_music_services::artwork_files::{image_data_url, read_bounded_artwork};
#[cfg(desktop)]
use ganbaru_music_services::interchange_files::read_music_import;
#[cfg(not(target_os = "ios"))]
use ganbaru_music_services::interchange_files::{IMPORT_EXTENSIONS, MusicExport};
#[cfg(not(target_os = "ios"))]
use ganbaru_music_services::media_folder::MediaFolderSelection;
#[cfg(desktop)]
use ganbaru_music_services::media_folder::{
    detect_non_empty_media_folder, existing_music_start_directory, scan_media_folder_with_cancel,
};
#[cfg(desktop)]
use ganbaru_music_services::path_authority::MusicPathKind;
#[cfg(target_os = "android")]
use ganbaru_music_services::{
    artwork_files::decode_image_data_url,
    interchange_files::MAX_INTERCHANGE_BYTES,
    media_folder::{MAX_MEDIA_FOLDER_FILES, MediaFolderTrack},
};
#[cfg(desktop)]
use handles::{authorize, grant_path};
#[cfg(desktop)]
use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
#[cfg(desktop)]
use tauri::Manager;
#[cfg(desktop)]
use tauri_plugin_dialog::{DialogExt, FilePath};

#[cfg(target_os = "android")]
pub(crate) mod android_playback;
#[cfg(not(target_os = "ios"))]
pub(crate) mod commands;
#[cfg(not(target_os = "ios"))]
pub(crate) mod handles;
#[cfg(not(target_os = "ios"))]
pub(crate) mod library;
#[cfg(desktop)]
pub(crate) mod media_controls;
pub(crate) mod player;
#[cfg(any(target_os = "android", test))]
pub(crate) mod soundscape_loops;
#[cfg(target_os = "android")]
pub(crate) mod soundscape_service;
#[cfg(not(target_os = "ios"))]
pub(crate) mod spotify;
#[cfg(not(target_os = "ios"))]
pub(crate) mod youtube;

#[cfg(desktop)]
use ganbaru_music_library::artwork::{ArtworkImage, extract_embedded_artwork, read_artwork_file};
#[cfg(not(target_os = "ios"))]
use ganbaru_music_library::managed_artwork;
#[cfg(desktop)]
use ganbaru_music_library::media::MEDIA_EXTENSIONS;

#[cfg(target_os = "android")]
const MAX_ARTWORK_BYTES: u64 = 12 * 1024 * 1024;
#[cfg(desktop)]
static MEDIA_FOLDER_SCAN_GENERATION: AtomicU64 = AtomicU64::new(0);

#[cfg(desktop)]
#[tauri::command]
pub async fn music_pick_media_folder(
    app: tauri::AppHandle,
) -> Result<Option<MediaFolderSelection>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut picker = app.dialog().file().set_title("Select music folder");
        if let Some(directory) = music_folder_start_directory(&app) {
            picker = picker.set_directory(directory);
        }

        let Some(folder) = with_file_dialog(|| picker.blocking_pick_folder())
            .map(dialog_path)
            .transpose()?
        else {
            return Ok(None);
        };
        grant_path(&app, MusicPathKind::Folder, &folder)?;

        let generation = MEDIA_FOLDER_SCAN_GENERATION.fetch_add(1, Ordering::AcqRel) + 1;
        scan_media_folder_with_cancel(&folder, || {
            MEDIA_FOLDER_SCAN_GENERATION.load(Ordering::Acquire) != generation
        })
        .map(Some)
    })
    .await
    .map_err(|e| format!("media folder picker failed: {e}"))?
}

#[cfg(target_os = "android")]
#[tauri::command]
pub async fn music_pick_media_folder(
    app: tauri::AppHandle,
) -> Result<Option<MediaFolderSelection>, String> {
    use ganbaru_mobile_media::MobileMediaExt;

    app.mobile_media()
        .pick_media_tree(MAX_MEDIA_FOLDER_FILES as u32, 48)
        .await
        .map(|selection| {
            selection.map(|tree| MediaFolderSelection {
                folder_path: tree.tree_uri,
                display_name: Some(tree.display_name),
                tracks: tree
                    .tracks
                    .into_iter()
                    .map(|track| MediaFolderTrack {
                        path: track.uri,
                        title: track.title,
                        artwork_path: track.artwork_uri,
                    })
                    .collect(),
                truncated: tree.truncated,
            })
        })
}

#[cfg(desktop)]
#[tauri::command]
pub async fn music_detect_default_folder(
    app: tauri::AppHandle,
) -> Result<Option<MediaFolderSelection>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let Some(folder) = music_folder_start_directory(&app) else {
            return Ok(None);
        };
        let selection = detect_non_empty_media_folder(&folder)?;
        // The operating system audio folder is offered as a source, so Rust grants it here.
        if selection.is_some() {
            grant_path(&app, MusicPathKind::Folder, &folder)?;
        }
        Ok(selection)
    })
    .await
    .map_err(|error| format!("default music folder scan failed: {error}"))?
}

#[cfg(target_os = "android")]
#[tauri::command]
pub async fn music_detect_default_folder() -> Result<Option<MediaFolderSelection>, String> {
    Ok(None)
}

#[cfg(desktop)]
#[tauri::command]
pub async fn music_pick_root_binding_folder(
    app: tauri::AppHandle,
) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut picker = app.dialog().file().set_title("Map imported music folder");
        if let Some(directory) = music_folder_start_directory(&app) {
            picker = picker.set_directory(directory);
        }
        let Some(folder) = with_file_dialog(|| picker.blocking_pick_folder())
            .map(dialog_path)
            .transpose()?
        else {
            return Ok(None);
        };
        grant_path(&app, MusicPathKind::Folder, &folder)?;
        Ok(Some(folder.to_string_lossy().into_owned()))
    })
    .await
    .map_err(|error| format!("music folder mapping picker failed: {error}"))?
}

#[cfg(target_os = "android")]
#[tauri::command]
pub async fn music_pick_root_binding_folder(
    app: tauri::AppHandle,
) -> Result<Option<String>, String> {
    use ganbaru_mobile_media::MobileMediaExt;

    app.mobile_media()
        .pick_media_tree(1, 48)
        .await
        .map(|selection| selection.map(|tree| tree.tree_uri))
}

#[cfg(desktop)]
#[tauri::command]
pub async fn music_pick_media_file(app: tauri::AppHandle) -> Result<Option<String>, String> {
    let selected = tauri::async_runtime::spawn_blocking(move || {
        let mut picker = app
            .dialog()
            .file()
            .set_title("Select replacement media file")
            .add_filter("Supported media", MEDIA_EXTENSIONS);
        if let Some(directory) = music_folder_start_directory(&app) {
            picker = picker.set_directory(directory);
        }
        pick_granted_file(&app, picker)
    })
    .await
    .map_err(|error| format!("media file picker failed: {error}"))??;
    Ok(selected.map(|path| path.to_string_lossy().into_owned()))
}

#[cfg(desktop)]
#[tauri::command]
pub async fn music_pick_soundscape_file(app: tauri::AppHandle) -> Result<Option<String>, String> {
    let selected = tauri::async_runtime::spawn_blocking(move || {
        let mut picker = app
            .dialog()
            .file()
            .set_title("Select background audio loop")
            .add_filter(
                "Supported audio",
                ganbaru_music_services::soundscape::SOUNDSCAPE_AUDIO_EXTENSIONS,
            );
        if let Some(directory) = music_folder_start_directory(&app) {
            picker = picker.set_directory(directory);
        }
        pick_granted_file(&app, picker)
    })
    .await
    .map_err(|error| format!("background audio picker failed: {error}"))??;
    Ok(selected.map(|path| path.to_string_lossy().into_owned()))
}

/// Lets the user pick an audio document and returns the path of this device's copy of it, or
/// `None` when canceled.
#[cfg(target_os = "android")]
#[tauri::command]
pub async fn music_pick_soundscape_file(app: tauri::AppHandle) -> Result<Option<String>, String> {
    soundscape_loops::pick(&app).await
}

/// Lets the user pick an image and copies it into the active vault as managed artwork.
/// Returns the managed reference an artwork override stores, or `None` when canceled.
#[cfg(desktop)]
#[tauri::command]
pub async fn music_pick_artwork_file(app: tauri::AppHandle) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = with_file_dialog(|| {
            app.dialog()
                .file()
                .set_title("Select playlist artwork")
                .add_filter("Images", &managed_artwork::ARTWORK_EXTENSIONS)
                .blocking_pick_file()
        })
        .map(dialog_path)
        .transpose()?
        else {
            return Ok(None);
        };
        let bytes = read_bounded_artwork(&path, u64::from(managed_artwork::MAX_ARTWORK_BYTES))?;
        import_managed_artwork(&app, &bytes).map(Some)
    })
    .await
    .map_err(|error| format!("artwork file picker failed: {error}"))?
}

/// Lets the user pick an image and copies it into the active vault as managed artwork.
/// Returns the managed reference an artwork override stores, or `None` when canceled.
#[cfg(target_os = "android")]
#[tauri::command]
pub async fn music_pick_artwork_file(app: tauri::AppHandle) -> Result<Option<String>, String> {
    use ganbaru_mobile_media::MobileMediaExt;

    let Some(uri) = app.mobile_media().pick_artwork_file().await? else {
        return Ok(None);
    };
    let data_url = app
        .mobile_media()
        .artwork_data_url(&uri, false, u64::from(managed_artwork::MAX_ARTWORK_BYTES))
        .await?
        .ok_or_else(|| "selected artwork is unavailable".to_string())?;
    let bytes = decode_image_data_url(&data_url)?;
    tauri::async_runtime::spawn_blocking(move || import_managed_artwork(&app, &bytes).map(Some))
        .await
        .map_err(|error| format!("artwork import task failed: {error}"))?
}

/// Copies verified image bytes into the Music artwork class of the active vault and returns
/// the managed reference.
#[cfg(not(target_os = "ios"))]
fn import_managed_artwork(app: &tauri::AppHandle, bytes: &[u8]) -> Result<String, String> {
    let vault_root = crate::vault::active_writable_vault_path(app)?;
    managed_artwork::import_artwork(&vault_root, bytes)
        .map(|artwork| artwork.reference)
        .map_err(|error| error.to_string())
}

/// Reads managed artwork of the active vault as a data URL after checking that the file
/// matches the digest and type its reference names.
#[cfg(not(target_os = "ios"))]
#[tauri::command]
pub async fn music_artwork_asset_data_url(
    app: tauri::AppHandle,
    reference: String,
) -> Result<String, String> {
    let vault_root = crate::vault::active_vault_path(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        ganbaru_music_services::artwork_files::managed_artwork_data_url(&vault_root, &reference)
    })
    .await
    .map_err(|error| format!("artwork loading task failed: {error}"))?
}

#[cfg(desktop)]
#[tauri::command]
pub async fn music_pick_and_read_interchange_file(
    app: tauri::AppHandle,
) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = with_file_dialog(|| {
            app.dialog()
                .file()
                .set_title("Import music playlists")
                .add_filter("Music playlists", &IMPORT_EXTENSIONS)
                .blocking_pick_file()
        })
        .map(dialog_path)
        .transpose()?
        else {
            return Ok(None);
        };
        read_music_import(&path).map(Some)
    })
    .await
    .map_err(|error| format!("music import picker failed: {error}"))?
}

#[cfg(target_os = "android")]
#[tauri::command]
pub async fn music_pick_and_read_interchange_file(
    app: tauri::AppHandle,
) -> Result<Option<String>, String> {
    use ganbaru_mobile_documents::MobileDocumentsExt;

    app.mobile_documents().pick_utf8_document_matching(
        MAX_INTERCHANGE_BYTES,
        &IMPORT_EXTENSIONS,
        &[
            "application/json",
            "application/vnd.apple.mpegurl",
            "audio/x-mpegurl",
            "text/plain",
        ],
        "music playlist",
    )
}

#[cfg(desktop)]
/// Writes a completed native Music snapshot after all SQLite reads have finished.
pub async fn music_pick_and_write_interchange_file(
    app: tauri::AppHandle,
    default_name: String,
    contents: String,
    format: String,
) -> Result<bool, String> {
    let export = MusicExport::new(&default_name, contents, &format)?;
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = with_file_dialog(|| {
            app.dialog()
                .file()
                .set_title("Export music playlists")
                .set_file_name(&export.file_name)
                .add_filter(export.label, &[export.extension])
                .blocking_save_file()
        })
        .map(dialog_path)
        .transpose()?
        else {
            return Ok(false);
        };
        export.write_to(&path)?;
        Ok(true)
    })
    .await
    .map_err(|error| format!("music export picker failed: {error}"))?
}

#[cfg(target_os = "android")]
/// Exports a completed native Music snapshot through the bounded Android adapter.
pub async fn music_pick_and_write_interchange_file(
    app: tauri::AppHandle,
    default_name: String,
    contents: String,
    format: String,
) -> Result<bool, String> {
    use ganbaru_mobile_documents::MobileDocumentsExt;

    let export = MusicExport::new(&default_name, contents, &format)?;
    app.mobile_documents().save_utf8_download_with_type(
        &export.file_name,
        &export.contents,
        MAX_INTERCHANGE_BYTES,
        &[export.extension],
        export.mime_type,
        "music playlist",
    )?;
    Ok(true)
}

#[cfg(desktop)]
#[tauri::command]
pub async fn music_artwork_data_url(app: tauri::AppHandle, path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = authorize(&app, &path, MusicPathKind::File)?;
        Ok(artwork_data_url(&read_artwork_file(&path)?))
    })
    .await
    .map_err(|error| format!("artwork loading task failed: {error}"))?
}

#[cfg(target_os = "android")]
#[tauri::command]
pub async fn music_artwork_data_url(app: tauri::AppHandle, path: String) -> Result<String, String> {
    use ganbaru_mobile_media::MobileMediaExt;

    app.mobile_media()
        .artwork_data_url(&path, false, MAX_ARTWORK_BYTES)
        .await?
        .ok_or_else(|| "selected artwork is unavailable".to_string())
}

#[cfg(desktop)]
#[tauri::command]
pub async fn music_embedded_artwork_data_url(
    app: tauri::AppHandle,
    path: String,
) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = authorize(&app, &path, MusicPathKind::File)?;
        Ok(extract_embedded_artwork(&path)?.map(|artwork| artwork_data_url(&artwork)))
    })
    .await
    .map_err(|error| format!("embedded artwork loading task failed: {error}"))?
}

#[cfg(target_os = "android")]
#[tauri::command]
pub async fn music_embedded_artwork_data_url(
    app: tauri::AppHandle,
    path: String,
) -> Result<Option<String>, String> {
    use ganbaru_mobile_media::MobileMediaExt;

    app.mobile_media()
        .artwork_data_url(&path, true, MAX_ARTWORK_BYTES)
        .await
}

#[cfg(desktop)]
fn artwork_data_url(artwork: &ArtworkImage) -> String {
    image_data_url(&artwork.content_type, &artwork.bytes)
}

#[cfg(desktop)]
fn music_folder_start_directory(app: &tauri::AppHandle) -> Option<PathBuf> {
    existing_music_start_directory(app.path().audio_dir().ok())
}

#[cfg(desktop)]
#[tauri::command]
pub async fn music_reveal_local_file(app: tauri::AppHandle, path: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = authorize(&app, &path, MusicPathKind::File)?;
        reveal_local_file(&path)
    })
    .await
    .map_err(|error| format!("media file location task failed: {error}"))?
}

/// Shows a native file picker and grants the chosen file on this device.
#[cfg(desktop)]
fn pick_granted_file(
    app: &tauri::AppHandle,
    picker: tauri_plugin_dialog::FileDialogBuilder<tauri::Wry>,
) -> Result<Option<PathBuf>, String> {
    let Some(file) = with_file_dialog(|| picker.blocking_pick_file())
        .map(dialog_path)
        .transpose()?
    else {
        return Ok(None);
    };
    grant_path(app, MusicPathKind::File, &file)?;
    Ok(Some(file))
}

#[cfg(desktop)]
fn dialog_path(path: FilePath) -> Result<PathBuf, String> {
    path.into_path()
        .map_err(|e| format!("selected path is not a local folder: {e}"))
}

#[cfg(target_os = "linux")]
fn reveal_local_file(path: &Path) -> Result<(), String> {
    let folder = path
        .parent()
        .ok_or_else(|| "media file has no containing folder".to_string())?;
    spawn_file_manager_command("xdg-open", [folder.as_os_str()])
}

#[cfg(target_os = "macos")]
fn reveal_local_file(path: &Path) -> Result<(), String> {
    spawn_file_manager_command("open", [std::ffi::OsStr::new("-R"), path.as_os_str()])
}

/// Selects the file through the shell item ID API, which takes the path as data rather than as
/// part of an `explorer.exe` command line, where commas and quotes act as separators.
#[cfg(windows)]
fn reveal_local_file(path: &Path) -> Result<(), String> {
    tauri_plugin_opener::reveal_item_in_dir(path)
        .map_err(|error| format!("open media file location: {error}"))
}

#[cfg(all(desktop, not(any(target_os = "linux", target_os = "macos", windows))))]
fn reveal_local_file(_path: &Path) -> Result<(), String> {
    Err("opening media file locations is not implemented for this platform".to_string())
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn spawn_file_manager_command<I, S>(program: &str, args: I) -> Result<(), String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    std::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("open media file location: {e}"))
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    use super::*;

    /// Returns the source of the first function named `name`, from its header line to its
    /// closing brace at column zero.
    fn function_source<'a>(source: &'a str, name: &str) -> &'a str {
        let header = format!("fn {name}(");
        let found = source
            .find(&header)
            .unwrap_or_else(|| panic!("{name} is defined"));
        let start = source[..found].rfind('\n').map_or(0, |index| index + 1);
        let end = source[start..]
            .find("\n}\n")
            .map_or(source.len(), |index| start + index + 3);
        &source[start..end]
    }

    #[test]
    fn music_file_commands_inspect_media_off_the_main_thread() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/music");
        for (file, command) in [
            ("commands.rs", "music_register_media_file"),
            ("commands.rs", "music_register_track_artwork"),
            ("player.rs", "media_player_probe"),
            ("player.rs", "music_video_still"),
        ] {
            let source =
                std::fs::read_to_string(root.join(file)).expect("read Music command source");
            let function = function_source(&source, command);
            assert!(
                function
                    .lines()
                    .next()
                    .is_some_and(|line| line.contains("async fn")),
                "{command} must be async so Tauri does not run it on the main thread"
            );
            assert!(
                function.contains("spawn_blocking("),
                "{command} must move file and parser work to a blocking thread"
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_reveal_resolves_the_path_as_data_instead_of_a_command_line() {
        let missing = std::env::temp_dir()
            .join("ganbaru-reveal")
            .join(r#"a,b",c.mp3"#);
        assert!(reveal_local_file(&missing).is_err());
    }
}
