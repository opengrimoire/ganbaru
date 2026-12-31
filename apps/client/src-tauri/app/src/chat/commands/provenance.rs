//! Commands over [`ganbaru_chat_services::provenance`].

use ganbaru_chat_contracts::models::ChatResult;
use ganbaru_chat_services::context::ChatStore;
use ganbaru_chat_services::provenance as service;
use ganbaru_chat_services::provenance::ChatMessageProvenance;
use tauri::State;

#[tauri::command]
pub async fn chat_message_provenance(
    store: State<'_, ChatStore>,
    db_url: String,
    message_item_id: String,
) -> ChatResult<ChatMessageProvenance> {
    service::chat_message_provenance(&store, db_url, message_item_id).await
}
