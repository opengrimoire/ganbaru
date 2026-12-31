//! Restores from the history of a page or a project.

use crate::guard::{self, Item, NoteWrite};
use crate::models::*;
use crate::page_history;
use crate::project_history::{
    NotesMutationResultDto, NotesProjectHistoryVersionDto, ensure_page_baseline_for_mutation,
    mutation_result,
};
use sqlx::SqlitePool;

/// Restores a page from its history, after a baseline of its project history.
pub async fn restore_page_history_snapshot(
    pool: &SqlitePool,
    page_id: &str,
    snapshot_id: &str,
) -> Result<NotesMutationResultDto<NoteLoadedPage>, String> {
    guard::require(pool, &[Item::page(page_id)], NoteWrite::Content).await?;
    ensure_page_baseline_for_mutation(pool, page_id).await?;
    let value = page_history::restore_page_history_snapshot(pool, page_id, snapshot_id).await?;
    mutation_result(pool, value).await
}

/// Copies blocks of a history snapshot back into the page.
pub async fn copy_page_history_blocks(
    pool: &SqlitePool,
    page_id: &str,
    snapshot_id: &str,
    request: NotePageHistoryCopyBlocks,
) -> Result<NotesMutationResultDto<NotePaginatedBlockList>, String> {
    guard::require(pool, &[Item::page(page_id)], NoteWrite::Content).await?;
    ensure_page_baseline_for_mutation(pool, page_id).await?;
    let value = page_history::copy_page_history_blocks(pool, page_id, snapshot_id, request).await?;
    mutation_result(pool, value).await
}

/// Restores the pages of a project as a history version holds them.
pub async fn restore_project_history_version(
    pool: &SqlitePool,
    project_id: &str,
    version_id: &str,
) -> Result<NotesProjectHistoryVersionDto, String> {
    let project = [Item::project(project_id)];
    guard::require(pool, &project, NoteWrite::Content).await?;
    crate::project_history::commands::notes_restore_project_history_version(
        pool,
        project_id.to_string(),
        version_id.to_string(),
    )
    .await
}
