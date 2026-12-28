use ganbaru_projects::guarded;
use ganbaru_projects::lifecycle::ProjectLifecycleChange;
use ganbaru_projects::project_commands;
use ganbaru_projects::{ProjectCreate, ProjectUpdate, ProjectsMutationRows};
use tauri::{AppHandle, Runtime};

use super::authority_changes;
use crate::db::connect_sqlite;
use crate::vault;
use ganbaru_chat_services::project_deletion;

#[tauri::command]
pub async fn projects_create_project<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    project: ProjectCreate,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app.clone(), db_url).await?;
    let vault_root = vault::active_writable_vault_path(&app)?;
    project_commands::create_project(&pool, &vault_root, project).await
}

#[tauri::command]
pub async fn projects_update_project<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    project: ProjectUpdate,
) -> Result<ProjectsMutationRows, String> {
    let authority = authority_changes::of(&app)?;
    let pool = connect_sqlite(app.clone(), db_url).await?;
    let vault_root = vault::active_writable_vault_path(&app)?;
    let mutation = guarded::projects::update_project(&pool, &vault_root, project).await?;
    // An update may move the project to another group, which changes the scope of its Chat runs.
    authority.scope_changed();
    Ok(mutation)
}

/// Moves a project between active, hidden, and archived, refused when it left `expected`.
#[tauri::command]
pub async fn projects_set_project_lifecycle<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    change: ProjectLifecycleChange,
) -> Result<ProjectsMutationRows, String> {
    let authority = authority_changes::of(&app)?;
    let pool = connect_sqlite(app.clone(), db_url).await?;
    vault::active_writable_vault_path(&app)?;
    let mutation = guarded::projects::set_project_lifecycle(&pool, change).await?;
    // Archiving a project ends the live authority of its Chat runs.
    authority.scope_changed();
    Ok(mutation)
}

#[tauri::command]
pub async fn projects_update_notes_settings<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    project_id: String,
    notes_default_open_mode: Option<String>,
    notes_history_retention_days: Option<i64>,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app, db_url).await?;
    guarded::projects::update_notes_settings(
        &pool,
        project_id,
        notes_default_open_mode,
        notes_history_retention_days,
    )
    .await
}

/// Deletes a project with what it owns, its Notes pages included, then removes the managed Chat
/// files its rows named. Its Calendar events stay without a project, and its managed working
/// folder stays on disk.
#[tauri::command]
pub async fn projects_delete_project<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    project_id: String,
) -> Result<ProjectsMutationRows, String> {
    let authority = authority_changes::of(&app)?;
    let pool = connect_sqlite(app.clone(), db_url).await?;
    let vault_root = vault::active_writable_vault_path(&app)?;
    project_deletion::delete_project(&pool, &vault_root, &project_id, || {
        authority.authorizations_removed()
    })
    .await
}
