//! Writes of tasks and their checklists, alone, in bulk, and by order or date.

use crate::dependency_cascade::{self, DependencyCascadeApply};
use crate::guard;
use crate::models::*;
use crate::reorder::{self, ProjectReorderRequest, ReorderItem};
use crate::shared_writes::SharedWrite;
use crate::task_bulk::{self, TaskBulkRequest};
use crate::task_commands;
use ganbaru_sync::manifest::vault::projects::{
    CHECKLIST_TABLE, FIELDS_TABLE, OPTIONS_TABLE, TASKS_TABLE,
};
use sqlx::SqlitePool;

/// Adds a task.
pub async fn create_task(
    pool: &SqlitePool,
    task: ProjectTaskCreate,
) -> Result<ProjectsMutationRows, String> {
    guard::require_request(pool, &task).await?;
    task_commands::create_task(pool, task).await
}

/// Changes a task.
pub async fn update_task(
    pool: &SqlitePool,
    task: ProjectTaskUpdate,
) -> Result<ProjectsMutationRows, String> {
    guard::require_request(pool, &task).await?;
    task_commands::update_task(pool, task).await
}

/// Adds a checklist item to a task.
pub async fn create_checklist_item(
    pool: &SqlitePool,
    item: ProjectChecklistItemCreate,
) -> Result<ProjectsMutationRows, String> {
    guard::require_request(pool, &item).await?;
    task_commands::create_checklist_item(pool, item).await
}

/// Changes a checklist item.
pub async fn update_checklist_item(
    pool: &SqlitePool,
    item: ProjectChecklistItemUpdate,
) -> Result<ProjectsMutationRows, String> {
    guard::require_request(pool, &item).await?;
    task_commands::update_checklist_item(pool, item).await
}

/// Deletes a checklist item.
pub async fn delete_checklist_item(
    pool: &SqlitePool,
    item_id: String,
) -> Result<ProjectsMutationRows, String> {
    guard::require_row(pool, CHECKLIST_TABLE, &item_id).await?;
    task_commands::delete_checklist_item(pool, item_id).await
}

/// Applies one change to several tasks, refused unless this person may change every one.
pub async fn apply_task_bulk(
    pool: &SqlitePool,
    request: TaskBulkRequest,
) -> Result<ProjectsMutationRows, String> {
    let writes: Vec<SharedWrite> = request
        .tasks
        .iter()
        .map(|task| SharedWrite::row(TASKS_TABLE, &task.id))
        .collect();
    guard::require(pool, &writes).await?;
    task_bulk::apply_task_bulk(pool, &request).await
}

/// Moves a task, a custom field, or an option to another place.
pub async fn reorder_item(
    pool: &SqlitePool,
    request: ProjectReorderRequest,
) -> Result<ProjectsMutationRows, String> {
    let (table, id) = match &request.item {
        ReorderItem::Task { id, .. } => (TASKS_TABLE, id),
        ReorderItem::CustomField { id, .. } => (FIELDS_TABLE, id),
        ReorderItem::CustomFieldOption { id, .. } => (OPTIONS_TABLE, id),
    };
    guard::require_row(pool, table, id).await?;
    reorder::reorder_item(pool, &request).await
}

/// Moves the tasks a reviewed dependency cascade names.
pub async fn apply_dependency_cascade(
    pool: &SqlitePool,
    request: DependencyCascadeApply,
) -> Result<ProjectsMutationRows, String> {
    guard::require_in_project(pool, TASKS_TABLE, &request.project_id).await?;
    dependency_cascade::apply_dependency_cascade(pool, &request).await
}
