//! The command that lists the Chat agents a task's people fields may name. The choice of agents
//! lives in [`ganbaru_projects::task_agents`].

use ganbaru_projects::task_agents::{ProjectTaskAgent, task_agents};
use tauri::{AppHandle, Runtime};

use crate::db::connect_sqlite;

/// Lists the agents a task of project `project_id` may name, then the agents its tasks already
/// name that it no longer offers, each group by name.
#[tauri::command]
pub async fn projects_task_agents<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    project_id: String,
) -> Result<Vec<ProjectTaskAgent>, String> {
    let pool = connect_sqlite(app, db_url).await?;
    task_agents(&pool, project_id.trim()).await
}
