//! Secure, LAN-only device enrollment and the snapshot bootstrap transport.

#[cfg(desktop)]
pub(crate) mod contact_requests;
#[cfg(desktop)]
pub(crate) mod coordinator;
#[cfg(desktop)]
pub(crate) mod discovery;
#[cfg(desktop)]
pub(crate) mod enrollment_approval;
#[cfg(desktop)]
mod key_store;
mod local_addresses;
pub mod receiver;
#[cfg(desktop)]
pub(crate) mod snapshot;
pub(crate) mod transport;

use crate::{PeersStore, SyncServices};
#[cfg(target_os = "linux")]
use ganbaru_sync_network::network_access;
pub use ganbaru_sync_network::{pairing, protocol};
#[cfg(desktop)]
pub use key_store::KeyringIdentityKeyStore;

#[cfg(desktop)]
use pairing::IdentityKeyStore;
use pairing::PairingManager;
use protocol::{COORDINATOR_PORT, DEVELOPMENT_COORDINATOR_PORT};
#[cfg(desktop)]
use protocol::{QrMatrix, invitation_qr_matrix};
use protocol::{SyncCompatibility, decode_invitation, encode_invitation};
use serde::Serialize;
use sha2::{Digest, Sha256};
#[cfg(desktop)]
use std::net::SocketAddr;
use std::path::PathBuf;
#[cfg(desktop)]
use std::sync::{Arc, Mutex};

#[cfg(desktop)]
pub(crate) use protocol::sha256_file;

pub(crate) fn current_compatibility(peers: &PeersStore) -> SyncCompatibility {
    let schema = Sha256::digest(ganbaru_db::migration_set_identity_material());
    SyncCompatibility {
        app_version: peers.app_version().to_string(),
        database_schema_sha256: format!("{schema:x}"),
    }
}

#[derive(Default)]
#[cfg(desktop)]
pub struct CoordinatorLifecycle {
    runtime: Mutex<Option<CoordinatorRuntime>>,
}

#[cfg(desktop)]
struct CoordinatorRuntime {
    port: u16,
    shutdown: tokio::sync::oneshot::Sender<()>,
    requests: coordinator::CoordinatorSender,
    /// Advertises this coordinator to enrolled devices until the runtime is dropped.
    _advertiser: discovery::Advertiser,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg(desktop)]
pub struct PairingInvitationView {
    invitation: String,
    qr: QrMatrix,
    endpoint: String,
    expires_at_ms: i64,
    #[cfg(target_os = "linux")]
    network_access: network_access::NetworkAccessStatus,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EnrolledDeviceView {
    device_id: String,
    label: Option<String>,
    is_coordinator: bool,
    kind: protocol::DeviceKind,
}

/// The latest vault copy a device confirmed it opened after getting it from this coordinator.
#[cfg(desktop)]
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CompletedCopyView {
    device_id: String,
    transfer_id: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingStatus {
    device_id: String,
    enrolled: bool,
    /// Whether the vault syncs through a server without a LAN enrollment.
    server_sync: bool,
    devices: Vec<EnrolledDeviceView>,
    peer_device_id: Option<String>,
    peer_label: Option<String>,
    coordinator_endpoint: Option<String>,
    vault_id: Option<String>,
    revoked_by_coordinator: bool,
    replica_ready: bool,
    can_invite: bool,
    untouched_starter_vault: bool,
    /// Whether this device lost its sync network key and a vault still needs the identity.
    identity_lost: bool,
    /// A device waiting for this coordinator to approve its enrollment.
    #[cfg(desktop)]
    pending_enrollment: Option<enrollment_approval::PendingEnrollmentView>,
    #[cfg(desktop)]
    last_completed_copy: Option<CompletedCopyView>,
    #[cfg(target_os = "linux")]
    network_access: network_access::NetworkAccessStatus,
}

#[cfg(desktop)]
impl CoordinatorLifecycle {
    /// Starts the coordinator on every local address at `port` unless it already runs, and
    /// returns the port it listens on.
    async fn start_on(
        &self,
        peers: SyncServices,
        manager: PairingManager,
        port: u16,
    ) -> Result<u16, String> {
        if let Some(port) = self.port()? {
            return Ok(port);
        }
        // The member listener holds the same port while this desktop was an enrolled member. Its
        // lock stays held until the coordinator records its port, so a pass cannot start the
        // member listener again in between.
        let member_peers = peers.clone();
        let member = member_peers.member_listener();
        let mut member_runtime = member.runtime.lock().await;
        member.stop_locked(&mut member_runtime).await;
        let listener = transport::CoordinatorListener::bind(port)
            .map_err(|error| format!("bind sync coordinator: {error}"))?;
        let port = listener
            .port()
            .map_err(|error| format!("read sync coordinator port: {error}"))?;
        let (shutdown, receiver) = tokio::sync::oneshot::channel();
        let (requests, request_receiver) = tokio::sync::mpsc::channel(8);
        let (contacts, contact_receiver) = contact_requests::channel();
        let services = transport::CoordinatorServices {
            coordinator: Some(requests.clone()),
            contacts: Some(contacts),
            hub: Some(
                crate::sync::sync_hub(&peers)
                    .with_contact(hub_contact_source(peers.clone(), manager.clone(), port))
                    .with_peer_hints(crate::sync::peer_hints(peers.clone())),
            ),
            enrollment_sealer: Some(crate::sync::enrollment_sealer(&peers)),
            approvals: peers.approvals().clone(),
            admission: lan_admission(&peers, port)?,
            quarantined: Some(crate::sync::quarantined_devices(&peers)),
            log_admission: Some(crate::sync::log_admission_source(&peers)),
            chat_live: peers.chat().map(|runs| {
                ganbaru_chat_services::live_execution::chat_live_routes(
                    runs,
                    crate::sync::member_admission_source(&peers),
                )
            }),
        };
        let tasks = peers.vault().runtime().clone();
        tasks.spawn(contact_requests::run(peers.clone(), contact_receiver));
        let advertiser_peers = peers.clone();
        tasks.spawn(coordinator::run(peers, manager.clone(), request_receiver));
        let advertiser_manager = manager.clone();
        tasks.spawn(transport::serve_with_coordinator(
            listener, manager, services, receiver,
        ));
        let mut runtime = self
            .runtime
            .lock()
            .map_err(|_| "coordinator lifecycle lock is unavailable".to_string())?;
        if runtime.is_some() {
            let _ = shutdown.send(());
            return Ok(runtime.as_ref().expect("checked runtime").port);
        }
        *runtime = Some(CoordinatorRuntime {
            port,
            shutdown,
            requests,
            _advertiser: discovery::Advertiser::spawn(
                PeersStore::clone(&advertiser_peers),
                advertiser_manager,
                port,
                discovery::AdvertiserRole::Coordinator,
            ),
        });
        drop(runtime);
        drop(member_runtime);
        Ok(port)
    }

    pub fn stop(&self) {
        if let Ok(mut runtime) = self.runtime.lock() {
            if let Some(runtime) = runtime.take() {
                let (response, _) = tokio::sync::oneshot::channel();
                let _ = runtime.requests.try_send(coordinator::CoordinatorRequest {
                    operation: coordinator::CoordinatorOperation::Shutdown,
                    response,
                });
                let _ = runtime.shutdown.send(());
            }
        }
    }

    /// The port the running coordinator listens on, or `None` when it is stopped.
    pub(crate) fn port(&self) -> Result<Option<u16>, String> {
        let runtime = self
            .runtime
            .lock()
            .map_err(|_| "coordinator lifecycle lock is unavailable".to_string())?;
        Ok(runtime.as_ref().map(|runtime| runtime.port))
    }

    /// The endpoint other devices should dial while the coordinator runs: its port on the
    /// preferred local address. `None` when it is stopped or no reportable address exists.
    pub(crate) fn reportable_endpoint(&self) -> Result<Option<SocketAddr>, String> {
        let Some(port) = self.port()? else {
            return Ok(None);
        };
        Ok(local_addresses::preferred_invitation_address()
            .ok()
            .map(|address| SocketAddr::new(address, port)))
    }
}

/// Loads pairing state. A failure disables pairing for this run instead of aborting startup, and
/// pairing commands report why.
pub fn initialize(
    pairing: &PairingManager,
    config_dir: Result<PathBuf, String>,
    #[cfg(desktop)] identity_keys: Arc<dyn IdentityKeyStore>,
) {
    let loaded = config_dir.and_then(|dir| {
        initialize_pairing(
            pairing,
            dir,
            #[cfg(desktop)]
            identity_keys,
        )
    });
    let Err(error) = loaded else {
        return;
    };
    eprintln!("device pairing is disabled: {error}");
    if let Err(disable_error) = pairing.disable(error) {
        eprintln!("disable device pairing: {disable_error}");
    }
}

#[cfg_attr(mobile, allow(unused_variables))]
fn initialize_pairing(
    pairing: &PairingManager,
    config_dir: PathBuf,
    #[cfg(desktop)] identity_keys: Arc<dyn IdentityKeyStore>,
) -> Result<(), String> {
    // On mobile the managed manager is the process one, which a headless sync pass may have
    // loaded first.
    #[cfg(mobile)]
    return ganbaru_vault::process_managers::process_managers().load_pairing(&config_dir);
    #[cfg(desktop)]
    {
        pairing.set_identity_key_store(identity_keys)?;
        pairing.set_identity_replacement_guard(
            ganbaru_vault::identity_guard::identity_replacement_guard(&config_dir),
        )?;
        let device_id = pairing.initialize(config_dir.clone())?;
        ganbaru_vault::record_device_id_in(&config_dir, &device_id)
    }
}

/// Starts the desktop's sync listening at launch. Deciding whether the coordinator listens opens
/// the vault, so it runs in a task and `setup` returns while the webview boots.
#[cfg(desktop)]
pub fn start_desktop(peers: &SyncServices) -> Result<(), String> {
    if peers.pairing().coordinator_pin()?.is_some() {
        receiver::start_enrollment_reconciliation(peers);
        return Ok(());
    }
    let peers = peers.clone();
    let tasks = peers.vault().runtime().clone();
    spawn_logged(
        &tasks,
        async move { start_desktop_when_reachable(&peers).await },
        "sync coordinator is unavailable",
    );
    Ok(())
}

/// Runs `task` in the background and logs its error with `context`.
#[cfg(desktop)]
fn spawn_logged(
    tasks: &tokio::runtime::Handle,
    task: impl Future<Output = Result<(), String>> + Send + 'static,
    context: &'static str,
) -> tokio::task::JoinHandle<()> {
    tasks.spawn(async move {
        if let Err(error) = task.await {
            eprintln!("{context}: {error}");
        }
    })
}

/// Whether the desktop coordinator listens before the user asks for it. Enrolled devices, a
/// transfer in flight, and contact cards handed out for this person are the only callers that
/// can expect it; otherwise it starts when pairing or Contacts first need it.
#[cfg(desktop)]
fn coordinator_needed_at_launch(
    enrolled_peers: bool,
    pending_transfer: bool,
    person_identity: bool,
) -> bool {
    enrolled_peers || pending_transfer || person_identity
}

/// Starts the coordinator when enrolled devices, a transfer, or a contact card may already be
/// trying to reach it. Runs at launch and after another vault becomes active.
#[cfg(desktop)]
pub async fn start_desktop_when_reachable(peers: &SyncServices) -> Result<(), String> {
    let manager = peers.pairing().clone();
    if manager.coordinator_pin()?.is_some() {
        return Ok(());
    }
    let needed = coordinator_needed_at_launch(
        !manager.enrolled_peers()?.is_empty(),
        manager.has_pending_transfer()?,
        crate::contacts::person_identity_exists(peers).await,
    );
    if needed {
        ensure_desktop_coordinator(peers).await?;
    }
    Ok(())
}

/// Starts the coordinator on every local address unless it already runs, and returns the port it
/// listens on. A device enrolled with another coordinator never coordinates, so it gets `None`.
#[cfg(desktop)]
pub(crate) async fn ensure_desktop_coordinator(
    peers: &SyncServices,
) -> Result<Option<u16>, String> {
    let manager = peers.pairing().clone();
    if manager.coordinator_pin()?.is_some() {
        return Ok(None);
    }
    let port = peers.coordinator_port();
    peers
        .coordinator()
        .start_on(peers.clone(), manager, port)
        .await
        .map(Some)
}

/// The sync listener of a member: an enrolled device that does not coordinate the vault serves
/// sync requests from the other members on the coordinator port, which it never binds for
/// anything else. A phone runs it only while the app is in the foreground.
#[derive(Default)]
pub struct MemberListenerLifecycle {
    runtime: tokio::sync::Mutex<Option<MemberListenerRuntime>>,
    /// The port the listener holds, or 0 while it is stopped, readable without waiting for a
    /// start or stop in progress.
    port: std::sync::atomic::AtomicU16,
}

struct MemberListenerRuntime {
    vault_id: String,
    port: u16,
    shutdown: tokio::sync::oneshot::Sender<()>,
    served: tokio::task::JoinHandle<()>,
    /// Advertises the listener over DNS-SD until the runtime is dropped. Phones never advertise.
    #[cfg(desktop)]
    _advertiser: discovery::Advertiser,
}

impl MemberListenerLifecycle {
    /// Stops the listener and waits until it released its port.
    pub(crate) async fn stop(&self) {
        self.stop_locked(&mut *self.runtime.lock().await).await;
    }

    /// Stops the listener `runtime` holds and waits until it released its port.
    async fn stop_locked(&self, runtime: &mut Option<MemberListenerRuntime>) {
        self.port.store(0, std::sync::atomic::Ordering::Relaxed);
        if let Some(runtime) = runtime.take() {
            let _ = runtime.shutdown.send(());
            if let Err(error) = runtime.served.await {
                eprintln!("sync member listener: stop: {error}");
            }
        }
    }

    /// Asks the listener to stop without waiting, for app exit.
    #[cfg(desktop)]
    pub fn stop_now(&self) {
        if let Ok(mut runtime) = self.runtime.try_lock()
            && let Some(runtime) = runtime.take()
        {
            let _ = runtime.shutdown.send(());
        }
        self.port.store(0, std::sync::atomic::Ordering::Relaxed);
    }

    /// The port the listener holds, when it runs.
    #[cfg(target_os = "linux")]
    pub(crate) fn port(&self) -> Option<u16> {
        match self.port.load(std::sync::atomic::Ordering::Relaxed) {
            0 => None,
            port => Some(port),
        }
    }
}

/// The endpoints the sync listener of this desktop is reachable at now: the coordinator's while
/// it runs, else the member listener's, else none.
#[cfg(desktop)]
pub(crate) fn sync_listener_endpoints(peers: &SyncServices) -> Result<Vec<String>, String> {
    let port = match peers.coordinator().port()? {
        Some(port) => port,
        None => match peers
            .member_listener()
            .port
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            0 => return Ok(Vec::new()),
            port => port,
        },
    };
    Ok(local_addresses::reported_endpoints(port))
}

/// Keeps the member listener of the pinned vault running while this device is an enrolled member,
/// and returns the endpoints it is reachable at. A device without a coordinator pin stops it,
/// since it either coordinates the vault itself or is not enrolled.
pub(crate) async fn ensure_member_listener(peers: &SyncServices) -> Result<Vec<String>, String> {
    let lifecycle = peers.member_listener();
    let manager = peers.pairing().clone();
    // The coordinator takes the same lock while it binds the port, so this check holds until
    // the listener below is recorded.
    let mut runtime = lifecycle.runtime.lock().await;
    let Some(pin) = manager.coordinator_pin()? else {
        lifecycle.stop_locked(&mut runtime).await;
        return Ok(Vec::new());
    };
    #[cfg(desktop)]
    if peers.coordinator().port()?.is_some() {
        lifecycle.stop_locked(&mut runtime).await;
        return Ok(Vec::new());
    }
    if let Some(running) = runtime.as_ref()
        && running.vault_id == pin.vault_id
        && !running.served.is_finished()
    {
        return Ok(local_addresses::reported_endpoints(running.port));
    }
    if let Some(stale) = runtime.take() {
        let _ = stale.shutdown.send(());
        let _ = stale.served.await;
    }
    let port = peers.coordinator_port();
    let listener = transport::CoordinatorListener::bind(port)
        .map_err(|error| format!("bind member sync listener: {error}"))?;
    let port = listener
        .port()
        .map_err(|error| format!("read member sync listener port: {error}"))?;
    let services = transport::MemberServices {
        hub: crate::sync::member_hub(peers)
            .with_contact(hub_contact_source(peers.clone(), manager.clone(), port))
            .with_peer_hints(crate::sync::peer_hints(peers.clone())),
        admission: crate::sync::member_admission_source(peers),
        lan: lan_admission(peers, port)?,
        #[cfg(desktop)]
        bundles: Some(transport::MemberBundles::new(
            snapshot::member_snapshot_preparer(peers.clone(), manager.clone()),
        )),
        #[cfg(desktop)]
        chat_live: peers.chat().map(|runs| {
            ganbaru_chat_services::live_execution::chat_live_routes(
                runs,
                crate::sync::member_admission_source(peers),
            )
        }),
    };
    let (shutdown, receiver) = tokio::sync::oneshot::channel();
    #[cfg(desktop)]
    let advertiser = discovery::Advertiser::spawn(
        PeersStore::clone(peers),
        manager.clone(),
        port,
        discovery::AdvertiserRole::Member,
    );
    let served = peers
        .vault()
        .runtime()
        .spawn(transport::serve_member_listener(
            listener, manager, services, receiver,
        ));
    *runtime = Some(MemberListenerRuntime {
        vault_id: pin.vault_id,
        port,
        shutdown,
        served,
        #[cfg(desktop)]
        _advertiser: advertiser,
    });
    lifecycle
        .port
        .store(port, std::sync::atomic::Ordering::Relaxed);
    Ok(local_addresses::reported_endpoints(port))
}

#[cfg(desktop)]
pub async fn sync_create_pairing_invitation(
    peers: &SyncServices,
) -> Result<PairingInvitationView, String> {
    let manager = peers.pairing().clone();
    let Some(port) = ensure_desktop_coordinator(peers).await? else {
        return Err("an enrolled client device cannot coordinate additional devices".to_string());
    };
    let endpoint = SocketAddr::new(local_addresses::preferred_invitation_address()?, port);
    // A device waiting with the replaced invitation can no longer be approved.
    peers.approvals().cancel();
    let invitation = manager.create_invitation(
        endpoint,
        peers.vault().vault_id()?,
        current_compatibility(peers),
        protocol::unix_time_ms(),
    )?;
    let encoded = encode_invitation(&invitation)?;
    Ok(PairingInvitationView {
        qr: invitation_qr_matrix(&invitation)?,
        invitation: encoded,
        endpoint: endpoint.to_string(),
        expires_at_ms: invitation.expires_at_ms,
        #[cfg(target_os = "linux")]
        network_access: network_access_status_for_port(peers, port)?,
    })
}

/// Admission for a coordinator listening on `port`: on Linux, LAN peers are served only on
/// networks where the user confirmed the firewall rules for the address they reached.
#[cfg(target_os = "linux")]
fn lan_admission(peers: &PeersStore, port: u16) -> Result<transport::LanAdmission, String> {
    let config_dir = peers.vault().config_dir().to_path_buf();
    Ok(transport::LanAdmission::deciding(move |local| {
        ganbaru_sync_network::network_access::admits_lan_peers(
            &config_dir,
            &local_addresses::firewall_interface_addresses(),
            local.ip(),
            port,
        )
    }))
}

/// What the sync hub of a desktop listening on `port` reports to enrolled devices: its current
/// listener endpoints under its own device id, refreshed at most every few seconds, then the
/// peer book's other members.
fn hub_contact_source(
    peers: SyncServices,
    manager: PairingManager,
    port: u16,
) -> crate::sync::hub::HubContactSource {
    let endpoints = std::sync::Arc::new(local_addresses::ReportedEndpointCache::default());
    std::sync::Arc::new(move |vault_id: &str| {
        let device_id = manager.device_id()?;
        let observed_ms = u64::try_from(protocol::unix_time_ms()).unwrap_or_default();
        let own = endpoints
            .get_or_refresh(std::time::Instant::now(), || {
                local_addresses::reported_endpoints(port)
            })
            .into_iter()
            .map(|endpoint| protocol::MemberEndpoint {
                device_id: device_id.clone(),
                endpoint,
                observed_ms,
            })
            .collect();
        let book = crate::sync::read_peer_book(&peers, vault_id);
        Ok(crate::sync::hub::HubContact {
            members: crate::sync::reported_members(&device_id, own, &book),
        })
    })
}

/// Admission for a coordinator listening on `port`. Only Linux keeps per-network firewall rules,
/// so other desktops serve every LAN peer.
#[cfg(not(target_os = "linux"))]
fn lan_admission(_peers: &PeersStore, _port: u16) -> Result<transport::LanAdmission, String> {
    Ok(transport::LanAdmission::default())
}

#[cfg(target_os = "linux")]
pub async fn sync_grant_network_access(
    peers: &SyncServices,
) -> Result<network_access::NetworkAccessStatus, String> {
    let port = listening_port(peers)?
        .ok_or_else(|| "neither the coordinator nor the member listener is running".to_string())?;
    let config_dir = peers.vault().config_dir().to_path_buf();
    let status = peers
        .vault()
        .runtime()
        .spawn_blocking(move || {
            network_access::grant(
                &config_dir,
                &local_addresses::reported_interface_addresses(),
                port,
            )
        })
        .await
        .map_err(|error| format!("authorize Linux network access: {error}"))?;
    crate::sync::firewall_changed(peers);
    status
}

#[cfg(target_os = "linux")]
pub async fn sync_revoke_network_access(
    peers: &SyncServices,
) -> Result<network_access::NetworkAccessStatus, String> {
    let config_dir = peers.vault().config_dir().to_path_buf();
    let status = peers
        .vault()
        .runtime()
        .spawn_blocking(move || network_access::revoke(&config_dir))
        .await
        .map_err(|error| format!("revoke Linux network access: {error}"))?;
    crate::sync::firewall_changed(peers);
    status
}

pub fn sync_decode_pairing_qr(
    width: usize,
    height: usize,
    luma: Vec<u8>,
) -> Result<String, String> {
    let invitation =
        protocol::decode_pairing_qr_luma(width, height, &luma, protocol::unix_time_ms())?;
    encode_invitation(&invitation)
}

pub async fn sync_enroll(
    peers: &SyncServices,
    invitation: String,
    device_label: String,
) -> Result<(), String> {
    let invitation = decode_invitation(&invitation, protocol::unix_time_ms())?;
    protocol::ensure_compatible(&current_compatibility(peers), &invitation.compatibility)?;
    let manager = peers.pairing().clone();
    manager.ensure_enrollment_target(&invitation)?;
    let device_kind = if cfg!(mobile) {
        protocol::DeviceKind::Phone
    } else {
        protocol::DeviceKind::Computer
    };
    let sync_device_key = crate::sync::ensure_device_key(peers, &invitation.vault_id).await?;
    #[cfg(desktop)]
    let sync_admin_key = Some(crate::sync::ensure_admin_key(peers, &invitation.vault_id).await?);
    #[cfg(mobile)]
    let sync_admin_key: Option<ganbaru_sync_contracts::AdminPublicKey> = None;
    transport::enroll(
        &manager,
        &invitation,
        device_label,
        device_kind,
        &sync_device_key,
        sync_admin_key.as_ref(),
    )
    .await?;
    #[cfg(desktop)]
    {
        peers.coordinator().stop();
        receiver::start_enrollment_reconciliation(peers);
    }
    Ok(())
}

/// Code this device shows while it enrolls with the invitation. The coordinator shows the same
/// code only for a request signed with this device's certificate.
pub fn sync_enrollment_code(peers: &SyncServices, invitation: String) -> Result<String, String> {
    let invitation = decode_invitation(&invitation, protocol::unix_time_ms())?;
    let certificate = peers.pairing().certificate()?;
    Ok(pairing::enrollment_code(&invitation, certificate.as_ref()))
}

/// Answers the enrollment waiting on this coordinator.
#[cfg(desktop)]
pub fn sync_respond_enrollment(
    peers: &SyncServices,
    request_id: String,
    approve: bool,
) -> Result<(), String> {
    let decision = if approve {
        enrollment_approval::EnrollmentDecision::Approved
    } else {
        enrollment_approval::EnrollmentDecision::Declined
    };
    peers.approvals().decide(&request_id, decision)
}

pub fn sync_suggested_device_name() -> String {
    suggested_device_label()
}

#[cfg(target_os = "android")]
pub(crate) fn suggested_device_label() -> String {
    std::process::Command::new("getprop")
        .arg("ro.product.model")
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .and_then(|label| normalized_device_label(&label))
        .unwrap_or_else(|| "Phone".to_string())
}

/// The name the operating system gives this computer: the name a person set in the system
/// settings when there is one, else the hostname. A desktop session rarely exports `HOSTNAME`,
/// so the environment is only the last resort.
#[cfg(desktop)]
pub(crate) fn suggested_device_label() -> String {
    system_computer_name()
        .into_iter()
        .chain(
            ["HOSTNAME", "COMPUTERNAME"]
                .into_iter()
                .filter_map(|name| std::env::var(name).ok()),
        )
        .find_map(|label| normalized_device_label(&label))
        .unwrap_or_else(|| "Computer".to_string())
}

/// The pretty hostname that GNOME, KDE, and `hostnamectl` set, then the kernel hostname.
#[cfg(all(desktop, target_os = "linux"))]
fn system_computer_name() -> Vec<String> {
    const MAX_NAME_FILE_BYTES: u64 = 4096;
    let read = |path: &str| {
        use std::io::Read;
        let mut text = String::new();
        std::fs::File::open(path)
            .and_then(|file| file.take(MAX_NAME_FILE_BYTES).read_to_string(&mut text))
            .ok()
            .map(|_| text)
    };
    read("/etc/machine-info")
        .and_then(|info| pretty_hostname(&info))
        .into_iter()
        .chain(read("/proc/sys/kernel/hostname"))
        .collect()
}

/// The computer name from the Sharing settings.
#[cfg(all(desktop, target_os = "macos"))]
fn system_computer_name() -> Vec<String> {
    COMPUTER_NAME
        .get()
        .and_then(|read| read())
        .into_iter()
        .collect()
}

/// Reads the computer name with a system command, which the host runs within its bounds.
#[cfg(target_os = "macos")]
static COMPUTER_NAME: std::sync::OnceLock<fn() -> Option<String>> = std::sync::OnceLock::new();

/// Sets how this process reads the computer name. Only the first call counts.
#[cfg(target_os = "macos")]
pub fn supply_computer_name(read: fn() -> Option<String>) {
    let _ = COMPUTER_NAME.set(read);
}

/// Windows names the computer in `COMPUTERNAME`, which the caller reads.
#[cfg(all(desktop, not(any(target_os = "linux", target_os = "macos"))))]
fn system_computer_name() -> Vec<String> {
    Vec::new()
}

/// Reads `PRETTY_HOSTNAME` from the environment-style `/etc/machine-info`, whose value may be
/// quoted with shell escapes.
#[cfg(any(all(desktop, target_os = "linux"), test))]
fn pretty_hostname(machine_info: &str) -> Option<String> {
    let value = machine_info
        .lines()
        .find_map(|line| line.trim().strip_prefix("PRETTY_HOSTNAME="))?
        .trim();
    let unquoted = match value.as_bytes().first() {
        Some(quote @ (b'"' | b'\'')) => value
            .strip_prefix(char::from(*quote))?
            .strip_suffix(char::from(*quote))?,
        _ => value,
    };
    let mut name = String::with_capacity(unquoted.len());
    let mut chars = unquoted.chars();
    while let Some(character) = chars.next() {
        if character == '\\' {
            name.extend(chars.next());
        } else {
            name.push(character);
        }
    }
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_string())
}

#[cfg(target_os = "ios")]
pub(crate) fn suggested_device_label() -> String {
    "Phone".to_string()
}

fn normalized_device_label(label: &str) -> Option<String> {
    let label = label.trim();
    protocol::validate_device_label("device label", label)
        .is_ok()
        .then(|| label.to_string())
}

pub fn sync_pairing_status(peers: &SyncServices) -> Result<PairingStatus, String> {
    let manager = peers.pairing();
    let device_id = manager.device_id()?;
    let coordinator = manager.coordinator_pin()?;
    let vault_id = status_vault_id(coordinator.as_ref(), || peers.vault().vault_id().ok());
    let enrolled_peers = match vault_id.as_deref() {
        Some(vault_id) => manager.enrolled_peers_for(vault_id)?,
        None => Vec::new(),
    };
    let peer = enrolled_peers.first();
    let mut devices = enrolled_peers
        .iter()
        .map(|peer| EnrolledDeviceView {
            device_id: peer.device_id.clone(),
            label: Some(peer.device_label.clone()),
            is_coordinator: false,
            kind: peer.device_kind,
        })
        .collect::<Vec<_>>();
    if let Some(coordinator) = coordinator.as_ref() {
        if !devices
            .iter()
            .any(|device| device.device_id == coordinator.device_id)
        {
            devices.push(EnrolledDeviceView {
                device_id: coordinator.device_id.clone(),
                label: coordinator.device_label.clone(),
                is_coordinator: true,
                kind: protocol::DeviceKind::Computer,
            });
        }
    }
    #[cfg(target_os = "linux")]
    let network_access = desktop_network_access_status(peers)?;
    Ok(PairingStatus {
        device_id,
        enrolled: !enrolled_peers.is_empty() || coordinator.is_some(),
        server_sync: match vault_id.as_deref() {
            Some(vault_id) => crate::sync::sync_files(peers, vault_id)?
                .server_sync_path()
                .exists(),
            None => false,
        },
        devices,
        peer_device_id: peer.map(|peer| peer.device_id.clone()).or_else(|| {
            coordinator
                .as_ref()
                .map(|coordinator| coordinator.device_id.clone())
        }),
        peer_label: peer.map(|peer| peer.device_label.clone()).or_else(|| {
            coordinator
                .as_ref()
                .and_then(|coordinator| coordinator.device_label.clone())
        }),
        coordinator_endpoint: coordinator
            .as_ref()
            .map(|coordinator| coordinator.current_endpoint().to_string()),
        vault_id,
        revoked_by_coordinator: manager.revoked_by_coordinator()?,
        replica_ready: manager.replica_ready()? || !enrolled_peers.is_empty(),
        can_invite: cfg!(desktop) && coordinator.is_none(),
        untouched_starter_vault: cfg!(mobile)
            && ganbaru_vault::active_vault_is_untouched_starter_in(peers.vault().config_dir())?,
        identity_lost: manager.identity_lost()?,
        #[cfg(desktop)]
        pending_enrollment: peers.approvals().pending()?,
        #[cfg(desktop)]
        last_completed_copy: manager
            .completed_activation()?
            .map(|copy| CompletedCopyView {
                device_id: copy.device_id,
                transfer_id: copy.transfer_id,
            }),
        #[cfg(target_os = "linux")]
        network_access,
    })
}

/// Vault whose memberships the pairing status reports: the pinned coordinator's vault on an enrolled
/// client, otherwise the active vault. Devices enrolled in other vaults stay hidden and inactive.
fn status_vault_id(
    coordinator: Option<&pairing::CoordinatorPin>,
    active_vault_id: impl FnOnce() -> Option<String>,
) -> Option<String> {
    coordinator
        .map(|coordinator| coordinator.vault_id.clone())
        .or_else(active_vault_id)
}

#[cfg(target_os = "linux")]
pub(crate) fn desktop_network_access_status(
    peers: &SyncServices,
) -> Result<network_access::NetworkAccessStatus, String> {
    match listening_port(peers)? {
        Some(port) => network_access_status_for_port(peers, port),
        None => Ok(network_access::not_required()),
    }
}

/// The port this desktop's sync listener holds: the coordinator's, otherwise the member
/// listener's. Both get the same scoped rules on the same port.
#[cfg(target_os = "linux")]
fn listening_port(peers: &SyncServices) -> Result<Option<u16>, String> {
    Ok(peers
        .coordinator()
        .port()?
        .or_else(|| peers.member_listener().port()))
}

/// Firewall state of the member listener, `None` while this desktop coordinates or the member
/// listener is not running.
#[cfg(target_os = "linux")]
pub(crate) fn member_network_access_state(
    peers: &SyncServices,
) -> Result<Option<network_access::NetworkAccessState>, String> {
    if peers.coordinator().port()?.is_some() {
        return Ok(None);
    }
    peers
        .member_listener()
        .port()
        .map(|port| network_access_status_for_port(peers, port).map(|status| status.state()))
        .transpose()
}

/// Firewall status for peers dialing any endpoint this coordinator reports on `port`, over IPv4
/// and IPv6.
#[cfg(target_os = "linux")]
fn network_access_status_for_port(
    peers: &PeersStore,
    port: u16,
) -> Result<network_access::NetworkAccessStatus, String> {
    let config_dir = peers.vault().config_dir().to_path_buf();
    Ok(network_access::status(
        &config_dir,
        &local_addresses::reported_interface_addresses(),
        port,
    ))
}

/// The port that sync listens on in the app with this bundle `identifier`. Development builds have
/// their own.
pub fn coordinator_port(identifier: &str) -> u16 {
    if identifier.ends_with(".dev") {
        DEVELOPMENT_COORDINATOR_PORT
    } else {
        COORDINATOR_PORT
    }
}

pub fn sync_leave(peers: &SyncServices, device_id: String) -> Result<(), String> {
    let manager = peers.pairing();
    manager.ensure_can_leave()?;
    let is_coordinator = manager
        .coordinator_pin()?
        .is_some_and(|coordinator| coordinator.device_id == device_id);
    if !is_coordinator && manager.enrolled_peer(&device_id)?.is_none() {
        return Err("enrolled device was not found".to_string());
    }
    manager.remove_device(&device_id)?;
    // The next pass removes the device from the vault's sync space.
    peers.runtime().sync_now();
    Ok(())
}

/// Keeps this device's copy of the synced vault as a vault of its own, for when its coordinator
/// is gone for good: it forgets the coordinator and every enrolled peer, and its copy stays as it
/// is, writable like any vault.
pub fn sync_recover_local_copy(peers: &SyncServices) -> Result<(), String> {
    let manager = peers.pairing();
    manager.ensure_can_leave()?;
    if manager.coordinator_pin()?.is_none() {
        return Err("this device is not enrolled with a coordinator".to_string());
    }
    manager.leave()
}

#[cfg(all(test, desktop))]
mod tests {
    use super::*;

    #[test]
    fn pretty_hostname_reads_the_name_set_in_system_settings() {
        assert_eq!(
            pretty_hostname("CHASSIS=laptop\nPRETTY_HOSTNAME=\"Alice's \\\"work\\\" laptop\"\n")
                .as_deref(),
            Some("Alice's \"work\" laptop")
        );
        assert_eq!(
            pretty_hostname("PRETTY_HOSTNAME='Mini PC'").as_deref(),
            Some("Mini PC")
        );
        assert_eq!(
            pretty_hostname("PRETTY_HOSTNAME=mini").as_deref(),
            Some("mini")
        );
        assert_eq!(pretty_hostname("PRETTY_HOSTNAME=\"\"\n"), None);
        assert_eq!(pretty_hostname("PRETTY_HOSTNAME=\"unclosed\n"), None);
        assert_eq!(pretty_hostname("CHASSIS=desktop\n"), None);
    }

    #[test]
    fn pairing_status_follows_the_pinned_coordinator_before_the_active_vault() {
        let coordinator = pairing::CoordinatorPin {
            device_id: "device-desktop".to_string(),
            device_label: None,
            endpoint: "192.168.10.4:43821".to_string(),
            vault_id: "vault-coordinated".to_string(),
            certificate_fingerprint: "fingerprint".to_string(),
            last_endpoint: None,
            reported_endpoints: Vec::new(),
            charter: None,
        };
        assert_eq!(
            status_vault_id(Some(&coordinator), || Some("vault-local".to_string())).as_deref(),
            Some("vault-coordinated")
        );
        assert_eq!(
            status_vault_id(None, || Some("vault-local".to_string())).as_deref(),
            Some("vault-local")
        );
        assert_eq!(status_vault_id(None, || None), None);
    }

    #[test]
    fn an_unenrolled_desktop_without_a_person_identity_does_not_listen_at_launch() {
        assert!(!coordinator_needed_at_launch(false, false, false));
        assert!(coordinator_needed_at_launch(true, false, false));
        assert!(coordinator_needed_at_launch(false, true, false));
        assert!(coordinator_needed_at_launch(false, false, true));
    }

    #[cfg(desktop)]
    #[test]
    fn the_launch_start_returns_before_its_task_runs() {
        let (open, opened) = std::sync::mpsc::channel::<()>();
        let (release, released) = tokio::sync::oneshot::channel::<()>();
        let runtime = tokio::runtime::Runtime::new().expect("start a runtime");
        let task = spawn_logged(
            runtime.handle(),
            async move {
                let _ = released.await;
                open.send(()).map_err(|error| error.to_string())
            },
            "test task",
        );
        assert!(
            opened.try_recv().is_err(),
            "the caller returns while the task still waits for the vault"
        );
        release.send(()).expect("the task waits");
        runtime.block_on(task).expect("the task ends");
        opened.try_recv().expect("the task ran to its end");
    }

    #[test]
    fn development_and_production_coordinators_use_distinct_ports() {
        assert_eq!(coordinator_port("org.opengrimoire.ganbaru"), 43_821);
        assert_eq!(coordinator_port("org.opengrimoire.ganbaru.dev"), 43_822);
    }
}
