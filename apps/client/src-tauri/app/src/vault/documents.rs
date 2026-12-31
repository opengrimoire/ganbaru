//! Native Calendar and theme document transfer, independent of vault selection.

#[cfg(desktop)]
use super::dialog_path;
#[cfg(desktop)]
use crate::native_dialogs::{on_dialog_thread, with_file_dialog};
#[cfg(desktop)]
use ganbaru_atomic_files::FileAccess;
#[cfg(target_os = "ios")]
use ganbaru_atomic_files::picked_files::read_utf8_capped;
#[cfg(desktop)]
use ganbaru_atomic_files::picked_files::{read_text_file_capped, require_extension};
#[cfg(any(desktop, target_os = "android"))]
use ganbaru_calendar::ics::ICS_PLAIN_MAX_BYTES;
#[cfg(target_os = "android")]
use ganbaru_calendar::ics::IcsFile;
use ganbaru_calendar::ics::PickedIcsFile;
#[cfg(any(desktop, target_os = "android"))]
use ganbaru_calendar::ics::PickedIcsFiles;
#[cfg(desktop)]
use ganbaru_calendar::ics::read_ics_import;
#[cfg(target_os = "android")]
use ganbaru_mobile_documents::MobileDocumentsExt;
#[cfg(not(target_os = "android"))]
use ganbaru_vault::write_text_file_atomically;
#[cfg(target_os = "ios")]
use std::io::Write;
use std::path::Path;
#[cfg(desktop)]
use std::path::PathBuf;
#[cfg(desktop)]
use tauri::Manager;
#[cfg(target_os = "ios")]
use tauri::Runtime;
#[cfg(not(target_os = "android"))]
use tauri_plugin_dialog::DialogExt;
#[cfg(target_os = "ios")]
use tauri_plugin_dialog::FilePath;
#[cfg(target_os = "ios")]
use tauri_plugin_fs::{FsExt, OpenOptions};

fn default_file_name(input: &str, fallback_stem: &str, extension: &str) -> String {
    let trimmed = input.trim();
    let from_input = Path::new(trimmed)
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or(fallback_stem);
    if Path::new(from_input)
        .extension()
        .and_then(|value| value.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case(extension))
    {
        from_input.to_string()
    } else {
        format!("{from_input}.{extension}")
    }
}

fn require_text_within_limit(contents: &str, max_bytes: u64, label: &str) -> Result<(), String> {
    let byte_count = contents.len() as u64;
    if byte_count > max_bytes {
        return Err(format!(
            "{label} is {byte_count} bytes, exceeding the limit of {max_bytes} bytes"
        ));
    }
    Ok(())
}

#[cfg(desktop)]
pub(crate) fn pick_open_path(
    app: &tauri::AppHandle,
    title: &str,
    filter_name: &str,
    extensions: &[&str],
    start_directory: Option<PathBuf>,
) -> Result<Option<PathBuf>, String> {
    let mut picker = app
        .dialog()
        .file()
        .set_title(title)
        .add_filter(filter_name, extensions);
    if let Some(directory) = start_directory {
        picker = picker.set_directory(directory);
    }
    with_file_dialog(|| picker.blocking_pick_file())
        .map(dialog_path)
        .transpose()
}

#[cfg(desktop)]
pub(crate) fn pick_save_path(
    app: &tauri::AppHandle,
    title: &str,
    default_name: &str,
    filter_name: &str,
    extensions: &[&str],
    start_directory: Option<PathBuf>,
) -> Result<Option<PathBuf>, String> {
    let mut picker = app
        .dialog()
        .file()
        .set_title(title)
        .set_file_name(default_name)
        .add_filter(filter_name, extensions);
    if let Some(directory) = start_directory {
        picker = picker.set_directory(directory);
    }
    with_file_dialog(|| picker.blocking_save_file())
        .map(dialog_path)
        .transpose()
}

#[cfg(desktop)]
pub(crate) fn existing_downloads_directory(app: &tauri::AppHandle) -> Option<PathBuf> {
    app.path().download_dir().ok().filter(|path| path.is_dir())
}

/// Theme JSON is small configuration data. One MiB leaves room for custom
/// comments and future tokens while rejecting accidental large-file picks.
const THEME_JSON_MAX_BYTES: u64 = 1024 * 1024;

/// A recovery kit text file holds one code and a short localized explanation.
#[cfg(any(desktop, target_os = "android"))]
const RECOVERY_KIT_TEXT_MAX_BYTES: u64 = 16 * 1024;

#[cfg(target_os = "ios")]
const THEME_JSON_DOCUMENT_FILTERS: &[&str] = &["json"];

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeJsonWriteOutcome {
    saved: bool,
    destination: Option<&'static str>,
    file_name: Option<String>,
}

impl ThemeJsonWriteOutcome {
    #[cfg(not(target_os = "android"))]
    fn cancelled() -> Self {
        Self {
            saved: false,
            destination: None,
            file_name: None,
        }
    }

    #[cfg(not(target_os = "android"))]
    fn saved_to_selected_file() -> Self {
        Self {
            saved: true,
            destination: None,
            file_name: None,
        }
    }

    #[cfg(target_os = "android")]
    fn saved_to_downloads(file_name: String) -> Self {
        Self {
            saved: true,
            destination: Some("downloads"),
            file_name: Some(file_name),
        }
    }
}

/// Open a native file picker and read one `.ics` file or every `.ics` entry
/// inside one `.zip` bundle, which then wait for import. The selected path
/// and the contents never cross the IPC boundary, and Rust re-validates the
/// extension before reading.
#[cfg(desktop)]
#[tauri::command]
pub async fn vault_pick_and_read_ics_import(
    app: tauri::AppHandle,
    picked: tauri::State<'_, PickedIcsFiles>,
) -> Result<Option<Vec<PickedIcsFile>>, String> {
    let start_directory = existing_downloads_directory(&app);
    let Some(path) = on_dialog_thread(move || {
        pick_open_path(
            &app,
            "Import calendar",
            "iCalendar (.ics or .zip)",
            &["ics", "zip"],
            start_directory,
        )
    })
    .await??
    else {
        return Ok(None);
    };

    Ok(Some(picked.replace(read_ics_import(&path)?)))
}

/// Open a native save dialog and write a calendar `.ics` export. The
/// selected path must still have a `.ics` extension.
#[cfg(desktop)]
pub(crate) async fn save_ics_export(
    app: tauri::AppHandle,
    default_name: String,
    contents: String,
) -> Result<bool, String> {
    require_text_within_limit(&contents, ICS_PLAIN_MAX_BYTES, "ICS export")?;
    let default_name = default_file_name(&default_name, "calendar", "ics");
    let Some(path) = on_dialog_thread(move || {
        pick_save_path(
            &app,
            "Export calendar",
            &default_name,
            "iCalendar",
            &["ics"],
            None,
        )
    })
    .await??
    else {
        return Ok(false);
    };
    require_extension(&path, &["ics"], "ICS export")?;
    write_text_file_atomically(&path, &contents, FileAccess::Default)?;
    Ok(true)
}

/// Ask Android to select and read one bounded iCalendar document, which then waits for import.
#[cfg(target_os = "android")]
#[tauri::command]
pub async fn vault_pick_and_read_ics_import(
    app: tauri::AppHandle,
    picked: tauri::State<'_, PickedIcsFiles>,
) -> Result<Option<Vec<PickedIcsFile>>, String> {
    app.mobile_documents()
        .pick_utf8_document_matching(
            ICS_PLAIN_MAX_BYTES,
            &["ics"],
            &["text/calendar", "application/ics", "text/plain"],
            "calendar",
        )
        .map(|selected| {
            selected.map(|contents| {
                picked.replace(vec![IcsFile {
                    name: "calendar.ics".to_string(),
                    contents,
                }])
            })
        })
}

/// Save an iCalendar export to Android's public Downloads collection.
#[cfg(target_os = "android")]
pub(crate) async fn save_ics_export(
    app: tauri::AppHandle,
    default_name: String,
    contents: String,
) -> Result<bool, String> {
    let default_name = default_file_name(&default_name, "calendar", "ics");
    app.mobile_documents().save_utf8_download_with_type(
        &default_name,
        &contents,
        ICS_PLAIN_MAX_BYTES,
        &["ics"],
        "text/calendar",
        "calendar",
    )?;
    Ok(true)
}

#[cfg(target_os = "ios")]
#[tauri::command]
pub async fn vault_pick_and_read_ics_import(
    _app: tauri::AppHandle,
) -> Result<Option<Vec<PickedIcsFile>>, String> {
    Err("calendar document import is not available on iOS yet".to_string())
}

#[cfg(target_os = "ios")]
pub(crate) async fn save_ics_export(
    _app: tauri::AppHandle,
    _default_name: String,
    _contents: String,
) -> Result<bool, String> {
    Err("calendar document export is not available on iOS yet".to_string())
}

/// Open a native file picker and read a theme `.json` file with a small cap.
#[cfg(desktop)]
#[tauri::command]
pub async fn vault_pick_and_read_theme_json(
    app: tauri::AppHandle,
) -> Result<Option<String>, String> {
    let Some(path) = on_dialog_thread(move || {
        pick_open_path(&app, "Import theme", "Theme JSON", &["json"], None)
    })
    .await??
    else {
        return Ok(None);
    };
    require_extension(&path, &["json"], "theme import")?;
    read_text_file_capped(&path, THEME_JSON_MAX_BYTES, "theme import").map(Some)
}

/// Open a native save dialog and write a theme `.json` export.
#[cfg(desktop)]
#[tauri::command]
pub async fn vault_pick_and_write_theme_json(
    app: tauri::AppHandle,
    default_name: String,
    contents: String,
) -> Result<ThemeJsonWriteOutcome, String> {
    require_text_within_limit(&contents, THEME_JSON_MAX_BYTES, "theme export")?;
    let default_name = default_file_name(&default_name, "theme", "json");
    let start_directory = existing_downloads_directory(&app);
    let Some(path) = on_dialog_thread(move || {
        pick_save_path(
            &app,
            "Export theme",
            &default_name,
            "Theme JSON",
            &["json"],
            start_directory,
        )
    })
    .await??
    else {
        return Ok(ThemeJsonWriteOutcome::cancelled());
    };
    require_extension(&path, &["json"], "theme export")?;
    write_text_file_atomically(&path, &contents, FileAccess::Default)?;
    Ok(ThemeJsonWriteOutcome::saved_to_selected_file())
}

/// Open a native save dialog and write the vault's recovery kit as a plain text file. Returns
/// whether the user picked a file.
#[cfg(desktop)]
#[tauri::command]
pub async fn vault_pick_and_write_recovery_kit(
    app: tauri::AppHandle,
    default_name: String,
    contents: String,
) -> Result<bool, String> {
    require_text_within_limit(&contents, RECOVERY_KIT_TEXT_MAX_BYTES, "recovery kit")?;
    let default_name = default_file_name(&default_name, "recovery-kit", "txt");
    let start_directory = existing_downloads_directory(&app);
    let Some(path) = on_dialog_thread(move || {
        pick_save_path(
            &app,
            "Save recovery kit",
            &default_name,
            "Text",
            &["txt"],
            start_directory,
        )
    })
    .await??
    else {
        return Ok(false);
    };
    require_extension(&path, &["txt"], "recovery kit")?;
    write_text_file_atomically(&path, &contents, FileAccess::OwnerOnly)?;
    Ok(true)
}

/// Ask Android's system picker where to save the vault's recovery kit as a plain text file, and
/// write it there. Returns whether the user picked a place.
#[cfg(target_os = "android")]
#[tauri::command]
pub async fn vault_pick_and_write_recovery_kit(
    app: tauri::AppHandle,
    default_name: String,
    contents: String,
) -> Result<bool, String> {
    require_text_within_limit(&contents, RECOVERY_KIT_TEXT_MAX_BYTES, "recovery kit")?;
    let default_name = default_file_name(&default_name, "recovery-kit", "txt");
    let documents = app.mobile_documents().clone();
    tauri::async_runtime::spawn_blocking(move || {
        documents.save_utf8_document(
            &default_name,
            &contents,
            RECOVERY_KIT_TEXT_MAX_BYTES,
            &["txt"],
            "text/plain",
            "recovery kit",
        )
    })
    .await
    .map_err(|error| format!("save recovery kit: {error}"))?
}

#[cfg(target_os = "ios")]
#[tauri::command]
pub async fn vault_pick_and_write_recovery_kit(
    _app: tauri::AppHandle,
    _default_name: String,
    _contents: String,
) -> Result<bool, String> {
    Err("recovery kit export is not available on iOS yet".to_string())
}

#[cfg(target_os = "ios")]
fn finish_mobile_document_access<R: Runtime, T>(
    app: &tauri::AppHandle<R>,
    path: FilePath,
    result: Result<T, String>,
) -> Result<T, String> {
    let cleanup = app
        .fs()
        .stop_accessing_security_scoped_resource(path)
        .map_err(|e| format!("release selected theme document: {e}"));
    match result {
        Err(error) => Err(error),
        Ok(value) => cleanup.map(|()| value),
    }
}

#[cfg(target_os = "ios")]
fn read_mobile_theme_document<R: Runtime>(
    app: &tauri::AppHandle<R>,
    path: FilePath,
) -> Result<String, String> {
    let mut options = OpenOptions::new();
    options.read(true);
    let result = (|| {
        let mut file = app
            .fs()
            .open(path.clone(), options)
            .map_err(|e| format!("failed to open theme import: {e}"))?;
        read_utf8_capped(&mut file, THEME_JSON_MAX_BYTES, "theme import")
    })();
    finish_mobile_document_access(app, path, result)
}

#[cfg(target_os = "ios")]
fn write_mobile_theme_document<R: Runtime>(
    app: &tauri::AppHandle<R>,
    path: FilePath,
    contents: &str,
) -> Result<(), String> {
    require_text_within_limit(contents, THEME_JSON_MAX_BYTES, "theme export")?;
    let mut options = OpenOptions::new();
    options.write(true).truncate(true);
    let result = (|| {
        let mut file = app
            .fs()
            .open(path.clone(), options)
            .map_err(|e| format!("failed to open theme export: {e}"))?;
        file.write_all(contents.as_bytes())
            .map_err(|e| format!("failed to write theme export: {e}"))?;
        file.flush()
            .map_err(|e| format!("failed to flush theme export: {e}"))?;
        Ok(())
    })();
    finish_mobile_document_access(app, path, result)
}

/// Open iOS document storage and read one bounded theme JSON file.
#[cfg(target_os = "ios")]
#[tauri::command]
pub async fn vault_pick_and_read_theme_json(
    app: tauri::AppHandle,
) -> Result<Option<String>, String> {
    let selected = app
        .dialog()
        .file()
        .add_filter("Theme JSON", THEME_JSON_DOCUMENT_FILTERS)
        .blocking_pick_file();
    selected
        .map(|path| read_mobile_theme_document(&app, path))
        .transpose()
}

/// Create a theme JSON document through iOS document storage.
#[cfg(target_os = "ios")]
#[tauri::command]
pub async fn vault_pick_and_write_theme_json(
    app: tauri::AppHandle,
    default_name: String,
    contents: String,
) -> Result<ThemeJsonWriteOutcome, String> {
    require_text_within_limit(&contents, THEME_JSON_MAX_BYTES, "theme export")?;
    let default_name = default_file_name(&default_name, "theme", "json");
    let selected = app
        .dialog()
        .file()
        .set_file_name(default_name)
        .add_filter("Theme JSON", THEME_JSON_DOCUMENT_FILTERS)
        .blocking_save_file();
    let Some(path) = selected else {
        return Ok(ThemeJsonWriteOutcome::cancelled());
    };
    write_mobile_theme_document(&app, path, &contents)?;
    Ok(ThemeJsonWriteOutcome::saved_to_selected_file())
}

/// Ask Android to select and read one bounded UTF-8 theme document.
#[cfg(target_os = "android")]
#[tauri::command]
pub async fn vault_pick_and_read_theme_json(
    app: tauri::AppHandle,
) -> Result<Option<String>, String> {
    app.mobile_documents()
        .pick_utf8_document(THEME_JSON_MAX_BYTES)
}

/// Save a theme JSON export to Android's public Downloads collection.
#[cfg(target_os = "android")]
#[tauri::command]
pub async fn vault_pick_and_write_theme_json(
    app: tauri::AppHandle,
    default_name: String,
    contents: String,
) -> Result<ThemeJsonWriteOutcome, String> {
    require_text_within_limit(&contents, THEME_JSON_MAX_BYTES, "theme export")?;
    let default_name = default_file_name(&default_name, "theme", "json");
    let file_name = app.mobile_documents().save_utf8_download(
        &default_name,
        &contents,
        THEME_JSON_MAX_BYTES,
    )?;
    Ok(ThemeJsonWriteOutcome::saved_to_downloads(file_name))
}

#[cfg(all(test, desktop))]
mod tests {
    use super::*;
    use ganbaru_vault::test_support::unique_path;
    use std::fs;

    #[test]
    fn theme_export_rejects_oversized_text_before_opening_a_document() {
        let contents = "x".repeat((THEME_JSON_MAX_BYTES + 1) as usize);
        let error =
            require_text_within_limit(&contents, THEME_JSON_MAX_BYTES, "theme export").unwrap_err();
        assert!(error.contains("exceeding the limit"));
    }

    #[test]
    fn default_file_name_drops_path_components_and_preserves_json_extension() {
        assert_eq!(
            default_file_name("../../midnight", "theme", "json"),
            "midnight.json"
        );
        assert_eq!(
            default_file_name("midnight.JSON", "theme", "json"),
            "midnight.JSON"
        );
    }

    #[cfg(desktop)]
    #[test]
    fn recovery_kit_text_is_capped_and_saved_as_txt() {
        let within = "A".repeat(RECOVERY_KIT_TEXT_MAX_BYTES as usize);
        assert!(require_text_within_limit(&within, RECOVERY_KIT_TEXT_MAX_BYTES, "kit").is_ok());
        let over = format!("{within}A");
        assert!(require_text_within_limit(&over, RECOVERY_KIT_TEXT_MAX_BYTES, "kit").is_err());
        assert_eq!(
            default_file_name("../Ganbaru recovery kit", "recovery-kit", "txt"),
            "Ganbaru recovery kit.txt"
        );
    }

    #[test]
    fn read_theme_json_rejects_oversized_files() {
        let path = unique_path("oversized.json");
        let file = fs::File::create(&path).expect("create file");
        file.set_len(THEME_JSON_MAX_BYTES + 1)
            .expect("set oversized length");
        let result = read_text_file_capped(&path, THEME_JSON_MAX_BYTES, "theme import");
        let _ = fs::remove_file(&path);
        let err = result.unwrap_err();
        assert!(
            err.contains("exceeding the limit"),
            "unexpected error: {err}"
        );
    }
}
