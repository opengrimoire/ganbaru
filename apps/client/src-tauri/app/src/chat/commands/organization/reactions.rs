//! Commands over [`ganbaru_chat_services::organization::reactions`].

use ganbaru_chat_contracts::models::{ChatConversationItemId, ChatMessageRead, ChatResult};
use ganbaru_chat_services::context::ChatStore;
use ganbaru_chat_services::organization::reactions as service;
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
