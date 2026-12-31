//! Commands over [`ganbaru_chat_services::conflicts`].

use ganbaru_chat_contracts::models::ChatResult;
use ganbaru_chat_services::conflicts as service;
use ganbaru_chat_services::conflicts::{ChatConflict, ChatConflictResolution};
use ganbaru_chat_services::context::ChatStore;
use tauri::State;

#[tauri::command]
pub async fn chat_conflicts(
    store: State<'_, ChatStore>,
    db_url: String,
) -> ChatResult<Vec<ChatConflict>> {
    service::chat_conflicts(&store, db_url).await
}

#[tauri::command]
pub async fn chat_resolve_conflict(
    store: State<'_, ChatStore>,
    db_url: String,
    resolution: ChatConflictResolution,
) -> ChatResult<()> {
    service::chat_resolve_conflict(&store, db_url, resolution).await
}
