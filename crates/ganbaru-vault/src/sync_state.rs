//! Where this installation keeps the device-local sync state of its vaults: the files of each
//! vault and the store of the sync private keys.

use super::access::VaultAccess;
use ganbaru_sync_replica::service::SYNC_DIRECTORY;
use ganbaru_sync_replica::writer::{SyncFiles, SyncKeyStore};
use std::path::PathBuf;
use std::sync::Arc;

impl VaultAccess {
    /// Device-local sync files of `vault_id`.
    pub fn sync_files(&self, vault_id: &str) -> Result<SyncFiles, String> {
        SyncFiles::new(self.sync_directory()?, vault_id)
    }

    /// The store of this installation's sync private keys: the operating-system keyring, unless the
    /// host supplied one.
    #[cfg(desktop)]
    pub fn sync_keys(&self) -> Result<Arc<dyn SyncKeyStore>, String> {
        if let Some(keys) = &self.sync_keys {
            return Ok(Arc::clone(keys));
        }
        Ok(Arc::new(ganbaru_sync_replica::writer::KeyringStore::new(
            self.device_id()?,
        )))
    }

    /// The store of this installation's sync private keys: files sealed with the platform key,
    /// unless the host supplied one.
    #[cfg(mobile)]
    pub fn sync_keys(&self) -> Result<Arc<dyn SyncKeyStore>, String> {
        if let Some(keys) = &self.sync_keys {
            return Ok(Arc::clone(keys));
        }
        Ok(Arc::new(ganbaru_sync_replica::writer::FileKeyStore::new(
            self.sync_directory()?,
            self.device_id()?,
            super::process_managers::process_managers().key_wrapper(),
        )))
    }

    /// The directory of device-local sync files, created on first use.
    fn sync_directory(&self) -> Result<PathBuf, String> {
        let directory = self.config_dir().join(SYNC_DIRECTORY);
        std::fs::create_dir_all(&directory)
            .map_err(|error| format!("create sync directory: {error}"))?;
        Ok(directory)
    }
}
