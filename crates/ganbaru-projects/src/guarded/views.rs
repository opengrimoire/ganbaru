//! Writes of the views of a project.

use crate::guard;
use crate::models::*;
use crate::views;
use ganbaru_sync::manifest::vault::projects::VIEWS_TABLE;
use sqlx::SqlitePool;

/// Adds a view to a project.
pub async fn create_view(
    pool: &SqlitePool,
    view: ProjectViewCreate,
) -> Result<ProjectsMutationRows, String> {
    guard::require_request(pool, &view).await?;
    views::create_view(pool, view).await
}

/// Renames a view.
pub async fn rename_view(
    pool: &SqlitePool,
    rename: ProjectViewRename,
) -> Result<ProjectsMutationRows, String> {
    guard::require_request(pool, &rename).await?;
    views::rename_view(pool, rename).await
}

/// Orders the views of a project.
pub async fn reorder_views(
    pool: &SqlitePool,
    reorder: ProjectViewReorder,
) -> Result<ProjectsMutationRows, String> {
    guard::require_request(pool, &reorder).await?;
    views::reorder_views(pool, reorder).await
}

/// Deletes a view.
pub async fn delete_view(pool: &SqlitePool, id: String) -> Result<ProjectsMutationRows, String> {
    guard::require_row(pool, VIEWS_TABLE, &id).await?;
    views::delete_view(pool, &id).await
}
