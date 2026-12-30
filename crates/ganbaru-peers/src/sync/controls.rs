//! The sync status, controls, recovery offers, quarantine, the authority
//! read models, and the authority actions of an admin desktop.

use super::authority::{self, AuthorityView, LateChangesView, OutboxEntryView};
use super::contests::{self, ContestsDto};
#[cfg(any(mobile, test, feature = "test-support"))]
use super::host::{AppHost, SyncHost};
use super::recovery::{self, RecoveryAction, RecoveryChoice, RecoveryEntryView};
use super::recovery_kit::{self, RecoveryKitState};
#[cfg(desktop)]
use super::service::{AuthorityAction, AuthorityAnswer, ForceRequest, LateDecision};
use super::service::{SyncRuntime, blocking};
use super::status::SyncStatusView;
use crate::SyncServices;
#[cfg(desktop)]
use ganbaru_sync::ContestEntry;
#[cfg(desktop)]
use ganbaru_sync_contracts::bounds::{MAX_DEVICE_ID_BYTES, MAX_WRITERS_PER_SPACE};
#[cfg(desktop)]
use ganbaru_sync_contracts::ids::parse_hex;
#[cfg(desktop)]
use ganbaru_sync_contracts::{Digest32, KitCode, LateResolution};
use ganbaru_sync_replica::authority::RECOVERY_KIT_LOCK;
use ganbaru_sync_replica::quarantine::Quarantine;
use serde::Deserialize;
use serde::Serialize;
use std::time::Duration;

/// How long a recovery action may wait for the service to run it.
const RECOVERY_TIMEOUT: Duration = Duration::from_secs(60);
/// How long Reset sync state may wait for the service to run it.
const RESET_TIMEOUT: Duration = Duration::from_secs(60);
/// How long an authority action may wait for the service to run it.
#[cfg(desktop)]
const AUTHORITY_TIMEOUT: Duration = Duration::from_secs(60);
/// Serializes changes of the quarantine file, so two commands never drop each other's change.
static QUARANTINE_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
/// Most devices a recovery kit's device review may mark. Every enrolled device certifies at
/// least one writer, so a space never enrolls more devices than it holds writers.
#[cfg(desktop)]
const MAX_REVIEW_REMOVALS: usize = MAX_WRITERS_PER_SPACE;

/// The latest sync status of the active vault.
pub fn sync_status(peers: &SyncServices) -> Result<SyncStatusView, String> {
    peers.runtime().status()
}

/// Runs a sync pass and waits up to `wait` for it, so that a change this device just committed
/// leaves before the application exits.
///
/// # Errors
///
/// Fails when the service is stopped or does not finish a pass in time.
#[cfg(desktop)]
pub async fn sync_before_exit(peers: &SyncServices, wait: Duration) -> Result<(), String> {
    ganbaru_sync_replica::service::pass_and_wait(peers.runtime(), wait).await
}

/// Runs a sync pass now.
pub fn sync_now(peers: &SyncServices) {
    peers.runtime().sync_now();
}

/// Reports whether the phone app is in the foreground. Going to the background stops the
/// member listener before the command returns, so the phone listens only while it is visible;
/// coming to the foreground reports what background passes applied, so views left loaded reload,
/// and runs a pass, which starts the listener when this phone is an enrolled member.
///
/// Coming to the foreground also removes the system notifications posted for rows of the
/// notifications list, and reports whether one of them was tapped. Going to the background marks
/// the rows unread then as announced, so a later background pass posts only newer ones.
#[cfg(any(mobile, test, feature = "test-support"))]
pub async fn sync_set_foreground(
    peers: &SyncServices,
    visible: bool,
) -> Result<ForegroundReport, String> {
    peers.runtime().set_foreground(visible);
    let mut report = ForegroundReport::default();
    if visible {
        let changes = super::background_changes::take();
        if !changes.is_empty() {
            let notices = changes.notices.into_iter().collect::<Vec<_>>();
            AppHost::of(peers)
                .report_changes(changes.tables, &notices)
                .await;
        }
        peers.runtime().sync_now();
        report.open_notifications = take_phone_notices(peers).await;
    } else {
        AppHost::of(peers).stop_serving_members().await;
        let seen = peers
            .platform()
            .mark_notices_seen(peers.vault().config_dir())
            .await;
        if let Err(error) = seen {
            eprintln!("phone notifications: {error}");
        }
    }
    Ok(report)
}

/// What the app learns when it reports coming to the foreground.
#[cfg(any(mobile, test, feature = "test-support"))]
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ForegroundReport {
    /// A notification for a row of the notifications list opened the app, so it shows the list.
    pub open_notifications: bool,
}

/// Removes the posted phone notifications and returns whether one of them opened the app. The
/// plugin call blocks on the Android main thread, so it runs on the blocking pool.
#[cfg(any(mobile, test, feature = "test-support"))]
async fn take_phone_notices(peers: &SyncServices) -> bool {
    let platform = peers.platform().clone();
    let taken = peers
        .vault()
        .runtime()
        .spawn_blocking(move || platform.take_phone_notices())
        .await;
    match taken {
        Ok(Ok(opened)) => opened,
        Ok(Err(error)) => {
            eprintln!("{error}");
            false
        }
        Err(error) => {
            eprintln!("take phone notifications: {error}");
            false
        }
    }
}

/// Pauses or resumes exchanges on this device. Local changes keep sealing while paused.
pub fn sync_set_paused(peers: &SyncServices, paused: bool) -> Result<(), String> {
    peers.runtime().set_paused(paused)
}

/// Deleted rows that kept edits their deletion did not see, newest edit first.
pub async fn sync_recovery_list(peers: &SyncServices) -> Result<Vec<RecoveryEntryView>, String> {
    recovery::list(peers).await
}

/// A recovery offer, by table name and row key.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryTarget {
    table: String,
    row_key: String,
}

/// Restores a recovery offer as a new row and closes the offer on every device. Returns the
/// new row id.
pub async fn sync_recovery_restore(
    peers: &SyncServices,
    target: RecoveryTarget,
) -> Result<Option<String>, String> {
    close_recovery(peers.runtime(), target, RecoveryAction::Restore).await
}

/// Discards a recovery offer on every device.
pub async fn sync_recovery_discard(
    peers: &SyncServices,
    target: RecoveryTarget,
) -> Result<(), String> {
    close_recovery(peers.runtime(), target, RecoveryAction::Discard)
        .await
        .map(|_| ())
}

/// Resets sync state on the coordinating computer or a removed device: removes every device
/// enrolled for the vault and clears the engine tables and this installation's writer state. A
/// computer then founds a new space that republishes every current row, unless it lost its
/// sync network key; a phone or a computer without its key enrolls again after a restart. Unenrolled
/// devices pair again. A client refuses it.
pub async fn sync_reset_state(peers: &SyncServices) -> Result<(), String> {
    let reply = peers.runtime().request_reset()?;
    tokio::time::timeout(RESET_TIMEOUT, reply)
        .await
        .map_err(|_| "sync did not reset its state in time".to_string())?
        .map_err(|_| "sync stopped before resetting its state".to_string())?
}

/// The devices this installation quarantined in the active vault.
pub async fn sync_quarantine_list(peers: &SyncServices) -> Result<Vec<String>, String> {
    let path = quarantine_path(peers)?;
    let quarantine = blocking(move || Quarantine::load(&path)).await?;
    Ok(quarantine.devices().iter().cloned().collect())
}

/// Quarantines another device of the active vault on this installation at once: its
/// connections are refused and the operations its writers sealed are not stored. On an admin
/// desktop it also proposes removing the device from the vault, which is permanent once the
/// anchor sequences it.
pub async fn sync_quarantine_device(peers: &SyncServices, device_id: String) -> Result<(), String> {
    if device_id == peers.vault().device_id()? {
        return Err("this device cannot quarantine itself".to_string());
    }
    let path = quarantine_path(peers)?;
    {
        let _guard = QUARANTINE_LOCK.lock().await;
        let target = device_id.clone();
        blocking(move || Quarantine::load(&path)?.add(&target)).await?;
    }
    #[cfg(desktop)]
    peers
        .runtime()
        .request_authority_detached(AuthorityAction::ProposeRemoval(device_id))?;
    peers.runtime().sync_now();
    Ok(())
}

/// Lifts the quarantine of a device on this installation, so its operations arrive again. A
/// removal the anchor already sequenced stays.
pub async fn sync_quarantine_lift(peers: &SyncServices, device_id: String) -> Result<(), String> {
    let path = quarantine_path(peers)?;
    {
        let _guard = QUARANTINE_LOCK.lock().await;
        blocking(move || Quarantine::load(&path)?.lift(&device_id)).await?;
    }
    peers.runtime().sync_now();
    Ok(())
}

/// Seals a handover that makes this enrolled admin desktop the anchor of the vault's sync space,
/// after an exchange that leaves it current with the coordinator. Returns the authorization
/// revision of the handover.
#[cfg(desktop)]
pub async fn sync_take_anchor(peers: &SyncServices) -> Result<u64, String> {
    match run_authority(peers.runtime(), AuthorityAction::TakeAnchor).await? {
        AuthorityAnswer::Anchored(revision) => Ok(revision),
        _ => Err("sync answered taking the anchor with something else".to_string()),
    }
}

/// On the coordinating computer, proposes making an enrolled desktop an admin with the admin key
/// it sent at pairing, so it can take the anchor.
#[cfg(desktop)]
pub async fn sync_promote_device(peers: &SyncServices, device_id: String) -> Result<(), String> {
    run_authority(peers.runtime(), AuthorityAction::Promote(device_id))
        .await
        .map(|_| ())
}

/// Installs a new recovery key from the anchor desktop. The new kit waits for the user to save
/// it, as [`sync_recovery_kit_state`] shows. The printed kit keeps its lineage and still signs a
/// forced handover or an enrollment, but opens no data encrypted after the change; only
/// [`sync_rotate_recovery_kit`] retires it.
#[cfg(desktop)]
pub async fn sync_regenerate_recovery_kit(peers: &SyncServices) -> Result<(), String> {
    match run_authority(peers.runtime(), AuthorityAction::RegenerateRecoveryKit).await? {
        AuthorityAnswer::RecoveryKit => Ok(()),
        _ => Err("sync answered the recovery kit request with something else".to_string()),
    }
}

/// Replaces the printed recovery kit with a new one that the current kit, `kit_code`, signs,
/// on any enrolled desktop. Once the anchor sequences the change, the old code signs nothing
/// and opens no data encrypted after it. The new kit waits for the user to save it, as
/// [`sync_recovery_kit_state`] shows. The derived key is never stored.
#[cfg(desktop)]
pub async fn sync_rotate_recovery_kit(
    peers: &SyncServices,
    kit_code: String,
) -> Result<(), String> {
    let kit_code = KitCode::new(kit_code);
    match run_authority(
        peers.runtime(),
        AuthorityAction::RotateRecoveryKit(kit_code),
    )
    .await?
    {
        AuthorityAnswer::RecoveryKit => Ok(()),
        _ => Err("sync answered the recovery kit request with something else".to_string()),
    }
}

/// The recovery kit of the active vault: whether the vault keeps a kit, and the kit whose seed
/// this device still holds because the user has not confirmed saving it.
pub async fn sync_recovery_kit_state(peers: &SyncServices) -> Result<RecoveryKitState, String> {
    let _kit = RECOVERY_KIT_LOCK.lock().await;
    let pool = peers.vault().connect().await?;
    let mut conn = acquire_kit_connection(&pool).await?;
    recovery_kit::state(
        &mut conn,
        &peers.vault().sync_keys()?,
        &peers.vault().vault_id()?,
    )
    .await
}

/// Creates or replaces the recovery kit of an active vault that does not sync yet; its public
/// keys found the charter when the vault first enrolls a device.
pub async fn sync_create_recovery_kit(peers: &SyncServices) -> Result<(), String> {
    let _kit = RECOVERY_KIT_LOCK.lock().await;
    let pool = peers.vault().connect().await?;
    let mut conn = acquire_kit_connection(&pool).await?;
    recovery_kit::create(
        &mut conn,
        &peers.vault().sync_keys()?,
        &peers.vault().vault_id()?,
        super::now_ms()?,
    )
    .await
}

/// Confirms that the user saved the waiting recovery kit by typing back the last group of its
/// code, then deletes its seed, so no device keeps it. Returns false when the group does not
/// match.
pub async fn sync_recovery_kit_saved(
    peers: &SyncServices,
    last_group: String,
) -> Result<bool, String> {
    let _kit = RECOVERY_KIT_LOCK.lock().await;
    let pool = peers.vault().connect().await?;
    let mut conn = acquire_kit_connection(&pool).await?;
    recovery_kit::confirm_saved(
        &mut conn,
        &peers.vault().sync_keys()?,
        &peers.vault().vault_id()?,
        &last_group,
    )
    .await
}

async fn acquire_kit_connection(
    pool: &sqlx::SqlitePool,
) -> Result<sqlx::pool::PoolConnection<sqlx::Sqlite>, String> {
    pool.acquire()
        .await
        .map_err(|error| format!("acquire sync connection: {error}"))
}

/// Uses a recovery kit on this enrolled desktop: proposes, signed with the recovery admin key
/// the code derives, making this desktop an admin, so it can take the anchor once the anchor
/// sequences the proposal. The derived key is never stored.
#[cfg(desktop)]
pub async fn sync_use_recovery_kit(peers: &SyncServices, code: String) -> Result<(), String> {
    let code = KitCode::new(code);
    run_authority(peers.runtime(), AuthorityAction::UseRecoveryKit(code))
        .await
        .map(|_| ())
}

/// An authorization entry the frontend names, by hexadecimal hash and revision.
#[cfg(desktop)]
#[derive(Debug, Deserialize)]
pub struct EntryTarget {
    hash: String,
    revision: u64,
}

/// Forces the anchor to this enrolled desktop after the anchor is lost: an admin desktop signs
/// the handover with its admin key, any other enrolled desktop with the recovery admin key
/// `kit_code` derives, which then also promotes it to admin. A kit handover continues from
/// `point`, a kit point the contest view offers, or by default from the point the engine
/// chooses, and then removes the old anchor and every device in `remove_devices`. With
/// `quarantine_anchor`, it then quarantines the lost anchor and proposes its removal, which it
/// sequences itself. Returns the authorization revision of the last entry it sealed and how
/// many entries after the handover have not landed yet.
#[cfg(desktop)]
pub async fn sync_force_anchor(
    peers: &SyncServices,
    kit_code: Option<String>,
    point: Option<EntryTarget>,
    remove_devices: Vec<String>,
    quarantine_anchor: bool,
) -> Result<ForceAnchorOutcome, String> {
    let kit_code = kit_code.map(KitCode::new);
    let request = force_request(kit_code, point, remove_devices)?;
    let (outcome, old_anchor) =
        match run_authority(peers.runtime(), AuthorityAction::ForceAnchor(request)).await? {
            AuthorityAnswer::ForcedAnchor {
                revision,
                old_anchor,
                incomplete,
            } => (
                ForceAnchorOutcome {
                    revision,
                    incomplete,
                },
                old_anchor,
            ),
            _ => return Err("sync answered forcing the anchor with something else".to_string()),
        };
    if quarantine_anchor && old_anchor != peers.vault().device_id()? {
        let path = quarantine_path(peers)?;
        {
            let _guard = QUARANTINE_LOCK.lock().await;
            let target = old_anchor.clone();
            blocking(move || Quarantine::load(&path)?.add(&target)).await?;
        }
        peers
            .runtime()
            .request_authority_detached(AuthorityAction::ProposeRemoval(old_anchor))?;
    }
    peers.runtime().sync_now();
    Ok(outcome)
}

/// What a forced anchor handover sealed.
#[cfg(desktop)]
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ForceAnchorOutcome {
    /// The authorization revision of the last entry sealed.
    revision: u64,
    /// How many entries after the handover still wait or were refused; the waiting ones finish
    /// in the service loop.
    incomplete: usize,
}

/// The anchor handover contests of the active vault's sync space, with the actions this
/// device may take in each, the removals the recovery kit's device review lists, and the record
/// storage backstop and growth alerts. `None` before the vault joined a sync space.
pub async fn sync_contests(peers: &SyncServices) -> Result<Option<ContestsDto>, String> {
    contests::read(peers, peers.runtime().records()).await
}

/// As a contestant, or as the anchor withdrawing its objection, yields to the candidate
/// handover `handover` names by hexadecimal hash. Returns the authorization revision of the
/// yield.
#[cfg(desktop)]
pub async fn sync_contest_yield(peers: &SyncServices, handover: String) -> Result<u64, String> {
    let handover = parse_digest(&handover, "handover")?;
    contest_step(peers.runtime(), AuthorityAction::Yield(handover)).await
}

/// As the anchor of the contested instance, blocks the candidate handover `handover` names by
/// removing its target, which keeps the vault frozen until the recovery kit is used. Returns
/// the authorization revision of the objection.
#[cfg(desktop)]
pub async fn sync_contest_object(peers: &SyncServices, handover: String) -> Result<u64, String> {
    let handover = parse_digest(&handover, "handover")?;
    contest_step(peers.runtime(), AuthorityAction::Object(handover)).await
}

/// Resumes full record exchange after the storage backstop stopped it, once the person freed
/// space or chose to continue.
pub fn sync_records_resume(peers: &SyncServices) {
    peers.runtime().records().resume();
    peers.runtime().sync_now();
}

/// The selected authorization state of the active vault's sync space: the anchor, every
/// enrolled device with its role, and whether this installation is an admin. `None` before the
/// vault joined a sync space.
pub async fn sync_authority(peers: &SyncServices) -> Result<Option<AuthorityView>, String> {
    authority::read(peers).await
}

/// The authorization proposals this device made that wait for the anchor or that the anchor
/// refused, newest first.
pub async fn sync_outbox_list(peers: &SyncServices) -> Result<Vec<OutboxEntryView>, String> {
    authority::outbox(peers).await
}

/// The first rows removed devices changed after their removal cutoff that no admin decided yet,
/// with their total.
pub async fn sync_late_changes(peers: &SyncServices) -> Result<LateChangesView, String> {
    authority::late_changes(peers).await
}

/// A late change, by removal revision, table name, and row key.
#[cfg(desktop)]
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LateChangeTarget {
    removal_revision: u64,
    table: String,
    row_key: String,
}

/// On an admin desktop, applies a late change with the local writer and proposes restoring it,
/// so every device records the decision once the anchor sequences it.
#[cfg(desktop)]
pub async fn sync_late_change_restore(
    peers: &SyncServices,
    target: LateChangeTarget,
) -> Result<(), String> {
    resolve_late(peers.runtime(), target, LateResolution::Restore).await
}

/// On an admin desktop, proposes discarding a late change for good.
#[cfg(desktop)]
pub async fn sync_late_change_discard(
    peers: &SyncServices,
    target: LateChangeTarget,
) -> Result<(), String> {
    resolve_late(peers.runtime(), target, LateResolution::Discard).await
}

/// On an admin desktop, proposes removing another enrolled device from the vault. The removal
/// is permanent once the anchor sequences it; the anchor itself cannot be removed.
#[cfg(desktop)]
pub async fn sync_remove_device(peers: &SyncServices, device_id: String) -> Result<(), String> {
    run_authority(peers.runtime(), AuthorityAction::Remove(device_id)).await?;
    peers.runtime().sync_now();
    Ok(())
}

#[cfg(desktop)]
async fn resolve_late(
    runtime: &SyncRuntime,
    target: LateChangeTarget,
    resolution: LateResolution,
) -> Result<(), String> {
    let decision = late_decision(target, resolution)?;
    run_authority(runtime, AuthorityAction::ResolveLate(decision)).await?;
    runtime.sync_now();
    Ok(())
}

/// Resolves the table name of a late change target against the vault manifest.
#[cfg(desktop)]
fn late_decision(
    target: LateChangeTarget,
    resolution: LateResolution,
) -> Result<LateDecision, String> {
    let table = ganbaru_sync::Engine::vault()
        .manifest()
        .table_named(&target.table)
        .ok_or_else(|| "the late change names an unknown table".to_string())?
        .id;
    if target.removal_revision == 0 {
        return Err("the late change names no removal".to_string());
    }
    Ok(LateDecision {
        removal_revision: target.removal_revision,
        table,
        row_key: target.row_key,
        resolution,
    })
}

#[cfg(desktop)]
async fn contest_step(runtime: &SyncRuntime, action: AuthorityAction) -> Result<u64, String> {
    let revision = match run_authority(runtime, action).await? {
        AuthorityAnswer::Contested(revision) => revision,
        _ => return Err("sync answered a contest action with something else".to_string()),
    };
    runtime.sync_now();
    Ok(revision)
}

/// The forced handover the frontend asks for, with a bounded device review.
#[cfg(desktop)]
fn force_request(
    kit: Option<KitCode>,
    point: Option<EntryTarget>,
    remove_devices: Vec<String>,
) -> Result<ForceRequest, String> {
    if kit.is_none() && (point.is_some() || !remove_devices.is_empty()) {
        return Err("only a recovery kit chooses a kit point or removes devices".to_string());
    }
    if remove_devices.len() > MAX_REVIEW_REMOVALS {
        return Err("the device review marks too many devices".to_string());
    }
    if remove_devices
        .iter()
        .any(|device_id| device_id.is_empty() || device_id.len() > MAX_DEVICE_ID_BYTES)
    {
        return Err("the device review names an invalid device".to_string());
    }
    let point = point
        .map(|point| {
            Ok::<_, String>(ContestEntry {
                hash: parse_digest(&point.hash, "kit point")?,
                revision: point.revision,
            })
        })
        .transpose()?;
    Ok(ForceRequest {
        kit,
        point,
        removals: remove_devices,
    })
}

/// A 32-byte hash in lowercase hexadecimal.
#[cfg(desktop)]
fn parse_digest(text: &str, what: &str) -> Result<Digest32, String> {
    parse_hex::<32>(text).ok_or_else(|| format!("the {what} hash is not valid"))
}

#[cfg(desktop)]
pub(super) async fn run_authority(
    runtime: &SyncRuntime,
    action: AuthorityAction,
) -> Result<AuthorityAnswer, String> {
    let reply = runtime.request_authority(action)?;
    tokio::time::timeout(AUTHORITY_TIMEOUT, reply)
        .await
        .map_err(|_| "sync did not run the request in time".to_string())?
        .map_err(|_| "sync stopped before the request ran".to_string())?
}

fn quarantine_path(peers: &SyncServices) -> Result<std::path::PathBuf, String> {
    let vault_id = peers.vault().vault_id()?;
    Ok(peers.vault().sync_files(&vault_id)?.quarantine_path())
}

async fn close_recovery(
    runtime: &SyncRuntime,
    target: RecoveryTarget,
    action: RecoveryAction,
) -> Result<Option<String>, String> {
    let table = recovery::restorers().table(&target.table)?;
    let reply = runtime.request_recovery(RecoveryChoice {
        table,
        row_key: target.row_key,
        action,
    })?;
    tokio::time::timeout(RECOVERY_TIMEOUT, reply)
        .await
        .map_err(|_| "sync did not run the recovery action in time".to_string())?
        .map_err(|_| "sync stopped before the recovery action ran".to_string())?
}

#[cfg(all(test, desktop))]
mod tests {
    use super::*;

    fn target(removal_revision: u64, table: &str) -> LateChangeTarget {
        LateChangeTarget {
            removal_revision,
            table: table.to_string(),
            row_key: "note-late".to_string(),
        }
    }

    #[test]
    fn sync_late_decision_resolves_the_table_by_name() {
        let decision =
            late_decision(target(3, "quick_notes"), LateResolution::Discard).expect("decision");
        let table = ganbaru_sync::Engine::vault()
            .manifest()
            .table_named("quick_notes")
            .expect("quick notes table")
            .id;
        assert_eq!(
            decision,
            LateDecision {
                removal_revision: 3,
                table,
                row_key: "note-late".to_string(),
                resolution: LateResolution::Discard,
            }
        );
    }

    #[test]
    fn sync_late_decision_refuses_unknown_tables_and_missing_removals() {
        assert!(late_decision(target(3, "sync_ops"), LateResolution::Restore).is_err());
        assert!(late_decision(target(0, "quick_notes"), LateResolution::Restore).is_err());
    }
}
