//! Commands that read and forget the redeemed codes that wait for approval.

use ganbaru_peers::PeersStore;
use ganbaru_peers::collaboration::CollaborationError;
use ganbaru_peers::collaboration::waiting::WaitingCodeView;
use tauri::State;

/// The codes this device redeemed that still wait for approval.
#[tauri::command]
pub async fn collaboration_waiting_codes(
    peers: State<'_, PeersStore>,
) -> Result<Vec<WaitingCodeView>, CollaborationError> {
    ganbaru_peers::collaboration::waiting::collaboration_waiting_codes(&peers).await
}

/// Stops listing the codes redeemed from `inviter_key` as waiting.
#[tauri::command]
pub async fn collaboration_forget_waiting_code(
    peers: State<'_, PeersStore>,
    inviter_key: String,
) -> Result<(), CollaborationError> {
    ganbaru_peers::collaboration::waiting::collaboration_forget_waiting_code(&peers, inviter_key)
        .await
}
