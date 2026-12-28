//! Commands over [`ganbaru_chat_services::restore_commands`].

use ganbaru_chat_contracts::models::ChatResult;
use ganbaru_chat_services::context::AgentRuns;
use ganbaru_chat_services::restore_commands as service;
use ganbaru_chat_services::restore_commands::{
    ChatRestorePreviewRead, ChatRestoreResultRead, ExecuteChatRestoreRequest,
    PreviewChatRestoreRequest,
};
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
