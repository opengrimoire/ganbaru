//! Commands over [`crate::chat::provenance`].

use crate::chat::context::ChatStore;
use crate::chat::provenance as service;
use crate::chat::provenance::ChatMessageProvenance;
use ganbaru_chat_contracts::models::ChatResult;
use tauri::State;

#[tauri::command]
pub async fn chat_message_provenance(
    store: State<'_, ChatStore>,
    db_url: String,
    message_item_id: String,
) -> ChatResult<ChatMessageProvenance> {
    service::chat_message_provenance(&store, db_url, message_item_id).await
}
