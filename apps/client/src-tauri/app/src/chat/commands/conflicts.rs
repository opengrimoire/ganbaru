//! Commands over [`crate::chat::conflicts`].

use crate::chat::conflicts as service;
use crate::chat::conflicts::{ChatConflict, ChatConflictResolution};
use crate::chat::context::ChatStore;
use ganbaru_chat_contracts::models::ChatResult;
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
