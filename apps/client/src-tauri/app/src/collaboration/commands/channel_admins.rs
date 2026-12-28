//! Commands that change the admins of a private channel and leave it.

use ganbaru_peers::PeersStore;
use ganbaru_peers::SyncServices;
use ganbaru_peers::collaboration::CollaborationError;
use ganbaru_peers::collaboration::channel_admins::ChannelAdminRequest;
use ganbaru_peers::collaboration::channel_admins::ChannelLeaveRequest;
use ganbaru_peers::collaboration::channel_admins::LeaveBlockersRequest;
use ganbaru_peers::collaboration::channel_admins::SoleAdminChannelView;
use tauri::State;

/// Makes a person of a private channel an admin, or takes admin away from them.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_set_channel_admin(
    peers: State<'_, SyncServices>,
    request: ChannelAdminRequest,
) -> Result<(), CollaborationError> {
    ganbaru_peers::collaboration::channel_admins::collaboration_set_channel_admin(&peers, request)
        .await
}

/// Leaves a private channel. The last admin names the next one, whose admin grant lands before
/// the caller leaves; the owner steps down, and the sync pass proposes their removal once the
/// successor's desktop took the anchor.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_leave_private_channel(
    peers: State<'_, SyncServices>,
    request: ChannelLeaveRequest,
) -> Result<(), CollaborationError> {
    ganbaru_peers::collaboration::channel_admins::collaboration_leave_private_channel(
        &peers, request,
    )
    .await
}

/// The private channels of the space joined through invitation `id` that the caller is the
/// last admin of, each with the people who could succeed them.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_leave_blockers(
    peers: State<'_, PeersStore>,
    request: LeaveBlockersRequest,
) -> Result<Vec<SoleAdminChannelView>, CollaborationError> {
    ganbaru_peers::collaboration::channel_admins::collaboration_leave_blockers(&peers, request)
        .await
}
