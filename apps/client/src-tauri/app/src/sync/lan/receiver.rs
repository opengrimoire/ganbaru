//! Snapshot bootstrap: receiving a vault copy, activating it, acknowledging it, and reporting
//! the sync status of this device.

use super::pairing::{PairingManager, PendingAcknowledgement, PendingActivation};
use super::protocol::BundleMetadata;
use super::transport::{BundleSource, FetchedBundle, TransferCancellation};
use crate::peers::SyncServices;
use crate::peers::background::Job;
use crate::peers::vault_copies::{ActivationDisk, Recovery, StagedCopy};
use serde::Serialize;
use std::sync::Mutex;
use std::time::Duration;

/// How often the enrollment loop retries a pending acknowledgement and the person key release.
const ENROLLMENT_RETRY_DELAY: Duration = Duration::from_secs(30);

/// Error returned while a vault other than the enrolled one is active. The webview maps it to a
/// localized status, so the text is stable.
pub(crate) const ENROLLED_VAULT_INACTIVE: &str = "the synced vault is not active on this device";

/// Refuses LAN sync work for the synced vault while another vault is active, so switching vaults
/// suspends that work instead of retargeting it. Before the synced vault has been activated here,
/// the active vault is the one the first enrollment replaces, and activation keeps it.
pub(crate) fn ensure_enrolled_vault_active(
    replica_ready: bool,
    active_vault_id: &str,
    enrolled_vault_id: &str,
) -> Result<(), String> {
    if replica_ready && active_vault_id != enrolled_vault_id {
        return Err(ENROLLED_VAULT_INACTIVE.to_string());
    }
    Ok(())
}

fn ensure_enrolled_vault_active_for(
    peers: &SyncServices,
    pairing: &PairingManager,
    enrolled_vault_id: &str,
) -> Result<(), String> {
    ensure_enrolled_vault_active(
        pairing.replica_ready()?,
        &peers.vault().vault_id()?,
        enrolled_vault_id,
    )
}

/// Where a received vault is activated.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Destination {
    /// Replaces the vault in use, carrying this device's changes forward when it holds the same
    /// vault.
    ActiveVault,
    /// A first enrollment on a computer: a new folder, so the vault in use stays where it is.
    #[cfg_attr(not(desktop), allow(dead_code))]
    NewFolder,
}

/// A first enrollment on a computer that holds another vault activates the synced vault in a new
/// folder. Everything else, including every Android receive, replaces the vault in use.
fn destination(
    desktop: bool,
    replica_ready: bool,
    active_holds_enrolled_vault: bool,
) -> Destination {
    if desktop && !replica_ready && !active_holds_enrolled_vault {
        Destination::NewFolder
    } else {
        Destination::ActiveVault
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReceiveOutcome {
    transfer_id: Option<String>,
    activated: bool,
    in_progress: bool,
}

/// Snapshot bootstrap state of this device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum BootstrapState {
    /// Nothing to copy: this device is not enrolled with a coordinator, or holds its copy already.
    None,
    /// Enrolled with a coordinator, but the synced vault has not been copied here yet.
    Required,
    /// A vault copy is being received.
    Running,
}

/// Sync status of this device, derived from pairing and receiver state only.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SyncDeviceStatus {
    /// Whether this device is enrolled: pinned to a coordinator, or coordinating enrolled devices.
    enrolled: bool,
    /// The coordinator of the enrollment: the pinned coordinator, or this desktop when it coordinates.
    coordinator_device_id: Option<String>,
    bootstrap: BootstrapState,
}

fn bootstrap_state(pinned: bool, replica_ready: bool, running: bool) -> BootstrapState {
    if running {
        BootstrapState::Running
    } else if pinned && !replica_ready {
        BootstrapState::Required
    } else {
        BootstrapState::None
    }
}

/// Reports whether this device is enrolled, which device coordinates the enrollment, and whether a
/// snapshot bootstrap is required or running.
pub(crate) fn sync_device_status(peers: &SyncServices) -> Result<SyncDeviceStatus, String> {
    let pairing = peers.pairing();
    let running = peers.receiver().is_running();
    if !pairing.is_loaded()? {
        return Ok(SyncDeviceStatus {
            enrolled: false,
            coordinator_device_id: None,
            bootstrap: bootstrap_state(false, false, running),
        });
    }
    let coordinator_device_id = pairing.current_coordinator()?;
    let pinned = pairing.coordinator_pin()?.is_some();
    Ok(SyncDeviceStatus {
        enrolled: coordinator_device_id.is_some(),
        coordinator_device_id,
        bootstrap: bootstrap_state(pinned, pairing.replica_ready()?, running),
    })
}

/// Whether this device is receiving a vault copy. At most one receive runs at a time, and its
/// cancellation lives in the phase, so a cancel never misses a receive that has started.
#[derive(Default)]
enum ReceiverPhase {
    #[default]
    Idle,
    Receiving {
        cancellation: TransferCancellation,
    },
}

/// Holds the receiving phase for one receive and returns the receiver to idle when dropped, so
/// an error, a panic, or a dropped command future cannot leave it running.
struct ReceiveGuard<'a> {
    lifecycle: &'a ReceiverLifecycle,
    cancellation: TransferCancellation,
}

impl Drop for ReceiveGuard<'_> {
    fn drop(&mut self) {
        match self.lifecycle.phase.lock() {
            Ok(mut phase) => *phase = ReceiverPhase::Idle,
            Err(poisoned) => *poisoned.into_inner() = ReceiverPhase::Idle,
        }
    }
}

#[derive(Default)]
pub(crate) struct ReceiverLifecycle {
    phase: Mutex<ReceiverPhase>,
    /// Folder the user chose for the first enrollment on a computer. The webview never names it; it
    /// only asks for the native folder picker.
    #[cfg_attr(not(desktop), allow(dead_code))]
    join_folder: Mutex<Option<std::path::PathBuf>>,
}

impl ReceiverLifecycle {
    /// Whether a vault copy is being received.
    fn is_running(&self) -> bool {
        self.phase
            .lock()
            .map(|phase| matches!(*phase, ReceiverPhase::Receiving { .. }))
            .unwrap_or(true)
    }

    #[cfg_attr(not(desktop), allow(dead_code))]
    fn join_folder(&self) -> Result<Option<std::path::PathBuf>, String> {
        self.join_folder
            .lock()
            .map(|folder| folder.clone())
            .map_err(|_| "synced vault folder choice is unavailable".to_string())
    }

    #[cfg_attr(not(desktop), allow(dead_code))]
    fn set_join_folder(&self, folder: Option<std::path::PathBuf>) -> Result<(), String> {
        *self
            .join_folder
            .lock()
            .map_err(|_| "synced vault folder choice is unavailable".to_string())? = folder;
        Ok(())
    }
}

/// Keeps `folder`, which the user picked for the first enrollment on a computer, for the next
/// bootstrap and returns it as shown text. A folder that holds files, or that lies inside or
/// holds another vault, is refused.
#[cfg(desktop)]
pub(crate) fn choose_join_folder(
    peers: &SyncServices,
    folder: std::path::PathBuf,
) -> Result<String, String> {
    peers
        .copies()
        .resolve_join_folder(Some(&folder), &folder, "")?;
    let shown = ganbaru_vault::path_to_string(&folder, "synced vault folder")?;
    peers.receiver().set_join_folder(Some(folder))?;
    Ok(shown)
}

/// Forgets the chosen folder, so the next first enrollment uses the default location.
#[cfg(desktop)]
pub(crate) fn sync_reset_join_folder(peers: &SyncServices) -> Result<(), String> {
    peers.receiver().set_join_folder(None)
}

impl ReceiverLifecycle {
    /// Starts a receive, or returns `None` while another receive runs.
    fn try_begin(&self) -> Result<Option<ReceiveGuard<'_>>, String> {
        let mut phase = self
            .phase
            .lock()
            .map_err(|_| "receiver state is unavailable".to_string())?;
        if matches!(*phase, ReceiverPhase::Receiving { .. }) {
            return Ok(None);
        }
        let cancellation = TransferCancellation::default();
        *phase = ReceiverPhase::Receiving {
            cancellation: cancellation.clone(),
        };
        Ok(Some(ReceiveGuard {
            lifecycle: self,
            cancellation,
        }))
    }

    /// Cancels the running receive. Does nothing while idle.
    fn cancel(&self) -> Result<(), String> {
        let phase = self
            .phase
            .lock()
            .map_err(|_| "receiver state is unavailable".to_string())?;
        if let ReceiverPhase::Receiving { cancellation } = &*phase {
            cancellation.cancel();
        }
        Ok(())
    }
}

/// The answer to a receive request while another receive runs.
fn receive_in_progress() -> ReceiveOutcome {
    ReceiveOutcome {
        transfer_id: None,
        activated: false,
        in_progress: true,
    }
}

/// Copies the synced vault to this device: the first copy after enrolling, or a fresh copy that
/// replaces the vault in use.
pub(crate) async fn sync_request_snapshot(peers: &SyncServices) -> Result<ReceiveOutcome, String> {
    receive_if_idle(peers).await
}

pub(crate) fn sync_cancel_join(peers: &SyncServices) -> Result<(), String> {
    peers.receiver().cancel()
}

async fn receive_if_idle(peers: &SyncServices) -> Result<ReceiveOutcome, String> {
    let lifecycle = peers.receiver();
    let Some(guard) = lifecycle.try_begin()? else {
        return Ok(receive_in_progress());
    };
    receive(peers, &guard.cancellation).await
}

async fn receive(
    peers: &SyncServices,
    cancellation: &TransferCancellation,
) -> Result<ReceiveOutcome, String> {
    let pairing = peers.pairing().clone();
    if let Some(transfer_id) = finish_interrupted_activation(peers, &pairing).await? {
        peers.platform().reload_views()?;
        return Ok(ReceiveOutcome {
            transfer_id: Some(transfer_id),
            activated: true,
            in_progress: false,
        });
    }
    flush_pending_acknowledgement(peers).await?;
    let coordinator = pairing
        .coordinator_pin()?
        .ok_or_else(|| "this device is not enrolled with a coordinator".to_string())?;
    ensure_enrolled_vault_active_for(peers, &pairing, &coordinator.vault_id)?;
    let replica_ready = pairing.replica_ready()?;
    let destination = destination(
        cfg!(desktop),
        replica_ready,
        peers.vault().vault_id()? == coordinator.vault_id,
    );
    #[cfg(not(desktop))]
    debug_assert_eq!(destination, Destination::ActiveVault);
    let previous = peers.copies().replaced_vault_policy()?;
    #[cfg(desktop)]
    let join_folder = match destination {
        Destination::NewFolder => Some(prepare_join_folder(peers)?),
        Destination::ActiveVault => None,
    };

    let pinned = crate::sync::pinned_trust(Some(&coordinator), &coordinator.vault_id)?;
    let sources = bundle_sources(
        peers,
        &coordinator.vault_id,
        &coordinator.device_id,
        pinned.as_ref().map(|(charter, _)| charter.hash()),
    )
    .await;
    if sources.is_empty() {
        return Err(NO_TRUSTED_SOURCE_ERROR.to_string());
    }
    let mut remaining = sources.as_slice();
    let (source, metadata, staging) = loop {
        let FetchedBundle {
            source,
            metadata,
            archive,
        } = super::transport::fetch_bundle(
            &pairing,
            remaining,
            super::current_compatibility(peers),
            cancellation,
        )
        .await?;
        #[cfg(desktop)]
        let staging = match &join_folder {
            Some(folder) => peers
                .copies()
                .staging_path_in(&folder.parent, &metadata.transfer_id),
            None => peers.copies().staging_path(&metadata.transfer_id)?,
        };
        #[cfg(not(desktop))]
        let staging = peers.copies().staging_path(&metadata.transfer_id)?;
        match stage_fetched_copy(
            peers,
            &pairing,
            &archive,
            &staging,
            &metadata,
            pinned.clone(),
        )
        .await
        {
            Ok(()) => break (source, metadata, staging),
            Err(error) => {
                remaining = after_source(remaining, &source);
                if remaining.is_empty() {
                    return Err(error);
                }
                eprintln!("vault copy from {} refused: {error}", source.describe());
            }
        }
    };
    let from_coordinator = source == BundleSource::Coordinator;
    #[cfg(desktop)]
    let new_folder = match &join_folder {
        Some(folder) => Some(resolve_staged_join_folder(peers, folder, &staging)?),
        None => None,
    };

    #[cfg(desktop)]
    let target = match &new_folder {
        Some(target) => target.clone(),
        None => peers.copies().replace_target()?,
    };
    #[cfg(not(desktop))]
    let target = peers.copies().replace_target()?;
    let pending = PendingAcknowledgement {
        vault_id: metadata.vault_id.clone(),
        device_id: pairing.device_id()?,
        transfer_id: metadata.transfer_id.clone(),
    };
    pairing.begin_activation(PendingActivation {
        acknowledgement: pending.clone(),
        target,
        staging: staging.clone(),
        from_coordinator,
    })?;
    let copy = StagedCopy {
        staging: &staging,
        transfer_id: &metadata.transfer_id,
        vault_id: &metadata.vault_id,
    };
    #[cfg(desktop)]
    let activated = match new_folder {
        Some(target) => {
            let activated = peers.copies().activate_in_new_folder(copy, target).await;
            if activated.is_ok() {
                peers.receiver().set_join_folder(None)?;
            }
            activated
        }
        None => peers.copies().activate(copy, previous).await,
    };
    #[cfg(not(desktop))]
    let activated = peers.copies().activate(copy, previous).await;
    if let Err(error) = activated {
        // The activation may have failed after the copy took its place, so the outcome is
        // judged from disk instead of assumed.
        match finish_interrupted_activation(peers, &pairing).await {
            Ok(Some(_)) => peers.platform().reload_views()?,
            Ok(None) => {}
            Err(resolve) => eprintln!("vault copy activation left undecided: {resolve}"),
        }
        return Err(error);
    }
    pairing.record_activation(&pending.transfer_id)?;
    let acknowledged = super::transport::acknowledge_new_copy(&pairing, &source, &pending).await;
    // The copy is active either way, so a lost answer is no failure of the copy.
    if let Err(error) = &acknowledged {
        eprintln!(
            "vault copy from {}: acknowledgement failed: {error}",
            source.describe()
        );
    }
    if from_coordinator && acknowledged.is_ok() {
        pairing.clear_pending_acknowledgement(&pending.transfer_id)?;
    }
    // The background pass sends a pending acknowledgement to the coordinator again and cleans up
    // after it. A member's copy is settled as it activates: the member releases an unacknowledged
    // copy when its reservation expires.
    if (acknowledged.is_ok() || !from_coordinator)
        && let Err(error) = pairing.remove_staging(&pending.transfer_id)
    {
        eprintln!("failed to clean completed vault transfer: {error}");
    }
    peers.platform().reload_views()?;
    Ok(ReceiveOutcome {
        transfer_id: Some(metadata.transfer_id),
        activated: true,
        in_progress: false,
    })
}

/// Copies the vault a new device just joined or recovered through its server and opens it: on a
/// computer in a new folder, on Android in place of the phone's vault, which is backed up first
/// unless it is the untouched starter. The enrollment admits this device without a coordinator
/// pin. A copy is settled once it opens, so an unanswered acknowledgement only leaves the server
/// to release its reservation when it expires. The copy is verified against `binding`: the
/// charter the enrollment was signed under, and the kit keys the server answered or the keys this
/// device joined with.
pub(crate) async fn receive_recovered(
    peers: &SyncServices,
    target: ganbaru_sync_replica::anchor_link::ServerTarget,
    vault_id: String,
    binding: crate::sync::RecoveryBinding,
) -> Result<ReceiveOutcome, String> {
    let lifecycle = peers.receiver();
    let Some(guard) = lifecycle.try_begin()? else {
        return Ok(receive_in_progress());
    };
    let source = BundleSource::Recovery { target, vault_id };
    receive_recovered_copy(peers, source, &binding, &guard.cancellation).await
}

async fn receive_recovered_copy(
    peers: &SyncServices,
    source: BundleSource,
    binding: &crate::sync::RecoveryBinding,
    cancellation: &TransferCancellation,
) -> Result<ReceiveOutcome, String> {
    let pairing = peers.pairing().clone();
    #[cfg(desktop)]
    let folder = prepare_join_folder(peers)?;
    #[cfg(not(desktop))]
    let previous = peers.copies().replaced_vault_policy()?;
    let FetchedBundle {
        source,
        metadata,
        archive,
    } = super::transport::fetch_bundle(
        &pairing,
        &[source],
        super::current_compatibility(peers),
        cancellation,
    )
    .await?;
    #[cfg(desktop)]
    let staging = peers
        .copies()
        .staging_path_in(&folder.parent, &metadata.transfer_id);
    #[cfg(not(desktop))]
    let staging = peers.copies().staging_path(&metadata.transfer_id)?;
    let marker = crate::sync::sync_files(peers, &metadata.vault_id)?.server_sync_path();
    let staged = async {
        peers
            .copies()
            .stage_archive(&archive, &staging, &metadata.vault_id)
            .await?;
        settle_recovered_copy(&staging, &marker, &metadata.vault_id, binding).await?;
        crate::sync::prepare_staged_copy(
            peers,
            &staging,
            &metadata.vault_id,
            metadata.derived_state_stale,
            Some((binding.charter.clone(), binding.person_key)),
        )
        .await
    }
    .await;
    if staged.is_err() {
        discard_refused_copy(&pairing, &staging, &metadata.transfer_id);
    }
    staged?;
    let copy = StagedCopy {
        staging: &staging,
        transfer_id: &metadata.transfer_id,
        vault_id: &metadata.vault_id,
    };
    #[cfg(desktop)]
    {
        let target = resolve_staged_join_folder(peers, &folder, &staging)?;
        peers.copies().activate_in_new_folder(copy, target).await?;
        peers.receiver().set_join_folder(None)?;
    }
    #[cfg(not(desktop))]
    peers.copies().activate(copy, previous).await?;
    let pending = PendingAcknowledgement {
        vault_id: metadata.vault_id.clone(),
        device_id: pairing.device_id()?,
        transfer_id: metadata.transfer_id.clone(),
    };
    if let Err(error) = super::transport::acknowledge_activation(&pairing, &source, &pending).await
    {
        eprintln!(
            "vault copy from {}: acknowledgement failed: {error}",
            source.describe()
        );
    }
    if let Err(error) = pairing.remove_staging(&metadata.transfer_id) {
        eprintln!("failed to clean completed vault transfer: {error}");
    }
    peers.platform().reload_views()?;
    Ok(ReceiveOutcome {
        transfer_id: Some(metadata.transfer_id),
        activated: true,
        in_progress: false,
    })
}

/// Holds the copy of `vault_id` staged at `staging` to the proof `binding` names. A copy that
/// fails is removed. A copy that does not satisfy the proof also removes the server sync marker
/// at `marker`, so the next attempt asks the server again before it signs anything; a
/// copy that only failed to read keeps it, so a retry skips the enrollment it already sent.
async fn settle_recovered_copy(
    staging: &std::path::Path,
    marker: &std::path::Path,
    vault_id: &str,
    binding: &crate::sync::RecoveryBinding,
) -> Result<(), String> {
    let verified = crate::sync::verify_recovered_copy(staging, vault_id, binding).await;
    let Err(refusal) = verified else {
        return Ok(());
    };
    if let Err(error) = std::fs::remove_dir_all(staging)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        eprintln!("failed to remove a refused recovered copy: {error}");
    }
    match refusal {
        crate::sync::RecoveredCopyError::Mismatch => {
            if let Err(error) = std::fs::remove_file(marker)
                && error.kind() != std::io::ErrorKind::NotFound
            {
                eprintln!("failed to remove the server sync marker: {error}");
            }
            Err(binding.proof.mismatch().to_string())
        }
        crate::sync::RecoveredCopyError::Failed(error) => Err(error),
    }
}

/// Why an enrolled device fetches no vault copy at all.
const NO_TRUSTED_SOURCE_ERROR: &str =
    "no enrolled device can provide a vault copy this device trusts; add it to sync again";

/// Stages the copy fetched in `archive` at `staging` and verifies it against `pinned`. A copy
/// that fails is removed with its download, so the next source starts clean.
async fn stage_fetched_copy(
    peers: &SyncServices,
    pairing: &PairingManager,
    archive: &std::path::Path,
    staging: &std::path::Path,
    metadata: &BundleMetadata,
    pinned: Option<crate::sync::CharterTrust>,
) -> Result<(), String> {
    let staged = async {
        peers
            .copies()
            .stage_archive(archive, staging, &metadata.vault_id)
            .await?;
        crate::sync::prepare_staged_copy(
            peers,
            staging,
            &metadata.vault_id,
            metadata.derived_state_stale,
            pinned,
        )
        .await
    }
    .await;
    if staged.is_err() {
        discard_refused_copy(pairing, staging, &metadata.transfer_id);
    }
    staged
}

/// Removes a refused copy staged at `staging` with the download of `transfer_id`, so the next
/// source starts clean.
fn discard_refused_copy(pairing: &PairingManager, staging: &std::path::Path, transfer_id: &str) {
    if let Err(error) = std::fs::remove_dir_all(staging)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        eprintln!("failed to remove a refused vault copy: {error}");
    }
    if let Err(error) = pairing.remove_staging(transfer_id) {
        eprintln!("failed to clean a refused vault transfer: {error}");
    }
}

/// The sources after `failed` in `sources`, or none when it is not among them.
fn after_source<'a>(sources: &'a [BundleSource], failed: &BundleSource) -> &'a [BundleSource] {
    sources
        .iter()
        .position(|source| source == failed)
        .map_or(&[], |index| &sources[index + 1..])
}

/// Where a vault copy is asked for, in order: the coordinator this device enrolled with, unless
/// the local selected log under `pinned_charter` removed it or this installation quarantined it,
/// then the member desktops the local selected log shows as live. A first copy comes from the
/// coordinator alone, since the log that names the other members arrives with it.
async fn bundle_sources(
    peers: &SyncServices,
    vault_id: &str,
    coordinator_device_id: &str,
    pinned_charter: Option<[u8; 32]>,
) -> Vec<BundleSource> {
    let mut sources = Vec::new();
    match crate::sync::bootstrap_coordinator_allowed(
        peers,
        vault_id,
        coordinator_device_id,
        pinned_charter,
    )
    .await
    {
        Ok(false) => eprintln!("vault copy: the sync log removed or quarantined the coordinator"),
        Ok(true) => sources.push(BundleSource::Coordinator),
        Err(error) => {
            eprintln!("vault copy: coordinator standing is unavailable: {error}");
            sources.push(BundleSource::Coordinator);
        }
    }
    match crate::sync::bootstrap_members(peers, vault_id, coordinator_device_id).await {
        Ok(members) => sources.extend(members),
        Err(error) => eprintln!("vault copy: member sources are unavailable: {error}"),
    }
    sources
}

async fn flush_pending_acknowledgement(peers: &SyncServices) -> Result<(), String> {
    let pairing = peers.pairing().clone();
    let Some(pending) = pairing.pending_acknowledgement()? else {
        return Ok(());
    };
    super::transport::acknowledge_activation(&pairing, &BundleSource::Coordinator, &pending)
        .await?;
    pairing.clear_pending_acknowledgement(&pending.transfer_id)?;
    if let Err(error) = pairing.remove_staging(&pending.transfer_id) {
        eprintln!("failed to clean acknowledged vault transfer: {error}");
    }
    Ok(())
}

/// How an activation that stopped before recording its outcome ends.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ActivationResolution {
    /// The swap of its target still needs recovery, so nothing is decided.
    Pending(String),
    /// The copy never took the target's place, or is gone, so the member keeps the readiness
    /// it had before.
    Abandon,
    /// The copy took its place but is not in use yet, so it is selected and then recorded.
    Select,
    /// The copy is in use, so it is recorded as activated.
    Commit,
}

/// Judges an interrupted activation from what it left on disk. The staged copy is renamed into
/// the target as the activation's only move of it, so a staged copy that is still there proves
/// the vault was never replaced.
pub(crate) fn resolve_activation(disk: &ActivationDisk) -> ActivationResolution {
    if let Recovery::Pending(reason) = &disk.swap {
        return ActivationResolution::Pending(reason.clone());
    }
    if disk.staging || !disk.target_holds_vault {
        ActivationResolution::Abandon
    } else if disk.target_active {
        ActivationResolution::Commit
    } else {
        ActivationResolution::Select
    }
}

/// Settles the activation this member recorded but never finished, judged from disk. Returns
/// the transfer whose copy it made the vault in use, so the caller reloads the shell.
async fn finish_interrupted_activation(
    peers: &SyncServices,
    pairing: &PairingManager,
) -> Result<Option<String>, String> {
    let Some(activation) = pairing.pending_activation()? else {
        return Ok(None);
    };
    let transfer_id = activation.acknowledgement.transfer_id.clone();
    let disk = peers.copies().observe_activation(
        &activation.target,
        &activation.staging,
        &activation.acknowledgement.vault_id,
    )?;
    match resolve_activation(&disk) {
        ActivationResolution::Pending(reason) => Err(reason),
        ActivationResolution::Abandon => {
            pairing.abandon_activation(&transfer_id)?;
            discard_refused_copy(pairing, &activation.staging, &transfer_id);
            Ok(None)
        }
        ActivationResolution::Commit => {
            pairing.record_activation(&transfer_id)?;
            Ok(None)
        }
        ActivationResolution::Select => {
            #[cfg(desktop)]
            peers
                .copies()
                .select_activated(&activation.target, &activation.acknowledgement.vault_id)
                .await?;
            pairing.record_activation(&transfer_id)?;
            Ok(Some(transfer_id))
        }
    }
}

/// One pass of the enrollment loop: retries a pending activation acknowledgement and asks the
/// coordinator for the person key while the synced vault is active here.
async fn reconcile_enrollment(peers: &SyncServices) {
    let pairing = peers.pairing().clone();
    // Settling holds the receive guard, so it never judges the folders of a running receive.
    let lifecycle = peers.receiver();
    if pairing
        .pending_activation()
        .is_ok_and(|pending| pending.is_some())
        && let Ok(Some(_guard)) = lifecycle.try_begin()
    {
        match finish_interrupted_activation(peers, &pairing).await {
            Ok(Some(_)) => {
                if let Err(error) = peers.platform().reload_views() {
                    eprintln!("vault copy activation finished; reload failed: {error}");
                }
            }
            Ok(None) => {}
            Err(error) => eprintln!("vault copy activation left undecided: {error}"),
        }
    }
    if !pairing.replica_ready().unwrap_or(false) {
        return;
    }
    let Some(coordinator) = pairing.coordinator_pin().ok().flatten() else {
        return;
    };
    if ensure_enrolled_vault_active_for(peers, &pairing, &coordinator.vault_id).is_err() {
        return;
    }
    if peers.receiver().is_running() {
        return;
    }
    if let Err(error) = flush_pending_acknowledgement(peers).await {
        eprintln!("vault copy acknowledgement deferred: {error}");
    }
    crate::contacts::key_release::try_release(peers).await;
}

#[cfg(target_os = "android")]
pub(crate) fn trigger_coordinator_reconciliation(peers: &SyncServices) {
    let enrolled = peers.clone();
    peers.vault().runtime().spawn(async move {
        reconcile_enrollment(&enrolled).await;
    });
}

/// Starts the enrollment loop that keeps retrying a pending acknowledgement and the person key
/// release. The process runs one loop, so a later call does nothing.
pub(crate) fn start_enrollment_reconciliation(peers: &SyncServices) {
    let enrolled = peers.clone();
    peers.background().start(
        Job::EnrollmentReconciliation,
        peers.vault().runtime(),
        |mut stop| async move {
            if !stop.rest(Duration::from_secs(5)).await {
                return;
            }
            loop {
                reconcile_enrollment(&enrolled).await;
                if !stop.rest(ENROLLMENT_RETRY_DELAY).await {
                    return;
                }
            }
        },
    );
}

/// Destination of a first enrollment on a computer, decided before the download.
#[cfg(desktop)]
struct JoinFolder {
    /// Folder the user chose, if any.
    chosen: Option<std::path::PathBuf>,
    /// Default vault folder of this platform.
    default: std::path::PathBuf,
    /// Folder that holds the staged vault and the folder it moves into.
    parent: std::path::PathBuf,
}

/// Reads the folder choice for a first enrollment and refuses a chosen folder that holds files
/// before anything is downloaded.
#[cfg(desktop)]
fn prepare_join_folder(peers: &SyncServices) -> Result<JoinFolder, String> {
    let chosen = peers.receiver().join_folder()?;
    let default = peers.copies().default_vault_path()?;
    if let Some(chosen) = &chosen {
        peers
            .copies()
            .resolve_join_folder(Some(chosen), &default, "")?;
    }
    let parent = chosen
        .as_deref()
        .unwrap_or(&default)
        .parent()
        .ok_or_else(|| "Ganbaru folder has no parent directory".to_string())?
        .to_path_buf();
    std::fs::create_dir_all(&parent)
        .map_err(|error| format!("create the synced vault parent folder: {error}"))?;
    Ok(JoinFolder {
        chosen,
        default,
        parent,
    })
}

/// Picks the folder the staged vault moves into, named after the vault it holds. The staged
/// copy is removed when no folder can take it.
#[cfg(desktop)]
fn resolve_staged_join_folder(
    peers: &SyncServices,
    folder: &JoinFolder,
    staging: &std::path::Path,
) -> Result<std::path::PathBuf, String> {
    let resolved = ganbaru_vault::vault_info_from_path(staging).and_then(|info| {
        peers.copies().resolve_join_folder(
            folder.chosen.as_deref(),
            &folder.default,
            &info.display_name,
        )
    });
    if resolved.is_err()
        && let Err(error) = std::fs::remove_dir_all(staging)
    {
        eprintln!("failed to clean the staged synced vault: {error}");
    }
    resolved
}

/// A phone pairing state under `root` that pins a coordinator desktop, as after enrolling.
#[cfg(all(test, desktop))]
pub(crate) fn test_enrolled_phone(root: &std::path::Path) -> PairingManager {
    let desktop = PairingManager::default();
    desktop.initialize(root.join("desktop")).unwrap();
    let invitation = desktop
        .create_invitation(
            "127.0.0.1:9".parse().unwrap(),
            "vault-1".to_string(),
            super::protocol::test_compatibility(),
            super::protocol::unix_time_ms(),
        )
        .unwrap();
    let phone = PairingManager::default();
    phone.initialize(root.join("phone")).unwrap();
    let (_, identity) = desktop.identity().unwrap();
    phone
        .record_coordinator(&invitation, identity.certificate.as_ref(), None)
        .unwrap();
    phone
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disk(staging: bool, target_holds_vault: bool, target_active: bool) -> ActivationDisk {
        ActivationDisk {
            swap: Recovery::Settled,
            staging,
            target_holds_vault,
            target_active,
        }
    }

    #[test]
    fn an_interrupted_activation_is_judged_from_what_it_left_on_disk() {
        use ActivationResolution::{Abandon, Commit, Select};
        // Before the copy moved: the staging is still there, whatever the target holds.
        assert_eq!(resolve_activation(&disk(true, false, true)), Abandon);
        assert_eq!(resolve_activation(&disk(true, true, true)), Abandon);
        assert_eq!(resolve_activation(&disk(true, true, false)), Abandon);
        // The copy is gone and the target is not the received vault.
        assert_eq!(resolve_activation(&disk(false, false, true)), Abandon);
        assert_eq!(resolve_activation(&disk(false, false, false)), Abandon);
        // The copy took its place in a new folder that was never selected.
        assert_eq!(resolve_activation(&disk(false, true, false)), Select);
        // The copy took its place in the vault in use.
        assert_eq!(resolve_activation(&disk(false, true, true)), Commit);
    }

    #[test]
    fn an_activation_whose_swap_still_needs_recovery_stays_undecided() {
        for (staging, holds, active) in [
            (true, true, true),
            (false, true, true),
            (false, false, false),
        ] {
            let disk = ActivationDisk {
                swap: Recovery::Pending("swap left as found".to_string()),
                ..disk(staging, holds, active)
            };
            assert_eq!(
                resolve_activation(&disk),
                ActivationResolution::Pending("swap left as found".to_string())
            );
        }
    }

    #[test]
    fn only_a_first_link_on_a_computer_over_another_vault_uses_a_new_folder() {
        assert_eq!(destination(true, false, false), Destination::NewFolder);
        // A fresh copy, a computer that already holds the synced vault, and Android all
        // replace the vault in use.
        assert_eq!(destination(true, true, true), Destination::ActiveVault);
        assert_eq!(destination(true, true, false), Destination::ActiveVault);
        assert_eq!(destination(true, false, true), Destination::ActiveVault);
        assert_eq!(destination(false, false, false), Destination::ActiveVault);
    }

    #[test]
    fn snapshot_work_is_refused_while_another_vault_is_active() {
        assert_eq!(
            ensure_enrolled_vault_active(true, "vault-other", "vault-enrolled"),
            Err(ENROLLED_VAULT_INACTIVE.to_string())
        );
        assert_eq!(
            ensure_enrolled_vault_active(true, "vault-enrolled", "vault-enrolled"),
            Ok(())
        );
        // The first enrollment replaces the active vault and keeps it beside the enrolled one.
        assert_eq!(
            ensure_enrolled_vault_active(false, "vault-other", "vault-enrolled"),
            Ok(())
        );
    }

    #[test]
    fn bootstrap_is_required_only_on_a_pinned_device_without_its_copy() {
        assert_eq!(
            bootstrap_state(true, false, false),
            BootstrapState::Required
        );
        assert_eq!(bootstrap_state(true, true, false), BootstrapState::None);
        // A coordinator and a removed device have nothing to copy.
        assert_eq!(bootstrap_state(false, false, false), BootstrapState::None);
        assert_eq!(bootstrap_state(false, true, false), BootstrapState::None);
    }

    #[test]
    fn a_running_receive_reports_running_whatever_the_pairing_state() {
        for pinned in [false, true] {
            for replica_ready in [false, true] {
                assert_eq!(
                    bootstrap_state(pinned, replica_ready, true),
                    BootstrapState::Running
                );
            }
        }
    }

    #[test]
    fn device_status_serializes_with_camel_case_fields_and_bootstrap_names() {
        let status = SyncDeviceStatus {
            enrolled: true,
            coordinator_device_id: Some("device-coordinator".to_string()),
            bootstrap: BootstrapState::Required,
        };
        assert_eq!(
            serde_json::to_value(&status).expect("serialize device status"),
            serde_json::json!({
                "enrolled": true,
                "coordinatorDeviceId": "device-coordinator",
                "bootstrap": "required",
            })
        );
    }

    #[test]
    fn receiver_runs_one_receive_at_a_time_and_returns_to_idle_when_it_ends() {
        let lifecycle = ReceiverLifecycle::default();
        assert!(!lifecycle.is_running());
        lifecycle.cancel().expect("cancel while idle does nothing");
        let guard = lifecycle.try_begin().expect("state").expect("idle");
        assert!(lifecycle.is_running());
        assert!(lifecycle.try_begin().expect("state").is_none());
        drop(guard);
        assert!(!lifecycle.is_running());
        let again = lifecycle.try_begin().expect("state").expect("idle again");
        assert!(!again.cancellation.is_cancelled());
    }

    #[test]
    fn cancel_reaches_the_running_receive_only() {
        let lifecycle = ReceiverLifecycle::default();
        let first = lifecycle.try_begin().expect("state").expect("idle");
        lifecycle.cancel().expect("cancel");
        assert!(first.cancellation.is_cancelled());
        drop(first);
        let second = lifecycle.try_begin().expect("state").expect("idle");
        assert!(!second.cancellation.is_cancelled());
    }

    #[test]
    fn a_panicking_receive_returns_the_receiver_to_idle() {
        let lifecycle = ReceiverLifecycle::default();
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = lifecycle.try_begin().expect("state").expect("idle");
            panic!("receive failed");
        }));
        assert!(outcome.is_err());
        assert!(!lifecycle.is_running());
    }
}

#[cfg(all(test, desktop))]
mod recovery_tests;
