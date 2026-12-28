//! The handle through which a service reaches the active vault without a user interface runtime.

use crate::db::{DatabaseState, DatabaseTarget, pools as db, resolved_vault::ActiveVault};
use crate::write_fence::VaultWriteFence;
use crate::{VaultAppState, WritableVaultPath};
use ganbaru_sync_replica::writer::SyncKeyStore;
use sqlx::SqlitePool;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::runtime::Handle;

mod working_folders;

/// Access to the active vault of one app config directory.
///
/// A service holds this handle and opens a pool for each operation. It never stores a pool: a
/// stored pool would survive a vault change and block a replacement. Every open passes the
/// connection gate and the process vault lock. Clones share the same registry and write fence.
#[derive(Clone)]
pub struct VaultAccess {
    config_dir: Arc<Path>,
    pools: DatabaseState,
    write_fence: VaultWriteFence,
    runtime: Handle,
    pub(crate) sync_keys: Option<Arc<dyn SyncKeyStore>>,
}

/// A database that a command may use, after the check against the process selection. Only
/// [`VaultAccess::authorize`] makes one.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AuthorizedDatabase(DatabaseTarget);

impl VaultAccess {
    /// Access to the active vault recorded in `config_dir`, through the pools and the write fence
    /// of this process. Services start their background work on `runtime`.
    pub fn new(
        config_dir: &Path,
        pools: DatabaseState,
        write_fence: VaultWriteFence,
        runtime: Handle,
    ) -> Self {
        Self {
            config_dir: config_dir.into(),
            pools,
            write_fence,
            runtime,
            sync_keys: None,
        }
    }

    /// The same access with the sync private keys in `keys` instead of the store of the platform.
    pub fn with_sync_keys(self, keys: Arc<dyn SyncKeyStore>) -> Self {
        Self {
            sync_keys: Some(keys),
            ..self
        }
    }

    /// The app config directory with the device-local state.
    pub fn config_dir(&self) -> &Path {
        &self.config_dir
    }

    /// The runtime for background work. Unlike `tokio::spawn`, it also works from a thread
    /// outside a runtime.
    pub fn runtime(&self) -> &Handle {
        &self.runtime
    }

    /// The managed write fence of this process.
    pub fn write_fence(&self) -> &VaultWriteFence {
        &self.write_fence
    }

    /// Checks the database `db_url` that a client names. The URL is an assertion, never a choice:
    /// a database other than the one this process selected is refused before any open.
    pub fn authorize(&self, db_url: &str) -> Result<AuthorizedDatabase, String> {
        db::authorize_target(db_url).map(AuthorizedDatabase)
    }

    /// Opens an authorized database for one operation.
    pub async fn open(&self, database: AuthorizedDatabase) -> Result<SqlitePool, String> {
        match database.0 {
            DatabaseTarget::Vault => self.connect().await,
            DatabaseTarget::Benchmark => {
                db::connect_benchmark_in(&self.pools, &self.config_dir).await
            }
        }
    }

    /// Opens the active vault for work that no client named a database for.
    pub async fn connect(&self) -> Result<SqlitePool, String> {
        db::connect_vault_in(&self.pools, &self.config_dir).await
    }

    /// Opens the active vault and names the vault that its pool belongs to.
    pub async fn connect_active(&self) -> Result<ActiveVault, String> {
        db::connect_active_vault_in(&self.pools, &self.config_dir).await
    }

    /// Closes every pool of this process, for a transition that holds the connection gate.
    pub async fn close_pools(&self) -> Result<(), String> {
        self.pools.close_all().await
    }

    /// The id of the active vault.
    pub fn vault_id(&self) -> Result<String, String> {
        crate::active_vault_id_in(&self.config_dir)
    }

    /// The root folder of the active vault.
    pub fn vault_path(&self) -> Result<PathBuf, String> {
        crate::active_vault_path_in(&self.config_dir)
    }

    /// The root folder of the active vault, with a permit for one managed write.
    pub fn writable_vault_path(&self) -> Result<WritableVaultPath, String> {
        crate::writable_vault_path_in(&self.config_dir, &self.write_fence)
    }

    /// The device-local app state.
    pub fn app_state(&self) -> Result<Arc<VaultAppState>, String> {
        crate::read_app_state_in(&self.config_dir)
    }

    /// Changes the device-local app state through `change` and saves it.
    pub fn update_app_state<T>(
        &self,
        change: impl FnOnce(&mut VaultAppState) -> Result<T, String>,
    ) -> Result<T, String> {
        crate::update_app_state_in(&self.config_dir, change)
    }

    /// The stable identifier of this installation, created on first use.
    pub fn device_id(&self) -> Result<String, String> {
        crate::ensure_device_id_in(&self.config_dir)
    }
}

#[cfg(test)]
mod tests;
