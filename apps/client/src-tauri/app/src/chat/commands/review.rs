//! Commands over [`crate::chat::review`].

pub mod engine;

use crate::chat::context::{ChatStore, Workspaces};
use crate::chat::review as service;
use crate::chat::review::{
    AttachChatReviewCommentRequest, ChatReviewCommentRead, CreateChatReviewCommentRequest,
};
use ganbaru_chat::repository::attachments::ChatAttachmentRead;
use ganbaru_chat_contracts::models::{ChatResult, ChatThreadId};
use tauri::State;

#[tauri::command]
pub async fn chat_list_review_comments(
    store: State<'_, ChatStore>,
    db_url: String,
    thread_id: ChatThreadId,
    include_resolved: bool,
) -> ChatResult<Vec<ChatReviewCommentRead>> {
    service::chat_list_review_comments(&store, db_url, thread_id, include_resolved).await
}

#[tauri::command]
pub async fn chat_create_review_comment(
    workspaces: State<'_, Workspaces>,
    db_url: String,
    request: CreateChatReviewCommentRequest,
) -> ChatResult<ChatReviewCommentRead> {
    service::chat_create_review_comment(&workspaces, db_url, request).await
}

#[tauri::command]
pub async fn chat_set_review_comment_resolved(
    store: State<'_, ChatStore>,
    db_url: String,
    thread_id: ChatThreadId,
    comment_id: String,
    resolved: bool,
) -> ChatResult<ChatReviewCommentRead> {
    service::chat_set_review_comment_resolved(&store, db_url, thread_id, comment_id, resolved).await
}

#[tauri::command]
pub async fn chat_attach_review_comment(
    store: State<'_, ChatStore>,
    db_url: String,
    request: AttachChatReviewCommentRequest,
) -> ChatResult<ChatAttachmentRead> {
    service::chat_attach_review_comment(&store, db_url, request).await
}
