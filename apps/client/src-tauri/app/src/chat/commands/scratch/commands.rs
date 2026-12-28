//! Commands over [`ganbaru_chat_services::scratch::commands`].

use ganbaru_chat::coordination::contracts::{
    BrowseChatScratchGenerationCommand, CleanupChatScratchCommand,
    PreviewChatScratchCleanupCommand, PromoteChatScratchFileCommand,
};
use ganbaru_chat_contracts::models::{
    ChatParticipantId, ChatReplyThreadId, ChatResult, ChatScratchCleanupPreviewRead,
    ChatScratchCleanupResultRead, ChatScratchDirectoryPageRead, ChatScratchPromotionResultRead,
    ChatScratchReclaimReportRead, ChatScratchScopeRead,
};
use ganbaru_chat_services::context::ChatStore;
use ganbaru_chat_services::scratch::commands as service;
use tauri::State;

#[tauri::command]
pub async fn chat_list_scratch_scopes(
    store: State<'_, ChatStore>,
    db_url: String,
    agent_id: Option<ChatParticipantId>,
    reply_thread_id: Option<ChatReplyThreadId>,
) -> ChatResult<Vec<ChatScratchScopeRead>> {
    service::chat_list_scratch_scopes(&store, db_url, agent_id, reply_thread_id).await
}

#[tauri::command]
pub async fn chat_browse_scratch_generation(
    store: State<'_, ChatStore>,
    db_url: String,
    request: BrowseChatScratchGenerationCommand,
) -> ChatResult<ChatScratchDirectoryPageRead> {
    service::chat_browse_scratch_generation(&store, db_url, request).await
}

#[tauri::command]
pub async fn chat_promote_scratch_file(
    store: State<'_, ChatStore>,
    db_url: String,
    request: PromoteChatScratchFileCommand,
) -> ChatResult<ChatScratchPromotionResultRead> {
    service::chat_promote_scratch_file(&store, db_url, request).await
}

#[tauri::command]
pub async fn chat_preview_scratch_cleanup(
    store: State<'_, ChatStore>,
    db_url: String,
    request: PreviewChatScratchCleanupCommand,
) -> ChatResult<ChatScratchCleanupPreviewRead> {
    service::chat_preview_scratch_cleanup(&store, db_url, request).await
}

#[tauri::command]
pub async fn chat_cleanup_scratch(
    store: State<'_, ChatStore>,
    db_url: String,
    request: CleanupChatScratchCommand,
) -> ChatResult<ChatScratchCleanupResultRead> {
    service::chat_cleanup_scratch(&store, db_url, request).await
}

#[tauri::command]
pub async fn chat_read_scratch_reclaim_report(
    store: State<'_, ChatStore>,
    db_url: String,
) -> ChatResult<ChatScratchReclaimReportRead> {
    service::chat_read_scratch_reclaim_report(&store, db_url).await
}
