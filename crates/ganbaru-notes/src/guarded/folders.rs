//! Writes of Notes folders.

use crate::folders;
use crate::guard::{self, Item, NoteWrite};
use crate::models::*;
use crate::project_history::{NotesMutationResultDto, mutation_result};
use sqlx::SqlitePool;

/// Creates a folder in a project or under another folder.
pub async fn create_folder(
    pool: &SqlitePool,
    folder: NoteFolderCreate,
) -> Result<NotesMutationResultDto<NoteFolderDto>, String> {
    let parent = match folder.parent_folder_id.as_deref() {
        Some(parent) => Item::folder(parent),
        None => Item::project(&folder.project_id),
    };
    guard::require(pool, &[parent], NoteWrite::Content).await?;
    let value = folders::create_folder(pool, folder).await?;
    mutation_result(pool, value).await
}

/// Renames a folder or moves it under another parent.
pub async fn update_folder(
    pool: &SqlitePool,
    folder_id: &str,
    update: NoteFolderUpdate,
) -> Result<NotesMutationResultDto<NoteFolderDto>, String> {
    guard_folder_update(pool, folder_id, &update).await?;
    let value = folders::update_folder(pool, folder_id, update).await?;
    mutation_result(pool, value).await
}

/// Deletes a folder, and returns its id.
pub async fn delete_folder(
    pool: &SqlitePool,
    folder_id: &str,
) -> Result<NotesMutationResultDto<String>, String> {
    guard::require(pool, &[Item::folder(folder_id)], NoteWrite::Placement).await?;
    let value = folders::delete_folder(pool, folder_id).await?;
    mutation_result(pool, value).await
}

/// A rename changes the folder's content; a move to another parent changes where it lives and
/// writes under the new parent too.
async fn guard_folder_update(
    pool: &SqlitePool,
    folder_id: &str,
    update: &NoteFolderUpdate,
) -> Result<(), String> {
    let current: Option<(Option<String>, String)> =
        sqlx::query_as("SELECT parent_folder_id, project_id FROM notes_folders WHERE id = ?")
            .bind(folder_id.trim())
            .fetch_optional(pool)
            .await
            .map_err(|e| format!("load Notes folder access: {e}"))?;
    let Some((parent_folder_id, project_id)) = current else {
        return guard::require(pool, &[Item::folder(folder_id)], NoteWrite::Placement).await;
    };
    if parent_folder_id.as_deref().map(str::trim)
        == update.parent_folder_id.as_deref().map(str::trim)
    {
        return guard::require(pool, &[Item::folder(folder_id)], NoteWrite::Content).await;
    }
    guard::require(pool, &[Item::folder(folder_id)], NoteWrite::Placement).await?;
    let destination = match update.parent_folder_id.as_deref() {
        Some(parent) => Item::folder(parent),
        None => Item::project(&project_id),
    };
    let destination = [destination];
    guard::require(pool, &destination, NoteWrite::Content).await?;
    guard::refuse_move_across_spaces(pool, &Item::folder(folder_id), &destination).await
}
