//! Encrypted vault backups: creating a backup file, inspecting a picked one, and restoring it.
//!
//! A backup is the snapshot another installation starts from, encrypted to the vault's recovery
//! kit and, once the vault is enrolled, to its current key epoch. A restore lands in one of two
//! ways. It replaces the vault in place only when the backup belongs to the active space,
//! neither log enrolled another device, so no enrolled device holds acknowledgements the restore
//! could rewind, and the backup names the full recovery keys (admin and encryption) and
//! charter of the active vault and of the kit that opened it. A backup file has no origin authentication, since anyone holding the
//! recovery public key can write one the kit opens, so restore treats it as content: its
//! device-local rows are reset, and its sync state never grants authority. Every other restore
//! is an independent copy: a new vault id and space with no
//! sync state, recovery identity, or person identity, so it never reappears in the space it
//! came from. A desktop opens the copy from a folder the user chooses; Android replaces the
//! active vault and keeps the replaced one restorable from Settings > Data.
//!
//! The picked file never travels back from the webview: inspection keeps it behind a random
//! token, and only that token selects it for the restore.

use super::backup::swap_journal::{self, Replacement};
use super::backup::{
    SkippedEntries, extract_backup_archive, move_into_new_folder, replacement_shrinks_drastically,
    validate_restored_vault,
};
use super::backup_keys::{self, EnrollmentSummary, RestoreKeys};
use super::quiescence::{self, RunningTerminals, VaultTransition};
use super::{
    VaultInfo, begin_reserved_quiescence, database_path, manifest_path, new_vault_id, now_utc,
    read_vault_manifest, vault_info_from_path, write_text_file_atomically,
};
use chrono::SecondsFormat;
use ganbaru_atomic_files::FileAccess;
use ganbaru_sync_contracts::backup::{BackupError, BackupHeader, FileKey};
use ganbaru_sync_contracts::{
    EncryptionKeyPair, RecoveryPublicKeys, RecoverySeed, SpaceId, SpaceKey,
};
use ganbaru_sync_replica::backup::{
    ArchiveGate, BackupFileError, BackupSealKeys, VaultManifest, create_encrypted_backup,
    decrypt_backup, read_backup_header, sweep_backup_staging, sweep_staging_entries,
};
use serde::Serialize;
use sqlx::Connection;
use std::fs;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Mutex;
use tauri::{Manager, Runtime};

/// File extension of encrypted backups.
pub(crate) const BACKUP_EXTENSION: &str = "ganbaru-backup";
/// Name of the backup file kind in pickers and Android Downloads.
pub(super) const BACKUP_FILE_KIND: &str = "Ganbaru backup";
/// App cache directory that holds backup staging and picked backups.
const TRANSFER_ROOT: &str = "vault-backups";
/// Prefix of the private directory one inspected backup lives in; the rest is its token.
const RESTORE_TRANSFER_PREFIX: &str = "restore-";
/// Prefix of the private directory one Android backup is written to before it is saved.
pub(super) const SAVE_TRANSFER_PREFIX: &str = "save-";
/// The decrypted archive inside a restore transfer directory.
const RESTORED_ARCHIVE_FILE: &str = "archive.zip";
/// Prefix of the folder that holds a restored vault before it replaces the vault beside it. The
/// target folder's name follows, so vaults sharing a parent folder, such as a production and a
/// development vault, never share or sweep each other's staging.
const RESTORE_STAGING_PREFIX: &str = ".ganbaru.restore.";
/// Prefix of the private folder an independent copy is restored in beside its new folder. The
/// identifier of the build that made it, a dot, and a random lowercase hex suffix follow, so a
/// build sweeps every copy staging it left behind and never one another build is still using.
const RESTORE_COPY_STAGING_PREFIX: &str = ".ganbaru.restore-copy.";
/// Length of the random suffix of an independent copy's staging folder.
const RESTORE_COPY_SUFFIX_CHARS: usize = 32;
/// Trigger names that keep the person identity and contact card from being deleted. An
/// independent copy recreates them unchanged after removing both rows.
const IDENTITY_TRIGGERS: [&str; 2] = [
    "contacts_local_identity_immutable_delete",
    "contact_card_prevent_delete",
];

/// Why a backup was not written or restored. The webview maps each reason to a localized
/// message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum BackupRefusal {
    /// The vault has no recovery kit, so no backup could be opened on a new device.
    NoRecoveryKit,
    /// The file is not a Ganbaru backup.
    NotBackup,
    /// The backup was written in a format this build does not read.
    UnsupportedVersion,
    /// The file is incomplete, changed, or damaged.
    Damaged,
    /// The backup opens only with the recovery kit.
    KitRequired,
    /// The recovery kit belongs to another vault.
    WrongKit,
    /// The recovery kit code is mistyped.
    InvalidKit,
    /// This Android device is enrolled, so a restore would replace a vault other devices share.
    EnrolledAndroid,
    /// The inspected backup is no longer held; pick it again.
    Expired,
}

impl BackupRefusal {
    /// Whether the picked file stays held, so the user can retry with a kit code.
    fn keeps_file(self) -> bool {
        matches!(self, Self::KitRequired | Self::WrongKit | Self::InvalidKit)
    }
}

/// What writing a backup did.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum BackupSaveOutcome {
    /// The user closed the save dialog.
    #[cfg_attr(mobile, allow(dead_code))]
    Cancelled,
    /// The backup was written under this file name.
    Saved {
        #[serde(rename = "fileName")]
        file_name: String,
    },
    /// The backup was not written.
    Refused { reason: BackupRefusal },
}

/// What inspecting a picked backup found.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum BackupInspection {
    /// The user closed the picker.
    Cancelled,
    /// The file cannot be restored here.
    Refused { reason: BackupRefusal },
    /// The file is held behind `token`; `needsKit` tells whether the restore needs the kit.
    Ready {
        token: String,
        #[serde(rename = "needsKit")]
        needs_kit: bool,
    },
}

/// How a restore placed the backup.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RestorePlacement {
    /// The backup replaced the active vault, which stays restorable from Settings > Data.
    InPlace,
    /// The backup became a new vault with its own id and space.
    IndependentCopy,
}

/// What a restore did.
#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum BackupRestoreOutcome {
    /// The user closed the folder picker.
    Cancelled,
    /// The backup was not restored and the active vault is unchanged.
    Refused { reason: BackupRefusal },
    /// The backup is now the active vault.
    Restored {
        vault: VaultInfo,
        placement: RestorePlacement,
    },
}

/// The platform a restore runs on, which decides where an independent copy goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RestorePlatform {
    /// The copy opens from its own folder beside the vault in use.
    #[cfg_attr(mobile, allow(dead_code))]
    Desktop,
    /// The copy replaces the one vault the app keeps.
    Android,
}

#[cfg(desktop)]
pub(super) const PLATFORM: RestorePlatform = RestorePlatform::Desktop;
#[cfg(mobile)]
pub(super) const PLATFORM: RestorePlatform = RestorePlatform::Android;

/// Refuses a restore on an Android device that is `enrolled` now, as the device status reports it.
/// Devices a sync log once enrolled and later removed do not count, so a phone that left sync
/// can restore.
fn refuse_enrolled(platform: RestorePlatform, enrolled: bool) -> Result<(), BackupRefusal> {
    if platform == RestorePlatform::Android && enrolled {
        return Err(BackupRefusal::EnrolledAndroid);
    }
    Ok(())
}

/// Whether this device is enrolled now: it pins a coordinator or coordinates enrolled peers.
pub(super) fn device_enrolled(app: &tauri::AppHandle) -> Result<bool, String> {
    app.state::<ganbaru_sync_network::pairing::PairingManager>()
        .is_enrolled()
}

/// Error of a restore that would put another vault in place of one enrolled on Android. The
/// Settings error formatter recognizes it and asks the user to leave sync first.
pub(super) const ENROLLED_ANDROID_RESTORE_ERROR: &str =
    "this phone syncs with other devices; remove it from sync before restoring another vault";

/// Refuses restoring another vault while this Android device is `enrolled`, with
/// [`ENROLLED_ANDROID_RESTORE_ERROR`].
pub(super) fn refuse_other_vault_while_enrolled(
    platform: RestorePlatform,
    enrolled: bool,
) -> Result<(), String> {
    refuse_enrolled(platform, enrolled).map_err(|_| ENROLLED_ANDROID_RESTORE_ERROR.to_string())
}

/// Chooses how a backup whose staged vault is summarized by `backup` restores over the active
/// vault `active`, or `None` when nothing is active. Any device a log ever enrolled, removed
/// ones included, makes an independent copy, so a restore never rewinds a space another device
/// may have acknowledged. Only a `trusted` staged vault, one whose authority restore may keep,
/// restores in place. A device that is enrolled now is refused before this.
fn plan_restore(
    active: Option<&EnrollmentSummary>,
    backup: &EnrollmentSummary,
    trusted: bool,
) -> RestorePlacement {
    match active {
        Some(active)
            if trusted
                && active.space == backup.space
                && active.other_devices == 0
                && backup.other_devices == 0 =>
        {
            RestorePlacement::InPlace
        }
        _ => RestorePlacement::IndependentCopy,
    }
}

/// Where a staged archive came from, which decides what restore may trust in it.
#[derive(Clone, Copy, Debug)]
enum ArchiveOrigin {
    /// A sealed backup file; `opened_by` is the public keys of the kit that opened it, or
    /// `None` when this installation's epoch key did. Anyone holding the recovery public key
    /// can write a file the kit opens, so its sync state is content, never authority.
    BackupFile {
        space: SpaceId,
        opened_by: Option<RecoveryPublicKeys>,
    },
    /// This device's own replaced-vault archive, which keeps its device rows on purpose.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    PrivateArchive,
}

impl ArchiveOrigin {
    /// The space a backup file declares, `None` for a private archive.
    fn space(&self) -> Option<&SpaceId> {
        match self {
            Self::BackupFile { space, .. } => Some(space),
            Self::PrivateArchive => None,
        }
    }

    /// Whether restore may keep the authority the staged vault names, given the `active` and
    /// `staged` keys. This device wrote a private archive, so its authority is not in question.
    fn trusts(&self, active: Option<&RestoreKeys>, staged: &RestoreKeys) -> bool {
        match self {
            Self::BackupFile { opened_by, .. } => {
                active.is_some_and(|active| same_authority(active, staged, opened_by.as_ref()))
            }
            Self::PrivateArchive => true,
        }
    }
}

/// Whether a staged backup names the same authority as the active vault. Its stored kit row
/// must hold every public key, admin and encryption, of the kit that opened it, when a kit
/// did, and of the active vault's row, since a later founding names that admin key as the
/// space's kit admin. Its log must name the opener's kit admin and match the active log,
/// charter and recovery admin keys included. A file opened with an epoch key needs the
/// active vault's whole kit row, since a removed device still holds old epoch keys.
fn same_authority(
    active: &RestoreKeys,
    staged: &RestoreKeys,
    opener: Option<&RecoveryPublicKeys>,
) -> bool {
    let (Some(key), Some(stored)) = (staged.recovery, staged.stored) else {
        return false;
    };
    if let Some(opener) = opener {
        if opener.encryption != key || stored != *opener {
            return false;
        }
        if staged.log.is_some_and(|log| log.kit_admin != opener.admin) {
            return false;
        }
    }
    match active.stored {
        Some(active_stored) if active_stored != stored => return false,
        None if opener.is_none() => return false,
        _ => {}
    }
    if active.recovery.is_some_and(|active_key| active_key != key) {
        return false;
    }
    active.log == staged.log
}

/// The refusal a format error means, `None` for a local failure such as the random source.
/// `with_kit` tells whether a kit code was offered, so a key that does not open the file is
/// the wrong kit rather than a missing one.
fn format_refusal(error: BackupError, with_kit: bool) -> Option<BackupRefusal> {
    match error {
        BackupError::NotBackup => Some(BackupRefusal::NotBackup),
        BackupError::Version(_) => Some(BackupRefusal::UnsupportedVersion),
        BackupError::Truncated
        | BackupError::Malformed
        | BackupError::TooLarge
        | BackupError::Authentication
        | BackupError::Finished => Some(BackupRefusal::Damaged),
        BackupError::Key | BackupError::Epoch if with_kit => Some(BackupRefusal::WrongKit),
        BackupError::Key | BackupError::Epoch => Some(BackupRefusal::KitRequired),
        BackupError::Random | BackupError::Seal => None,
    }
}

/// A restore that stopped: refused with a reason the user sees, cancelled, or failed.
#[derive(Debug)]
enum RestoreError {
    Refused(BackupRefusal),
    #[cfg_attr(mobile, allow(dead_code))]
    Cancelled,
    Failed(String),
}

impl From<String> for RestoreError {
    fn from(error: String) -> Self {
        Self::Failed(error)
    }
}

impl From<BackupRefusal> for RestoreError {
    fn from(reason: BackupRefusal) -> Self {
        Self::Refused(reason)
    }
}

impl RestoreError {
    fn from_file(error: BackupFileError, with_kit: bool) -> Self {
        match error {
            BackupFileError::Format(format) => match format_refusal(format, with_kit) {
                Some(reason) => Self::Refused(reason),
                None => Self::Failed(format!("open backup: {format}")),
            },
            BackupFileError::Io(message) => Self::Failed(message),
        }
    }
}

/// The key a restore opens the backup's file key with.
enum Unlock {
    /// The active space's key of the backup's epoch.
    Epoch(SpaceKey),
    /// The recovery encryption key of the kit the user entered, with every public key the kit
    /// derives.
    Kit(EncryptionKeyPair, RecoveryPublicKeys),
}

impl Unlock {
    /// The kit when one was entered, and else the epoch key this installation holds.
    fn choose(kit: Option<String>, epoch_key: Option<SpaceKey>) -> Result<Self, BackupRefusal> {
        if let Some(code) = kit {
            let seed =
                RecoverySeed::parse_owned_kit_code(code).map_err(|_| BackupRefusal::InvalidKit)?;
            let pair = seed
                .recovery_encryption_key()
                .map_err(|_| BackupRefusal::InvalidKit)?;
            let public = seed.public_keys().map_err(|_| BackupRefusal::InvalidKit)?;
            return Ok(Self::Kit(pair, public));
        }
        epoch_key.map(Self::Epoch).ok_or(BackupRefusal::KitRequired)
    }

    fn with_kit(&self) -> bool {
        matches!(self, Self::Kit(..))
    }

    /// The public keys of the kit, `None` for an epoch key.
    fn opener(&self) -> Option<RecoveryPublicKeys> {
        match self {
            Self::Epoch(_) => None,
            Self::Kit(_, public) => Some(*public),
        }
    }

    fn open(&self, header: &BackupHeader) -> Result<FileKey, BackupError> {
        match self {
            Self::Epoch(key) => header.open_with_epoch_key(key),
            Self::Kit(pair, _) => header.open_with_recovery(pair),
        }
    }
}

/// A picked backup held between inspection and restore.
struct PendingBackup {
    token: String,
    /// The backup file: the user's file on a desktop, a private copy on Android.
    source: PathBuf,
    /// The private directory removed with everything in it when the backup is let go.
    transfer: PathBuf,
}

static PENDING_BACKUP: Mutex<Option<PendingBackup>> = Mutex::new(None);

fn pending_slot() -> Result<std::sync::MutexGuard<'static, Option<PendingBackup>>, String> {
    PENDING_BACKUP
        .lock()
        .map_err(|_| "the picked backup is unavailable".to_string())
}

/// Removes the private directory of a backup that is no longer held.
fn discard(pending: PendingBackup) {
    if let Err(error) = fs::remove_dir_all(&pending.transfer)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        eprintln!("Backup restore cleanup: {error}");
    }
}

/// Holds `next` as the picked backup, letting go of any earlier one.
fn hold_pending(next: Option<PendingBackup>) -> Result<(), String> {
    let previous = std::mem::replace(&mut *pending_slot()?, next);
    if let Some(previous) = previous {
        discard(previous);
    }
    Ok(())
}

/// Takes the picked backup held behind `token`, leaving any other one held.
fn take_pending(token: &str) -> Result<Option<PendingBackup>, String> {
    let mut slot = pending_slot()?;
    if slot.as_ref().is_some_and(|pending| pending.token == token) {
        Ok(slot.take())
    } else {
        Ok(None)
    }
}

/// The app cache directory backups are staged in.
pub(super) fn transfer_root<R: Runtime>(app: &tauri::AppHandle<R>) -> Result<PathBuf, String> {
    let root = app
        .path()
        .app_cache_dir()
        .map_err(|error| format!("find app cache directory: {error}"))?
        .join(TRANSFER_ROOT);
    ganbaru_atomic_files::create_private_directories(&root)
        .map_err(|error| format!("create backup staging: {error}"))?;
    Ok(root)
}

/// Creates the private directory a picked backup is held in, after removing the ones earlier
/// inspections left. Returns the token and the directory.
fn new_restore_transfer<R: Runtime>(
    app: &tauri::AppHandle<R>,
) -> Result<(String, PathBuf), String> {
    let root = transfer_root(app)?;
    remove_stale_transfers(&root, RESTORE_TRANSFER_PREFIX);
    let directory =
        ganbaru_atomic_files::create_private_temporary_directory(&root, RESTORE_TRANSFER_PREFIX)
            .map_err(|error| format!("create backup staging: {error}"))?;
    let token = directory
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix(RESTORE_TRANSFER_PREFIX))
        .ok_or_else(|| "create backup staging: unexpected directory name".to_string())?
        .to_string();
    Ok((token, directory))
}

/// Removes directories under `root` named with `prefix` that an exit left behind. The caller
/// holds the vault transition, so none of them is in use.
pub(super) fn remove_stale_transfers(root: &Path, prefix: &str) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let stale = entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.starts_with(prefix));
        if stale && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// Removes the plaintext an interrupted backup or restore left: picked backups, Android saves,
/// and backup staging in the transfer root, and restore staging beside the vault a restore
/// replaces. Startup calls it after interrupted swaps are recovered, so a staged vault a swap
/// still needs is never swept, and before the sync service or any command runs.
///
/// Restore staging below a parent chosen for an earlier independent copy is not known here;
/// the next restore into that parent sweeps it.
pub(crate) fn sweep_interrupted_backups(app: &tauri::AppHandle) -> Result<(), String> {
    let _transition = quiescence::reserve_vault_transition()?;
    sweep_interrupted_backups_at(
        &transfer_root(app)?,
        restore_target(app)?.as_deref(),
        &app.config().identifier,
    )
}

/// The vault folder an in-place restore replaces, beside which it stages: the selected vault
/// on desktop, read without validating it, and the app-private vault on Android.
fn restore_target(app: &tauri::AppHandle) -> Result<Option<PathBuf>, String> {
    #[cfg(target_os = "android")]
    {
        super::default_vault_path(app).map(Some)
    }
    #[cfg(not(target_os = "android"))]
    {
        Ok(super::read_app_state(app)?
            .active_vault_path
            .as_ref()
            .map(PathBuf::from))
    }
}

/// Removes what interrupted backups and restores left below `transfer_root` and beside
/// `restore_target`. The caller holds the vault transition, so none of it is in use.
fn sweep_interrupted_backups_at(
    transfer_root: &Path,
    restore_target: Option<&Path>,
    build: &str,
) -> Result<(), String> {
    remove_stale_transfers(transfer_root, RESTORE_TRANSFER_PREFIX);
    remove_stale_transfers(transfer_root, SAVE_TRANSFER_PREFIX);
    let mut failures = Vec::new();
    if let Err(error) = sweep_backup_staging(transfer_root) {
        failures.push(error.to_string());
    }
    if let Some(target) = restore_target
        && let Err(error) = sweep_restore_staging(target, build)
    {
        failures.push(error);
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("; "))
    }
}

/// Removes the in-place restore staging of `target` and the independent-copy staging the build
/// `build` left beside it, and nothing staged for another folder or by another build. A swap of
/// `target` left pending may still need its staged vault, so the in-place staging stays until
/// the swap settles.
fn sweep_restore_staging(target: &Path, build: &str) -> Result<(), String> {
    let parent = staging_parent(target)?;
    let in_place = restore_staging_name(target)?;
    let copy = restore_copy_staging_prefix(build);
    let keep_in_place = swap_journal::has_unfinished_swap(target);
    sweep_staging_entries(parent, |name| {
        (name == in_place && !keep_in_place) || is_restore_copy_staging(name, &copy)
    })
    .map_err(|error| format!("sweep restore staging: {error}"))
}

/// The folder restore staging of `target` lives in.
fn staging_parent(target: &Path) -> Result<&Path, String> {
    target
        .parent()
        .ok_or_else(|| "Ganbaru folder has no parent directory".to_string())
}

/// The name of `target`'s folder, which its staging names carry.
fn staging_target_name(target: &Path) -> Result<&str, String> {
    target
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| "the Ganbaru folder name is not valid text".to_string())
}

/// The name of the folder a restore stages `target`'s replacement in.
fn restore_staging_name(target: &Path) -> Result<String, String> {
    Ok(format!(
        "{RESTORE_STAGING_PREFIX}{}",
        staging_target_name(target)?
    ))
}

/// The prefix of the private folders the build `build` stages independent copies in.
fn restore_copy_staging_prefix(build: &str) -> String {
    format!("{RESTORE_COPY_STAGING_PREFIX}{build}.")
}

/// Whether `name` is a private staging folder made with `prefix` and a random suffix.
fn is_restore_copy_staging(name: &str, prefix: &str) -> bool {
    name.strip_prefix(prefix).is_some_and(|suffix| {
        suffix.len() == RESTORE_COPY_SUFFIX_CHARS
            && suffix
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })
}

/// Removes a folder a restore staged when the restore stops before using it.
struct StagedFolder(Option<PathBuf>);

impl StagedFolder {
    fn new(path: &Path) -> Self {
        Self(Some(path.to_path_buf()))
    }

    /// Keeps the folder, which the restore moved into place.
    fn keep(mut self) {
        self.0 = None;
    }
}

impl Drop for StagedFolder {
    fn drop(&mut self) {
        if let Some(path) = self.0.take()
            && let Err(error) = fs::remove_dir_all(&path)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            eprintln!("Backup restore cleanup: {error}");
        }
    }
}

pub(super) async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| format!("backup worker failed: {error}"))
}

/// The active vault as a restore sees it.
struct ActiveVault {
    root: PathBuf,
    /// Whether this device is enrolled now, as the device status reports it.
    enrolled: bool,
    database: ActiveDatabase,
}

impl ActiveVault {
    /// What its database holds, `None` when the database is lost.
    fn opened(&self) -> Option<&OpenedVault> {
        match &self.database {
            ActiveDatabase::Open(opened) => Some(opened.as_ref()),
            ActiveDatabase::Lost => None,
        }
    }
}

/// What a restore could read from the active vault's database.
enum ActiveDatabase {
    /// The database opened.
    Open(Box<OpenedVault>),
    /// The marker records data that the missing or empty database no longer holds, so nothing
    /// in the vault vouches for a backup and the vault is replaced only as another vault, which
    /// keeps the lost folder.
    Lost,
}

/// The sync state read from an active vault whose database opened.
struct OpenedVault {
    summary: EnrollmentSummary,
    /// The recovery key and charter its sync state names.
    keys: RestoreKeys,
    /// The active space's key of the backup's epoch, when this installation holds it.
    epoch_key: Option<SpaceKey>,
}

/// Maps the open of the active vault's database to `None` when the vault refused to open because
/// its database is lost, so a backup can still be restored over it. Every other failure stays an
/// error, so a damaged database is never treated as gone.
fn opened_or_lost<T>(opened: Result<T, String>) -> Result<Option<T>, String> {
    match opened {
        Ok(pool) => Ok(Some(pool)),
        Err(error) if error == super::VAULT_DATABASE_MISSING => Ok(None),
        Err(error) => Err(error),
    }
}

/// Reads the active vault's enrollment summary and, for a backup of its space, the epoch key.
/// `None` when no vault is selected yet, as during first-run setup.
async fn active_vault_for(
    app: &tauri::AppHandle,
    header: &BackupHeader,
) -> Result<Option<ActiveVault>, String> {
    active_vault_with(app, Some(header)).await
}

/// Reads the active vault and, when `header` names a backup, the epoch key that may open it.
async fn active_vault_with(
    app: &tauri::AppHandle,
    header: Option<&BackupHeader>,
) -> Result<Option<ActiveVault>, String> {
    if super::read_app_state(app)?.active_vault_path.is_none() {
        return Ok(None);
    }
    let root = super::active_vault_path(app)?;
    let vault_id = super::active_vault_id(app)?;
    let device_id = super::ensure_device_id(app)?;
    let enrolled = device_enrolled(app)?;
    let Some(pool) = opened_or_lost(crate::db::connect_vault(app).await)? else {
        return Ok(Some(ActiveVault {
            root,
            enrolled,
            database: ActiveDatabase::Lost,
        }));
    };
    let mut conn = pool
        .acquire()
        .await
        .map_err(|error| format!("open the vault database: {error}"))?;
    let summary = backup_keys::enrollment_summary(&mut conn, &vault_id, &device_id).await?;
    let keys = backup_keys::restore_keys(&mut conn, &vault_id).await?;
    let epoch_key = match header {
        Some(header) => {
            backup_keys::active_epoch_key(
                &super::access(app)?,
                &mut conn,
                &vault_id,
                &header.space,
                header.epoch,
            )
            .await?
        }
        None => None,
    };
    Ok(Some(ActiveVault {
        root,
        enrolled,
        database: ActiveDatabase::Open(Box::new(OpenedVault {
            summary,
            keys,
            epoch_key,
        })),
    }))
}

/// Refuses a restore on an Android device that is enrolled now while a vault is active.
fn refuse_enrolled_active(active: Option<&ActiveVault>) -> Result<(), BackupRefusal> {
    refuse_enrolled(PLATFORM, active.is_some_and(|active| active.enrolled))
}

/// The keys a backup of the active vault is sealed to, `None` without a recovery kit.
pub(super) async fn active_seal_keys(
    app: &tauri::AppHandle,
    vault_id: &str,
) -> Result<Option<BackupSealKeys>, String> {
    let pool = crate::db::connect_vault(app).await?;
    let mut conn = pool
        .acquire()
        .await
        .map_err(|error| format!("open the vault database: {error}"))?;
    backup_keys::backup_seal_keys(&super::access(app)?, &mut conn, vault_id).await
}

/// Writes an encrypted backup of the vault at `vault_root` to `destination` while vault
/// writers are excluded, then resumes them.
async fn write_backup(
    app: &tauri::AppHandle,
    transition: VaultTransition,
    vault_root: &Path,
    keys: &BackupSealKeys,
    destination: &Path,
) -> Result<u64, String> {
    let staging = transfer_root(app)?;
    let quiescence = begin_reserved_quiescence(app, transition, RunningTerminals::Continue).await?;
    let written = create_encrypted_backup(
        &ArchiveGate::process(),
        vault_root,
        &staging,
        keys,
        destination,
    )
    .await
    .map_err(|error| format!("write encrypted backup: {error}"));
    let resumed = blocking(move || quiescence.finish())
        .await
        .and_then(|resumed| resumed);
    match (written, resumed) {
        (Ok(bytes), Ok(())) => Ok(bytes),
        (Err(error), Ok(())) | (Ok(_), Err(error)) => Err(error),
        (Err(error), Err(resume)) => {
            Err(format!("{error}; resuming runtimes also failed: {resume}"))
        }
    }
}

/// A file name for a new backup, stamped with the current time.
fn backup_file_name() -> String {
    stamped_file_name("ganbaru-backup")
}

/// A backup file name that starts with `stem` and carries the current time.
pub(super) fn stamped_file_name(stem: &str) -> String {
    let timestamp = now_utc()
        .to_rfc3339_opts(SecondsFormat::Secs, true)
        .replace(':', "-");
    format!("{stem}-{timestamp}.{BACKUP_EXTENSION}")
}

/// Writes an encrypted backup of the active vault to a file the user chooses.
#[cfg(desktop)]
#[tauri::command]
pub async fn vault_backup_to_file(app: tauri::AppHandle) -> Result<BackupSaveOutcome, String> {
    use super::documents::{existing_downloads_directory, pick_save_path};
    use ganbaru_atomic_files::picked_files::require_extension;
    let transition = quiescence::reserve_vault_transition()?;
    let vault_root = super::active_vault_path(&app)?;
    let vault_id = super::active_vault_id(&app)?;
    let Some(keys) = active_seal_keys(&app, &vault_id).await? else {
        return Ok(BackupSaveOutcome::Refused {
            reason: BackupRefusal::NoRecoveryKit,
        });
    };
    let default_name = backup_file_name();
    let start_directory = existing_downloads_directory(&app);
    let dialog_app = app.clone();
    let Some(destination) = crate::native_dialogs::on_dialog_thread(move || {
        pick_save_path(
            &dialog_app,
            "Save encrypted backup",
            &default_name,
            BACKUP_FILE_KIND,
            &[BACKUP_EXTENSION],
            start_directory,
        )
    })
    .await??
    else {
        return Ok(BackupSaveOutcome::Cancelled);
    };
    require_extension(&destination, &[BACKUP_EXTENSION], "backup")?;
    let file_name = destination
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    write_backup(&app, transition, &vault_root, &keys, &destination).await?;
    Ok(BackupSaveOutcome::Saved { file_name })
}

/// Writes an encrypted backup of the active vault to Android Downloads.
#[cfg(target_os = "android")]
#[tauri::command]
pub async fn vault_backup_to_downloads(app: tauri::AppHandle) -> Result<BackupSaveOutcome, String> {
    let transition = quiescence::reserve_vault_transition()?;
    let vault_root = super::active_vault_path(&app)?;
    let vault_id = super::active_vault_id(&app)?;
    let Some(keys) = active_seal_keys(&app, &vault_id).await? else {
        return Ok(BackupSaveOutcome::Refused {
            reason: BackupRefusal::NoRecoveryKit,
        });
    };
    let save_app = app.clone();
    save_sealed_to_downloads(&app, backup_file_name(), |destination| async move {
        write_backup(&save_app, transition, &vault_root, &keys, &destination).await
    })
    .await
}

/// Saves the private backup of a replaced vault at `archive` to Android Downloads, sealed to
/// the recovery kit of the vault in use. Refused while that vault has no kit; the plaintext
/// archive never leaves app-private storage.
#[cfg(target_os = "android")]
pub(super) async fn export_replaced_backup(
    app: &tauri::AppHandle,
    archive: &Path,
) -> Result<BackupSaveOutcome, String> {
    use super::replaced_vaults::{
        archived_vault_id, replaced_export_seal_keys, seal_replaced_backup,
    };
    let _transition = quiescence::reserve_vault_transition()?;
    let vault_id = super::active_vault_id(app)?;
    let active = active_seal_keys(app, &vault_id).await?;
    let replaced_vault_id = archived_vault_id(archive)?;
    let keys = match replaced_export_seal_keys(&replaced_vault_id, active) {
        Ok(keys) => keys,
        Err(reason) => return Ok(BackupSaveOutcome::Refused { reason }),
    };
    let archive = archive.to_path_buf();
    save_sealed_to_downloads(
        app,
        stamped_file_name("ganbaru-replaced-backup"),
        |destination| async move {
            blocking(move || seal_replaced_backup(&archive, &keys, &destination)).await?
        },
    )
    .await
}

/// Seals a backup with `seal` into a private transfer folder, then saves it to Android Downloads
/// as `file_name` and removes the transfer folder.
#[cfg(target_os = "android")]
async fn save_sealed_to_downloads<F, Fut>(
    app: &tauri::AppHandle,
    file_name: String,
    seal: F,
) -> Result<BackupSaveOutcome, String>
where
    F: FnOnce(PathBuf) -> Fut,
    Fut: std::future::Future<Output = Result<u64, String>>,
{
    use ganbaru_mobile_documents::MobileDocumentsExt;
    let root = transfer_root(app)?;
    remove_stale_transfers(&root, SAVE_TRANSFER_PREFIX);
    let transfer =
        ganbaru_atomic_files::create_private_temporary_directory(&root, SAVE_TRANSFER_PREFIX)
            .map_err(|error| format!("create backup staging: {error}"))?;
    let destination = transfer.join(format!("backup.{BACKUP_EXTENSION}"));
    let result = async {
        seal(destination.clone()).await?;
        let source = super::path_to_string(&destination, "backup file")?;
        let save_app = app.clone();
        let saved = blocking(move || {
            save_app.mobile_documents().save_file_download(
                &source,
                &file_name,
                ganbaru_sync_contracts::backup::MAX_BACKUP_FILE_BYTES,
                &[BACKUP_EXTENSION],
                "application/octet-stream",
                BACKUP_FILE_KIND,
            )
        })
        .await??;
        Ok(BackupSaveOutcome::Saved { file_name: saved })
    }
    .await;
    if let Err(error) = fs::remove_dir_all(&transfer) {
        eprintln!("Backup cleanup: {error}");
    }
    result
}

/// Android Downloads exist only on Android; iOS and the desktop mobile handler tests register
/// this refusal instead.
#[cfg(all(not(target_os = "android"), any(test, target_os = "ios")))]
#[tauri::command]
pub async fn vault_backup_to_downloads() -> Result<BackupSaveOutcome, String> {
    Err("saving a backup to Downloads is only available on Android".to_string())
}

/// Asks the user for a backup file. A desktop keeps the user's file; Android copies the
/// picked document into `transfer`, reading no more than the largest backup.
#[cfg(desktop)]
async fn pick_backup(app: &tauri::AppHandle, _transfer: &Path) -> Result<Option<PathBuf>, String> {
    use super::documents::{existing_downloads_directory, pick_open_path};
    let start_directory = existing_downloads_directory(app);
    let dialog_app = app.clone();
    crate::native_dialogs::on_dialog_thread(move || {
        pick_open_path(
            &dialog_app,
            "Restore a Ganbaru backup",
            BACKUP_FILE_KIND,
            &[BACKUP_EXTENSION],
            start_directory,
        )
    })
    .await?
}

#[cfg(target_os = "android")]
async fn pick_backup(app: &tauri::AppHandle, transfer: &Path) -> Result<Option<PathBuf>, String> {
    use ganbaru_mobile_documents::MobileDocumentsExt;
    let destination = transfer.join(format!("picked.{BACKUP_EXTENSION}"));
    let destination_text = super::path_to_string(&destination, "picked backup")?;
    let picker_app = app.clone();
    // The picker accepts any document; the magic check below tells a backup apart, since
    // Android document providers do not report a stable type for this extension.
    let picked = blocking(move || {
        picker_app.mobile_documents().pick_document_to_path(
            &destination_text,
            ganbaru_sync_contracts::backup::MAX_BACKUP_FILE_BYTES,
            &[],
            &["*/*"],
            BACKUP_FILE_KIND,
        )
    })
    .await??;
    Ok(picked.map(|_| destination))
}

#[cfg(target_os = "ios")]
async fn pick_backup(_app: &tauri::AppHandle, _transfer: &Path) -> Result<Option<PathBuf>, String> {
    Err("backup restore is not available on this platform".to_string())
}

/// Lets the user pick a backup and reports whether it can be restored here and whether the
/// restore needs the recovery kit. The file stays held behind the returned token.
#[tauri::command]
pub async fn vault_inspect_backup(app: tauri::AppHandle) -> Result<BackupInspection, String> {
    let _transition = quiescence::reserve_vault_transition()?;
    hold_pending(None)?;
    let (token, transfer) = new_restore_transfer(&app)?;
    let pending_transfer = transfer.clone();
    let inspected = async {
        let Some(source) = pick_backup(&app, &transfer).await? else {
            return Ok(BackupInspection::Cancelled);
        };
        let header_source = source.clone();
        let header = match blocking(move || read_backup_header(&header_source)).await? {
            Ok(header) => header,
            Err(error) => {
                return match RestoreError::from_file(error, false) {
                    RestoreError::Refused(reason) => Ok(BackupInspection::Refused { reason }),
                    RestoreError::Cancelled => Ok(BackupInspection::Cancelled),
                    RestoreError::Failed(error) => Err(error),
                };
            }
        };
        let active = active_vault_for(&app, &header).await?;
        if let Err(reason) = refuse_enrolled_active(active.as_ref()) {
            return Ok(BackupInspection::Refused { reason });
        }
        let needs_kit = active
            .as_ref()
            .and_then(ActiveVault::opened)
            .and_then(|opened| opened.epoch_key.as_ref())
            .is_none();
        hold_pending(Some(PendingBackup {
            token: token.clone(),
            source,
            transfer: pending_transfer,
        }))?;
        Ok(BackupInspection::Ready { token, needs_kit })
    }
    .await;
    if !matches!(inspected, Ok(BackupInspection::Ready { .. }))
        && let Err(error) = fs::remove_dir_all(&transfer)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        eprintln!("Backup restore cleanup: {error}");
    }
    inspected
}

/// Restores the backup inspection held behind `token`, opening it with the kit code `kit` or,
/// without one, with the active space's epoch key. A refusal that a kit code can fix keeps the
/// file held for another try.
#[tauri::command]
pub async fn vault_restore_backup(
    app: tauri::AppHandle,
    token: String,
    kit: Option<String>,
) -> Result<BackupRestoreOutcome, String> {
    let transition = quiescence::reserve_vault_transition()?;
    let Some(pending) = take_pending(&token)? else {
        return Ok(BackupRestoreOutcome::Refused {
            reason: BackupRefusal::Expired,
        });
    };
    let result = restore_pending(&app, transition, &pending, kit).await;
    match &result {
        Err(RestoreError::Refused(reason)) if reason.keeps_file() => {
            hold_pending(Some(pending))?;
        }
        _ => discard(pending),
    }
    restore_outcome(result)
}

/// The outcome the webview receives for a finished restore attempt.
fn restore_outcome(
    result: Result<(VaultInfo, RestorePlacement), RestoreError>,
) -> Result<BackupRestoreOutcome, String> {
    match result {
        Ok((vault, placement)) => Ok(BackupRestoreOutcome::Restored { vault, placement }),
        Err(RestoreError::Refused(reason)) => Ok(BackupRestoreOutcome::Refused { reason }),
        Err(RestoreError::Cancelled) => Ok(BackupRestoreOutcome::Cancelled),
        Err(RestoreError::Failed(error)) => Err(error),
    }
}

/// Restores the copy of a vault this phone replaced, named by `id` inside the private
/// replaced-vault folder. It is placed like a restored backup, so the active vault is kept as a
/// rollback copy, and a phone synced with other devices refuses.
#[cfg(target_os = "android")]
#[tauri::command]
pub async fn vault_restore_replaced_backup(
    app: tauri::AppHandle,
    id: String,
) -> Result<BackupRestoreOutcome, String> {
    let transition = quiescence::reserve_vault_transition()?;
    let root = super::replaced_vaults::replaced_vaults_root(&app)?;
    let archive = super::replaced_vaults::replaced_vault_backup_path(&root, &id)?;
    let result = async {
        let active = active_vault_with(&app, None).await?;
        refuse_enrolled_active(active.as_ref())?;
        place_restored_backup(
            &app,
            transition,
            &archive,
            ArchiveOrigin::PrivateArchive,
            active.as_ref(),
        )
        .await
    }
    .await;
    restore_outcome(result)
}

/// Report that replaced vault backups exist only on Android.
#[cfg(all(not(target_os = "android"), any(test, target_os = "ios")))]
#[tauri::command]
pub async fn vault_restore_replaced_backup(id: String) -> Result<BackupRestoreOutcome, String> {
    let _ = id;
    Err("replaced vault backups are only available on Android".to_string())
}

/// Decrypts the held backup and restores it as this platform places it.
async fn restore_pending(
    app: &tauri::AppHandle,
    transition: VaultTransition,
    pending: &PendingBackup,
    kit: Option<String>,
) -> Result<(VaultInfo, RestorePlacement), RestoreError> {
    let source = pending.source.clone();
    let header = blocking(move || read_backup_header(&source))
        .await?
        .map_err(|error| RestoreError::from_file(error, false))?;
    let active = active_vault_for(app, &header).await?;
    refuse_enrolled_active(active.as_ref())?;
    let epoch_key = active
        .as_ref()
        .and_then(ActiveVault::opened)
        .and_then(|opened| opened.epoch_key.clone());
    let unlock = Unlock::choose(kit, epoch_key)?;
    let with_kit = unlock.with_kit();
    let opener = unlock.opener();
    let archive = pending.transfer.join(RESTORED_ARCHIVE_FILE);
    let source = pending.source.clone();
    let decrypt_archive = archive.clone();
    let expected = header.clone();
    blocking(move || {
        if let Err(error) = fs::remove_file(&decrypt_archive)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            return Err(BackupFileError::Io(format!(
                "remove an earlier restored archive: {error}"
            )));
        }
        decrypt_backup(
            &source,
            |read| {
                // The file is read again here, so it must still be the backup inspected.
                if *read != expected {
                    return Err(BackupError::Malformed);
                }
                unlock.open(read)
            },
            &decrypt_archive,
        )
    })
    .await?
    .map_err(|error| RestoreError::from_file(error, with_kit))?;
    let origin = ArchiveOrigin::BackupFile {
        space: header.space,
        opened_by: opener,
    };
    place_restored_backup(app, transition, &archive, origin, active.as_ref()).await
}

/// Rebuilds the derived state of the vault staged in a folder with the hooks of every domain.
pub(crate) type StagedRebuild =
    fn(&Path) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + '_>>;

/// How a restore rebuilds a staged vault, registered by the composition root.
#[derive(Clone, Copy)]
pub(crate) struct RestoreRebuild(pub(crate) StagedRebuild);

/// The rebuild the composition root registered.
fn staged_rebuild(app: &tauri::AppHandle) -> Result<StagedRebuild, String> {
    app.try_state::<RestoreRebuild>()
        .map(|rebuild| rebuild.0)
        .ok_or_else(|| "restoring a backup is not ready yet".to_string())
}

/// Extracts the archive into the new folder `staging` and checks that it is a whole vault
/// whose schema is exactly the one the current migrations create, before any row is read or
/// written, so a forged trigger, view, index, or table never reaches a later write. A backup
/// file must be a vault of the space it declares, and its device-local rows are reset, since
/// the file proves only that the kit or an epoch key opens it. `rebuild` then derives the rest.
async fn stage_restored_vault(
    archive: &Path,
    staging: &Path,
    origin: ArchiveOrigin,
    rebuild: StagedRebuild,
) -> Result<VaultInfo, RestoreError> {
    let extract_archive = archive.to_path_buf();
    let extract_staging = staging.to_path_buf();
    let skipped: SkippedEntries = blocking(move || {
        if extract_staging.exists() {
            fs::remove_dir_all(&extract_staging)
                .map_err(|error| format!("remove stale restore staging: {error}"))?;
        }
        extract_backup_archive(&extract_archive, &extract_staging, None)
    })
    .await??;
    skipped.report("Backup restore", "outside the vault layout");
    let info = validate_restored_vault(staging).await?;
    if let Some(space) = origin.space() {
        if SpaceId::personal(&info.vault_id) != *space {
            return Err(RestoreError::Refused(BackupRefusal::Damaged));
        }
        ganbaru_sync_replica::backup::prepare_snapshot_copy(&database_path(staging)).await?;
    }
    // A backup does not say whether a server wrote it, and rebuilding repeats what a desktop
    // already computed.
    rebuild(staging).await?;
    Ok(info)
}

/// Stages the archive at `archive`, which came from `origin`, into `staging` and chooses how
/// it lands over the `active` vault, as the device `device_id` sees both. Every platform
/// places a backup through this, so the origin check and the restore plan stay wired together.
async fn stage_and_plan(
    device_id: &str,
    archive: &Path,
    staging: &Path,
    origin: ArchiveOrigin,
    active: Option<&ActiveVault>,
    rebuild: StagedRebuild,
) -> Result<(VaultInfo, RestorePlacement), RestoreError> {
    let info = stage_restored_vault(archive, staging, origin, rebuild).await?;
    let (backup, staged_keys) = read_staged_state(staging, &info.vault_id, device_id).await?;
    let opened = active.and_then(ActiveVault::opened);
    let trusted = origin.trusts(opened.map(|opened| &opened.keys), &staged_keys);
    let placement = plan_restore(opened.map(|opened| &opened.summary), &backup, trusted);
    Ok((info, placement))
}

/// The enrollment summary of the staged vault at `staging` seen from the device `device_id`, and
/// the authority it names.
async fn read_staged_state(
    staging: &Path,
    vault_id: &str,
    device_id: &str,
) -> Result<(EnrollmentSummary, RestoreKeys), String> {
    let registry = ganbaru_db::DatabasePoolRegistry::default();
    let pool = registry
        .connect_path_read_only(database_path(staging))
        .await?;
    let state = async {
        let mut conn = pool
            .acquire()
            .await
            .map_err(|error| format!("open the restored database: {error}"))?;
        let summary = backup_keys::enrollment_summary(&mut conn, vault_id, device_id).await?;
        let keys = backup_keys::restore_keys(&mut conn, vault_id).await?;
        Ok::<_, String>((summary, keys))
    }
    .await;
    let closed = registry.close_all().await;
    let state = state?;
    closed?;
    Ok(state)
}

/// Turns the staged vault at `staging` into an independent copy: a new vault id, so a new
/// space, with no sync state, recovery kit, or person identity. The next open founds a fresh
/// space and creates a new person identity, whose key belongs to the new vault id.
async fn detach_restored_copy(staging: &Path) -> Result<(), String> {
    detach_database(&database_path(staging)).await?;
    let manifest = read_vault_manifest(staging)?;
    let detached = VaultManifest {
        vault_id: new_vault_id(),
        created_at: now_utc().to_rfc3339_opts(SecondsFormat::Millis, true),
        ..manifest
    };
    let json = serde_json::to_string_pretty(&detached)
        .map_err(|error| format!("encode the restored vault marker: {error}"))?;
    write_text_file_atomically(&manifest_path(staging), &json, FileAccess::OwnerOnly)
}

/// Removes the person identity, contact card, recovery kit, and every engine table from the
/// database at `path`, keeping its domain rows.
async fn detach_database(path: &Path) -> Result<(), String> {
    let registry = ganbaru_db::DatabasePoolRegistry::default();
    let pool = registry.connect_path(path).await?;
    let detached = async {
        let mut conn = pool
            .acquire()
            .await
            .map_err(|error| format!("open the restored database: {error}"))?;
        remove_person_identity(&mut conn).await?;
        ganbaru_sync::local::reset_sync_state(&mut conn)
            .await
            .map_err(|error| format!("reset the restored sync state: {error}"))?;
        sqlx::query("DELETE FROM sync_recovery_kit")
            .execute(&mut *conn)
            .await
            .map_err(|error| format!("remove the restored recovery kit: {error}"))?;
        Ok::<(), String>(())
    }
    .await;
    let closed = registry.close_all().await;
    detached?;
    closed
}

/// Deletes the person identity and contact card in one transaction. The triggers that forbid
/// it are dropped for the deletion and recreated from their stored definitions.
async fn remove_person_identity(conn: &mut sqlx::SqliteConnection) -> Result<(), String> {
    let failed = |error: sqlx::Error| format!("remove the restored person identity: {error}");
    let mut tx = conn.begin().await.map_err(failed)?;
    let mut definitions = Vec::with_capacity(IDENTITY_TRIGGERS.len());
    for name in IDENTITY_TRIGGERS {
        let definition: String =
            sqlx::query_scalar("SELECT sql FROM sqlite_master WHERE type = 'trigger' AND name = ?")
                .bind(name)
                .fetch_one(&mut *tx)
                .await
                .map_err(failed)?;
        definitions.push(definition);
    }
    for name in IDENTITY_TRIGGERS {
        sqlx::query(sqlx::AssertSqlSafe(format!("DROP TRIGGER \"{name}\"")))
            .execute(&mut *tx)
            .await
            .map_err(failed)?;
    }
    for statement in [
        "DELETE FROM contacts_local_identity",
        "DELETE FROM contact_card",
    ] {
        sqlx::query(statement)
            .execute(&mut *tx)
            .await
            .map_err(failed)?;
    }
    for definition in definitions {
        sqlx::query(sqlx::AssertSqlSafe(definition))
            .execute(&mut *tx)
            .await
            .map_err(failed)?;
    }
    tx.commit().await.map_err(failed)
}

/// The staging folder a restore uses beside `target`.
fn restore_staging_path(target: &Path) -> Result<PathBuf, String> {
    Ok(staging_parent(target)?.join(restore_staging_name(target)?))
}

/// Replaces the vault at `target` with the staged vault while every runtime is drained, then
/// selects it. `other_vault` tells whether the staged vault is an independent copy, and
/// `expected_active` is the vault the restore started from, which must still be selected.
async fn replace_active_vault(
    app: &tauri::AppHandle,
    transition: VaultTransition,
    (staging, target): (&Path, &Path),
    other_vault: bool,
    expected_active: Option<PathBuf>,
) -> Result<VaultInfo, String> {
    let replacement = if other_vault {
        Replacement::OtherVault
    } else {
        Replacement::SameVault {
            flagged: replacement_shrinks_drastically(target, staging).await,
        }
    };
    let quiescence = begin_reserved_quiescence(app, transition, RunningTerminals::Block).await?;
    let activation_app = app.clone();
    let (staging, target) = (staging.to_path_buf(), target.to_path_buf());
    blocking(move || {
        let activated = (|| {
            let active = super::read_app_state(&activation_app)?
                .active_vault_path
                .as_ref()
                .map(PathBuf::from);
            if active != expected_active {
                return Err("the active vault changed while preparing the restore".to_string());
            }
            super::ensure_vault_skeleton(&staging)?;
            super::vault_lock::process_vault_lock().replace_with(&staging, &target, || {
                swap_journal::swap(&staging, &target, replacement)
            })?;
            let info = vault_info_from_path(&target)?;
            super::select_quiesced_vault(&activation_app, &info, &quiescence)?;
            Ok(info)
        })();
        let resumed = quiescence.finish();
        match (activated, resumed) {
            (Ok(info), Ok(())) => Ok(info),
            (Err(error), Ok(())) | (Ok(_), Err(error)) => Err(error),
            (Err(error), Err(resume)) => {
                Err(format!("{error}; resuming runtimes also failed: {resume}"))
            }
        }
    })
    .await?
}

/// Places the vault archive at `archive`, which came from `origin`, as this platform restores
/// it. A staged vault whose authority restore may not keep becomes an independent copy.
#[cfg(desktop)]
async fn place_restored_backup(
    app: &tauri::AppHandle,
    transition: VaultTransition,
    archive: &Path,
    origin: ArchiveOrigin,
    active: Option<&ActiveVault>,
) -> Result<(VaultInfo, RestorePlacement), RestoreError> {
    if let Some(active) = active
        && let Some(opened) = active.opened()
        && origin.space() == Some(&opened.summary.space)
        && opened.summary.other_devices == 0
    {
        let target = &active.root;
        let staging = restore_staging_path(target)?;
        let recover_target = target.clone();
        blocking(move || swap_journal::recover_or_refuse(&recover_target)).await??;
        let staged = StagedFolder::new(&staging);
        let device_id = super::ensure_device_id(app)?;
        let (_, placement) = stage_and_plan(
            &device_id,
            archive,
            &staging,
            origin,
            Some(active),
            staged_rebuild(app)?,
        )
        .await?;
        if placement == RestorePlacement::InPlace {
            let restored = replace_active_vault(
                app,
                transition,
                (&staging, target),
                false,
                Some(target.clone()),
            )
            .await?;
            staged.keep();
            return Ok((restored, RestorePlacement::InPlace));
        }
    }
    let restored = restore_in_new_folder(app, transition, archive, origin).await?;
    Ok((restored, RestorePlacement::IndependentCopy))
}

/// Restores the backup as an independent copy in a folder the user chooses, then opens it.
#[cfg(desktop)]
async fn restore_in_new_folder(
    app: &tauri::AppHandle,
    transition: VaultTransition,
    archive: &Path,
    origin: ArchiveOrigin,
) -> Result<VaultInfo, RestoreError> {
    use super::backup::{is_free_folder, resolve_join_folder, vault_folder_name};
    let start_directory = super::existing_documents_directory(app);
    let Some(chosen) = super::pick_folder(
        app,
        "Choose where to open the restored vault",
        start_directory,
    )
    .await?
    else {
        return Err(RestoreError::Cancelled);
    };
    let target = if is_free_folder(&chosen) {
        chosen
    } else {
        let default = chosen.join(vault_folder_name("", super::default_vault_name()));
        resolve_join_folder(None, &default, super::default_vault_name())?
    };
    let parent = target
        .parent()
        .ok_or_else(|| "the chosen folder has no parent directory".to_string())?;
    let sweep_target = target.clone();
    let build = app.config().identifier.clone();
    blocking(move || sweep_restore_staging(&sweep_target, &build)).await??;
    let staging_parent = ganbaru_atomic_files::create_private_temporary_directory(
        parent,
        &restore_copy_staging_prefix(&app.config().identifier),
    )
    .map_err(|error| format!("create restore staging: {error}"))?;
    let staged = StagedFolder::new(&staging_parent);
    let staging = staging_parent.join("vault");
    stage_restored_vault(archive, &staging, origin, staged_rebuild(app)?).await?;
    detach_restored_copy(&staging).await?;
    let (move_staging, move_target) = (staging.clone(), target.clone());
    blocking(move || {
        super::ensure_vault_skeleton(&move_staging)?;
        move_into_new_folder(&move_staging, &move_target)
    })
    .await??;
    drop(staged);
    let info = vault_info_from_path(&target)?;
    super::select_reserved_vault(app, &info, transition).await?;
    Ok(info)
}

#[cfg(target_os = "android")]
async fn place_restored_backup(
    app: &tauri::AppHandle,
    transition: VaultTransition,
    archive: &Path,
    origin: ArchiveOrigin,
    active: Option<&ActiveVault>,
) -> Result<(VaultInfo, RestorePlacement), RestoreError> {
    let target = super::default_vault_path(app)?;
    let staging = restore_staging_path(&target)?;
    let recover_target = target.clone();
    blocking(move || {
        if let Some(parent) = recover_target.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("create app data directory: {error}"))?;
        }
        swap_journal::recover_or_refuse(&recover_target)
    })
    .await??;
    let staged = StagedFolder::new(&staging);
    let device_id = super::ensure_device_id(app)?;
    let (_, placement) = stage_and_plan(
        &device_id,
        archive,
        &staging,
        origin,
        active,
        staged_rebuild(app)?,
    )
    .await?;
    let other_vault = placement == RestorePlacement::IndependentCopy;
    if other_vault {
        detach_restored_copy(&staging).await?;
    }
    let restored = if active.is_none() && super::backup::is_free_folder(&target) {
        let (move_staging, move_target) = (staging.clone(), target.clone());
        blocking(move || {
            super::ensure_vault_skeleton(&move_staging)?;
            move_into_new_folder(&move_staging, &move_target)
        })
        .await??;
        let info = vault_info_from_path(&target)?;
        super::select_reserved_vault(app, &info, transition).await?;
        info
    } else {
        replace_active_vault(
            app,
            transition,
            (&staging, &target),
            other_vault,
            active.map(|active| active.root.clone()),
        )
        .await?
    };
    staged.keep();
    Ok((restored, placement))
}

#[cfg(target_os = "ios")]
async fn place_restored_backup(
    _app: &tauri::AppHandle,
    _transition: VaultTransition,
    _archive: &Path,
    _origin: ArchiveOrigin,
    _active: Option<&ActiveVault>,
) -> Result<(VaultInfo, RestorePlacement), RestoreError> {
    Err(RestoreError::Failed(
        "backup restore is not available on this platform".to_string(),
    ))
}

#[cfg(test)]
mod tests;
