//! Commands that send a change that waited too long again.

use ganbaru_peers::SyncServices;
use ganbaru_peers::collaboration::CollaborationError;
use ganbaru_peers::collaboration::scoped::ScopePersonRequest;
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
    ganbaru_peers::collaboration::scoped::delivery::collaboration_send_lapsed_again(&peers, request)
        .await
}
