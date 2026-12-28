//! Commands for backups, restores, database rollbacks, and vaults kept after a replacement.

use super::backups;
#[cfg(any(test, mobile))]
use ganbaru_vault::VaultInfo;
use ganbaru_vault::rollbacks::RollbackListing;
use ganbaru_vault_backup::automatic_backup::{
    self, AutomaticBackupStatus, AutomaticBackupUpdate, BackupInterval,
};
use ganbaru_vault_backup::database_rollback;
use ganbaru_vault_backup::encrypted_backup::{
    self, BackupInspection, BackupRestoreOutcome, BackupSaveOutcome,
};
#[cfg(any(test, mobile))]
use ganbaru_vault_backup::kept_folders::KeptVaultFolder;
#[cfg(any(test, mobile))]
use ganbaru_vault_backup::replaced_vaults::ReplacedVaultBackup;
#[cfg(target_os = "android")]
use ganbaru_vault_backup::{kept_folders, replaced_vaults};
use tauri::AppHandle;

/// Saves an encrypted backup of the active vault to a file the user picks. Refused while the
/// vault has no recovery kit, because nothing could open the backup.
#[cfg(desktop)]
#[tauri::command]
pub async fn vault_backup_to_file(app: AppHandle) -> Result<BackupSaveOutcome, String> {
    encrypted_backup::vault_backup_to_file(&backups(&app)?).await
}

/// Saves an encrypted backup of the active vault to Android Downloads.
#[cfg(target_os = "android")]
#[tauri::command]
pub async fn vault_backup_to_downloads(app: AppHandle) -> Result<BackupSaveOutcome, String> {
    encrypted_backup::vault_backup_to_downloads(&backups(&app)?).await
}

/// Android Downloads exist only on Android; iOS and the desktop mobile handler tests register
/// this refusal instead.
#[cfg(all(not(target_os = "android"), any(test, target_os = "ios")))]
#[tauri::command]
pub async fn vault_backup_to_downloads() -> Result<BackupSaveOutcome, String> {
    Err("saving a backup to Downloads is only available on Android".to_string())
}

/// Lets the user pick a backup and reports whether it can be restored here and whether the
/// restore needs the recovery kit.
#[tauri::command]
pub async fn vault_inspect_backup(app: AppHandle) -> Result<BackupInspection, String> {
    encrypted_backup::vault_inspect_backup(&backups(&app)?).await
}

/// Restores the backup held behind `token`, opened with `kit` when it needs the recovery kit.
#[tauri::command]
pub async fn vault_restore_backup(
    app: AppHandle,
    token: String,
    kit: Option<String>,
) -> Result<BackupRestoreOutcome, String> {
    encrypted_backup::vault_restore_backup(&backups(&app)?, token, kit).await
}

/// Restores the copy of a vault this phone replaced.
#[cfg(target_os = "android")]
#[tauri::command]
pub async fn vault_restore_replaced_backup(
    app: AppHandle,
    id: String,
) -> Result<BackupRestoreOutcome, String> {
    encrypted_backup::vault_restore_replaced_backup(&backups(&app)?, id).await
}

/// Reports that replaced vault backups exist only on Android.
#[cfg(all(not(target_os = "android"), any(test, target_os = "ios")))]
#[tauri::command]
pub async fn vault_restore_replaced_backup(id: String) -> Result<BackupRestoreOutcome, String> {
    let _ = id;
    Err("replaced vault backups are only available on Android".to_string())
}

/// Reports whether automatic backups are on, where they go, and how the last one ended.
#[tauri::command]
pub async fn vault_automatic_backup_status(
    app: AppHandle,
) -> Result<AutomaticBackupStatus, String> {
    automatic_backup::vault_automatic_backup_status(&backups(&app)?).await
}

/// Turns automatic backups on or off and sets how often they are written.
#[tauri::command]
pub async fn vault_automatic_backup_configure(
    app: AppHandle,
    enabled: bool,
    interval: BackupInterval,
) -> Result<AutomaticBackupUpdate, String> {
    automatic_backup::vault_automatic_backup_configure(&backups(&app)?, enabled, interval).await
}

/// Lets the user pick the folder of automatic backups.
#[tauri::command]
pub async fn vault_automatic_backup_choose_folder(
    app: AppHandle,
) -> Result<AutomaticBackupUpdate, String> {
    automatic_backup::vault_automatic_backup_choose_folder(&backups(&app)?).await
}

/// Returns automatic backups to their default folder.
#[tauri::command]
pub async fn vault_automatic_backup_reset_folder(
    app: AppHandle,
) -> Result<AutomaticBackupStatus, String> {
    automatic_backup::vault_automatic_backup_reset_folder(&backups(&app)?).await
}

/// Writes an automatic backup now.
#[tauri::command]
pub async fn vault_automatic_backup_run_now(
    app: AppHandle,
) -> Result<AutomaticBackupStatus, String> {
    automatic_backup::vault_automatic_backup_run_now(&backups(&app)?).await
}

/// Lists the restorable database rollbacks of the active vault.
#[tauri::command]
pub async fn vault_database_rollbacks(app: AppHandle) -> Result<RollbackListing, String> {
    database_rollback::vault_database_rollbacks(&backups(&app)?).await
}

/// Dismisses the review notice of a flagged rollback of the active vault.
#[tauri::command]
pub async fn vault_dismiss_database_rollback(app: AppHandle, id: String) -> Result<(), String> {
    database_rollback::vault_dismiss_database_rollback(&backups(&app)?, id).await
}

/// Restores a retained database rollback in place of the current database.
#[tauri::command]
pub async fn vault_restore_database_rollback(app: AppHandle, id: String) -> Result<(), String> {
    database_rollback::vault_restore_database_rollback(&backups(&app)?, id).await
}

/// Lists the backups of vaults this phone replaced.
#[cfg(target_os = "android")]
#[tauri::command]
pub fn vault_replaced_backups(app: AppHandle) -> Result<Vec<ReplacedVaultBackup>, String> {
    replaced_vaults::vault_replaced_backups(&backups(&app)?)
}

/// Reports that replaced vault backups exist only on Android.
#[cfg(all(not(target_os = "android"), any(test, target_os = "ios")))]
#[tauri::command]
pub fn vault_replaced_backups() -> Result<Vec<ReplacedVaultBackup>, String> {
    Ok(Vec::new())
}

/// Saves one backup of a replaced vault to Android Downloads, sealed to the recovery kit of the
/// vault in use.
#[cfg(target_os = "android")]
#[tauri::command]
pub async fn vault_export_replaced_backup(
    app: AppHandle,
    id: String,
) -> Result<BackupSaveOutcome, String> {
    replaced_vaults::vault_export_replaced_backup(&backups(&app)?, id).await
}

/// Reports that replaced vault backups exist only on Android.
#[cfg(all(not(target_os = "android"), any(test, target_os = "ios")))]
#[tauri::command]
pub async fn vault_export_replaced_backup(id: String) -> Result<BackupSaveOutcome, String> {
    let _ = id;
    Err("replaced vault backups are only available on Android".to_string())
}

/// Deletes one backup of a replaced vault.
#[cfg(target_os = "android")]
#[tauri::command]
pub fn vault_delete_replaced_backup(app: AppHandle, id: String) -> Result<(), String> {
    replaced_vaults::vault_delete_replaced_backup(&backups(&app)?, id)
}

/// Reports that replaced vault backups exist only on Android.
#[cfg(all(not(target_os = "android"), any(test, target_os = "ios")))]
#[tauri::command]
pub fn vault_delete_replaced_backup(id: String) -> Result<(), String> {
    let _ = id;
    Err("replaced vault backups are only available on Android".to_string())
}

/// Lists the vault folders kept beside the vault in use.
#[cfg(target_os = "android")]
#[tauri::command]
pub async fn vault_kept_folders(app: AppHandle) -> Result<Vec<KeptVaultFolder>, String> {
    kept_folders::vault_kept_folders(&backups(&app)?).await
}

/// Reports that kept vault folders are listed only on Android.
#[cfg(all(not(target_os = "android"), any(test, target_os = "ios")))]
#[tauri::command]
pub fn vault_kept_folders() -> Result<Vec<KeptVaultFolder>, String> {
    Ok(Vec::new())
}

/// Starts a new empty vault in place of the vault whose database is lost.
#[cfg(target_os = "android")]
#[tauri::command]
pub async fn vault_start_new_after_lost_database(app: AppHandle) -> Result<VaultInfo, String> {
    kept_folders::vault_start_new_after_lost_database(&backups(&app)?).await
}

/// Reports that starting a new vault after a lost database is offered only on Android.
#[cfg(all(not(target_os = "android"), any(test, target_os = "ios")))]
#[tauri::command]
pub fn vault_start_new_after_lost_database() -> Result<VaultInfo, String> {
    Err("starting a new vault after a lost database is only available on Android".to_string())
}

/// Puts a kept vault folder back in place of the vault in use.
#[cfg(target_os = "android")]
#[tauri::command]
pub async fn vault_put_back_kept_folder(app: AppHandle, id: String) -> Result<VaultInfo, String> {
    kept_folders::vault_put_back_kept_folder(&backups(&app)?, id).await
}

/// Reports that putting back a kept vault folder is offered only on Android.
#[cfg(all(not(target_os = "android"), any(test, target_os = "ios")))]
#[tauri::command]
pub fn vault_put_back_kept_folder(id: String) -> Result<VaultInfo, String> {
    let _ = id;
    Err("kept vault folders are only available on Android".to_string())
}
