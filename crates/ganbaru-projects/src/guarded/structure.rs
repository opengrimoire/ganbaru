//! Writes of the sections, statuses, priorities, and tags of a project.

use crate::guard;
use crate::lifecycle::{self, SectionLifecycleChange};
use crate::models::*;
use crate::shared_writes::SharedWrite;
use crate::structure_commands;
use ganbaru_sync::manifest::vault::projects::{
    PRIORITIES_TABLE, SECTIONS_TABLE, STATUSES_TABLE, TAG_LINKS_TABLE, TAGS_TABLE,
};
use sqlx::SqlitePool;

/// Adds a section to a project.
pub async fn create_section(
    pool: &SqlitePool,
    section: ProjectSectionCreate,
) -> Result<ProjectsMutationRows, String> {
    guard::require_request(pool, &section).await?;
    structure_commands::create_section(pool, section).await
}

/// Changes a section.
pub async fn update_section(
    pool: &SqlitePool,
    section: ProjectSectionUpdate,
) -> Result<ProjectsMutationRows, String> {
    guard::require_request(pool, &section).await?;
    structure_commands::update_section(pool, section).await
}

/// Hides, archives, or restores a section, refused when it left the state the caller read.
pub async fn set_section_lifecycle(
    pool: &SqlitePool,
    change: SectionLifecycleChange,
) -> Result<ProjectsMutationRows, String> {
    guard::require_row(pool, SECTIONS_TABLE, &change.section_id).await?;
    lifecycle::set_section_lifecycle(pool, change).await
}

/// Adds a status to a project.
pub async fn create_status(
    pool: &SqlitePool,
    status: ProjectStatusCreate,
) -> Result<ProjectsMutationRows, String> {
    guard::require_request(pool, &status).await?;
    structure_commands::create_status(pool, status).await
}

/// Changes a status.
pub async fn update_status(
    pool: &SqlitePool,
    status: ProjectStatusUpdate,
) -> Result<ProjectsMutationRows, String> {
    guard::require_request(pool, &status).await?;
    structure_commands::update_status(pool, status).await
}

/// Deletes a status.
pub async fn delete_status(
    pool: &SqlitePool,
    status_id: String,
) -> Result<ProjectsMutationRows, String> {
    guard::require_row(pool, STATUSES_TABLE, &status_id).await?;
    structure_commands::delete_status(pool, status_id).await
}

/// Adds a priority to a project.
pub async fn create_priority(
    pool: &SqlitePool,
    priority: ProjectPriorityCreate,
) -> Result<ProjectsMutationRows, String> {
    guard::require_request(pool, &priority).await?;
    structure_commands::create_priority(pool, priority).await
}

/// Changes a priority.
pub async fn update_priority(
    pool: &SqlitePool,
    priority: ProjectPriorityUpdate,
) -> Result<ProjectsMutationRows, String> {
    guard::require_request(pool, &priority).await?;
    structure_commands::update_priority(pool, priority).await
}

/// Deletes a priority of a project.
pub async fn delete_priority(
    pool: &SqlitePool,
    project_id: String,
    priority_id: String,
) -> Result<ProjectsMutationRows, String> {
    guard::require_in_project(pool, PRIORITIES_TABLE, &project_id).await?;
    structure_commands::delete_priority(pool, project_id, priority_id).await
}

/// Adds a tag to a project.
pub async fn create_tag(
    pool: &SqlitePool,
    tag: ProjectTagCreate,
) -> Result<ProjectsMutationRows, String> {
    guard::require_request(pool, &tag).await?;
    structure_commands::create_tag(pool, tag).await
}

/// Changes a tag.
pub async fn update_tag(
    pool: &SqlitePool,
    tag: ProjectTagUpdate,
) -> Result<ProjectsMutationRows, String> {
    guard::require_request(pool, &tag).await?;
    structure_commands::update_tag(pool, tag).await
}

/// Deletes a tag and takes it off every task.
pub async fn delete_tag(pool: &SqlitePool, tag_id: String) -> Result<ProjectsMutationRows, String> {
    guard::require(
        pool,
        &[
            SharedWrite::row(TAGS_TABLE, &tag_id),
            SharedWrite::under(TAG_LINKS_TABLE, TAGS_TABLE, &tag_id),
        ],
    )
    .await?;
    structure_commands::delete_tag(pool, tag_id).await
}
