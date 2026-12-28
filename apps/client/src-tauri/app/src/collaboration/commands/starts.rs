//! Commands that record and settle the starts of private conversations.

use crate::collaboration::CollaborationError;
use crate::collaboration::private_chat::DirectConversationRequest;
use crate::collaboration::private_chat::PrivateChannelRequest;
use crate::collaboration::private_chat::starts::PrivateStartRef;
use crate::collaboration::private_chat::starts::StartAnswer;
use crate::peers::Collaboration;
use tauri::State;

/// Asks one of the person's desktops to open the direct conversation of a shared project with
/// one person. A direct conversation that already reached this device opens instead.
#[tauri::command]
pub async fn collaboration_start_direct_conversation(
    peers: State<'_, Collaboration>,
    request: DirectConversationRequest,
) -> Result<StartAnswer, CollaborationError> {
    crate::collaboration::private_chat::starts::collaboration_start_direct_conversation(
        &peers, request,
    )
    .await
}

/// Asks one of the person's desktops to create a private channel with its first members.
#[tauri::command]
pub async fn collaboration_start_private_channel(
    peers: State<'_, Collaboration>,
    request: PrivateChannelRequest,
) -> Result<StartAnswer, CollaborationError> {
    crate::collaboration::private_chat::starts::collaboration_start_private_channel(&peers, request)
        .await
}

/// Records a new start for the request of a failed one and discards the failed one. A founded
/// start whose conversation has not arrived stays as it is while sync runs again.
#[tauri::command]
pub async fn collaboration_retry_private_start(
    peers: State<'_, Collaboration>,
    request: PrivateStartRef,
) -> Result<StartAnswer, CollaborationError> {
    crate::collaboration::private_chat::starts::collaboration_retry_private_start(&peers, request)
        .await
}

/// Discards a start that is waiting or failed, or dismisses a founded one whose conversation has
/// not arrived, which keeps the conversation.
#[tauri::command]
pub async fn collaboration_discard_private_start(
    peers: State<'_, Collaboration>,
    request: PrivateStartRef,
) -> Result<(), CollaborationError> {
    crate::collaboration::private_chat::starts::collaboration_discard_private_start(&peers, request)
        .await
}
