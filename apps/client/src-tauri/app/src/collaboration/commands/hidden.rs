//! Commands that hide received invitations.

use crate::collaboration::CollaborationError;
use crate::peers::PeersStore;
use tauri::State;

/// Clears the finished invitations `ids` from the inbox on this device. At most the inbox's
/// bound of ids is taken, and each must be a well-formed invitation id.
#[tauri::command]
pub async fn collaboration_hide_invitations(
    peers: State<'_, PeersStore>,
    ids: Vec<String>,
) -> Result<(), CollaborationError> {
    crate::collaboration::hidden::collaboration_hide_invitations(&peers, ids).await
}
