//! Commands over [`ganbaru_chat_services::organization::message_edits`].

use ganbaru_chat::coordination::contracts::EditChatMessageCommand;
use ganbaru_chat_contracts::models::{ChatConversationItemId, ChatMessageRead, ChatResult};
use ganbaru_chat_services::context::ChatStore;
use ganbaru_chat_services::organization::message_edits as service;
use tauri::State;

#[tauri::command]
pub async fn chat_edit_message(
    store: State<'_, ChatStore>,
    db_url: String,
    request: EditChatMessageCommand,
) -> ChatResult<ChatMessageRead> {
    service::chat_edit_message(&store, db_url, request).await
}

#[tauri::command]
pub async fn chat_delete_message(
    store: State<'_, ChatStore>,
    db_url: String,
    item_id: ChatConversationItemId,
) -> ChatResult<ChatMessageRead> {
    service::chat_delete_message(&store, db_url, item_id).await
}
