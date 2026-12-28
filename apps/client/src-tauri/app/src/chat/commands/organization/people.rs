//! Commands over [`ganbaru_chat_services::organization::people`].

use ganbaru_chat_contracts::models::{ChatConversationId, ChatConversationPersonRead, ChatResult};
use ganbaru_chat_services::context::ChatStore;
use ganbaru_chat_services::organization::people as service;
use tauri::State;

#[tauri::command]
pub async fn chat_list_conversation_people(
    store: State<'_, ChatStore>,
    db_url: String,
    conversation_id: ChatConversationId,
) -> ChatResult<Vec<ChatConversationPersonRead>> {
    service::chat_list_conversation_people(&store, db_url, conversation_id).await
}
