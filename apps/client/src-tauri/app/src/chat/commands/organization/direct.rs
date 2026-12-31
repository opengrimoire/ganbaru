//! Commands over [`ganbaru_chat_services::organization::direct`].

use ganbaru_chat::coordination::contracts::ChatScheduledMessageRead;
use ganbaru_chat_contracts::models::{ChatConversationId, ChatMessageRead, ChatResult};
use ganbaru_chat_services::context::ChatStore;
use ganbaru_chat_services::organization::direct as service;
use ganbaru_chat_services::organization::direct::{
    ChatDirectConversationPageRead, PostDirectMessageCommand, ScheduleDirectMessageCommand,
};
use tauri::State;

#[tauri::command]
pub async fn chat_read_direct_conversation_page(
    store: State<'_, ChatStore>,
    db_url: String,
    conversation_id: ChatConversationId,
    cursor: Option<String>,
    limit: Option<u32>,
) -> ChatResult<ChatDirectConversationPageRead> {
    service::chat_read_direct_conversation_page(&store, db_url, conversation_id, cursor, limit)
        .await
}

#[tauri::command]
pub async fn chat_post_direct_message(
    store: State<'_, ChatStore>,
    db_url: String,
    request: PostDirectMessageCommand,
) -> ChatResult<ChatMessageRead> {
    service::chat_post_direct_message(&store, db_url, request).await
}

#[tauri::command]
pub async fn chat_schedule_direct_message(
    store: State<'_, ChatStore>,
    db_url: String,
    request: ScheduleDirectMessageCommand,
) -> ChatResult<ChatScheduledMessageRead> {
    service::chat_schedule_direct_message(&store, db_url, request).await
}

#[tauri::command]
pub async fn chat_list_scheduled_direct_messages(
    store: State<'_, ChatStore>,
    db_url: String,
    conversation_id: ChatConversationId,
) -> ChatResult<Vec<ChatScheduledMessageRead>> {
    service::chat_list_scheduled_direct_messages(&store, db_url, conversation_id).await
}

#[tauri::command]
pub async fn chat_set_direct_conversation_read(
    store: State<'_, ChatStore>,
    db_url: String,
    conversation_id: ChatConversationId,
) -> ChatResult<()> {
    service::chat_set_direct_conversation_read(&store, db_url, conversation_id).await
}
