//! Commands for the sync status, its subscription, controls, recovery offers, quarantine, and
//! the authority of an admin desktop.

#[cfg(desktop)]
pub(crate) mod companion;
#[cfg(any(mobile, test))]
pub(crate) mod connectivity;
pub(crate) mod lan;
pub(crate) mod receiver;
pub(crate) mod server;
pub(crate) mod server_join;

use crate::runtime::peers_host::events::{SyncNotice, SyncSubscribers};
use ganbaru_peers::SyncServices;
use ganbaru_peers::sync::authority::AuthorityView;
use ganbaru_peers::sync::authority::LateChangesView;
use ganbaru_peers::sync::authority::OutboxEntryView;
use ganbaru_peers::sync::contests::ContestsDto;
#[cfg(desktop)]
use ganbaru_peers::sync::controls::EntryTarget;
#[cfg(desktop)]
use ganbaru_peers::sync::controls::ForceAnchorOutcome;
#[cfg(any(mobile, test))]
use ganbaru_peers::sync::controls::ForegroundReport;
#[cfg(desktop)]
use ganbaru_peers::sync::controls::LateChangeTarget;
use ganbaru_peers::sync::controls::RecoveryTarget;
use ganbaru_peers::sync::recovery::RecoveryEntryView;
use ganbaru_peers::sync::recovery_kit::RecoveryKitState;
use ganbaru_peers::sync::status::SyncStatusView;
use tauri::ipc::Channel;
use tauri::{Runtime, State, Webview};

/// Longest subscription id, which fits a UUID.
const MAX_SUBSCRIPTION_ID_BYTES: usize = 64;

/// The latest sync status of the active vault.
#[tauri::command]
pub fn sync_status(peers: State<'_, SyncServices>) -> Result<SyncStatusView, String> {
    ganbaru_peers::sync::controls::sync_status(&peers)
}

/// Streams status and applied-change notices to the calling WebView, replacing its previous
/// subscription.
#[tauri::command]
pub fn sync_subscribe<R: Runtime>(
    webview: Webview<R>,
    subscribers: State<'_, SyncSubscribers>,
    subscription_id: String,
    channel: Channel<SyncNotice>,
) -> Result<(), String> {
    validate_subscription_id(&subscription_id)?;
    subscribers.subscribe(webview.label().to_string(), subscription_id, channel)
}

/// Ends the calling WebView's subscription when it is still the current one.
#[tauri::command]
pub fn sync_unsubscribe<R: Runtime>(
    webview: Webview<R>,
    subscribers: State<'_, SyncSubscribers>,
    subscription_id: String,
) -> Result<(), String> {
    validate_subscription_id(&subscription_id)?;
    subscribers.unsubscribe(webview.label(), &subscription_id)
}

fn validate_subscription_id(id: &str) -> Result<(), String> {
    if id.is_empty()
        || id.len() > MAX_SUBSCRIPTION_ID_BYTES
        || !id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    {
        return Err("sync subscription id is invalid".to_string());
    }
    Ok(())
}

/// Runs a sync pass now.
#[tauri::command]
pub fn sync_now(peers: State<'_, SyncServices>) {
    ganbaru_peers::sync::controls::sync_now(&peers)
}

/// Reports whether the phone app is in the foreground. Going to the background stops the
/// member listener before the command returns, so the phone listens only while it is visible;
/// coming to the foreground reports what background passes applied, so views left loaded reload,
/// and runs a pass, which starts the listener when this phone is an enrolled member.
///
/// Coming to the foreground also removes the system notifications posted for rows of the
/// notifications list, and reports whether one of them was tapped. Going to the background marks
/// the rows unread then as announced, so a later background pass posts only newer ones.
#[cfg(any(mobile, test))]
#[tauri::command]
pub async fn sync_set_foreground(
    peers: State<'_, SyncServices>,
    visible: bool,
) -> Result<ForegroundReport, String> {
    ganbaru_peers::sync::controls::sync_set_foreground(&peers, visible).await
}

/// Pauses or resumes exchanges on this device. Local changes keep sealing while paused.
#[tauri::command]
pub fn sync_set_paused(peers: State<'_, SyncServices>, paused: bool) -> Result<(), String> {
    ganbaru_peers::sync::controls::sync_set_paused(&peers, paused)
}

/// Deleted rows that kept edits their deletion did not see, newest edit first.
#[tauri::command]
pub async fn sync_recovery_list(
    peers: State<'_, SyncServices>,
) -> Result<Vec<RecoveryEntryView>, String> {
    ganbaru_peers::sync::controls::sync_recovery_list(&peers).await
}

/// Restores a recovery offer as a new row and closes the offer on every device. Returns the
/// new row id.
#[tauri::command]
pub async fn sync_recovery_restore(
    peers: State<'_, SyncServices>,
    target: RecoveryTarget,
) -> Result<Option<String>, String> {
    ganbaru_peers::sync::controls::sync_recovery_restore(&peers, target).await
}

/// Discards a recovery offer on every device.
#[tauri::command]
pub async fn sync_recovery_discard(
    peers: State<'_, SyncServices>,
    target: RecoveryTarget,
) -> Result<(), String> {
    ganbaru_peers::sync::controls::sync_recovery_discard(&peers, target).await
}

/// Resets sync state on the coordinating computer or a removed device: removes every device
/// enrolled for the vault and clears the engine tables and this installation's writer state. A
/// computer then founds a new space that republishes every current row, unless it lost its
/// sync network key; a phone or a computer without its key enrolls again after a restart. Unenrolled
/// devices pair again. A client refuses it.
#[tauri::command]
pub async fn sync_reset_state(peers: State<'_, SyncServices>) -> Result<(), String> {
    ganbaru_peers::sync::controls::sync_reset_state(&peers).await
}

/// The devices this installation quarantined in the active vault.
#[tauri::command]
pub async fn sync_quarantine_list(peers: State<'_, SyncServices>) -> Result<Vec<String>, String> {
    ganbaru_peers::sync::controls::sync_quarantine_list(&peers).await
}

/// Quarantines another device of the active vault on this installation at once: its
/// connections are refused and the operations its writers sealed are not stored. On an admin
/// desktop it also proposes removing the device from the vault, which is permanent once the
/// anchor sequences it.
#[tauri::command]
pub async fn sync_quarantine_device(
    peers: State<'_, SyncServices>,
    device_id: String,
) -> Result<(), String> {
    ganbaru_peers::sync::controls::sync_quarantine_device(&peers, device_id).await
}

/// Lifts the quarantine of a device on this installation, so its operations arrive again. A
/// removal the anchor already sequenced stays.
#[tauri::command]
pub async fn sync_quarantine_lift(
    peers: State<'_, SyncServices>,
    device_id: String,
) -> Result<(), String> {
    ganbaru_peers::sync::controls::sync_quarantine_lift(&peers, device_id).await
}

/// Seals a handover that makes this enrolled admin desktop the anchor of the vault's sync space,
/// after an exchange that leaves it current with the coordinator. Returns the authorization
/// revision of the handover.
#[cfg(desktop)]
#[tauri::command]
pub async fn sync_take_anchor(peers: State<'_, SyncServices>) -> Result<u64, String> {
    ganbaru_peers::sync::controls::sync_take_anchor(&peers).await
}

/// On the coordinating computer, proposes making an enrolled desktop an admin with the admin key
/// it sent at pairing, so it can take the anchor.
#[cfg(desktop)]
#[tauri::command]
pub async fn sync_promote_device(
    peers: State<'_, SyncServices>,
    device_id: String,
) -> Result<(), String> {
    ganbaru_peers::sync::controls::sync_promote_device(&peers, device_id).await
}

/// Installs a new recovery key from the anchor desktop. The new kit waits for the user to save
/// it, as [`sync_recovery_kit_state`] shows. The printed kit keeps its lineage and still signs a
/// forced handover or an enrollment, but opens no data encrypted after the change; only
/// [`sync_rotate_recovery_kit`] retires it.
#[cfg(desktop)]
#[tauri::command]
pub async fn sync_regenerate_recovery_kit(peers: State<'_, SyncServices>) -> Result<(), String> {
    ganbaru_peers::sync::controls::sync_regenerate_recovery_kit(&peers).await
}

/// Replaces the printed recovery kit with a new one that the current kit, `kit_code`, signs,
/// on any enrolled desktop. Once the anchor sequences the change, the old code signs nothing
/// and opens no data encrypted after it. The new kit waits for the user to save it, as
/// [`sync_recovery_kit_state`] shows. The derived key is never stored.
#[cfg(desktop)]
#[tauri::command]
pub async fn sync_rotate_recovery_kit(
    peers: State<'_, SyncServices>,
    kit_code: String,
) -> Result<(), String> {
    ganbaru_peers::sync::controls::sync_rotate_recovery_kit(&peers, kit_code).await
}

/// The recovery kit of the active vault: whether the vault keeps a kit, and the kit whose seed
/// this device still holds because the user has not confirmed saving it.
#[tauri::command]
pub async fn sync_recovery_kit_state(
    peers: State<'_, SyncServices>,
) -> Result<RecoveryKitState, String> {
    ganbaru_peers::sync::controls::sync_recovery_kit_state(&peers).await
}

/// Creates or replaces the recovery kit of an active vault that does not sync yet; its public
/// keys found the charter when the vault first enrolls a device.
#[tauri::command]
pub async fn sync_create_recovery_kit(peers: State<'_, SyncServices>) -> Result<(), String> {
    ganbaru_peers::sync::controls::sync_create_recovery_kit(&peers).await
}

/// Confirms that the user saved the waiting recovery kit by typing back the last group of its
/// code, then deletes its seed, so no device keeps it. Returns false when the group does not
/// match.
#[tauri::command]
pub async fn sync_recovery_kit_saved(
    peers: State<'_, SyncServices>,
    last_group: String,
) -> Result<bool, String> {
    ganbaru_peers::sync::controls::sync_recovery_kit_saved(&peers, last_group).await
}

/// Uses a recovery kit on this enrolled desktop: proposes, signed with the recovery admin key
/// the code derives, making this desktop an admin, so it can take the anchor once the anchor
/// sequences the proposal. The derived key is never stored.
#[cfg(desktop)]
#[tauri::command]
pub async fn sync_use_recovery_kit(
    peers: State<'_, SyncServices>,
    code: String,
) -> Result<(), String> {
    ganbaru_peers::sync::controls::sync_use_recovery_kit(&peers, code).await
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
#[tauri::command]
pub async fn sync_force_anchor(
    peers: State<'_, SyncServices>,
    kit_code: Option<String>,
    point: Option<EntryTarget>,
    remove_devices: Vec<String>,
    quarantine_anchor: bool,
) -> Result<ForceAnchorOutcome, String> {
    ganbaru_peers::sync::controls::sync_force_anchor(
        &peers,
        kit_code,
        point,
        remove_devices,
        quarantine_anchor,
    )
    .await
}

/// The anchor handover contests of the active vault's sync space, with the actions this
/// device may take in each, the removals the recovery kit's device review lists, and the record
/// storage backstop and growth alerts. `None` before the vault joined a sync space.
#[tauri::command]
pub async fn sync_contests(peers: State<'_, SyncServices>) -> Result<Option<ContestsDto>, String> {
    ganbaru_peers::sync::controls::sync_contests(&peers).await
}

/// As a contestant, or as the anchor withdrawing its objection, yields to the candidate
/// handover `handover` names by hexadecimal hash. Returns the authorization revision of the
/// yield.
#[cfg(desktop)]
#[tauri::command]
pub async fn sync_contest_yield(
    peers: State<'_, SyncServices>,
    handover: String,
) -> Result<u64, String> {
    ganbaru_peers::sync::controls::sync_contest_yield(&peers, handover).await
}

/// As the anchor of the contested instance, blocks the candidate handover `handover` names by
/// removing its target, which keeps the vault frozen until the recovery kit is used. Returns
/// the authorization revision of the objection.
#[cfg(desktop)]
#[tauri::command]
pub async fn sync_contest_object(
    peers: State<'_, SyncServices>,
    handover: String,
) -> Result<u64, String> {
    ganbaru_peers::sync::controls::sync_contest_object(&peers, handover).await
}

/// Resumes full record exchange after the storage backstop stopped it, once the person freed
/// space or chose to continue.
#[tauri::command]
pub fn sync_records_resume(peers: State<'_, SyncServices>) {
    ganbaru_peers::sync::controls::sync_records_resume(&peers)
}

/// The selected authorization state of the active vault's sync space: the anchor, every
/// enrolled device with its role, and whether this installation is an admin. `None` before the
/// vault joined a sync space.
#[tauri::command]
pub async fn sync_authority(
    peers: State<'_, SyncServices>,
) -> Result<Option<AuthorityView>, String> {
    ganbaru_peers::sync::controls::sync_authority(&peers).await
}

/// The authorization proposals this device made that wait for the anchor or that the anchor
/// refused, newest first.
#[tauri::command]
pub async fn sync_outbox_list(
    peers: State<'_, SyncServices>,
) -> Result<Vec<OutboxEntryView>, String> {
    ganbaru_peers::sync::controls::sync_outbox_list(&peers).await
}

/// The first rows removed devices changed after their removal cutoff that no admin decided yet,
/// with their total.
#[tauri::command]
pub async fn sync_late_changes(peers: State<'_, SyncServices>) -> Result<LateChangesView, String> {
    ganbaru_peers::sync::controls::sync_late_changes(&peers).await
}

/// On an admin desktop, applies a late change with the local writer and proposes restoring it,
/// so every device records the decision once the anchor sequences it.
#[cfg(desktop)]
#[tauri::command]
pub async fn sync_late_change_restore(
    peers: State<'_, SyncServices>,
    target: LateChangeTarget,
) -> Result<(), String> {
    ganbaru_peers::sync::controls::sync_late_change_restore(&peers, target).await
}

/// On an admin desktop, proposes discarding a late change for good.
#[cfg(desktop)]
#[tauri::command]
pub async fn sync_late_change_discard(
    peers: State<'_, SyncServices>,
    target: LateChangeTarget,
) -> Result<(), String> {
    ganbaru_peers::sync::controls::sync_late_change_discard(&peers, target).await
}

/// On an admin desktop, proposes removing another enrolled device from the vault. The removal
/// is permanent once the anchor sequences it; the anchor itself cannot be removed.
#[cfg(desktop)]
#[tauri::command]
pub async fn sync_remove_device(
    peers: State<'_, SyncServices>,
    device_id: String,
) -> Result<(), String> {
    ganbaru_peers::sync::controls::sync_remove_device(&peers, device_id).await
}
