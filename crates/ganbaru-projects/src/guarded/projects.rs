//! Writes of a project itself and of its open conflicts.

use crate::conflicts::{self, ProjectsConflictError, ProjectsConflictResolution};
use crate::guard;
use crate::lifecycle::{self, ProjectLifecycleChange};
use crate::models::*;
use crate::project_commands;
use ganbaru_sync::manifest::vault::projects::PROJECTS_TABLE;
use sqlx::SqlitePool;
use std::path::Path;

/// Changes a project, and renames its managed folder with it.
pub async fn update_project(
    pool: &SqlitePool,
    vault_root: &Path,
    project: ProjectUpdate,
) -> Result<ProjectsMutationRows, String> {
    guard::require_request(pool, &project).await?;
    project_commands::update_project(pool, vault_root, project).await
}

/// Moves a project between active, hidden, and archived, refused when it left `expected`.
pub async fn set_project_lifecycle(
    pool: &SqlitePool,
    change: ProjectLifecycleChange,
) -> Result<ProjectsMutationRows, String> {
    guard::require_row(pool, PROJECTS_TABLE, &change.project_id).await?;
    lifecycle::set_project_lifecycle(pool, change).await
}

/// Changes how a project opens and keeps its Notes pages.
pub async fn update_notes_settings(
    pool: &SqlitePool,
    project_id: String,
    notes_default_open_mode: Option<String>,
    notes_history_retention_days: Option<i64>,
) -> Result<ProjectsMutationRows, String> {
    guard::require_row(pool, PROJECTS_TABLE, &project_id).await?;
    project_commands::update_notes_settings(
        pool,
        project_id,
        notes_default_open_mode,
        notes_history_retention_days,
    )
    .await
}

/// Resolves a text conflict by keeping the displayed version or using another one, or a hidden
/// dependency by keeping it removed or adding it again.
pub async fn resolve_conflict(
    pool: &SqlitePool,
    vault_id: &str,
    resolution: ProjectsConflictResolution,
    now_ms: u64,
) -> Result<ProjectsMutationRows, ProjectsConflictError> {
    guard::require_request(pool, &resolution).await?;
    conflicts::resolve_from_pool(pool, vault_id, resolution, now_ms).await
}
