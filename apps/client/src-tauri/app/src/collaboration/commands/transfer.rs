//! Commands that offer and answer a change of ownership.

use ganbaru_peers::Collaboration;
use ganbaru_peers::PeersStore;
use ganbaru_peers::collaboration::CollaborationError;
use ganbaru_peers::collaboration::transfer::AnswerTransferRequest;
use ganbaru_peers::collaboration::transfer::OfferTransferRequest;
use ganbaru_peers::collaboration::transfer::TransferOfferView;
use ganbaru_peers::collaboration::transfer::WithdrawTransferRequest;
use tauri::State;

/// Offers ownership of the scope to one active member and sends the offer to their mailbox.
#[tauri::command]
pub async fn collaboration_transfer_ownership(
    peers: State<'_, PeersStore>,
    request: OfferTransferRequest,
) -> Result<(), CollaborationError> {
    ganbaru_peers::collaboration::transfer::collaboration_transfer_ownership(&peers, request).await
}

/// The ownership offers this device sent or holds.
#[tauri::command]
pub async fn collaboration_transfer_offers(
    peers: State<'_, PeersStore>,
) -> Result<Vec<TransferOfferView>, CollaborationError> {
    ganbaru_peers::collaboration::transfer::collaboration_transfer_offers(&peers).await
}

/// Accepts or declines a received offer and sends the answer to the owner. An acceptance names
/// this desktop and its admin key as the ones that take the space.
#[tauri::command]
pub async fn collaboration_answer_transfer(
    peers: State<'_, Collaboration>,
    request: AnswerTransferRequest,
) -> Result<(), CollaborationError> {
    ganbaru_peers::collaboration::transfer::collaboration_answer_transfer(&peers, request).await
}

/// Withdraws an open ownership offer this device sent.
#[tauri::command]
pub async fn collaboration_withdraw_transfer(
    peers: State<'_, PeersStore>,
    request: WithdrawTransferRequest,
) -> Result<(), CollaborationError> {
    ganbaru_peers::collaboration::transfer::collaboration_withdraw_transfer(&peers, request).await
}
