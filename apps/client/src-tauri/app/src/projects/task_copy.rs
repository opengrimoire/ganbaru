use ganbaru_projects::shared_writes::SharedWrite;
use ganbaru_projects::task_copy::{self, ProjectTaskCopy, ProjectTaskCopyRequest};
use ganbaru_sync::manifest::vault::projects::{PROJECTS_TABLE, TASKS_TABLE};
use sqlx::SqlitePool;
use tauri::{AppHandle, Runtime};

use super::guard;
use crate::db::connect_sqlite;

/// Copies a task and its open subtasks into another project, the form a move across spaces
/// takes; the interface archives the original once the copy commits.
#[tauri::command]
pub async fn projects_copy_task<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: ProjectTaskCopyRequest,
) -> Result<ProjectTaskCopy, String> {
    let pool = connect_sqlite(app, db_url).await?;
    copy_task(&pool, &request).await
}

/// Refuses unless this person may change the original, which the copy replaces, and add tasks
/// to the destination, then copies it keeping only the assignees and reviewers the destination
/// allows.
pub(crate) async fn copy_task(
    pool: &SqlitePool,
    request: &ProjectTaskCopyRequest,
) -> Result<ProjectTaskCopy, String> {
    guard::require(
        pool,
        &[
            SharedWrite::row(TASKS_TABLE, request.task_id.trim()),
            SharedWrite::under(TASKS_TABLE, PROJECTS_TABLE, request.project_id.trim()),
        ],
    )
    .await?;
    let assignable = guard::assignable_in_project(pool, &request.project_id).await?;
    task_copy::copy_task_to_project(pool, request, &assignable).await
}
