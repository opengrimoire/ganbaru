//! The restore record path and the watcher of the shortcuts that an open overlay disables.

#[cfg(target_os = "linux")]
use super::shortcut_watcher::ShortcutWatcher;
#[cfg(target_os = "linux")]
use ganbaru_focus_services::overlay::shortcuts::{self, SHORTCUT_RESTORE_FILE, StopWatcher};
#[cfg(target_os = "linux")]
use tauri::Manager;

#[cfg(target_os = "linux")]
fn shortcut_restore_path(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    let mut path = app.path().app_config_dir().map_err(|e| e.to_string())?;
    path.push(SHORTCUT_RESTORE_FILE);
    Ok(path)
}

/// Records and disables the shortcuts that would leave the overlay, under a watcher that restores
/// them if the app ends first.
#[cfg(target_os = "linux")]
pub(super) fn disable_overlay_shortcuts(
    app: &tauri::AppHandle,
) -> Result<shortcuts::ShortcutRestoreCleanup, String> {
    shortcuts::disable_overlay_shortcuts(shortcut_restore_path(app)?, |record| {
        let watcher = ShortcutWatcher::start(record)?;
        Ok(Box::new(move || watcher.stop()) as StopWatcher)
    })
}

#[cfg(target_os = "linux")]
pub fn restore_stale_shortcuts(app: &tauri::AppHandle) -> Result<(), String> {
    shortcuts::restore_recorded_shortcuts(&shortcut_restore_path(app)?)
}

#[cfg(not(target_os = "linux"))]
pub fn restore_stale_shortcuts(_app: &tauri::AppHandle) -> Result<(), String> {
    Ok(())
}
