//! Commands that turn the server beside a desktop on and off.

use ganbaru_peers::SyncServices;
use ganbaru_peers::sync::companion::SyncCompanionError;
use ganbaru_peers::sync::companion::SyncCompanionOn;
use ganbaru_peers::sync::companion::SyncCompanionStep;
use tauri::State;

/// The host of the full copy when this desktop can turn delivery on there, `None` otherwise.
/// Reads only local state.
#[tauri::command]
pub async fn sync_companion_available(
    peers: State<'_, SyncServices>,
) -> Result<Option<String>, SyncCompanionError> {
    ganbaru_peers::sync::companion::sync_companion_available(&peers).await
}

/// On a live admin desktop, makes the full copy deliver to other people at `address`. The server
/// starts its companion on trial, this device checks the address, and only then the log names it,
/// so a failure leaves nothing on. Repeat the call after `WaitingForAnchor` or a failure.
#[tauri::command]
pub async fn sync_turn_on_companion(
    peers: State<'_, SyncServices>,
    address: String,
) -> Result<SyncCompanionOn, SyncCompanionError> {
    ganbaru_peers::sync::companion::sync_turn_on_companion(&peers, address).await
}

/// On a live admin desktop, stops the delivery to other people. The server keeps what it holds
/// for them, so turning it on again resumes every share.
#[tauri::command]
pub async fn sync_turn_off_companion(
    peers: State<'_, SyncServices>,
) -> Result<SyncCompanionStep, SyncCompanionError> {
    ganbaru_peers::sync::companion::sync_turn_off_companion(&peers).await
}
