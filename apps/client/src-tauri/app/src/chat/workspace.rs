//! Tauri device-state integration for project working folders.

pub mod commands;
pub mod files;
pub mod observer;

use crate::chat::context::{ChatStore, Workspaces};
use ganbaru_chat_contracts::models::{
    ChatError, ChatErrorCode, ChatResult, ProjectWorkingFolderId,
};
use ganbaru_working_folders::ProjectWorkingFolderBindingState;
use sqlx::SqlitePool;
use std::path::Path;

pub use ganbaru_chat::workspace::*;

/// Binds a managed working folder on this device when it has no binding yet, at the folder this
/// vault claims for it inside `projects/`, creating the folder when missing. An existing binding
/// is kept; [`commands::projects_recreate_managed_working_folder`] drops it to bind again.
pub async fn ensure_managed_working_folder_binding(
    store: &ChatStore,
    pool: &SqlitePool,
    working_folder: &ProjectWorkingFolder,
) -> ChatResult<()> {
    if working_folder.kind != WorkingFolderKind::Managed {
        return Ok(());
    }
    let existing = store
        .vault()
        .working_folder_scope()
        .map_err(device_state_error)?
        .bindings
        .contains_key(&working_folder.id);
    if existing {
        return Ok(());
    }
    let vault_root = store
        .vault()
        .writable_vault_path()
        .map_err(device_state_error)?;
    let folder_name = ganbaru_projects::managed_folders::claim_managed_folder(
        pool,
        &vault_root,
        working_folder.id.as_str(),
    )
    .await
    .map_err(|message| {
        eprintln!(
            "Managed working folder {} could not be claimed: {message}",
            working_folder.id
        );
        ChatError::new(
            ChatErrorCode::Persistence,
            "The managed project working folder could not be assigned inside the active Ganbaru folder",
            true,
        )
    })?;
    let folder_path =
        ganbaru_working_folders::resolve_managed_project_folder(&vault_root, &folder_name)
            .map_err(|_| {
        ChatError::new(
            ChatErrorCode::Permission,
            "The managed project working folder could not be created inside the active Ganbaru folder",
            true,
        )
    })?;
    let (_, binding) = prepare_workspace_binding(working_folder, &folder_path)?;
    store_active_device_binding(store, &working_folder.id, binding).map(|_| ())
}

pub fn validate_external_folder_outside_vault(
    store: &ChatStore,
    selected_path: &Path,
) -> ChatResult<()> {
    let selected = canonical_existing_directory(selected_path)?;
    let vault_root = store.vault().vault_path().map_err(device_state_error)?;
    if paths_overlap(&selected, &vault_root) {
        return Err(ChatError::validation(
            "workingFolderPath",
            "External project working folders cannot overlap the active Ganbaru folder",
        ));
    }
    Ok(())
}

/// Stores this device's binding for a working folder and returns whether it replaced a
/// binding to another directory, which also drops the folder's trust decision.
pub fn store_active_device_binding(
    store: &ChatStore,
    working_folder_id: &ProjectWorkingFolderId,
    binding: ProjectWorkingFolderBindingState,
) -> ChatResult<bool> {
    store
        .vault()
        .update_working_folder_scope(|scope| {
            let previous = scope.bindings.insert(working_folder_id.clone(), binding);
            let rebound = previous.is_some_and(|previous| {
                scope
                    .bindings
                    .get(working_folder_id)
                    .is_some_and(|current| {
                        current.canonical_path != previous.canonical_path
                            || current.filesystem_identity != previous.filesystem_identity
                    })
            });
            if rebound {
                scope.trust.remove(working_folder_id);
            }
            Ok(rebound)
        })
        .map_err(device_state_error)
}

pub fn remove_active_device_binding(
    workspaces: &Workspaces,
    working_folder_id: &ProjectWorkingFolderId,
) -> ChatResult<()> {
    workspaces
        .store()
        .vault()
        .update_working_folder_scope(|scope| {
            scope.bindings.remove(working_folder_id);
            scope.trust.remove(working_folder_id);
            Ok(())
        })
        .map_err(device_state_error)?;
    // An unbound folder's preview logins and site data go with its binding. The unbind has
    // already happened, so a cleanup failure is reported without undoing it.
    #[cfg(desktop)]
    if let Err(error) = workspaces
        .browser()
        .discard_preview_data(std::slice::from_ref(working_folder_id))
    {
        eprintln!(
            "Could not discard Chat preview data for an unbound working folder: {}",
            error.message
        );
    }
    Ok(())
}

fn paths_overlap(left: &Path, right: &Path) -> bool {
    left == right || left.starts_with(right) || right.starts_with(left)
}

fn device_state_error(_error: String) -> ChatError {
    ChatError::new(
        ChatErrorCode::Persistence,
        "Chat device state could not be updated",
        true,
    )
}

#[cfg(test)]
mod tests {
    use super::paths_overlap;
    use std::path::Path;

    #[test]
    fn external_folder_overlap_rejects_vault_ancestors_descendants_and_identity() {
        let vault = Path::new("data").join("Ganbaru");
        let vault = vault.as_path();
        assert!(paths_overlap(vault, vault));
        assert!(paths_overlap(Path::new("data"), vault));
        assert!(paths_overlap(&vault.join("projects").join("repo"), vault));
        assert!(!paths_overlap(Path::new("work/repo"), vault));
    }
}
