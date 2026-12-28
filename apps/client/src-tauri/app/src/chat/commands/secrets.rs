//! Commands over [`crate::chat::secrets`].

use crate::chat::context::{ChatStore, ProviderSettings};
use crate::chat::secrets as service;
use crate::chat::secrets::ChatSecretRequestRead;
use ganbaru_chat_contracts::models::{ChatReplyThreadId, ChatResult};
use tauri::State;

#[tauri::command]
pub async fn chat_provide_secret(
    providers: State<'_, ProviderSettings>,
    db_url: String,
    request_id: String,
    value: String,
) -> ChatResult<()> {
    service::chat_provide_secret(&providers, db_url, request_id, value).await
}

#[tauri::command]
pub async fn chat_decline_secret(
    store: State<'_, ChatStore>,
    db_url: String,
    request_id: String,
) -> ChatResult<()> {
    service::chat_decline_secret(&store, db_url, request_id).await
}

#[tauri::command]
pub async fn chat_list_secret_requests(
    store: State<'_, ChatStore>,
    db_url: String,
    reply_thread_id: ChatReplyThreadId,
) -> ChatResult<Vec<ChatSecretRequestRead>> {
    service::chat_list_secret_requests(&store, db_url, reply_thread_id).await
}
