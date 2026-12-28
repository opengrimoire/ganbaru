use ganbaru_projects::ProjectsMutationRows;
use ganbaru_projects::guarded;
use ganbaru_projects::task_bulk::TaskBulkRequest;
use tauri::{AppHandle, Runtime};

use crate::db::connect_sqlite;

/// Applies one change to several tasks, refused unless this person may change every one.
#[tauri::command]
pub async fn projects_apply_task_bulk<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: TaskBulkRequest,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app, db_url).await?;
    guarded::tasks::apply_task_bulk(&pool, request).await
}
