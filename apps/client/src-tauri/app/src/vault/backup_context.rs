//! What backup, restore, and vault replacement need from their host.

use super::access::VaultAccess;
use super::encrypted_backup::StagedRebuild;
use super::transitions::VaultTransitions;
use ganbaru_sync_network::pairing::PairingManager;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;

/// A later answer of the person or of the platform's document storage.
pub(crate) type DocumentAnswer<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, String>> + Send + 'a>>;

/// The folders of this installation that backups use. Each keeps the reason it is unknown, which
/// only the operation that needs the folder reports.
#[derive(Clone)]
pub(crate) struct BackupPlaces {
    /// The folder a vault uses when the person chose none.
    #[cfg_attr(target_os = "ios", allow(dead_code))]
    pub(crate) default_vault: Result<PathBuf, String>,
    /// The folder for files the system may delete.
    pub(crate) app_cache: Result<PathBuf, String>,
    /// The private folder with the backups of replaced vaults.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub(crate) replaced_vaults: Result<PathBuf, String>,
    /// The identifier of the build, which names its own staging folders.
    #[cfg_attr(not(desktop), allow(dead_code))]
    pub(crate) build: String,
}

/// A folder of the shared Android storage that holds automatic backups.
#[cfg(target_os = "android")]
#[derive(Clone, Copy, Debug)]
pub(crate) enum SharedBackupFolder<'a> {
    /// This subfolder of the shared Documents folder.
    Documents(&'a str),
    /// The folder the person picked, by its document tree URI.
    Tree(&'a str),
}

/// A folder the person picked for automatic backups on Android.
#[cfg(target_os = "android")]
#[derive(Clone, Debug)]
pub(crate) struct PickedBackupFolder {
    pub(crate) tree_uri: String,
    pub(crate) display_name: String,
}

/// The pickers and the document storage of the platform.
pub(crate) trait BackupDocuments: Send + Sync {
    /// Asks for a backup file to restore. A platform without readable paths copies the picked
    /// document into `transfer`, reading no more than the largest backup.
    fn pick_backup<'a>(&'a self, transfer: &'a Path) -> DocumentAnswer<'a, Option<PathBuf>>;

    /// Asks where to save a new backup, offering `file_name`.
    #[cfg(desktop)]
    fn pick_save_path(&self, file_name: String) -> DocumentAnswer<'_, Option<PathBuf>>;

    /// Asks for the folder a restored copy opens in.
    #[cfg(desktop)]
    fn pick_new_vault_folder(&self) -> DocumentAnswer<'_, Option<PathBuf>>;

    /// Asks for the folder of automatic backups, starting at `start_directory`.
    #[cfg(desktop)]
    fn pick_automatic_backup_folder(
        &self,
        start_directory: Option<PathBuf>,
    ) -> DocumentAnswer<'_, Option<PathBuf>>;

    /// Asks for the shared folder of automatic backups. Blocks until the person answers.
    #[cfg(target_os = "android")]
    fn pick_shared_backup_folder(&self) -> Result<Option<PickedBackupFolder>, String>;

    /// Whether the folder behind `tree_uri` can still be written.
    #[cfg(target_os = "android")]
    fn shared_backup_folder_available(&self, tree_uri: &str) -> Result<bool, String>;

    /// Copies the backup at `source` into the shared Downloads folder and returns its final name.
    #[cfg(target_os = "android")]
    fn save_backup_to_downloads(&self, source: &str, file_name: &str) -> Result<String, String>;

    /// Copies the backup at `source` into `folder` and returns its final name.
    #[cfg(target_os = "android")]
    fn save_shared_backup(
        &self,
        folder: SharedBackupFolder<'_>,
        source: &str,
        file_name: &str,
    ) -> Result<String, String>;

    /// The names of the files in `folder` that start with `prefix`.
    #[cfg(target_os = "android")]
    fn list_shared_backups(
        &self,
        folder: SharedBackupFolder<'_>,
        prefix: &str,
    ) -> Result<Vec<String>, String>;

    /// Deletes the files `names` in `folder`, which all start with `prefix`.
    #[cfg(target_os = "android")]
    fn delete_shared_backups(
        &self,
        folder: SharedBackupFolder<'_>,
        prefix: &str,
        names: &[String],
    ) -> Result<(), String>;
}

/// Backup, restore, and replacement of the active vault. Clones share the same vault access.
#[derive(Clone)]
pub(crate) struct VaultBackups {
    pub(crate) transitions: VaultTransitions,
    pub(crate) pairing: PairingManager,
    pub(crate) places: BackupPlaces,
    /// Rebuilds the derived state of a restored vault, `None` until the host registered it.
    pub(crate) rebuild: Option<StagedRebuild>,
    pub(crate) documents: Arc<dyn BackupDocuments>,
    /// Tells the interface that the state of automatic backups changed.
    pub(crate) automatic_backup_changed: Arc<dyn Fn() + Send + Sync>,
}

impl VaultBackups {
    /// The active vault.
    pub(crate) fn vault(&self) -> &VaultAccess {
        self.transitions.vault()
    }

    /// The folder a vault uses when the person chose none.
    #[cfg(any(desktop, target_os = "android"))]
    pub(crate) fn default_vault_path(&self) -> Result<PathBuf, String> {
        self.places.default_vault.clone()
    }

    /// Whether the active vault is the untouched Android starter vault. Desktop never has one.
    pub(crate) fn untouched_starter_vault(&self) -> Result<bool, String> {
        if !cfg!(mobile) {
            return Ok(false);
        }
        super::active_vault_is_untouched_starter_in(self.vault().config_dir())
    }

    /// The rebuild of a restored vault.
    pub(crate) fn staged_rebuild(&self) -> Result<StagedRebuild, String> {
        self.rebuild
            .ok_or_else(|| "restoring a backup is not ready yet".to_string())
    }
}
