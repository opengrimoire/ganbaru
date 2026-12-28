//! Commands over [`crate::chat::drafts`].

use crate::chat::context::ChatStore;
use crate::chat::drafts as service;
use crate::chat::drafts::SaveChatDraftRequest;
use ganbaru_chat::repository::drafts::ChatDraftRead;
use ganbaru_chat_contracts::models::ChatResult;
use tauri::State;

#[tauri::command]
pub async fn chat_save_draft(
    store: State<'_, ChatStore>,
    db_url: String,
    draft: SaveChatDraftRequest,
) -> ChatResult<ChatDraftRead> {
    service::chat_save_draft(&store, db_url, draft).await
}

#[tauri::command]
pub async fn chat_read_draft(
    store: State<'_, ChatStore>,
    db_url: String,
    draft_id: String,
) -> ChatResult<Option<ChatDraftRead>> {
    service::chat_read_draft(&store, db_url, draft_id).await
}

#[tauri::command]
pub async fn chat_delete_draft(
    store: State<'_, ChatStore>,
    db_url: String,
    draft_id: String,
) -> ChatResult<bool> {
    service::chat_delete_draft(&store, db_url, draft_id).await
}
