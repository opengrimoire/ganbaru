use ganbaru_projects::ProjectsMutationRows;
use ganbaru_projects::reorder::{self, ProjectReorderRequest, ReorderItem};
use ganbaru_sync::manifest::vault::projects::{FIELDS_TABLE, OPTIONS_TABLE, TASKS_TABLE};
use tauri::{AppHandle, Runtime};

use super::guard;
use crate::db::connect_sqlite;

#[tauri::command]
pub async fn projects_reorder_item<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: ProjectReorderRequest,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app, db_url).await?;
    let (table, id) = match &request.item {
        ReorderItem::Task { id, .. } => (TASKS_TABLE, id),
        ReorderItem::CustomField { id, .. } => (FIELDS_TABLE, id),
        ReorderItem::CustomFieldOption { id, .. } => (OPTIONS_TABLE, id),
    };
    guard::require_row(&pool, table, id).await?;
    reorder::reorder_item(&pool, &request).await
}
