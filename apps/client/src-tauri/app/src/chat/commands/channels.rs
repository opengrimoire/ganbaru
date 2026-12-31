//! Commands over [`ganbaru_chat_services::channels`].

use ganbaru_chat_contracts::models::{ChatChannelId, ChatChannelRead, ChatResult};
use ganbaru_chat_services::channels as service;
use ganbaru_chat_services::channels::{
    ChatReferenceItems, CreateChatChannelCommand, UpdateChatChannelDetailsCommand,
};
use ganbaru_chat_services::context::ChatStore;
use tauri::State;

#[tauri::command]
pub async fn chat_list_channels(
    store: State<'_, ChatStore>,
    db_url: String,
    project_id: String,
    archived: bool,
) -> ChatResult<Vec<ChatChannelRead>> {
    service::chat_list_channels(&store, db_url, project_id, archived).await
}

#[tauri::command]
pub async fn chat_list_navigation_channels(
    store: State<'_, ChatStore>,
    db_url: String,
) -> ChatResult<Vec<ChatChannelRead>> {
    service::chat_list_navigation_channels(&store, db_url).await
}

#[tauri::command]
pub async fn chat_search_reference_items(
    store: State<'_, ChatStore>,
    db_url: String,
    project_id: String,
    query: String,
) -> ChatResult<ChatReferenceItems> {
    service::chat_search_reference_items(&store, db_url, project_id, query).await
}

#[tauri::command]
pub async fn chat_read_channel(
    store: State<'_, ChatStore>,
    db_url: String,
    channel_id: ChatChannelId,
) -> ChatResult<ChatChannelRead> {
    service::chat_read_channel(&store, db_url, channel_id).await
}

#[tauri::command]
pub async fn chat_read_local_participant_id(
    store: State<'_, ChatStore>,
    db_url: String,
) -> ChatResult<String> {
    service::chat_read_local_participant_id(&store, db_url).await
}

#[tauri::command]
pub async fn chat_create_channel(
    store: State<'_, ChatStore>,
    db_url: String,
    request: CreateChatChannelCommand,
) -> ChatResult<ChatChannelRead> {
    service::chat_create_channel(&store, db_url, request).await
}

#[tauri::command]
pub async fn chat_update_channel_details(
    store: State<'_, ChatStore>,
    db_url: String,
    request: UpdateChatChannelDetailsCommand,
) -> ChatResult<ChatChannelRead> {
    service::chat_update_channel_details(&store, db_url, request).await
}

#[tauri::command]
pub async fn chat_archive_channel(
    store: State<'_, ChatStore>,
    db_url: String,
    channel_id: ChatChannelId,
    expected_revision: u64,
) -> ChatResult<ChatChannelRead> {
    service::chat_archive_channel(&store, db_url, channel_id, expected_revision).await
}

#[tauri::command]
pub async fn chat_restore_channel(
    store: State<'_, ChatStore>,
    db_url: String,
    channel_id: ChatChannelId,
    expected_revision: u64,
) -> ChatResult<ChatChannelRead> {
    service::chat_restore_channel(&store, db_url, channel_id, expected_revision).await
}

#[tauri::command]
pub async fn chat_delete_channel(
    store: State<'_, ChatStore>,
    db_url: String,
    channel_id: ChatChannelId,
    expected_revision: u64,
) -> ChatResult<()> {
    service::chat_delete_channel(&store, db_url, channel_id, expected_revision).await
}

#[tauri::command]
pub async fn chat_set_channel_read(
    store: State<'_, ChatStore>,
    db_url: String,
    channel_id: ChatChannelId,
    read: bool,
) -> ChatResult<ChatChannelRead> {
    service::chat_set_channel_read(&store, db_url, channel_id, read).await
}
