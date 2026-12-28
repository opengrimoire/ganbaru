//! Where this installation keeps the device-local sync state of its vaults: the files of each
//! vault and the store of the sync private keys.

use ganbaru_sync_replica::service::SYNC_DIRECTORY;
use ganbaru_sync_replica::writer::{SyncFiles, SyncKeyStore};
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, Runtime};

/// The directory of device-local sync files, created on first use.
fn directory<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    let directory = super::app_config_dir(app)?.join(SYNC_DIRECTORY);
    std::fs::create_dir_all(&directory)
        .map_err(|error| format!("create sync directory: {error}"))?;
    Ok(directory)
}

/// Device-local sync files of `vault_id`.
pub(crate) fn sync_files<R: Runtime>(
    app: &AppHandle<R>,
    vault_id: &str,
) -> Result<SyncFiles, String> {
    SyncFiles::new(directory(app)?, vault_id)
}

/// The store of this installation's sync private keys: the operating-system keyring.
#[cfg(desktop)]
pub(crate) fn key_store<R: Runtime>(app: &AppHandle<R>) -> Result<Arc<dyn SyncKeyStore>, String> {
    Ok(Arc::new(ganbaru_sync_replica::writer::KeyringStore::new(
        super::ensure_device_id(app)?,
    )))
}

/// The store of this installation's sync private keys: files sealed with the platform key.
#[cfg(mobile)]
pub(crate) fn key_store<R: Runtime>(app: &AppHandle<R>) -> Result<Arc<dyn SyncKeyStore>, String> {
    Ok(Arc::new(ganbaru_sync_replica::writer::FileKeyStore::new(
        directory(app)?,
        super::ensure_device_id(app)?,
        super::process_managers::process_managers().key_wrapper(),
    )))
}
