use ganbaru_projects::relationship_commands;
use ganbaru_projects::shared_writes::SharedWrite;
use ganbaru_projects::task_people::{self, TaskPersonRole};
use ganbaru_projects::{
    ProjectLinkableEvent, ProjectLinkableEventSearch, ProjectTaskDependencyCreate,
    ProjectTaskEventLinkCreate, ProjectTaskTagLinkCreate, ProjectsMutationRows,
};
use ganbaru_sync::manifest::vault::projects::{
    DEPENDENCIES_TABLE, TAG_LINKS_TABLE, TASK_PEOPLE_TABLE, TASKS_TABLE,
};
use tauri::{AppHandle, Runtime};

use super::guard;
use crate::db::connect_sqlite;

#[tauri::command]
pub async fn projects_create_task_dependency<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    dependency: ProjectTaskDependencyCreate,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app, db_url).await?;
    guard::require_request(&pool, &dependency).await?;
    relationship_commands::create_task_dependency(&pool, dependency).await
}

#[tauri::command]
pub async fn projects_delete_task_dependency<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    dependency_id: String,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app, db_url).await?;
    guard::require_row(&pool, DEPENDENCIES_TABLE, &dependency_id).await?;
    relationship_commands::delete_task_dependency(&pool, dependency_id).await
}

#[tauri::command]
pub async fn projects_link_task_tag<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    link: ProjectTaskTagLinkCreate,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app, db_url).await?;
    guard::require_request(&pool, &link).await?;
    relationship_commands::link_task_tag(&pool, link).await
}

#[tauri::command]
pub async fn projects_unlink_task_tag<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    task_id: String,
    tag_id: String,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app, db_url).await?;
    guard::require(
        &pool,
        &[SharedWrite::under(TAG_LINKS_TABLE, TASKS_TABLE, &task_id)],
    )
    .await?;
    relationship_commands::unlink_task_tag(&pool, task_id, tag_id).await
}

/// Names a person or an agent on a task in `role`. A person must hold access to the task's project
/// and an agent must be one it can use, see [`guard::require_assignable`].
#[tauri::command]
pub async fn projects_add_task_person<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    task_id: String,
    role: TaskPersonRole,
    participant_id: String,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app, db_url).await?;
    guard::require(
        &pool,
        &[SharedWrite::under(TASK_PEOPLE_TABLE, TASKS_TABLE, &task_id)],
    )
    .await?;
    guard::require_assignable(&pool, &task_id, &participant_id).await?;
    task_people::add_task_person(&pool, role, task_id, participant_id).await
}

/// Takes a person or an agent out of `role` on a task, whether or not the project still offers them.
#[tauri::command]
pub async fn projects_remove_task_person<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    task_id: String,
    role: TaskPersonRole,
    participant_id: String,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app, db_url).await?;
    guard::require(
        &pool,
        &[SharedWrite::under(TASK_PEOPLE_TABLE, TASKS_TABLE, &task_id)],
    )
    .await?;
    task_people::remove_task_person(&pool, role, task_id, participant_id).await
}

/// Links a task to a Calendar event. The link and the event's project live in Calendar tables,
/// which linked replicas write like the owner.
#[tauri::command]
pub async fn projects_link_task_event<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    link: ProjectTaskEventLinkCreate,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app, db_url).await?;
    relationship_commands::link_task_event(&pool, link).await
}

/// Unlinks a task from a Calendar event.
#[tauri::command]
pub async fn projects_unlink_task_event<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    task_id: String,
    event_id: String,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app, db_url).await?;
    relationship_commands::unlink_task_event(&pool, task_id, event_id).await
}

#[tauri::command]
pub async fn projects_search_linkable_events<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    search: ProjectLinkableEventSearch,
) -> Result<Vec<ProjectLinkableEvent>, String> {
    let pool = connect_sqlite(app, db_url).await?;
    relationship_commands::search_linkable_events(&pool, search).await
}
