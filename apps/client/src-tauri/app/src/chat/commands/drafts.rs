//! Commands over [`ganbaru_chat_services::drafts`].

use ganbaru_chat::repository::drafts::ChatDraftRead;
use ganbaru_chat_contracts::models::ChatResult;
use ganbaru_chat_services::context::ChatStore;
use ganbaru_chat_services::drafts as service;
use ganbaru_chat_services::drafts::SaveChatDraftRequest;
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
