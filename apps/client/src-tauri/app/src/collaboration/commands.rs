//! Commands for the person mailbox and for received invitations, with those of every sharing
//! domain below. Android registers the reads and the record-only answers.

pub(crate) mod agent_grants;
#[cfg(desktop)]
pub(crate) mod channel_admins;
#[cfg(desktop)]
pub(crate) mod codes;
#[cfg(desktop)]
pub(crate) mod delivery;
pub(crate) mod hidden;
#[cfg(mobile)]
pub(crate) mod mobile;
#[cfg(desktop)]
pub(crate) mod notices;
pub(crate) mod private_chat;
pub(crate) mod scoped;
pub(crate) mod shared;
pub(crate) mod starts;
#[cfg(desktop)]
pub(crate) mod transfer;
#[cfg(desktop)]
pub(crate) mod waiting;

#[cfg(desktop)]
use ganbaru_peers::Collaboration;
use ganbaru_peers::PeersStore;
use ganbaru_peers::SyncServices;
use ganbaru_peers::collaboration::CollaborationError;
use ganbaru_peers::collaboration::invitations::InvitationRequest;
use ganbaru_peers::collaboration::invitations::InvitationView;
#[cfg(desktop)]
use ganbaru_peers::collaboration::invitations::LeaveRequest;
use ganbaru_peers::collaboration::invitations::PersonMailboxView;
use tauri::State;

/// Creates the person mailbox on the relay a setup code names and stores it as the one this
/// device polls and publishes in its card. The setup code must be its own: the code a sync
/// server was added with is spent by claiming the vault's space.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_create_mailbox(
    peers: State<'_, Collaboration>,
    code: String,
) -> Result<(), CollaborationError> {
    ganbaru_peers::collaboration::collaboration_create_mailbox(&peers, code).await
}

/// Creates the person mailbox on the relay the active vault syncs through, on the authority of
/// this desktop's admin key of the vault, so no second setup code is needed. A mailbox already
/// on that relay is kept and takes the address the relay is reached at now. Refused with
/// `no_vault_relay` when the vault names no relay a card can carry, with `not_permitted` on a
/// desktop that is not a live admin of the vault, and with `mailbox_exists` when the mailbox is
/// on another relay.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_create_mailbox_on_vault_relay(
    peers: State<'_, Collaboration>,
) -> Result<(), CollaborationError> {
    ganbaru_peers::collaboration::collaboration_create_mailbox_on_vault_relay(&peers).await
}

/// The relay address of the active vault's relay when this desktop can create the person
/// mailbox there without a setup code, `None` otherwise. Reads only local state.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_vault_relay(
    peers: State<'_, SyncServices>,
) -> Result<Option<PersonMailboxView>, CollaborationError> {
    ganbaru_peers::collaboration::collaboration_vault_relay(&peers).await
}

/// The mailbox this device polls, or `None` when it created none.
#[tauri::command]
pub async fn collaboration_mailbox(
    peers: State<'_, PeersStore>,
) -> Result<Option<PersonMailboxView>, CollaborationError> {
    ganbaru_peers::collaboration::invitations::collaboration_mailbox(&peers).await
}

/// Received invitations with the join each accepted one started.
#[tauri::command]
pub async fn collaboration_invitations(
    peers: State<'_, SyncServices>,
) -> Result<Vec<InvitationView>, CollaborationError> {
    ganbaru_peers::collaboration::invitations::collaboration_invitations(&peers).await
}

/// Accepts a pending invitation as this device: signs the acceptance with a certificate for
/// this device, records the join, and keeps the acceptance so the mailbox pass sends it to
/// the inviter and resends it until a grant answers or the join ends.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_accept(
    peers: State<'_, Collaboration>,
    request: InvitationRequest,
) -> Result<Vec<InvitationView>, CollaborationError> {
    ganbaru_peers::collaboration::invitations::collaboration_accept(&peers, request).await
}

/// Declines a pending invitation. Nothing is sent; the inviter sees it lapse.
#[tauri::command]
pub async fn collaboration_decline(
    peers: State<'_, SyncServices>,
    request: InvitationRequest,
) -> Result<Vec<InvitationView>, CollaborationError> {
    ganbaru_peers::collaboration::invitations::collaboration_decline(&peers, request).await
}

/// Leaves the space this device joined through invitation `id`. Each private channel in it the
/// person is the last admin of first gets the admin `successors` names for it, and the leave is
/// refused with [`CollaborationError::LastChannelAdmin`] when one has none. The sync service
/// removes the person's own grant and purges the space on its next pass.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_leave(
    peers: State<'_, SyncServices>,
    request: LeaveRequest,
) -> Result<Vec<InvitationView>, CollaborationError> {
    ganbaru_peers::collaboration::invitations::collaboration_leave(&peers, request).await
}
