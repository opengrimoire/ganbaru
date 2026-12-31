use ganbaru_projects::task_copy::{ProjectTaskCopy, ProjectTaskCopyRequest, copy_task};
use tauri::{AppHandle, Runtime};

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
