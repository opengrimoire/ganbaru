//! Commands over [`crate::chat::organization::reactions`].

use crate::chat::context::ChatStore;
use crate::chat::organization::reactions as service;
use ganbaru_chat_contracts::models::{ChatConversationItemId, ChatMessageRead, ChatResult};
use tauri::State;

#[tauri::command]
pub async fn chat_toggle_message_reaction(
    store: State<'_, ChatStore>,
    db_url: String,
    item_id: ChatConversationItemId,
    reaction: String,
) -> ChatResult<ChatMessageRead> {
    service::chat_toggle_message_reaction(&store, db_url, item_id, reaction).await
}
