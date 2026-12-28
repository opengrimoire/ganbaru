//! Commands that read and change who can use a shared scope.

#[cfg(desktop)]
use ganbaru_peers::Collaboration;
use ganbaru_peers::SyncServices;
use ganbaru_peers::collaboration::CollaborationError;
#[cfg(desktop)]
use ganbaru_peers::collaboration::scoped::AdoptEarlierShareRequest;
#[cfg(desktop)]
use ganbaru_peers::collaboration::scoped::EarlierShareView;
#[cfg(desktop)]
use ganbaru_peers::collaboration::scoped::IssuedInvitationView;
#[cfg(desktop)]
use ganbaru_peers::collaboration::scoped::ScopeAccessRequest;
use ganbaru_peers::collaboration::scoped::ScopeAccessView;
#[cfg(desktop)]
use ganbaru_peers::collaboration::scoped::ScopeInvitationRequest;
#[cfg(desktop)]
use ganbaru_peers::collaboration::scoped::ScopeInviteRequest;
#[cfg(desktop)]
use ganbaru_peers::collaboration::scoped::ScopePersonRequest;
use ganbaru_peers::collaboration::scoped::ScopeRequest;
#[cfg(desktop)]
use ganbaru_peers::collaboration::scoped::ScopeRestrictedRequest;
#[cfg(desktop)]
use ganbaru_peers::collaboration::scoped::ShareOutcomeView;
use tauri::State;

/// How the scope is shared, its members with resolved people, and the invitations issued for
/// it.
#[tauri::command]
pub async fn collaboration_scope_access(
    peers: State<'_, SyncServices>,
    scope: ScopeRequest,
) -> Result<ScopeAccessView, CollaborationError> {
    ganbaru_peers::collaboration::scoped::collaboration_scope_access(&peers, scope).await
}

/// Proposes a new access for a member of the scope. The anchor applies it when it sequences
/// the proposal; the view changes once the log carries it.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_set_access(
    peers: State<'_, SyncServices>,
    request: ScopeAccessRequest,
) -> Result<(), CollaborationError> {
    ganbaru_peers::collaboration::scoped::collaboration_set_access(&peers, request).await
}

/// Proposes removing a person from the scope, or the caller leaving it.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_remove_person(
    peers: State<'_, SyncServices>,
    request: ScopePersonRequest,
) -> Result<(), CollaborationError> {
    ganbaru_peers::collaboration::scoped::collaboration_remove_person(&peers, request).await
}

/// Withdraws a pending invitation issued for the scope: the ledger marks it revoked, so its
/// acceptance is refused, and the removal of the invitee's admission is proposed.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_withdraw_invitation(
    peers: State<'_, SyncServices>,
    request: ScopeInvitationRequest,
) -> Result<(), CollaborationError> {
    ganbaru_peers::collaboration::scoped::collaboration_withdraw_invitation(&peers, request).await
}

/// Shares a scope as a new space anchored by this device. Founding is decided by the shareable
/// scope kinds, so a closed kind is refused before anything of the scope is written; only sync
/// may be on by then. A scope whose root lives in a shared space becomes a child space of it when the
/// [`ChildSpaces`] switch is open, as the released one is. Sharing a project brings in the
/// shares made earlier inside it and returns what it did to each and how many Chat agents it took
/// off the project because the space cannot resolve them. Without a person mailbox nobody could be
/// invited, so the share is refused before anything is founded.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_share(
    peers: State<'_, SyncServices>,
    scope: ScopeRequest,
) -> Result<ShareOutcomeView, CollaborationError> {
    ganbaru_peers::collaboration::scoped::collaboration_share(&peers, scope).await
}

/// Asks again for one earlier share inside a shared project to follow it, after its join was
/// refused or never answered. Only the project's
/// owner asks, and a share that has joined or cannot join is answered with its effect as the
/// space logs say, without asking anything.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_adopt_earlier_share(
    peers: State<'_, SyncServices>,
    request: AdoptEarlierShareRequest,
) -> Result<EarlierShareView, CollaborationError> {
    ganbaru_peers::collaboration::scoped::collaboration_adopt_earlier_share(&peers, request).await
}

/// Makes a scope inside a shared space restricted, so only the people its own list names reach
/// it, or back to following the parent's members. A scope that is not yet a child space would
/// be founded as one with the requested membership, which no build does yet: see
/// [`ChildSpaces`]. Returns the scope access afterwards.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_set_restricted(
    peers: State<'_, SyncServices>,
    request: ScopeRestrictedRequest,
) -> Result<ScopeAccessView, CollaborationError> {
    ganbaru_peers::collaboration::scoped::collaboration_set_restricted(&peers, request).await
}

/// Issues an invitation for the scope, sends it to the invitee's mailbox when their card names
/// one, and returns it either way. Only the desktop that polls the person mailbox and anchors
/// the space issues, since only it answers the acceptance.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_issue_invitation(
    peers: State<'_, Collaboration>,
    request: ScopeInviteRequest,
) -> Result<IssuedInvitationView, CollaborationError> {
    ganbaru_peers::collaboration::scoped::collaboration_issue_invitation(&peers, request).await
}

/// Stops sharing the scope: the codes and pending invitations this device issued for it are
/// withdrawn, then the owner asks the anchoring device's sync pass to remove everyone the space
/// admitted. The space stays open to its owner, so inviting somebody shares it again.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_stop_sharing(
    peers: State<'_, Collaboration>,
    scope: ScopeRequest,
) -> Result<(), CollaborationError> {
    ganbaru_peers::collaboration::scoped::collaboration_stop_sharing(&peers, scope).await
}
