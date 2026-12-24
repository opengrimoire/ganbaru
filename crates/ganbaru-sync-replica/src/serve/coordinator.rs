//! The desktop coordinator listener: TLS pinned to enrolled devices, quarantine and log admission,
//! and sync dispatch. Pairing, snapshot, and contact requests go to the caller's routes.

use super::bundles::{
    StreamCheck, StreamCheckFuture, continue_stream, continue_unless_unavailable,
};
use super::limits::{ConnectionLimits, PendingPermit};
use super::member::{HandshakeAdmission, refuse};
use super::{
    COORDINATOR_BUSY_CODE, CoordinatorListener, LanAdmission, MEMBERSHIP_REVOKED_CODE,
    MemberAdmissionSource, Peer, Routes, TLS_HANDSHAKE_TIMEOUT, accept_connections, accept_tls,
    admitted_local_address, load_tls_identity, refuse_unread, send_error, timeout_control,
};
use crate::hub::SyncHub;
use crate::peers::admission::{MemberAdmission, MemberRefusal};
use ganbaru_sync_network::dial::LoopbackPolicy;
use ganbaru_sync_network::pairing::{PairingManager, TlsIdentity, certificate_fingerprint};
use ganbaru_sync_network::protocol::{self, ControlMessage, read_served_control, write_control};
use ganbaru_sync_network::tls::PinnedClientVerifier;
use rustls::pki_types::CertificateDer;
use std::collections::BTreeSet;
use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use tokio::net::TcpStream;
use tokio_rustls::TlsAcceptor;

/// TLS server configuration built once per set of trusted device certificates, so connections
/// reuse it until enrollment or revocation changes the set.
#[derive(Clone, Default)]
struct ServerConfigCache(Arc<Mutex<Option<CachedServerConfig>>>);

struct CachedServerConfig {
    client_certificates: Vec<CertificateDer<'static>>,
    people: BTreeSet<String>,
    config: Arc<rustls::ServerConfig>,
}

impl ServerConfigCache {
    /// The configuration for the enrolled and revoked devices pairing pins and the `people`
    /// fingerprints the shared spaces enrolled.
    async fn current(
        &self,
        manager: &PairingManager,
        people: BTreeSet<String>,
    ) -> Result<Arc<rustls::ServerConfig>, String> {
        let client_certificates = manager.client_auth_certificates()?;
        if let Some(cached) = self.lock()?.as_ref()
            && cached.client_certificates == client_certificates
            && cached.people == people
        {
            return Ok(cached.config.clone());
        }
        let (_, identity) = load_tls_identity(manager).await?;
        let config = Arc::new(server_config(identity, &client_certificates, &people)?);
        *self.lock()? = Some(CachedServerConfig {
            client_certificates,
            people,
            config: config.clone(),
        });
        Ok(config)
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Option<CachedServerConfig>>, String> {
        self.0
            .lock()
            .map_err(|_| "coordinator TLS configuration lock is unavailable".to_string())
    }
}

/// The device ids this installation quarantined in the active vault. The listener turns their
/// connections away right after the TLS handshake.
pub type QuarantinedDevices = Arc<
    dyn Fn() -> Pin<Box<dyn Future<Output = Result<BTreeSet<String>, String>> + Send>>
        + Send
        + Sync,
>;

/// What a coordinator listener serves itself, whom it admits, and the routes it hands the
/// remaining requests to.
#[derive(Clone)]
pub struct CoordinatorServices<R> {
    /// The hub that answers sync requests, if this coordinator serves sync.
    pub hub: Option<SyncHub>,
    /// Whether the network behind each local address may reach the listener at all.
    pub admission: LanAdmission,
    /// Devices whose connections are refused while they stay quarantined.
    pub quarantined: Option<QuarantinedDevices>,
    /// The selected log's admission: an enrolled device the log removed reaches no service, and
    /// sync requests need a device the log enrolled.
    pub log_admission: Option<MemberAdmissionSource>,
    /// Pairing, snapshot, and contact requests.
    pub routes: R,
}

/// Serves `listener` until shutdown. `loopback` decides whether loopback peers are admitted.
pub async fn serve_coordinator<R: Routes>(
    listener: CoordinatorListener,
    limits: ConnectionLimits,
    loopback: LoopbackPolicy,
    manager: PairingManager,
    services: CoordinatorServices<R>,
    shutdown: tokio::sync::oneshot::Receiver<()>,
) {
    let configs = ServerConfigCache::default();
    let handshakes = HandshakeAdmission::default();
    accept_connections(
        || listener.accept(),
        shutdown,
        |socket, source: SocketAddr| {
            let Some(local) = admitted_local_address(&socket, source.ip(), loopback) else {
                // Refused before the pending budget so a host outside the local networks never
                // costs a slot, a task, or a read.
                drop(socket);
                return;
            };
            let Some(permit) = limits.admit(source.ip()) else {
                // Closing at once keeps a flood from holding descriptors or handshakes.
                drop(socket);
                return;
            };
            let configs = configs.clone();
            let connection = Services {
                manager: manager.clone(),
                features: services.clone(),
                limits: limits.clone(),
                handshakes: handshakes.clone(),
            };
            tokio::spawn(async move {
                if !connection.features.admission.admits(local).await {
                    return;
                }
                if let Err(error) =
                    handle_connection(socket, source.ip(), permit, configs, connection).await
                {
                    eprintln!("sync coordinator connection failed: {error}");
                }
            });
        },
    )
    .await;
}

/// What one connection may reach on the coordinator.
struct Services<R> {
    manager: PairingManager,
    features: CoordinatorServices<R>,
    limits: ConnectionLimits,
    /// The log admission handshakes are configured from, read at most every few seconds.
    handshakes: HandshakeAdmission,
}

async fn handle_connection<R: Routes>(
    socket: TcpStream,
    source: IpAddr,
    permit: PendingPermit,
    configs: ServerConfigCache,
    services: Services<R>,
) -> Result<(), String> {
    let Services {
        manager,
        features:
            CoordinatorServices {
                hub,
                admission: _,
                quarantined,
                log_admission,
                routes,
            },
        limits,
        handshakes,
    } = services;
    let people = match log_admission.as_ref() {
        Some(source) => match handshakes.current(source).await {
            Ok(admission) => admission
                .map(|admission| admission.shared_fingerprints())
                .unwrap_or_default(),
            Err(error) => {
                eprintln!("sync: read the log admission for the handshake: {error}");
                BTreeSet::new()
            }
        },
        None => BTreeSet::new(),
    };
    let config = configs.current(&manager, people).await?;
    let Some(mut stream) =
        accept_tls(TlsAcceptor::from(config), socket, TLS_HANDSHAKE_TIMEOUT).await?
    else {
        return Ok(());
    };
    let peer_certificate = stream
        .get_ref()
        .1
        .peer_certificates()
        .and_then(|certificates| certificates.first())
        .cloned();
    if let Some(quarantined) = quarantined.as_ref()
        && peer_certificate.is_some()
        && let Ok(peer) = manager.authenticated_peer(peer_certificate.as_ref())
        && refuses_quarantined(quarantined().await, &peer.device_id)
    {
        return Err(format!("refused quarantined device {}", peer.device_id));
    }
    let revoked = manager.is_revoked_certificate(peer_certificate.as_ref())?;
    // An enrolled certificate moves the connection to the authenticated budget; anything else keeps
    // its pending slot and the small frame bound until it closes.
    let (_pending, authenticated) = if peer_certificate.is_some() && !revoked {
        let Some(authenticated) = permit.authenticate() else {
            return send_error(
                &mut stream,
                COORDINATOR_BUSY_CODE,
                "the coordinator is handling too many connections; retry shortly",
                true,
            )
            .await;
        };
        (None, Some(authenticated))
    } else {
        (Some(permit), None)
    };
    let control_limit = if authenticated.is_some() {
        protocol::MAX_CONTROL_BYTES
    } else {
        protocol::MAX_UNAUTHENTICATED_CONTROL_BYTES
    };
    let request = match timeout_control(read_served_control(&mut stream, control_limit)).await {
        Ok(request) => request,
        Err(error) => {
            let peer = authenticated
                .is_some()
                .then(|| manager.authenticated_peer(peer_certificate.as_ref()).ok())
                .flatten();
            let device_id = peer.as_ref().map(|peer| peer.device_id.as_str());
            return refuse_unread(&mut stream, &error, hub.as_ref(), device_id).await;
        }
    };

    if revoked {
        return send_error(
            &mut stream,
            MEMBERSHIP_REVOKED_CODE,
            "this device was removed by the coordinator",
            false,
        )
        .await;
    }

    // A certificate pairing does not link passed the handshake as a device a shared space
    // enrolled, another person's, which reaches the sync of that space and nothing else.
    if let Some(certificate) = peer_certificate.as_ref()
        && manager.authenticated_peer(Some(certificate)).is_err()
        && request.sync_device().is_some()
    {
        let person = Person {
            hub: hub.as_ref(),
            admission: log_admission.as_ref(),
            quarantined: quarantined.as_ref(),
            certificate,
        };
        return serve_person(&mut stream, person, request).await;
    }

    if let (Some(source), Some(certificate)) = (log_admission.as_ref(), peer_certificate.as_ref())
        && let Some(refusal) = log_refusal(source().await, certificate, &request)
    {
        return send_error(
            &mut stream,
            refusal.code(),
            refusal.describe(),
            refusal.retryable(),
        )
        .await;
    }

    if let Some(device_id) = request.sync_device() {
        let enrolled = manager.authenticated_peer(peer_certificate.as_ref())?;
        if enrolled.device_id != device_id {
            return Err("authenticated device identity does not match the request".to_string());
        }
        let Some(hub) = hub.as_ref() else {
            return send_error(
                &mut stream,
                "sync_unsupported",
                "this coordinator does not serve sync",
                false,
            )
            .await;
        };
        let response = hub.respond_paired(&enrolled.vault_id, request).await;
        return timeout_control(write_control(&mut stream, &response)).await;
    }

    if routes.handles(&request) {
        let peer = Peer {
            manager: &manager,
            source,
            certificate: peer_certificate.as_ref(),
            limits: &limits,
            admission: None,
            admission_source: log_admission.as_ref(),
        };
        return routes.serve(&mut stream, peer, request).await;
    }
    send_error(
        &mut stream,
        "unsupported_message",
        "the coordinator does not accept this message in the current state",
        false,
    )
    .await
}

/// What a sync request from another person's device is checked against and answered by.
struct Person<'a> {
    hub: Option<&'a SyncHub>,
    admission: Option<&'a MemberAdmissionSource>,
    quarantined: Option<&'a QuarantinedDevices>,
    certificate: &'a CertificateDer<'static>,
}

/// Answers a sync request from a device pairing does not link: only for a shared space whose
/// selected log enrolled the device with this certificate, as a member listener would, and
/// never for a device this installation quarantined.
async fn serve_person<S>(
    stream: &mut S,
    person: Person<'_>,
    request: ControlMessage,
) -> Result<(), String>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let (Some(hub), Some(source)) = (person.hub, person.admission) else {
        return Err("authenticated client certificate is required".to_string());
    };
    let admission = match source().await {
        Ok(Some(admission)) => admission,
        Ok(None) => return refuse(stream, MemberRefusal::Unknown).await,
        Err(error) => {
            eprintln!("sync: read the log admission: {error}");
            return refuse(stream, MemberRefusal::Unavailable).await;
        }
    };
    let fingerprint = certificate_fingerprint(person.certificate.as_ref());
    if let Err(refusal) = admission.person_request(&fingerprint, &request) {
        return refuse(stream, refusal).await;
    }
    if let Some(quarantined) = person.quarantined
        && let Some(device_id) = request.sync_device()
        && refuses_quarantined(quarantined().await, device_id)
    {
        return refuse(stream, MemberRefusal::Quarantined).await;
    }
    let response = hub.respond(request).await;
    timeout_control(write_control(stream, &response)).await
}

/// Coordinator TLS: version 1.3 only, and client certificates checked against the exact pinned
/// certificates of enrolled and revoked devices and the `people` fingerprints shared spaces
/// enrolled, so a revoked device still reaches its stale-link cleanup while an unknown
/// certificate never completes the handshake. A client without a certificate still connects,
/// for pairing and contact requests.
fn server_config(
    identity: TlsIdentity,
    client_certificates: &[CertificateDer<'static>],
    people: &BTreeSet<String>,
) -> Result<rustls::ServerConfig, String> {
    let builder = rustls::ServerConfig::builder_with_protocol_versions(&[&rustls::version::TLS13]);
    let config = if client_certificates.is_empty() && people.is_empty() {
        builder.with_no_client_auth()
    } else {
        let fingerprints = client_certificates
            .iter()
            .map(|certificate| certificate_fingerprint(certificate.as_ref()))
            .chain(people.iter().cloned());
        builder
            .with_client_cert_verifier(Arc::new(PinnedClientVerifier::pinned(fingerprints, false)))
    }
    .with_single_cert(vec![identity.certificate], identity.private_key.clone_key())
    .map_err(|error| format!("configure coordinator TLS identity: {error}"))?;
    Ok(config)
}

/// Why the selected log turns away `request` from the device whose certificate is
/// `certificate`: a device the log removed reaches no coordinator service but record exchange,
/// pairing still enrolling it or not, and any other sync request needs a device the log enrolled.
/// A device a frozen anchor handover contest holds gets no copy and no person key until the
/// contest resolves, and keeps sync, since record exchange is how the contest reaches it.
/// Record exchange is served to every paired device, so an authorization branch the local log
/// does not select still reaches it, and so is the space handshake, which the hub answers such
/// a device with the spaces that take record exchange only. A request from a certificate
/// the log does not know, such as a device enrolled before its enrollment was sequenced, keeps
/// every other service. Without a log pairing alone decides, and a log that cannot be read
/// refuses every request until it can be, since it may hold the removal.
pub fn log_refusal(
    admission: Result<Option<MemberAdmission>, String>,
    certificate: &CertificateDer<'_>,
    request: &ControlMessage,
) -> Option<MemberRefusal> {
    let admission = match admission {
        Ok(Some(admission)) => admission,
        Ok(None) => return None,
        Err(error) => {
            eprintln!("sync: read the log admission: {error}");
            return Some(MemberRefusal::Unavailable);
        }
    };
    let fingerprint = certificate_fingerprint(certificate.as_ref());
    if request.is_vault_material() && admission.is_held(&fingerprint) {
        return Some(MemberRefusal::Held);
    }
    match admission.certificate(&fingerprint) {
        Ok(_) | Err(MemberRefusal::Quarantined) => None,
        Err(MemberRefusal::Removed | MemberRefusal::Unknown)
            if request.is_record_exchange()
                || matches!(request, ControlMessage::SyncSpaces { .. }) =>
        {
            None
        }
        Err(MemberRefusal::Removed) => Some(MemberRefusal::Removed),
        Err(refusal) if request.sync_device().is_some() => Some(refusal),
        Err(_) => None,
    }
}

/// The check the coordinator runs during a copy: [`log_refusal`] for `request` from the device
/// whose certificate is `certificate`, against the selected log as it is now. A coordinator
/// without a log, a device the log does not know yet, and a log that cannot be read all let the
/// copy continue, so a briefly locked database never ends an honest transfer.
pub fn log_stream_check<'a>(
    source: Option<&'a MemberAdmissionSource>,
    certificate: Option<&'a CertificateDer<'static>>,
    request: ControlMessage,
) -> StreamCheck<'a> {
    let (Some(source), Some(certificate)) = (source, certificate) else {
        return continue_stream();
    };
    Box::new(move || -> StreamCheckFuture<'a> {
        let request = request.clone();
        Box::pin(async move {
            match log_refusal(source().await, certificate, &request) {
                Some(refusal) => continue_unless_unavailable(Err(refusal)),
                None => Ok(()),
            }
        })
    })
}

/// Whether the listener turns an enrolled device away as quarantined. A quarantine list that
/// cannot be read is reported and refuses no one, so a damaged file never locks every enrolled
/// device out, snapshot recovery included.
pub fn refuses_quarantined(quarantined: Result<BTreeSet<String>, String>, device_id: &str) -> bool {
    match quarantined {
        Ok(devices) => devices.contains(device_id),
        Err(error) => {
            eprintln!("sync: read the quarantine list: {error}");
            false
        }
    }
}
