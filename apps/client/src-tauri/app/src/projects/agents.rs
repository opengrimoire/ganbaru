//! Commands of the agents added to a project. Who may add and remove which agent lives in
//! [`ganbaru_projects::roster`].

use ganbaru_projects::roster::{
    self, ProjectAgentRemoval, ProjectAgentRequest, ProjectRosterAgent,
};
use tauri::{AppHandle, Runtime};

use super::authority_changes;
use crate::db::connect_sqlite;

/// Lists the agents on the roster of project `project_id`, by name.
#[tauri::command]
pub async fn projects_agents<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    project_id: String,
) -> Result<Vec<ProjectRosterAgent>, String> {
    let pool = connect_sqlite(app, db_url).await?;
    roster::roster(&pool, project_id.trim()).await
}

/// Adds one of this person's agents to a project.
#[tauri::command]
pub async fn projects_add_agent<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: ProjectAgentRequest,
) -> Result<Vec<ProjectRosterAgent>, String> {
    let pool = connect_sqlite(app, db_url).await?;
    roster::add_agent(&pool, &request).await
}

/// Counts the Chat channels of a project that removing an agent takes it out of.
#[tauri::command]
pub async fn projects_agent_removal_preview<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: ProjectAgentRequest,
) -> Result<ProjectAgentRemoval, String> {
    let pool = connect_sqlite(app, db_url).await?;
    roster::preview_removal(&pool, &request).await
}

/// Removes an agent from a project and from the project's Chat channels.
#[tauri::command]
pub async fn projects_remove_agent(
    app: tauri::AppHandle,
    db_url: String,
    request: ProjectAgentRequest,
) -> Result<Vec<ProjectRosterAgent>, String> {
    let authority = authority_changes::of(&app)?;
    let pool = connect_sqlite(app, db_url).await?;
    roster::remove_agent(&pool, &request, async || {
        authority.memberships_removed(&pool).await
    })
    .await
}
