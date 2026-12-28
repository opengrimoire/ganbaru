//! Commands over [`ganbaru_chat_services::review::engine`].

use ganbaru_chat::review_engine::{
    ApplyChatReviewActionRequest, ChatReviewActionResultRead, ChatReviewOpenRead,
    ChatReviewPatchesRead, OpenChatReviewRequest, ReadChatReviewPatchesRequest,
};
use ganbaru_chat_contracts::models::ChatResult;
use ganbaru_chat_services::context::Workspaces;
use ganbaru_chat_services::review::engine as service;
use tauri::State;

#[tauri::command]
pub async fn chat_open_review(
    workspaces: State<'_, Workspaces>,
    db_url: String,
    request: OpenChatReviewRequest,
) -> ChatResult<ChatReviewOpenRead> {
    service::chat_open_review(&workspaces, db_url, request).await
}

#[tauri::command]
pub async fn chat_read_review_patches(
    workspaces: State<'_, Workspaces>,
    db_url: String,
    request: ReadChatReviewPatchesRequest,
) -> ChatResult<ChatReviewPatchesRead> {
    service::chat_read_review_patches(&workspaces, db_url, request).await
}

#[tauri::command]
pub async fn chat_apply_review_action(
    workspaces: State<'_, Workspaces>,
    db_url: String,
    request: ApplyChatReviewActionRequest,
) -> ChatResult<ChatReviewActionResultRead> {
    service::chat_apply_review_action(&workspaces, db_url, request).await
}
