use ganbaru_projects::event_defaults::save_event_defaults;
use ganbaru_projects::lifecycle::{self, SectionLifecycleChange};
use ganbaru_projects::shared_writes::SharedWrite;
use ganbaru_projects::structure_commands;
use ganbaru_projects::{
    EventDefaultsSave, GroupProjectReorder, ProjectGroupCreate, ProjectGroupReorder,
    ProjectGroupUpdate, ProjectPriorityCreate, ProjectPriorityUpdate, ProjectSectionCreate,
    ProjectSectionUpdate, ProjectStatusCreate, ProjectStatusUpdate, ProjectTagCreate,
    ProjectTagUpdate, ProjectsMutationRows,
};
use ganbaru_sync::manifest::vault::projects::{
    PRIORITIES_TABLE, SECTIONS_TABLE, STATUSES_TABLE, TAG_LINKS_TABLE, TAGS_TABLE,
};
use tauri::{AppHandle, Runtime};

use super::guard;
use crate::db::connect_sqlite;
use crate::vault;

#[tauri::command]
pub async fn projects_create_group<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    group: ProjectGroupCreate,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app.clone(), db_url).await?;
    let vault_root = vault::active_writable_vault_path(&app)?;
    structure_commands::create_group(&pool, &vault_root, group).await
}

#[tauri::command]
pub async fn projects_update_group<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    group: ProjectGroupUpdate,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app.clone(), db_url).await?;
    let vault_root = vault::active_writable_vault_path(&app)?;
    structure_commands::update_group(&pool, &vault_root, group).await
}

/// Deletes a group. Its projects stay with everything they own and move outside every group.
#[tauri::command]
pub async fn projects_delete_group<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    group_id: String,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app.clone(), db_url).await?;
    vault::active_writable_vault_path(&app)?;
    structure_commands::delete_group(&pool, group_id).await
}

/// Saves the event defaults of a group, or of events without a project when no group is named.
#[tauri::command]
pub async fn projects_save_event_defaults<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    defaults: EventDefaultsSave,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app, db_url).await?;
    save_event_defaults(&pool, defaults).await
}
#[tauri::command]
pub async fn projects_set_group_collapsed<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    group_id: String,
    collapsed: bool,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app, db_url).await?;
    structure_commands::set_group_collapsed(&pool, group_id, collapsed).await
}

#[tauri::command]
pub async fn projects_create_section<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    section: ProjectSectionCreate,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app, db_url).await?;
    guard::require_request(&pool, &section).await?;
    structure_commands::create_section(&pool, section).await
}

#[tauri::command]
pub async fn projects_update_section<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    section: ProjectSectionUpdate,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app, db_url).await?;
    guard::require_request(&pool, &section).await?;
    structure_commands::update_section(&pool, section).await
}

/// Hides, archives, or restores a section, refused when it left the state the caller read.
#[tauri::command]
pub async fn projects_set_section_lifecycle<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    change: SectionLifecycleChange,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app, db_url).await?;
    guard::require_row(&pool, SECTIONS_TABLE, &change.section_id).await?;
    lifecycle::set_section_lifecycle(&pool, change).await
}

#[tauri::command]
pub async fn projects_create_status<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    status: ProjectStatusCreate,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app, db_url).await?;
    guard::require_request(&pool, &status).await?;
    structure_commands::create_status(&pool, status).await
}

#[tauri::command]
pub async fn projects_update_status<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    status: ProjectStatusUpdate,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app, db_url).await?;
    guard::require_request(&pool, &status).await?;
    structure_commands::update_status(&pool, status).await
}

#[tauri::command]
pub async fn projects_delete_status<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    status_id: String,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app, db_url).await?;
    guard::require_row(&pool, STATUSES_TABLE, &status_id).await?;
    structure_commands::delete_status(&pool, status_id).await
}

#[tauri::command]
pub async fn projects_create_priority<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    priority: ProjectPriorityCreate,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app, db_url).await?;
    guard::require_request(&pool, &priority).await?;
    structure_commands::create_priority(&pool, priority).await
}

#[tauri::command]
pub async fn projects_update_priority<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    priority: ProjectPriorityUpdate,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app, db_url).await?;
    guard::require_request(&pool, &priority).await?;
    structure_commands::update_priority(&pool, priority).await
}

#[tauri::command]
pub async fn projects_delete_priority<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    project_id: String,
    priority_id: String,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app, db_url).await?;
    guard::require_in_project(&pool, PRIORITIES_TABLE, &project_id).await?;
    structure_commands::delete_priority(&pool, project_id, priority_id).await
}

#[tauri::command]
pub async fn projects_create_tag<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    tag: ProjectTagCreate,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app, db_url).await?;
    guard::require_request(&pool, &tag).await?;
    structure_commands::create_tag(&pool, tag).await
}

#[tauri::command]
pub async fn projects_update_tag<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    tag: ProjectTagUpdate,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app, db_url).await?;
    guard::require_request(&pool, &tag).await?;
    structure_commands::update_tag(&pool, tag).await
}

#[tauri::command]
pub async fn projects_delete_tag<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    tag_id: String,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app, db_url).await?;
    guard::require(
        &pool,
        &[
            SharedWrite::row(TAGS_TABLE, &tag_id),
            SharedWrite::under(TAG_LINKS_TABLE, TAGS_TABLE, &tag_id),
        ],
    )
    .await?;
    structure_commands::delete_tag(&pool, tag_id).await
}

#[tauri::command]
pub async fn projects_reorder_groups<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    reorder: ProjectGroupReorder,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app, db_url).await?;
    structure_commands::reorder_groups(&pool, reorder).await
}

#[tauri::command]
pub async fn projects_reorder_group_projects<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    reorder: GroupProjectReorder,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app, db_url).await?;
    structure_commands::reorder_group_projects(&pool, reorder).await
}
