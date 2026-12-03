use ganbaru_projects::relationship_commands;
use ganbaru_projects::shared_writes::SharedWrite;
use ganbaru_projects::task_people::{self, TaskPersonRole};
use ganbaru_projects::{
    ProjectLinkableEvent, ProjectLinkableEventSearch, ProjectTaskDependencyCreate,
    ProjectTaskEventLinkCreate, ProjectTaskTagLinkCreate, ProjectsMutationRows,
};
use ganbaru_sync::manifest::vault::projects::{
    ASSIGNEES_TABLE, DEPENDENCIES_TABLE, REVIEWERS_TABLE, TAG_LINKS_TABLE, TASKS_TABLE,
};
use ganbaru_sync_contracts::TableId;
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

/// Assigns a person to a task. The person must hold access to the task's project, see
/// [`guard::require_assignable`].
#[tauri::command]
pub async fn projects_assign_task_person<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    task_id: String,
    person_id: String,
) -> Result<ProjectsMutationRows, String> {
    add_task_person(app, db_url, TaskPersonRole::Assignee, task_id, person_id).await
}

/// Takes a person off a task, whether or not they still hold access to its project.
#[tauri::command]
pub async fn projects_unassign_task_person<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    task_id: String,
    person_id: String,
) -> Result<ProjectsMutationRows, String> {
    remove_task_person(app, db_url, TaskPersonRole::Assignee, task_id, person_id).await
}

/// Adds a reviewer to a task. A reviewer follows the rules of an assignee, see
/// [`guard::require_assignable`].
#[tauri::command]
pub async fn projects_add_task_reviewer<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    task_id: String,
    person_id: String,
) -> Result<ProjectsMutationRows, String> {
    add_task_person(app, db_url, TaskPersonRole::Reviewer, task_id, person_id).await
}

/// Takes a reviewer off a task, whether or not they still hold access to its project.
#[tauri::command]
pub async fn projects_remove_task_reviewer<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    task_id: String,
    person_id: String,
) -> Result<ProjectsMutationRows, String> {
    remove_task_person(app, db_url, TaskPersonRole::Reviewer, task_id, person_id).await
}

/// The replicated table that holds the people of `role`.
fn people_table(role: TaskPersonRole) -> TableId {
    match role {
        TaskPersonRole::Assignee => ASSIGNEES_TABLE,
        TaskPersonRole::Reviewer => REVIEWERS_TABLE,
    }
}

/// Adds a person who may be assigned in the task's project to the task in `role`.
async fn add_task_person<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    role: TaskPersonRole,
    task_id: String,
    person_id: String,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app, db_url).await?;
    guard::require(
        &pool,
        &[SharedWrite::under(
            people_table(role),
            TASKS_TABLE,
            &task_id,
        )],
    )
    .await?;
    guard::require_assignable(&pool, &task_id, &person_id).await?;
    task_people::add_task_person(&pool, role, task_id, person_id).await
}

/// Takes a person out of `role` on a task.
async fn remove_task_person<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    role: TaskPersonRole,
    task_id: String,
    person_id: String,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app, db_url).await?;
    guard::require(
        &pool,
        &[SharedWrite::under(
            people_table(role),
            TASKS_TABLE,
            &task_id,
        )],
    )
    .await?;
    task_people::remove_task_person(&pool, role, task_id, person_id).await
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
