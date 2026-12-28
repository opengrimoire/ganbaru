//! Commands that create, approve, and redeem invitation codes.

use crate::collaboration::CollaborationError;
use crate::collaboration::codes::CodeAnswerRequest;
use crate::collaboration::codes::CodeInvitationView;
use crate::collaboration::codes::CreateCodeRequest;
use crate::collaboration::codes::IssuedCodeView;
use crate::collaboration::codes::PendingApprovalView;
use crate::collaboration::codes::RedeemCodeRequest;
use crate::collaboration::codes::RedeemedCodeView;
use crate::collaboration::codes::RevokeCodeRequest;
use crate::collaboration::codes::ScopeCodeView;
use crate::collaboration::codes::ScopeCodesRequest;
use crate::collaboration::codes::SetCodeAccessRequest;
use crate::collaboration::codes::SetCodeExpiryRequest;
use crate::peers::Collaboration;
use crate::peers::SyncServices;
use tauri::State;

/// Issues an invitation code for the scope. Only the desktop that polls the person mailbox and
/// anchors the space issues, since only it takes the redemption and issues the invitation.
#[tauri::command]
pub async fn collaboration_create_code(
    peers: State<'_, SyncServices>,
    request: CreateCodeRequest,
) -> Result<IssuedCodeView, CollaborationError> {
    crate::collaboration::codes::collaboration_create_code(&peers, request).await
}

/// The outstanding codes this device issued for a scope, oldest first.
#[tauri::command]
pub async fn collaboration_scope_codes(
    peers: State<'_, SyncServices>,
    request: ScopeCodesRequest,
) -> Result<Vec<ScopeCodeView>, CollaborationError> {
    crate::collaboration::codes::collaboration_scope_codes(&peers, request).await
}

/// Revokes an outstanding code this device issued, so it can no longer be redeemed or
/// approved.
#[tauri::command]
pub async fn collaboration_revoke_code(
    peers: State<'_, Collaboration>,
    request: RevokeCodeRequest,
) -> Result<(), CollaborationError> {
    crate::collaboration::codes::collaboration_revoke_code(&peers, request).await
}

/// Changes the access an outstanding code this device issued offers, and its expiry when the
/// request names one, keeping the code.
#[tauri::command]
pub async fn collaboration_set_code_access(
    peers: State<'_, SyncServices>,
    request: SetCodeAccessRequest,
) -> Result<(), CollaborationError> {
    crate::collaboration::codes::collaboration_set_code_access(&peers, request).await
}

/// Changes when an unused code this device issued stops working, keeping the code.
#[tauri::command]
pub async fn collaboration_set_code_expiry(
    peers: State<'_, SyncServices>,
    request: SetCodeExpiryRequest,
) -> Result<(), CollaborationError> {
    crate::collaboration::codes::collaboration_set_code_expiry(&peers, request).await
}

/// Redeems a pasted invitation code and sends the redemption to its inviter's mailbox.
#[tauri::command]
pub async fn collaboration_redeem_code(
    peers: State<'_, Collaboration>,
    request: RedeemCodeRequest,
) -> Result<RedeemedCodeView, CollaborationError> {
    crate::collaboration::codes::collaboration_redeem_code(&peers, request).await
}

/// Redemptions of codes this device issued that wait for a decision.
#[tauri::command]
pub async fn collaboration_pending_approvals(
    peers: State<'_, SyncServices>,
) -> Result<Vec<PendingApprovalView>, CollaborationError> {
    crate::collaboration::codes::collaboration_pending_approvals(&peers).await
}

/// Approves or declines a redemption. An approval issues the invitation to the redeemer, or
/// takes the one an earlier approval issued, and sends it to their mailbox; a declined or
/// dismissed redemption returns nothing.
#[tauri::command]
pub async fn collaboration_approve(
    peers: State<'_, Collaboration>,
    request: CodeAnswerRequest,
) -> Result<Option<CodeInvitationView>, CollaborationError> {
    crate::collaboration::codes::collaboration_approve(&peers, request).await
}
