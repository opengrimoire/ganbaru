use ganbaru_projects::ProjectsMutationRows;
use ganbaru_projects::guarded;
use ganbaru_projects::reorder::ProjectReorderRequest;
use tauri::{AppHandle, Runtime};

use crate::db::connect_sqlite;

#[tauri::command]
pub async fn projects_reorder_item<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: ProjectReorderRequest,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app, db_url).await?;
    guarded::tasks::reorder_item(&pool, request).await
}
