use ganbaru_projects::ProjectsMutationRows;
use ganbaru_projects::shared_writes::SharedWrite;
use ganbaru_projects::task_bulk::{self, TaskBulkRequest};
use ganbaru_sync::manifest::vault::projects::TASKS_TABLE;
use tauri::{AppHandle, Runtime};

use super::guard;
use crate::db::connect_sqlite;

/// Applies one change to several tasks, refused unless this person may change every one.
#[tauri::command]
pub async fn projects_apply_task_bulk<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: TaskBulkRequest,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app, db_url).await?;
    let writes: Vec<SharedWrite> = request
        .tasks
        .iter()
        .map(|task| SharedWrite::row(TASKS_TABLE, &task.id))
        .collect();
    guard::require(&pool, &writes).await?;
    task_bulk::apply_task_bulk(&pool, &request).await
}
