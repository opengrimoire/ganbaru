//! Commands that claim the notices of new invitations.

use crate::collaboration::CollaborationError;
use crate::collaboration::notices::InvitationNoticeView;
use crate::peers::PeersStore;
use tauri::State;

/// The received invitations this device has not announced yet, recorded as announced. The
/// interface shows one system notification per returned notice with
/// `show_collaboration_notification`; an empty list means nothing to announce now, including
/// while notifications are off or a Focus phase runs on this device.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_claim_invitation_notices(
    peers: State<'_, PeersStore>,
) -> Result<Vec<InvitationNoticeView>, CollaborationError> {
    crate::collaboration::notices::collaboration_claim_invitation_notices(&peers).await
}
