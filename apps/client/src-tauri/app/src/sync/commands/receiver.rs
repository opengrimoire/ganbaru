//! Commands that receive the vault copy of an enrolled device and choose where it goes.

use ganbaru_peers::SyncServices;
use ganbaru_peers::sync::lan::receiver::ReceiveOutcome;
use ganbaru_peers::sync::lan::receiver::SyncDeviceStatus;
use tauri::State;

/// Reports whether this device is enrolled, which device coordinates the enrollment, and whether a
/// snapshot bootstrap is required or running.
#[tauri::command]
pub(crate) fn sync_device_status(
    peers: State<'_, SyncServices>,
) -> Result<SyncDeviceStatus, String> {
    ganbaru_peers::sync::lan::receiver::sync_device_status(&peers)
}

/// Opens the folder picker for the first enrollment on a computer and keeps the chosen folder for
/// the next bootstrap. Returns the chosen folder, or `None` when the picker was closed, which
/// keeps the earlier choice. A folder that holds files, or that lies inside or holds another
/// vault, is refused.
#[cfg(desktop)]
#[tauri::command]
pub(crate) async fn sync_pick_join_folder(
    app: tauri::AppHandle,
    peers: State<'_, SyncServices>,
) -> Result<Option<String>, String> {
    let start = crate::vault::default_vault_path(&app)
        .ok()
        .and_then(|path| path.parent().map(std::path::Path::to_path_buf))
        .filter(|path| path.is_dir());
    let Some(folder) = crate::vault::pick_folder(&app, "Choose a folder", start).await? else {
        return Ok(None);
    };
    ganbaru_peers::sync::lan::receiver::choose_join_folder(&peers, folder).map(Some)
}

/// Forgets the chosen folder, so the next first enrollment uses the default location.
#[cfg(desktop)]
#[tauri::command]
pub(crate) fn sync_reset_join_folder(peers: State<'_, SyncServices>) -> Result<(), String> {
    ganbaru_peers::sync::lan::receiver::sync_reset_join_folder(&peers)
}

/// Copies the synced vault to this device: the first copy after enrolling, or a fresh copy that
/// replaces the vault in use.
#[tauri::command]
pub(crate) async fn sync_request_snapshot(
    peers: State<'_, SyncServices>,
) -> Result<ReceiveOutcome, String> {
    ganbaru_peers::sync::lan::receiver::sync_request_snapshot(&peers).await
}

#[tauri::command]
pub(crate) fn sync_cancel_join(peers: State<'_, SyncServices>) -> Result<(), String> {
    ganbaru_peers::sync::lan::receiver::sync_cancel_join(&peers)
}
