//! Commands over [`crate::chat::organization::people`].

use crate::chat::context::ChatStore;
use crate::chat::organization::people as service;
use ganbaru_chat_contracts::models::{ChatConversationId, ChatConversationPersonRead, ChatResult};
use tauri::State;

#[tauri::command]
pub async fn chat_list_conversation_people(
    store: State<'_, ChatStore>,
    db_url: String,
    conversation_id: ChatConversationId,
) -> ChatResult<Vec<ChatConversationPersonRead>> {
    service::chat_list_conversation_people(&store, db_url, conversation_id).await
}
