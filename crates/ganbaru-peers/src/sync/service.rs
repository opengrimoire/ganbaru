//! The host's side of the sync service: it hands the service the shared runtime state, the
//! vault commit notice, and the async runtime of the host. The service itself is
//! [`ganbaru_sync_replica::service`].

use super::host::AppHost;
use super::writer::SyncFiles;
use crate::SyncServices;
use crate::sync::hub::{HubPeerHints, SyncHub};
#[cfg(desktop)]
use ganbaru_sync_contracts::AdminPublicKey;
use ganbaru_sync_contracts::DevicePublicKey;
use ganbaru_sync_replica::peers::book::PeerEndpoints;
#[cfg(desktop)]
use ganbaru_sync_replica::serve::coordinator::QuarantinedDevices;
use ganbaru_sync_replica::serve::member::MemberAdmissionSource;
#[cfg(any(target_os = "android", test))]
pub use ganbaru_sync_replica::service::HeadlessPass;
use ganbaru_sync_replica::service::peers::BundleSource;
use ganbaru_sync_replica::service::{self as replica, QuiescedSync, ServiceStart};
#[cfg(desktop)]
pub(crate) use ganbaru_sync_replica::service::{
    AuthorityAction, AuthorityAnswer, ForceRequest, LateDecision,
};
pub use ganbaru_sync_replica::service::{
    RELAY_LOOPBACK, SyncRuntime, blocking, release_runtime_handle,
};
#[cfg(mobile)]
use std::path::PathBuf;
#[cfg(desktop)]
use std::sync::Arc;

/// The device key this installation signs with in `vault_id`, created on first use.
pub async fn ensure_device_key(
    peers: &SyncServices,
    vault_id: &str,
) -> Result<DevicePublicKey, String> {
    replica::ensure_device_key(&AppHost::of(peers), vault_id).await
}

/// The device key and the public device encryption key this desktop accepts invitations with
/// in `vault_id`, both created on first use. They are the keys the personal log enrolls, so the
/// anchor of a shared space sees the same device the person's own devices know.
#[cfg(desktop)]
pub(crate) async fn accepting_device_keys(
    peers: &SyncServices,
    vault_id: &str,
) -> Result<
    (
        ganbaru_sync_contracts::DeviceKeyPair,
        ganbaru_sync_contracts::EncryptionPublicKey,
    ),
    String,
> {
    let keys = peers.vault().sync_keys()?;
    let vault_id = vault_id.to_string();
    blocking(move || {
        let device = ganbaru_sync_replica::writer::ensure_device_key(keys.as_ref(), &vault_id)?;
        let encryption =
            ganbaru_sync_replica::keys::ensure_encryption_key(keys.as_ref(), &vault_id)?;
        Ok((device, encryption.public_key()))
    })
    .await
}

/// The admin key this desktop holds for `vault_id`, created on first use.
#[cfg(desktop)]
pub(crate) async fn ensure_admin_key(
    peers: &SyncServices,
    vault_id: &str,
) -> Result<AdminPublicKey, String> {
    replica::ensure_admin_key(&AppHost::of(peers), vault_id).await
}

/// The admin key this desktop holds for shared `space` of `vault_id`, created on first use.
#[cfg(desktop)]
pub(crate) async fn ensure_space_admin_key(
    peers: &SyncServices,
    vault_id: &str,
    space: ganbaru_sync_contracts::SpaceId,
) -> Result<AdminPublicKey, String> {
    replica::ensure_space_admin_key(&AppHost::of(peers), vault_id, space).await
}

/// The admin key this desktop holds for `vault_id`, if any.
#[cfg(desktop)]
pub(crate) async fn stored_admin_key(
    peers: &SyncServices,
    vault_id: &str,
) -> Result<Option<AdminPublicKey>, String> {
    replica::stored_admin_key(&AppHost::of(peers), vault_id).await
}

/// Device-local sync files of `vault_id`.
pub fn sync_files(peers: &SyncServices, vault_id: &str) -> Result<SyncFiles, String> {
    replica::sync_files(&AppHost::of(peers), vault_id)
}

/// What a vault replacement seals before the vault is quiesced, or `None` while sync is off.
pub fn quiesced_sync(peers: &SyncServices) -> Option<QuiescedSync> {
    replica::quiesced_sync(&AppHost::of(peers))
}

/// Seals the local changes `plan` names while the vault is quiesced.
pub async fn seal_quiesced(peers: &SyncServices, plan: Option<QuiescedSync>) {
    replica::seal_quiesced(&AppHost::of(peers), plan).await;
}

/// How the member listener reads which devices the selected log admits.
pub fn member_admission_source(peers: &SyncServices) -> MemberAdmissionSource {
    replica::member_admission_source(&AppHost::of(peers))
}

/// How the coordinator listener reads which devices the selected log admits.
#[cfg(desktop)]
pub(crate) fn log_admission_source(peers: &SyncServices) -> MemberAdmissionSource {
    replica::log_admission_source(&AppHost::of(peers))
}

/// How the coordinator listener reads the devices this installation quarantined.
#[cfg(desktop)]
pub(crate) fn quarantined_devices(peers: &SyncServices) -> QuarantinedDevices {
    replica::quarantined_devices(&AppHost::of(peers))
}

/// The peer hints a hub gives the devices it serves.
pub fn peer_hints(peers: SyncServices) -> HubPeerHints {
    replica::peers::peer_hints(AppHost(peers))
}

/// The member endpoints the peer book of `vault_id` keeps.
pub fn read_peer_book(peers: &SyncServices, vault_id: &str) -> PeerEndpoints {
    replica::peers::read_peer_book(&AppHost::of(peers), vault_id)
}

/// The enrolled devices a new member can copy the vault from besides the coordinator.
pub async fn bootstrap_members(
    peers: &SyncServices,
    vault_id: &str,
    coordinator_device_id: &str,
) -> Result<Vec<BundleSource>, String> {
    replica::peers::bootstrap_members(&AppHost::of(peers), vault_id, coordinator_device_id).await
}

/// Whether the pinned coordinator stays a copy source for `vault_id`: not once this installation
/// quarantined it, or the local selected log under `pinned_charter` removed it.
pub async fn bootstrap_coordinator_allowed(
    peers: &SyncServices,
    vault_id: &str,
    coordinator_device_id: &str,
    pinned_charter: Option<[u8; 32]>,
) -> Result<bool, String> {
    replica::peers::bootstrap_coordinator_allowed(
        &AppHost::of(peers),
        vault_id,
        coordinator_device_id,
        pinned_charter,
    )
    .await
}

/// What starts the service in the app: the vault commit notice and the runtime of the host.
fn service_start(peers: &SyncServices) -> ServiceStart {
    ServiceStart {
        commits: ganbaru_vault::db::vault_commits().clone(),
        spawner: peers.vault().runtime().clone(),
    }
}

/// Registers the service state as the runtime a headless pass hands its work to, and starts
/// the service. Runs once at startup, before the frontend opens the vault.
pub fn setup(peers: &SyncServices) {
    replica::setup(&AppHost::of(peers), peers.runtime(), &service_start(peers));
}

/// The hub the coordinator listener routes sync requests to, serving the active vault.
#[cfg(desktop)]
pub(crate) fn sync_hub(peers: &SyncServices) -> SyncHub {
    replica::sync_hub(&AppHost::of(peers), peers.runtime())
}

/// The hub a member listener routes admitted sync requests to, serving the active vault.
pub fn member_hub(peers: &SyncServices) -> SyncHub {
    replica::member_hub(&AppHost::of(peers), peers.runtime())
}

/// Stops the service before a vault transition, letting a running pass finish first.
pub async fn stop_for_vault_replacement(peers: &SyncServices) -> Result<(), String> {
    replica::stop_for_vault_replacement(&AppHost::of(peers), peers.runtime()).await
}

/// Ends sync, contacts, and collaboration for good, for a host that keeps its process. The
/// background loops get `limit` to end, and a running pass finishes first within the bound of a
/// vault transition. Returns whether all of it ended by itself.
pub async fn stop(peers: &SyncServices, limit: std::time::Duration) -> bool {
    #[cfg(desktop)]
    peers.coordinator().stop();
    let loops = peers.background().stop(limit).await;
    let service = stop_for_vault_replacement(peers).await;
    if let Err(error) = &service {
        eprintln!("stop sync: {error}");
    }
    release_runtime_handle();
    loops && service.is_ok()
}

/// Restarts the service after a vault transition.
pub fn resume_after_vault_replacement(peers: &SyncServices) -> Result<(), String> {
    replica::resume_after_vault_replacement(
        &AppHost::of(peers),
        peers.runtime(),
        &service_start(peers),
    )
}

/// Seals the enrollment of a device the coordinator just enrolled by running a pass of the app
/// service and waiting for it, which reconciles enrolled devices with the space.
#[cfg(desktop)]
pub(crate) fn enrollment_sealer(
    peers: &SyncServices,
) -> crate::sync::lan::transport::EnrollmentSealer {
    let runtime = peers.runtime().clone();
    Arc::new(move || {
        let runtime = runtime.clone();
        Box::pin(async move { replica::seal_enrollment(&runtime).await })
    })
}

/// Runs one pass for the app config directory `config_dir` without the app runtime. When the
/// app service of this process is running, it runs the pass instead. A pass of its own opens the
/// vault through `pools`, serves `domains`, and reports `app_version`.
#[cfg(target_os = "android")]
pub async fn headless_pass(
    config_dir: PathBuf,
    pools: &'static ganbaru_vault::db::DatabaseState,
    domains: &'static super::domains::SyncDomains,
    app_version: &'static str,
) -> Result<HeadlessPass, String> {
    let open = async move {
        blocking(move || super::host::HeadlessHost::open(&config_dir, pools, domains, app_version))
            .await
    };
    replica::headless_pass(open).await
}

#[cfg(all(test, desktop))]
mod headless_tests;
#[cfg(all(any(test, feature = "test-support"), desktop))]
pub(crate) mod paired_vault;
