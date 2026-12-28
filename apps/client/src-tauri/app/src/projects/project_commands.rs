#[cfg(desktop)]
use ganbaru_chat::repository::project_files;
use ganbaru_projects::lifecycle::{self, ProjectLifecycleChange};
use ganbaru_projects::project_commands;
use ganbaru_projects::{ProjectCreate, ProjectUpdate, ProjectsMutationRows};
use ganbaru_sync::manifest::vault::projects::PROJECTS_TABLE;
#[cfg(desktop)]
use sqlx::SqlitePool;
#[cfg(desktop)]
use std::path::Path;
use tauri::{AppHandle, Runtime};

use super::{authority_changes, guard};
use crate::db::connect_sqlite;
use crate::vault;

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
    guard::require_request(&pool, &project).await?;
    let mutation = project_commands::update_project(&pool, &vault_root, project).await?;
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
    guard::require_row(&pool, PROJECTS_TABLE, &change.project_id).await?;
    let mutation = lifecycle::set_project_lifecycle(&pool, change).await?;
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
    guard::require_row(&pool, PROJECTS_TABLE, &project_id).await?;
    project_commands::update_notes_settings(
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
    #[cfg(mobile)]
    let _ = vault_root;
    #[cfg(desktop)]
    let chat_files =
        project_files::managed_file_paths_of_projects(&pool, std::slice::from_ref(&project_id))
            .await
            .map_err(|error| format!("list Chat files of the project: {}", error.message))?;
    guard::require_row(&pool, PROJECTS_TABLE, &project_id).await?;
    ganbaru_notes::guard::require_project_delete(&pool, &project_id).await?;
    let mutation =
        delete_project_and_wake(&pool, &project_id, || authority.authorizations_removed()).await?;
    #[cfg(desktop)]
    remove_deleted_project_chat_files(&pool, &vault_root, &chat_files).await;
    Ok(mutation)
}

/// Deletes a project with its Notes pages, then calls `wake` to start the access revocation drain: the cascade
/// removes the project's Chat conversations with the authorizations and runs that targeted them,
/// so only the drain's orphaned run sweep can stop those runs.
pub(crate) async fn delete_project_and_wake(
    pool: &sqlx::SqlitePool,
    project_id: &str,
    wake: impl FnOnce(),
) -> Result<ProjectsMutationRows, String> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|error| format!("begin project delete: {error}"))?;
    ganbaru_notes::writes::delete_project_pages_tx(&mut tx, project_id).await?;
    let mutation = project_commands::delete_project_tx(&mut tx, project_id).await?;
    tx.commit()
        .await
        .map_err(|error| format!("commit project delete: {error}"))?;
    wake();
    Ok(mutation)
}

/// Removes the managed Chat files of a deleted project. The deletion has already committed, so a
/// file that cannot be removed is reported and left for manual cleanup instead of failing the
/// command. Mobile builds have no Chat repository, so files a vault carried to a phone stay
/// until a desktop deletes them.
#[cfg(desktop)]
async fn remove_deleted_project_chat_files(pool: &SqlitePool, vault_root: &Path, paths: &[String]) {
    match project_files::remove_unreferenced_managed_files(pool, vault_root, paths).await {
        Ok(failures) => {
            for failure in failures {
                eprintln!(
                    "Could not remove Chat file {} of a deleted project: {}",
                    failure.managed_relative_path, failure.reason
                );
            }
        }
        Err(error) => eprintln!(
            "Could not check Chat files of a deleted project: {}",
            error.message
        ),
    }
}
