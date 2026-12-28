//! Quick note files of a vault, stored and read on the blocking threads of a runtime. The caller
//! names the vault root. A root that also holds the permit to write the vault keeps it until the
//! file is stored.

use std::path::{Path, PathBuf};

use serde::Serialize;
use tokio::runtime::Handle;

use crate::images::{self, QuickNoteImage, QuickNoteImageError, QuickNoteImageFile};
use crate::recordings::{self, QuickNoteRecordingError, QuickNoteRecordingFile};

/// Stores image `bytes` in the vault and returns the reference a note saves.
pub async fn store_image(
    runtime: &Handle,
    vault_root: impl AsRef<Path> + Send + 'static,
    bytes: Vec<u8>,
) -> Result<QuickNoteImage, QuickNoteImageError> {
    blocking(runtime, move || {
        images::import_image(vault_root.as_ref(), &bytes)
    })
    .await
}

/// Reads a verified image file of the vault.
pub async fn read_image(
    runtime: &Handle,
    vault_root: PathBuf,
    file: QuickNoteImageFile,
) -> Result<Vec<u8>, QuickNoteImageError> {
    blocking(runtime, move || images::read_image(&vault_root, &file)).await
}

/// Saves a copy of an image of the vault at `vault_root` as `target`, a file the user picked.
/// The caller resolves the vault before asking for the file, so the copy comes from the vault
/// that was active then.
pub async fn save_image_copy(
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

/// Stores recorded audio in the vault and returns the file a note references.
pub async fn store_recording(
    runtime: &Handle,
    vault_root: impl AsRef<Path> + Send + 'static,
    bytes: Vec<u8>,
) -> Result<QuickNoteRecordingFile, QuickNoteRecordingError> {
    blocking(runtime, move || {
        recordings::import_recording(vault_root.as_ref(), &bytes)
    })
    .await
}

/// Reads a verified recording file of the vault.
pub async fn read_recording(
    runtime: &Handle,
    vault_root: PathBuf,
    file: QuickNoteRecordingFile,
) -> Result<Vec<u8>, QuickNoteRecordingError> {
    blocking(runtime, move || {
        recordings::read_recording(&vault_root, &file)
    })
    .await
}

/// Images a picker imported, and how many picked files were left out.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickNoteImagePick {
    pub images: Vec<QuickNoteImage>,
    pub rejected: Vec<QuickNoteImageRejection>,
    pub skipped: usize,
}

/// A picked file that could not be imported.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickNoteImageRejection {
    pub file_name: String,
    pub error: QuickNoteImageError,
}

/// Imports up to `limit` local image files, reporting the rest as skipped. The vault root is only
/// asked for when there is a file to import.
pub async fn import_image_files<Root: AsRef<Path> + Send + 'static>(
    runtime: &Handle,
    vault_root: impl FnOnce() -> Result<Root, String>,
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
    let vault_root = vault_root()?;
    blocking(runtime, move || {
        for path in paths.iter().take(limit) {
            // A file that cannot be read is reported like any other refused file; only a failed
            // vault write stops the import.
            let imported = images::read_image_source(path)
                .map(|bytes| images::import_image(vault_root.as_ref(), &bytes));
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

fn display_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Runs file work on the blocking threads of `runtime`.
pub async fn blocking<T, E>(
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
