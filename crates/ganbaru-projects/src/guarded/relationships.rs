//! Writes of what a task is tied to: other tasks, tags, people, and agents.

use crate::guard;
use crate::models::*;
use crate::relationship_commands;
use crate::shared_writes::SharedWrite;
use crate::task_people::{self, TaskPersonRole};
use ganbaru_sync::manifest::vault::projects::{
    DEPENDENCIES_TABLE, TAG_LINKS_TABLE, TASK_PEOPLE_TABLE, TASKS_TABLE,
};
use sqlx::SqlitePool;

/// Makes one task wait for another.
pub async fn create_task_dependency(
    pool: &SqlitePool,
    dependency: ProjectTaskDependencyCreate,
) -> Result<ProjectsMutationRows, String> {
    guard::require_request(pool, &dependency).await?;
    relationship_commands::create_task_dependency(pool, dependency).await
}

/// Deletes a dependency between two tasks.
pub async fn delete_task_dependency(
    pool: &SqlitePool,
    dependency_id: String,
) -> Result<ProjectsMutationRows, String> {
    guard::require_row(pool, DEPENDENCIES_TABLE, &dependency_id).await?;
    relationship_commands::delete_task_dependency(pool, dependency_id).await
}

/// Puts a tag on a task.
pub async fn link_task_tag(
    pool: &SqlitePool,
    link: ProjectTaskTagLinkCreate,
) -> Result<ProjectsMutationRows, String> {
    guard::require_request(pool, &link).await?;
    relationship_commands::link_task_tag(pool, link).await
}

/// Takes a tag off a task.
pub async fn unlink_task_tag(
    pool: &SqlitePool,
    task_id: String,
    tag_id: String,
) -> Result<ProjectsMutationRows, String> {
    guard::require(
        pool,
        &[SharedWrite::under(TAG_LINKS_TABLE, TASKS_TABLE, &task_id)],
    )
    .await?;
    relationship_commands::unlink_task_tag(pool, task_id, tag_id).await
}

/// Names a person or an agent on a task in `role`. A person must hold access to the task's project
/// and an agent must be one it can use, see [`guard::require_assignable`].
pub async fn add_task_person(
    pool: &SqlitePool,
    task_id: String,
    role: TaskPersonRole,
    participant_id: String,
) -> Result<ProjectsMutationRows, String> {
    guard::require(
        pool,
        &[SharedWrite::under(TASK_PEOPLE_TABLE, TASKS_TABLE, &task_id)],
    )
    .await?;
    guard::require_assignable(pool, &task_id, &participant_id).await?;
    task_people::add_task_person(pool, role, task_id, participant_id).await
}

/// Takes a person or an agent out of `role` on a task, whether or not the project still offers them.
pub async fn remove_task_person(
    pool: &SqlitePool,
    task_id: String,
    role: TaskPersonRole,
    participant_id: String,
) -> Result<ProjectsMutationRows, String> {
    guard::require(
        pool,
        &[SharedWrite::under(TASK_PEOPLE_TABLE, TASKS_TABLE, &task_id)],
    )
    .await?;
    task_people::remove_task_person(pool, role, task_id, participant_id).await
}
