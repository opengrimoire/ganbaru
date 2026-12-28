//! Commands that read what other people share and what reached them.

use crate::collaboration::CollaborationError;
use crate::collaboration::shared::DeliveredScopeView;
use crate::collaboration::shared::SharedScopeView;
use crate::peers::PeersStore;
use tauri::State;

/// The shared roots this vault holds, for the shared badges, "Shared with me", and the
/// capability guard. Without a person identity no root can be shared, so the list is empty.
#[tauri::command]
pub async fn collaboration_shared_scopes(
    peers: State<'_, PeersStore>,
) -> Result<Vec<SharedScopeView>, CollaborationError> {
    crate::collaboration::shared::collaboration_shared_scopes(&peers).await
}

/// The shared roots that stop reaching people elsewhere when the vault's server stops delivering.
#[tauri::command]
pub async fn collaboration_delivered_scopes(
    peers: State<'_, PeersStore>,
) -> Result<Vec<DeliveredScopeView>, CollaborationError> {
    crate::collaboration::shared::collaboration_delivered_scopes(&peers).await
}
