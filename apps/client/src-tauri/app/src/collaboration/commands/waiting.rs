//! Commands that read and forget the redeemed codes that wait for approval.

use crate::collaboration::CollaborationError;
use crate::collaboration::waiting::WaitingCodeView;
use crate::peers::PeersStore;
use tauri::State;

/// The codes this device redeemed that still wait for approval.
#[tauri::command]
pub async fn collaboration_waiting_codes(
    peers: State<'_, PeersStore>,
) -> Result<Vec<WaitingCodeView>, CollaborationError> {
    crate::collaboration::waiting::collaboration_waiting_codes(&peers).await
}

/// Stops listing the codes redeemed from `inviter_key` as waiting.
#[tauri::command]
pub async fn collaboration_forget_waiting_code(
    peers: State<'_, PeersStore>,
    inviter_key: String,
) -> Result<(), CollaborationError> {
    crate::collaboration::waiting::collaboration_forget_waiting_code(&peers, inviter_key).await
}
