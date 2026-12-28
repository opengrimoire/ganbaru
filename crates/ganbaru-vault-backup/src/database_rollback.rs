//! The rollback copy commands behind Settings, and the anchor check before a restore.

use crate::context::VaultBackups;
use ganbaru_sync::AuthorizationView;
use ganbaru_sync_contracts::Digest32;
use ganbaru_sync_replica::backup::seal_keys::space_state;
use ganbaru_vault::rollbacks::{
    Retention, RollbackListing, database_file, dismiss_rollback, restore_rollback,
    validate_rollback, vault_id_at, visible_rollbacks,
};
use std::path::Path;

/// Lists the active vault's database rollbacks, newest first, with the copies that cannot be read.
pub async fn vault_database_rollbacks(backups: &VaultBackups) -> Result<RollbackListing, String> {
    let (vault, _) = ganbaru_vault::active_vault_in(backups.vault().config_dir())?;
    visible_rollbacks(&vault)
}

/// Dismisses the review notice of a flagged rollback of the active vault. The
/// rollback directory is device-local, so a read-only copy may dismiss it too.
pub async fn vault_dismiss_database_rollback(
    backups: &VaultBackups,
    id: String,
) -> Result<(), String> {
    let (vault, _) = ganbaru_vault::active_vault_in(backups.vault().config_dir())?;
    tokio::task::spawn_blocking(move || dismiss_rollback(&vault, &id))
        .await
        .map_err(|error| format!("database rollback dismiss worker failed: {error}"))?
}

/// Refuses restoring the copy described by `retention` when it is another vault and this
/// Android device is `enrolled` now, as a restored backup is refused there.
fn refuse_other_vault_rollback(
    platform: crate::encrypted_backup::RestorePlatform,
    retention: &Retention,
    enrolled: bool,
) -> Result<(), String> {
    if !retention.is_other_vault() {
        return Ok(());
    }
    crate::encrypted_backup::refuse_other_vault_while_enrolled(platform, enrolled)
}

/// The head of a vault's selected authorization log, seen from one device.
#[derive(Clone, Debug, PartialEq, Eq)]
struct LogHead {
    /// Entry hash of the selected head.
    entry_hash: Digest32,
    /// Whether the seeing device anchors the log.
    anchored_here: bool,
    /// Devices other than the seeing one that the log enrolled and has not removed.
    other_live_devices: usize,
}

/// The head of `view` seen from the device `device_id`.
fn log_head_of(view: &AuthorizationView, device_id: &str) -> LogHead {
    LogHead {
        entry_hash: view.entry_hash,
        anchored_here: view.anchor_device_id == device_id,
        other_live_devices: view
            .devices
            .iter()
            .filter(|device| device.device_id != device_id && device.removed_revision.is_none())
            .count(),
    }
}

/// The head of the selected log of the vault `vault_id` whose database `conn` opens, seen
/// from `device_id`, or `None` when the database holds no log.
async fn log_head(
    conn: &mut sqlx::SqliteConnection,
    vault_id: &str,
    device_id: &str,
) -> Result<Option<LogHead>, String> {
    Ok(space_state(conn, vault_id)
        .await?
        .map(|(_, view)| log_head_of(&view, device_id)))
}

/// Whether a rollback would rewind authorization a live anchor already sequenced: this
/// device anchors a log other live devices follow, and nothing shows the copy holds its head.
fn rewinds_live_anchor(live: Option<&LogHead>, copy: Option<&LogHead>) -> bool {
    live.is_some_and(|live| {
        live.anchored_here
            && live.other_live_devices > 0
            && copy.is_none_or(|copy| copy.entry_hash != live.entry_hash)
    })
}

/// The log head of the database at `path`, or `None` when it has no log. A database that
/// cannot be opened or read also answers `None`, with the cause logged.
async fn readable_log_head(path: &Path, vault_id: &str, device_id: &str) -> Option<LogHead> {
    let registry = ganbaru_db::DatabasePoolRegistry::default();
    let head = async {
        let pool = registry.connect_path_read_only(path).await?;
        let mut conn = pool
            .acquire()
            .await
            .map_err(|error| format!("open database: {error}"))?;
        log_head(&mut conn, vault_id, device_id).await
    }
    .await;
    if let Err(error) = registry.close_all().await {
        eprintln!(
            "close {} after reading its log head: {error}",
            path.display()
        );
    }
    head.unwrap_or_else(|error| {
        eprintln!("read the log head of {}: {error}", path.display());
        None
    })
}

/// Error of a rollback that would rewind the authorization head of an anchor other live
/// devices follow. The Settings error formatter recognizes it and asks the user to hand the
/// anchor over or remove those devices first.
pub(super) const ANCHOR_ROLLBACK_ERROR: &str = "this device anchors other live devices and the rollback copy is behind its authorization head; hand the anchor over or remove those devices first";

/// Refuses a rollback to the database in `copy_dir` that would rewind a live anchor. A live
/// vault whose id or head cannot be read has no head to protect, so the rollback proceeds.
async fn refuse_anchor_rewind(
    vault: &Path,
    copy_dir: &Path,
    device_id: &str,
) -> Result<(), String> {
    let vault_id = match vault_id_at(vault) {
        Ok(vault_id) => vault_id,
        Err(error) => {
            eprintln!("read the vault id before a rollback: {error}");
            return Ok(());
        }
    };
    let live = readable_log_head(&database_file(vault, ""), &vault_id, device_id).await;
    if live.is_none() {
        return Ok(());
    }
    let copy = readable_log_head(&database_file(copy_dir, ""), &vault_id, device_id).await;
    if rewinds_live_anchor(live.as_ref(), copy.as_ref()) {
        return Err(ANCHOR_ROLLBACK_ERROR.to_string());
    }
    Ok(())
}

/// Restores a database rollback of the active vault under the shared vault
/// transition guard. The caller reloads the app afterwards so every runtime
/// reopens the restored data from a clean state.
pub async fn vault_restore_database_rollback(
    backups: &VaultBackups,
    id: String,
) -> Result<(), String> {
    let transition = ganbaru_vault::quiescence::reserve_vault_transition()?;
    let writable_vault = backups.vault().writable_vault_path()?;
    let (copy_dir, retention) = validate_rollback(writable_vault.as_ref(), &id).await?;
    if retention.is_other_vault() {
        refuse_other_vault_rollback(
            crate::encrypted_backup::PLATFORM,
            &retention,
            backups.pairing.is_enrolled()?,
        )?;
    }
    let device_id = backups.vault().device_id()?;
    let quiescence = backups
        .transitions
        .begin(
            transition,
            ganbaru_vault::quiescence::RunningTerminals::Block,
        )
        .await?;
    let vault: &Path = writable_vault.as_ref();
    let restored = async {
        if !retention.is_other_vault() {
            refuse_anchor_rewind(vault, &copy_dir, &device_id).await?;
        }
        restore_rollback(vault, &id, ganbaru_vault::now_utc()).await
    }
    .await
    .and_then(|other_vault| match other_vault {
        true => ganbaru_vault::vault_info_from_path(vault)
            .and_then(|info| backups.transitions.select_quiesced(&info, &quiescence)),
        false => Ok(()),
    });
    let resumed = tokio::task::spawn_blocking(move || quiescence.finish())
        .await
        .map_err(|error| format!("database rollback resume worker failed: {error}"))
        .and_then(|resumed| resumed);
    match (restored, resumed) {
        (Ok(()), Ok(())) => Ok(()),
        (Err(error), Ok(())) | (Ok(()), Err(error)) => Err(error),
        (Err(error), Err(resume)) => {
            Err(format!("{error}; resuming runtimes also failed: {resume}"))
        }
    }
}

#[cfg(test)]
mod tests;
