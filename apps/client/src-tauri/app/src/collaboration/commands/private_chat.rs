//! Commands that create and settle private channels and conversations.

#[cfg(desktop)]
use ganbaru_peers::Collaboration;
use ganbaru_peers::SyncServices;
use ganbaru_peers::collaboration::CollaborationError;
#[cfg(desktop)]
use ganbaru_peers::collaboration::private_chat::DirectConversationRequest;
#[cfg(desktop)]
use ganbaru_peers::collaboration::private_chat::PrivateChannelCreated;
#[cfg(desktop)]
use ganbaru_peers::collaboration::private_chat::PrivateChannelRequest;
#[cfg(desktop)]
use ganbaru_peers::collaboration::private_chat::PrivateConversationRequest;
use ganbaru_peers::collaboration::private_chat::PrivateConversationsRequest;
use ganbaru_peers::collaboration::private_chat::PrivateConversationsView;
#[cfg(desktop)]
use ganbaru_peers::collaboration::private_chat::PrivateSettled;
#[cfg(desktop)]
use ganbaru_peers::collaboration::private_chat::convert::{
    ChannelOpenRequest, ChannelOpened, ChannelPrivacyRequest,
};
use tauri::State;

/// The private conversations of a project, with whether this device can start one.
#[tauri::command]
pub async fn collaboration_private_conversations(
    peers: State<'_, SyncServices>,
    request: PrivateConversationsRequest,
) -> Result<PrivateConversationsView, CollaborationError> {
    ganbaru_peers::collaboration::private_chat::collaboration_private_conversations(&peers, request)
        .await
}

/// Creates a private channel in a shared project and admits the people it lists.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_create_private_channel(
    peers: State<'_, Collaboration>,
    request: PrivateChannelRequest,
) -> Result<PrivateChannelCreated, CollaborationError> {
    ganbaru_peers::collaboration::private_chat::collaboration_create_private_channel(
        &peers, request,
    )
    .await
}

/// Makes an open channel of a shared project private to the people the request keeps.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_make_channel_private(
    peers: State<'_, Collaboration>,
    request: ChannelPrivacyRequest,
) -> Result<PrivateSettled, CollaborationError> {
    ganbaru_peers::collaboration::private_chat::convert::collaboration_make_channel_private(
        &peers, request,
    )
    .await
}

/// Opens a private channel to everyone in its project, for an admin of the channel.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_make_channel_open(
    peers: State<'_, Collaboration>,
    request: ChannelOpenRequest,
) -> Result<ChannelOpened, CollaborationError> {
    ganbaru_peers::collaboration::private_chat::convert::collaboration_make_channel_open(
        &peers, request,
    )
    .await
}

/// Opens the direct conversation of a shared project with one person, creating it when none
/// exists. Either person may have created it, and any member of the project creates one.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_open_direct_conversation(
    peers: State<'_, Collaboration>,
    request: DirectConversationRequest,
) -> Result<PrivateSettled, CollaborationError> {
    ganbaru_peers::collaboration::private_chat::collaboration_open_direct_conversation(
        &peers, request,
    )
    .await
}

/// Finishes setting up a private conversation this person created: founds it when it is still
/// held and retries every admission that waits.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_finish_private_conversation(
    peers: State<'_, Collaboration>,
    request: PrivateConversationRequest,
) -> Result<PrivateSettled, CollaborationError> {
    ganbaru_peers::collaboration::private_chat::collaboration_finish_private_conversation(
        &peers, request,
    )
    .await
}

/// Discards a private conversation this person created whose founding never went through:
/// its rows are deleted and the hold released before anything of it sealed.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_discard_private_conversation(
    peers: State<'_, SyncServices>,
    request: PrivateConversationRequest,
) -> Result<(), CollaborationError> {
    ganbaru_peers::collaboration::private_chat::collaboration_discard_private_conversation(
        &peers, request,
    )
    .await
}
