//! Commands that send a change that waited too long again.

use crate::collaboration::CollaborationError;
use crate::collaboration::scoped::ScopePersonRequest;
use crate::peers::SyncServices;
use tauri::State;

/// Makes again the lapsed people change of this device that names a person of a scope, after
/// checking it against the space as it stands: a change the space already shows sends nothing,
/// and one that no longer fits is refused so the person makes a new one. The change goes
/// through the same checks as when it was first made.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_send_lapsed_again(
    peers: State<'_, SyncServices>,
    request: ScopePersonRequest,
) -> Result<(), CollaborationError> {
    crate::collaboration::scoped::delivery::collaboration_send_lapsed_again(&peers, request).await
}
