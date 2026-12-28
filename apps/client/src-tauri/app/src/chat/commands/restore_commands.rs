//! Commands over [`crate::chat::restore_commands`].

use crate::chat::context::AgentRuns;
use crate::chat::restore_commands as service;
use crate::chat::restore_commands::{
    ChatRestorePreviewRead, ChatRestoreResultRead, ExecuteChatRestoreRequest,
    PreviewChatRestoreRequest,
};
use ganbaru_chat_contracts::models::ChatResult;
use tauri::State;

#[tauri::command]
pub async fn chat_preview_checkpoint_restore(
    runs: State<'_, AgentRuns>,
    db_url: String,
    request: PreviewChatRestoreRequest,
) -> ChatResult<ChatRestorePreviewRead> {
    service::chat_preview_checkpoint_restore(&runs, db_url, request).await
}

#[tauri::command]
pub async fn chat_execute_checkpoint_restore(
    runs: State<'_, AgentRuns>,
    db_url: String,
    request: ExecuteChatRestoreRequest,
) -> ChatResult<ChatRestoreResultRead> {
    service::chat_execute_checkpoint_restore(&runs, db_url, request).await
}
