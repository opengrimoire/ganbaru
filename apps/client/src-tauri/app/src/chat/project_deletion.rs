//! Deletion of a project with the Notes pages and Chat conversations it owns.

#[cfg(desktop)]
use ganbaru_chat::repository::project_files;
use ganbaru_projects::{ProjectsMutationRows, project_commands};
use sqlx::SqlitePool;
#[cfg(desktop)]
use std::path::Path;

/// Deletes a project with its Notes pages, then calls `wake` to start the access revocation
/// drain: the cascade removes the project's Chat conversations with the authorizations and runs
/// that targeted them, so only the drain's orphaned run sweep can stop those runs.
pub(crate) async fn delete_project_and_wake(
    pool: &SqlitePool,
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
pub(crate) async fn remove_deleted_project_chat_files(
    pool: &SqlitePool,
    vault_root: &Path,
    paths: &[String],
) {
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
