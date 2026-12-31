//! Writes of comments, reactions, and suggestions.

use crate::comments;
use crate::guard::{self, Item, NoteWrite};
use crate::models::*;
use crate::project_history::{NotesMutationResultDto, mutation_result};
use crate::suggestions;
use sqlx::SqlitePool;

/// Starts a discussion or answers one.
pub async fn create_comment(
    pool: &SqlitePool,
    request: NoteCommentCreate,
) -> Result<NotesMutationResultDto<NoteCommentThreadDto>, String> {
    guard::require(pool, &guard::comment_target(&request), NoteWrite::Comment).await?;
    let value = comments::create_comment(pool, request).await?;
    mutation_result(pool, value).await
}

/// Changes the text of a comment.
pub async fn update_comment(
    pool: &SqlitePool,
    comment_id: &str,
    update: NoteCommentUpdate,
) -> Result<NotesMutationResultDto<NoteCommentThreadDto>, String> {
    guard::require(pool, &[Item::comment(comment_id)], NoteWrite::Comment).await?;
    let value = comments::update_comment(pool, comment_id, update).await?;
    mutation_result(pool, value).await
}

/// Deletes a comment.
pub async fn delete_comment(
    pool: &SqlitePool,
    comment_id: &str,
) -> Result<NotesMutationResultDto<NoteCommentThreadDto>, String> {
    guard::require(pool, &[Item::comment(comment_id)], NoteWrite::Comment).await?;
    let value = comments::delete_comment(pool, comment_id).await?;
    mutation_result(pool, value).await
}

/// Resolves a discussion or opens it again.
pub async fn resolve_comment_thread(
    pool: &SqlitePool,
    discussion_id: &str,
    resolved: Option<bool>,
) -> Result<NotesMutationResultDto<NoteCommentThreadDto>, String> {
    guard::require(pool, &[Item::thread(discussion_id)], NoteWrite::Comment).await?;
    let value =
        comments::resolve_comment_thread(pool, discussion_id, resolved.unwrap_or(true)).await?;
    mutation_result(pool, value).await
}

/// Add or remove the local user's emoji reaction on one comment.
pub async fn toggle_comment_reaction(
    pool: &SqlitePool,
    comment_id: &str,
    emoji: &str,
) -> Result<NotesMutationResultDto<NoteCommentThreadDto>, String> {
    guard::require(pool, &[Item::comment(comment_id)], NoteWrite::Comment).await?;
    let value = comments::toggle_comment_reaction(pool, comment_id, emoji).await?;
    mutation_result(pool, value).await
}

/// Suggests a change of the text of a block.
pub async fn create_suggestion(
    pool: &SqlitePool,
    request: NoteSuggestionCreate,
) -> Result<NotesMutationResultDto<NoteSuggestionDto>, String> {
    guard::require(pool, &[Item::block(&request.block_id)], NoteWrite::Comment).await?;
    let value = suggestions::create_suggestion(pool, request).await?;
    mutation_result(pool, value).await
}

/// Applies a suggestion to its block.
pub async fn accept_suggestion(
    pool: &SqlitePool,
    suggestion_id: &str,
) -> Result<NotesMutationResultDto<NoteSuggestionDto>, String> {
    let suggestion = [Item::suggestion(suggestion_id)];
    guard::require(pool, &suggestion, NoteWrite::Decide).await?;
    let value = suggestions::accept_suggestion(pool, suggestion_id).await?;
    mutation_result(pool, value).await
}

/// Closes a suggestion without applying it.
pub async fn reject_suggestion(
    pool: &SqlitePool,
    suggestion_id: &str,
) -> Result<NotesMutationResultDto<NoteSuggestionDto>, String> {
    let suggestion = [Item::suggestion(suggestion_id)];
    guard::require(pool, &suggestion, NoteWrite::Decide).await?;
    let value = suggestions::reject_suggestion(pool, suggestion_id).await?;
    mutation_result(pool, value).await
}
