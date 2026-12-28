//! Quick notes work that needs more than one pool: files of the active vault, the vault identity,
//! and the device names. It reaches the vault through [`VaultAccess`], so every host shares it.

use ganbaru_quick_notes::{
    QuickNoteConflictError, QuickNoteConflictRead, QuickNoteConflictResolution,
    QuickNoteConflictResolved, QuickNoteImage, QuickNoteImageError, QuickNoteImageFile,
    QuickNoteRecordingError, QuickNoteRecordingFile, images, recordings,
};
use ganbaru_sync_network::pairing::PairingManager;
#[cfg(desktop)]
use serde::Serialize;
#[cfg(desktop)]
use std::path::{Path, PathBuf};
use tokio::runtime::Handle;

use crate::vault::WritableVaultPath;
use crate::vault::access::{AuthorizedDatabase, VaultAccess};

/// The conflicts of the note `id`, with every version and the device that wrote it. `pairing`
/// knows the names of the other devices.
pub(super) async fn conflict(
    vault: &VaultAccess,
    pairing: &PairingManager,
    database: AuthorizedDatabase,
    id: &str,
) -> Result<QuickNoteConflictRead, QuickNoteConflictError> {
    let vault_id = vault.vault_id()?;
    let devices = crate::vault::devices::read_with(vault.device_id()?, pairing);
    let pool = vault.open(database).await?;
    ganbaru_quick_notes::conflict_from_pool(&pool, &vault_id, &devices, id).await
}

/// Resolves a title or body conflict by keeping the displayed version, using another one, or
/// keeping both in separate notes.
pub(super) async fn resolve_conflict(
    vault: &VaultAccess,
    database: AuthorizedDatabase,
    resolution: QuickNoteConflictResolution,
) -> Result<QuickNoteConflictResolved, QuickNoteConflictError> {
    let vault_id = vault.vault_id()?;
    let now_ms = ganbaru_sync_replica::now_ms()?;
    let pool = vault.open(database).await?;
    ganbaru_quick_notes::resolve_from_pool(&pool, &vault_id, resolution, now_ms).await
}

/// Stores image `bytes` in the active vault and returns the reference a note saves.
pub(super) async fn import_image(
    vault: &VaultAccess,
    bytes: Vec<u8>,
) -> Result<QuickNoteImage, QuickNoteImageError> {
    let vault_root = vault.writable_vault_path()?;
    store_image(vault.runtime(), vault_root, bytes).await
}

/// Stores image `bytes` under a vault path the caller already holds for writing, so a
/// replacement that starts in between waits for the image.
pub(super) async fn store_image(
    runtime: &Handle,
    vault_root: WritableVaultPath,
    bytes: Vec<u8>,
) -> Result<QuickNoteImage, QuickNoteImageError> {
    blocking(runtime, move || images::import_image(&vault_root, &bytes)).await
}

/// Reads a verified image file of the active vault.
pub(super) async fn read_image(
    vault: &VaultAccess,
    file: QuickNoteImageFile,
) -> Result<Vec<u8>, QuickNoteImageError> {
    let vault_root = vault.vault_path()?;
    blocking(vault.runtime(), move || {
        images::read_image(&vault_root, &file)
    })
    .await
}

/// Saves a copy of an image of the vault at `vault_root` as `target`, a file the user picked.
/// The caller resolves the vault before asking for the file, so the copy comes from the vault
/// that was active then.
#[cfg(desktop)]
pub(super) async fn save_image_copy(
    runtime: &Handle,
    vault_root: PathBuf,
    file: QuickNoteImageFile,
    target: PathBuf,
) -> Result<(), QuickNoteImageError> {
    blocking(runtime, move || {
        let bytes = images::read_image(&vault_root, &file)?;
        std::fs::write(&target, bytes)
            .map_err(|error| QuickNoteImageError::Failed(format!("save image: {error}")))
    })
    .await
}

/// Stores recorded audio in the active vault and returns the file a note references.
pub(super) async fn import_recording(
    vault: &VaultAccess,
    bytes: Vec<u8>,
) -> Result<QuickNoteRecordingFile, QuickNoteRecordingError> {
    let vault_root = vault.writable_vault_path()?;
    blocking(vault.runtime(), move || {
        recordings::import_recording(&vault_root, &bytes)
    })
    .await
}

/// Reads a verified recording file of the active vault.
pub(super) async fn read_recording(
    vault: &VaultAccess,
    file: QuickNoteRecordingFile,
) -> Result<Vec<u8>, QuickNoteRecordingError> {
    let vault_root = vault.vault_path()?;
    blocking(vault.runtime(), move || {
        recordings::read_recording(&vault_root, &file)
    })
    .await
}

/// Images a picker imported, and how many picked files were left out.
#[cfg(desktop)]
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickNoteImagePick {
    pub(super) images: Vec<QuickNoteImage>,
    pub(super) rejected: Vec<QuickNoteImageRejection>,
    pub(super) skipped: usize,
}

/// A picked file that could not be imported.
#[cfg(desktop)]
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickNoteImageRejection {
    pub(super) file_name: String,
    pub(super) error: QuickNoteImageError,
}

/// Imports up to `limit` local image files, reporting the rest as skipped.
#[cfg(desktop)]
pub(super) async fn import_image_files(
    vault: &VaultAccess,
    paths: Vec<PathBuf>,
    limit: usize,
) -> Result<QuickNoteImagePick, QuickNoteImageError> {
    let limit = limit.min(images::MAX_IMAGES);
    let mut pick = QuickNoteImagePick {
        skipped: paths.len().saturating_sub(limit),
        ..QuickNoteImagePick::default()
    };
    if paths.is_empty() {
        return Ok(pick);
    }
    let vault_root = vault.writable_vault_path()?;
    blocking(vault.runtime(), move || {
        for path in paths.iter().take(limit) {
            // A file that cannot be read is reported like any other refused file; only a failed
            // vault write stops the import.
            let imported = images::read_image_source(path)
                .map(|bytes| images::import_image(&vault_root, &bytes));
            match imported {
                Ok(Ok(image)) => pick.images.push(image),
                Ok(Err(QuickNoteImageError::Failed(message))) => {
                    return Err(QuickNoteImageError::Failed(message));
                }
                Ok(Err(error)) | Err(error) => pick.rejected.push(QuickNoteImageRejection {
                    file_name: display_name(path),
                    error,
                }),
            }
        }
        Ok(pick)
    })
    .await
}

#[cfg(desktop)]
fn display_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Runs file work on the blocking threads of `runtime`.
pub(super) async fn blocking<T, E>(
    runtime: &Handle,
    work: impl FnOnce() -> Result<T, E> + Send + 'static,
) -> Result<T, E>
where
    T: Send + 'static,
    E: From<String> + Send + 'static,
{
    runtime
        .spawn_blocking(work)
        .await
        .map_err(|error| E::from(format!("Quick notes task failed: {error}")))?
}

#[cfg(test)]
mod tests;
