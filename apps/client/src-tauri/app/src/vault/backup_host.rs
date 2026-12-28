//! What this app gives backup, restore, and vault replacement: folders, pickers, and events.

use super::{default_vault_path, transitions};
#[cfg(target_os = "android")]
use ganbaru_mobile_documents::{BackupFolder, MobileDocumentsExt};
#[cfg(target_os = "android")]
use ganbaru_sync_contracts::backup::MAX_BACKUP_FILE_BYTES;
use ganbaru_sync_network::pairing::PairingManager;
use ganbaru_vault_backup::context::{BackupDocuments, BackupPlaces, DocumentAnswer, VaultBackups};
#[cfg(target_os = "android")]
use ganbaru_vault_backup::context::{PickedBackupFolder, SharedBackupFolder};
use ganbaru_vault_backup::encrypted_backup::StagedRebuild;
#[cfg(not(target_os = "ios"))]
use ganbaru_vault_backup::encrypted_backup::{BACKUP_EXTENSION, BACKUP_FILE_KIND};
use ganbaru_vault_backup::replaced_vaults::REPLACED_VAULTS_DIRECTORY;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager};

/// Told to the interface when the state of automatic backups changed.
const AUTOMATIC_BACKUP_CHANGED_EVENT: &str = "vault-automatic-backup-changed";

/// How a restore rebuilds a staged vault, registered by the composition root.
#[derive(Clone, Copy)]
pub(crate) struct RestoreRebuild(pub(crate) StagedRebuild);

/// Backup, restore, and replacement of the active vault of this app.
pub(crate) fn backups(app: &AppHandle) -> Result<VaultBackups, String> {
    let changed_app = app.clone();
    Ok(VaultBackups {
        transitions: transitions(app)?,
        pairing: app
            .try_state::<PairingManager>()
            .ok_or("the vault is still starting; retry in a moment")?
            .inner()
            .clone(),
        places: places(app),
        rebuild: app
            .try_state::<RestoreRebuild>()
            .map(|rebuild| rebuild.inner().0),
        documents: Arc::new(AppBackupDocuments(app.clone())),
        automatic_backup_changed: Arc::new(move || {
            if let Err(error) = changed_app.emit(AUTOMATIC_BACKUP_CHANGED_EVENT, ()) {
                eprintln!("Automatic backup status event: {error}");
            }
        }),
    })
}

fn places(app: &AppHandle) -> BackupPlaces {
    let paths = app.path();
    BackupPlaces {
        default_vault: default_vault_path(app),
        app_cache: paths
            .app_cache_dir()
            .map_err(|error| format!("find app cache directory: {error}")),
        replaced_vaults: paths
            .app_data_dir()
            .map(|folder| folder.join(REPLACED_VAULTS_DIRECTORY))
            .map_err(|error| format!("find private application data folder: {error}")),
        build: app.config().identifier.clone(),
    }
}

/// The dialogs of this app and, on Android, its shared document storage.
struct AppBackupDocuments(AppHandle);

#[cfg(desktop)]
impl BackupDocuments for AppBackupDocuments {
    fn pick_backup<'a>(&'a self, _transfer: &'a Path) -> DocumentAnswer<'a, Option<PathBuf>> {
        let app = self.0.clone();
        Box::pin(async move {
            let start_directory = super::documents::existing_downloads_directory(&app);
            crate::native_dialogs::on_dialog_thread(move || {
                super::documents::pick_open_path(
                    &app,
                    "Restore a Ganbaru backup",
                    BACKUP_FILE_KIND,
                    &[BACKUP_EXTENSION],
                    start_directory,
                )
            })
            .await?
        })
    }

    fn pick_save_path(&self, file_name: String) -> DocumentAnswer<'_, Option<PathBuf>> {
        let app = self.0.clone();
        Box::pin(async move {
            let start_directory = super::documents::existing_downloads_directory(&app);
            crate::native_dialogs::on_dialog_thread(move || {
                super::documents::pick_save_path(
                    &app,
                    "Save encrypted backup",
                    &file_name,
                    BACKUP_FILE_KIND,
                    &[BACKUP_EXTENSION],
                    start_directory,
                )
            })
            .await?
        })
    }

    fn pick_new_vault_folder(&self) -> DocumentAnswer<'_, Option<PathBuf>> {
        Box::pin(super::pick_folder(
            &self.0,
            "Choose where to open the restored vault",
            super::existing_documents_directory(&self.0),
        ))
    }

    fn pick_automatic_backup_folder(
        &self,
        start_directory: Option<PathBuf>,
    ) -> DocumentAnswer<'_, Option<PathBuf>> {
        Box::pin(super::pick_folder(
            &self.0,
            "Choose where automatic backups go",
            start_directory,
        ))
    }
}

#[cfg(target_os = "android")]
impl BackupDocuments for AppBackupDocuments {
    fn pick_backup<'a>(&'a self, transfer: &'a Path) -> DocumentAnswer<'a, Option<PathBuf>> {
        let app = self.0.clone();
        Box::pin(async move {
            let destination = transfer.join(format!("picked.{BACKUP_EXTENSION}"));
            let destination_text = super::path_to_string(&destination, "picked backup")?;
            // The picker accepts any document, since Android document providers do not report a
            // stable type for this extension. The magic check of the header tells a backup apart.
            let picked = ganbaru_vault_backup::encrypted_backup::blocking(move || {
                app.mobile_documents().pick_document_to_path(
                    &destination_text,
                    MAX_BACKUP_FILE_BYTES,
                    &[],
                    &["*/*"],
                    BACKUP_FILE_KIND,
                )
            })
            .await??;
            Ok(picked.map(|_| destination))
        })
    }

    fn pick_shared_backup_folder(&self) -> Result<Option<PickedBackupFolder>, String> {
        let picked = self.0.mobile_documents().pick_backup_tree()?;
        Ok(picked.map(|tree| PickedBackupFolder {
            tree_uri: tree.tree_uri,
            display_name: tree.display_name,
        }))
    }

    fn shared_backup_folder_available(&self, tree_uri: &str) -> Result<bool, String> {
        self.0.mobile_documents().backup_tree_available(tree_uri)
    }

    fn save_backup_to_downloads(&self, source: &str, file_name: &str) -> Result<String, String> {
        self.0.mobile_documents().save_file_download(
            source,
            file_name,
            MAX_BACKUP_FILE_BYTES,
            &[BACKUP_EXTENSION],
            "application/octet-stream",
            BACKUP_FILE_KIND,
        )
    }

    fn save_shared_backup(
        &self,
        folder: SharedBackupFolder<'_>,
        source: &str,
        file_name: &str,
    ) -> Result<String, String> {
        self.0.mobile_documents().save_file_to_backup_folder(
            document_folder(folder),
            source,
            file_name,
            MAX_BACKUP_FILE_BYTES,
            &[BACKUP_EXTENSION],
            "application/octet-stream",
            BACKUP_FILE_KIND,
        )
    }

    fn list_shared_backups(
        &self,
        folder: SharedBackupFolder<'_>,
        prefix: &str,
    ) -> Result<Vec<String>, String> {
        self.0
            .mobile_documents()
            .list_backup_folder_files(document_folder(folder), prefix)
    }

    fn delete_shared_backups(
        &self,
        folder: SharedBackupFolder<'_>,
        prefix: &str,
        names: &[String],
    ) -> Result<(), String> {
        self.0
            .mobile_documents()
            .delete_backup_folder_files(document_folder(folder), prefix, names)
            .map(|_| ())
    }
}

#[cfg(target_os = "android")]
fn document_folder(folder: SharedBackupFolder<'_>) -> BackupFolder<'_> {
    match folder {
        SharedBackupFolder::Documents(subdirectory) => BackupFolder::Documents { subdirectory },
        SharedBackupFolder::Tree(uri) => BackupFolder::Tree { uri },
    }
}

#[cfg(target_os = "ios")]
impl BackupDocuments for AppBackupDocuments {
    fn pick_backup<'a>(&'a self, _transfer: &'a Path) -> DocumentAnswer<'a, Option<PathBuf>> {
        Box::pin(async { Err("backup restore is not available on this platform".to_string()) })
    }
}
