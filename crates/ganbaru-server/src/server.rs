//! The relay's TLS listener and per-connection sessions.
//!
//! A session starts unauthenticated with small frames, names its space, and then either claims
//! the space with a setup token or an admin of a space claimed with one, runs signed admin
//! commands, or authenticates with an epoch credential. Every signature covers the connection's
//! TLS exporter, so a captured credential or admin command cannot be replayed on another
//! connection.
//!
//! A session may instead name a mailbox, see [`mailbox`], or open a checkpoint grant, see
//! [`checkpoint`].

mod authorization;
mod checkpoint;
mod head;
mod mailbox;
mod proposal;

use crate::limits::{
    ADMIN_RATE_BURST, ADMIN_RATE_REFILL, BudgetPermit, ConnectionBudget, FRAME_BODY_TIMEOUT,
    FRAME_MEMORY_WAIT, FrameMemory, FrameReservation, IDLE_TIMEOUT, MAILBOX_RATE_BURST,
    MAILBOX_RATE_REFILL, MAX_AUTHENTICATED_CONNECTIONS, MAX_AUTHENTICATED_CONNECTIONS_PER_SOURCE,
    MAX_IN_FLIGHT_FRAME_BYTES, MAX_PENDING_CONNECTIONS, MAX_PENDING_CONNECTIONS_PER_SOURCE,
    MAX_RATE_LIMITED_SOURCES, PRE_AUTH_DEADLINE, PRE_AUTH_FRAME_TIMEOUT, RateLimiter, SourceKey,
    TLS_HANDSHAKE_TIMEOUT, WRITE_TIMEOUT,
};
use crate::store::{
    AdminChange, ClaimAuthority, ClaimRequest, EpochHolder, EpochPage, EpochStanding, EpochState,
    RelayStore, StoreError,
};
use ganbaru_sync_contracts::keys::SIGNATURE_BYTES;
use ganbaru_sync_contracts::mailbox::MailboxId;
use ganbaru_sync_contracts::relay::{MAX_RELAY_ASSET_CHUNK_BYTES, MAX_RELAY_RECORD_BYTES};
use ganbaru_sync_contracts::{
    AdminPublicKey, MailboxOwnerPublicKey, RelayAccessPublicKey, RelayAssetChunk, RelayRecord,
    SpaceId, WriterId,
};
use ganbaru_sync_network::protocol::relay::{
    MAX_RELAY_ADMIN_KEYS, MAX_RELAY_EPOCH_ENTRY_BYTES, RELAY_ADMIN_DOMAIN, RELAY_AUTH_DOMAIN,
    RELAY_CLAIM_ADMIN_DOMAIN, RELAY_CLAIM_DOMAIN, RELAY_EPOCH_DOMAIN, RELAY_EXPORTER_BYTES,
    RELAY_EXPORTER_LABEL, RELAY_PROTOCOL_VERSION, RELAY_WAIT_TIMEOUT, RelayAdminAction,
    RelayAdminCommand, RelayAuthorizedClaim, RelayBinding, RelayCheckpointLocator, RelayEpochEntry,
    RelayEpochHolder, RelayRefusalCode, RelayRequest, RelayResponse, RelaySetupToken,
    RelayWriterRange, check_relay_version, decode_relay_access_key, decode_relay_admin_key,
    decode_relay_asset, decode_relay_bytes, decode_relay_signature, decode_relay_space,
    decode_relay_writer, encode_relay_asset, encode_relay_bytes,
};
use ganbaru_sync_network::protocol::{
    MAX_CONTROL_BYTES, MAX_UNAUTHENTICATED_CONTROL_BYTES, SyncSeq, read_frame, read_frame_body,
    read_frame_length, send_at_once, write_frame,
};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Notify, RwLock, RwLockReadGuard, RwLockWriteGuard};
use tokio::time::Instant;
use tokio_rustls::TlsAcceptor;
use tokio_rustls::server::TlsStream;

/// The decoded fields every claim carries about the space it creates.
struct ClaimParts {
    access_key: RelayAccessPublicKey,
    admins: Vec<AdminPublicKey>,
    signer: AdminPublicKey,
    signature: [u8; SIGNATURE_BYTES],
}

impl ClaimParts {
    fn decode(
        access_key: &str,
        admins: &[String],
        signer: &str,
        signature: &str,
    ) -> Result<Self, String> {
        Ok(Self {
            access_key: decode_relay_access_key(access_key)?,
            admins: admins
                .iter()
                .map(|admin| decode_relay_admin_key(admin))
                .collect::<Result<_, _>>()?,
            signer: decode_relay_admin_key(signer)?,
            signature: decode_relay_signature(signature)?,
        })
    }

    /// Checks that an admin of the new space signed `payload` under `domain`.
    fn verify(&self, domain: &[u8], payload: &[u8]) -> Result<(), &'static str> {
        if self.admins.len() > MAX_RELAY_ADMIN_KEYS || !self.admins.contains(&self.signer) {
            return Err("signer is not in the admin set");
        }
        if !self.signer.verify(domain, payload, &self.signature) {
            return Err("admin signature is invalid");
        }
        Ok(())
    }
}

/// How often the relay trims every space by age and drops expired setup tokens.
pub const RETENTION_SWEEP_INTERVAL: Duration = Duration::from_secs(10 * 60);
/// Pause after a failed accept, so a full descriptor table does not spin the loop.
const ACCEPT_BACKOFF: Duration = Duration::from_millis(200);

/// Current Unix time in milliseconds.
pub fn unix_time_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
        })
}

/// Connection budgets of a relay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConnectionLimits {
    /// Unauthenticated connections at once.
    pub pending: usize,
    /// Unauthenticated connections per source.
    pub pending_per_source: usize,
    /// Authenticated connections at once.
    pub authenticated: usize,
    /// Authenticated connections per source.
    pub authenticated_per_source: usize,
    /// Frame bytes authenticated requests and their responses may hold at once.
    pub frame_memory_bytes: usize,
    /// Longest a request waits for frame memory before the relay answers busy.
    pub frame_memory_wait: Duration,
    /// Mailbox creations, deposits, and owner credentials one source may send in a burst.
    pub mailbox_rate_burst: u32,
    /// Time one more such request is allowed after a burst.
    pub mailbox_rate_refill: Duration,
    /// Admin requests one source may send in a burst before it authenticates.
    pub admin_rate_burst: u32,
    /// Time one more such request is allowed after a burst.
    pub admin_rate_refill: Duration,
    /// Sources each rate limiter tracks at once.
    pub rate_limited_sources: usize,
}

impl Default for ConnectionLimits {
    fn default() -> Self {
        Self {
            pending: MAX_PENDING_CONNECTIONS,
            pending_per_source: MAX_PENDING_CONNECTIONS_PER_SOURCE,
            authenticated: MAX_AUTHENTICATED_CONNECTIONS,
            authenticated_per_source: MAX_AUTHENTICATED_CONNECTIONS_PER_SOURCE,
            frame_memory_bytes: MAX_IN_FLIGHT_FRAME_BYTES,
            frame_memory_wait: FRAME_MEMORY_WAIT,
            mailbox_rate_burst: MAILBOX_RATE_BURST,
            mailbox_rate_refill: MAILBOX_RATE_REFILL,
            admin_rate_burst: ADMIN_RATE_BURST,
            admin_rate_refill: ADMIN_RATE_REFILL,
            rate_limited_sources: MAX_RATE_LIMITED_SOURCES,
        }
    }
}

/// Frame bytes one authenticated request reserves: its own frame plus room for the largest
/// response, held until the response is written.
fn request_reservation(length: usize) -> usize {
    length.saturating_add(MAX_CONTROL_BYTES)
}

/// How an authenticated read ended.
enum Incoming {
    /// A request to handle.
    Request(RelayRequest),
    /// A refusal to send before closing.
    Refuse(RelayResponse),
    /// The connection ended or timed out.
    Closed,
}

struct Shared {
    store: RelayStore,
    waits: Mutex<HashMap<SpaceId, Arc<Notify>>>,
    /// Per space, a counter of admin changes that replace epoch keys (an epoch repair or a space
    /// removal). Authentication and every authenticated request hold it for reading, and those
    /// changes hold it for writing while they commit and then advance it, so a connection that
    /// verified against a replaced key can never act after the change. Entries exist only for
    /// spaces the store holds: callers check the space before creating one, and an entry is
    /// evicted once its space is gone and no handler holds it.
    generations: Mutex<HashMap<SpaceId, Arc<RwLock<u64>>>>,
    /// Source of every generation value, so a value is never handed out twice, even to a space
    /// whose entry was evicted and created again.
    next_generation: AtomicU64,
    pending: ConnectionBudget,
    authenticated: ConnectionBudget,
    frame_memory: FrameMemory,
    frame_memory_wait: Duration,
    /// Charged before any store work of a mailbox creation, deposit, or owner credential.
    mailbox_rate: RateLimiter,
    /// Charged before any work of an admin request on a connection that has not authenticated.
    admin_rate: RateLimiter,
}

impl Shared {
    fn fresh_generation(&self) -> u64 {
        self.next_generation.fetch_add(1, Ordering::Relaxed)
    }

    /// The generation lock of `space`, created when missing. Call only after the store showed
    /// the space exists.
    fn generation(&self, space: &SpaceId) -> Arc<RwLock<u64>> {
        let mut generations = self
            .generations
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        Arc::clone(
            generations
                .entry(*space)
                .or_insert_with(|| Arc::new(RwLock::new(self.fresh_generation()))),
        )
    }

    /// The generation lock of `space` if it has one, without creating it.
    fn existing_generation(&self, space: &SpaceId) -> Option<Arc<RwLock<u64>>> {
        self.generations
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(space)
            .map(Arc::clone)
    }

    /// Releases a handler's generation lock of a space the store no longer holds, evicting the
    /// entry when no other handler holds it. Clones are taken only under the map lock, so a
    /// count of one there means nobody can be waiting on this entry.
    fn release_removed(&self, space: &SpaceId, lock: Arc<RwLock<u64>>) {
        drop(lock);
        let mut generations = self
            .generations
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if generations
            .get(space)
            .is_some_and(|entry| Arc::strong_count(entry) == 1)
        {
            generations.remove(space);
        }
    }

    /// Wakes the waiters of a removed space and drops its notifier. A waiter still holding the
    /// old notifier has already been woken.
    fn forget_waits(&self, space: &SpaceId) {
        let mut waits = self
            .waits
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(notify) = waits.remove(space) {
            notify.notify_waiters();
        }
    }

    fn notifier(&self, space: &SpaceId) -> Arc<Notify> {
        let mut waits = self
            .waits
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        Arc::clone(waits.entry(*space).or_default())
    }

    fn wake(&self, space: &SpaceId) {
        let waits = self
            .waits
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(notify) = waits.get(space) {
            notify.notify_waiters();
        }
    }
}

/// Counts entries in a running server's per-space maps.
#[cfg(test)]
pub(crate) struct ServerProbe(Arc<Shared>);

#[cfg(test)]
impl ServerProbe {
    /// Spaces with a generation entry.
    pub(crate) fn generations(&self) -> usize {
        self.0
            .generations
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .len()
    }

    /// Spaces with a wait notifier.
    pub(crate) fn waits(&self) -> usize {
        self.0
            .waits
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .len()
    }
}

/// A bound relay listener.
pub struct RelayServer {
    listener: TcpListener,
    acceptor: TlsAcceptor,
    shared: Arc<Shared>,
}

impl RelayServer {
    /// Serves `store` on `listener` with the TLS identity in `tls`.
    pub fn new(
        listener: TcpListener,
        tls: Arc<rustls::ServerConfig>,
        store: RelayStore,
        limits: ConnectionLimits,
    ) -> Self {
        Self {
            listener,
            acceptor: TlsAcceptor::from(tls),
            shared: Arc::new(Shared {
                store,
                waits: Mutex::new(HashMap::new()),
                generations: Mutex::new(HashMap::new()),
                next_generation: AtomicU64::new(0),
                pending: ConnectionBudget::new(limits.pending, limits.pending_per_source),
                authenticated: ConnectionBudget::new(
                    limits.authenticated,
                    limits.authenticated_per_source,
                ),
                frame_memory: FrameMemory::new(limits.frame_memory_bytes),
                frame_memory_wait: limits.frame_memory_wait,
                mailbox_rate: RateLimiter::new(
                    limits.mailbox_rate_burst,
                    limits.mailbox_rate_refill,
                    limits.rate_limited_sources,
                ),
                admin_rate: RateLimiter::new(
                    limits.admin_rate_burst,
                    limits.admin_rate_refill,
                    limits.rate_limited_sources,
                ),
            }),
        }
    }

    /// Address the listener is bound to.
    pub fn local_addr(&self) -> Result<SocketAddr, String> {
        self.listener
            .local_addr()
            .map_err(|error| format!("read relay listener address: {error}"))
    }

    /// A view of the per-space maps that stays valid while the server runs.
    #[cfg(test)]
    pub(crate) fn probe(&self) -> ServerProbe {
        ServerProbe(Arc::clone(&self.shared))
    }

    /// Accepts connections until the task is dropped, and trims storage periodically.
    pub async fn run(self) {
        let mut sweep = tokio::time::interval(RETENTION_SWEEP_INTERVAL);
        loop {
            tokio::select! {
                accepted = self.listener.accept() => match accepted {
                    Ok((stream, peer)) => self.admit(stream, peer),
                    Err(error) => {
                        eprintln!("relay accept failed: {error}");
                        tokio::time::sleep(ACCEPT_BACKOFF).await;
                    }
                },
                _ = sweep.tick() => {
                    if let Err(error) = self.shared.store.sweep(unix_time_ms()).await {
                        eprintln!("relay retention sweep failed: {error}");
                    }
                }
            }
        }
    }

    fn admit(&self, stream: TcpStream, peer: SocketAddr) {
        let source = SourceKey::of(peer.ip());
        // Without a pending slot the connection closes before any TLS work.
        let Some(permit) = self.shared.pending.try_acquire(source) else {
            return;
        };
        send_at_once(&stream);
        let acceptor = self.acceptor.clone();
        let shared = Arc::clone(&self.shared);
        tokio::spawn(async move {
            let Ok(Ok(tls)) =
                tokio::time::timeout(TLS_HANDSHAKE_TIMEOUT, acceptor.accept(stream)).await
            else {
                return;
            };
            let Ok(exporter) = tls.get_ref().1.export_keying_material(
                [0u8; RELAY_EXPORTER_BYTES],
                RELAY_EXPORTER_LABEL,
                None,
            ) else {
                return;
            };
            let mut session = Session {
                shared,
                source,
                exporter,
                phase: Phase::Start,
                permit,
                deadline: Instant::now() + PRE_AUTH_DEADLINE,
                reservation: None,
            };
            session.run(tls).await;
        });
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Start,
    Space(SpaceId),
    /// `generation` is the space's epoch generation when the credential verified; see
    /// [`Shared::generations`].
    Authenticated {
        space: SpaceId,
        epoch: u32,
        generation: u64,
    },
    /// The connection named a mailbox; anyone may deposit, and the owner may authenticate.
    Mailbox(MailboxId),
    /// The mailbox owner key verified. Every owner request checks the mailbox still has this
    /// owner key, so a mailbox removed and created again is out of reach.
    MailboxOwner {
        mailbox: MailboxId,
        owner: MailboxOwnerPublicKey,
    },
    /// A fetch secret opened the checkpoint under this locator; the connection reads only it.
    Checkpoint(RelayCheckpointLocator),
}

/// Whether a session continues after a response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Next {
    Continue,
    Close,
}

struct Session {
    shared: Arc<Shared>,
    source: SourceKey,
    exporter: [u8; RELAY_EXPORTER_BYTES],
    phase: Phase,
    permit: BudgetPermit,
    deadline: Instant,
    /// Frame memory of the authenticated request being served.
    reservation: Option<FrameReservation>,
}

fn refused(code: RelayRefusalCode, message: &str) -> (RelayResponse, Next) {
    let next = match code {
        RelayRefusalCode::Version
        | RelayRefusalCode::Authentication
        | RelayRefusalCode::Token
        | RelayRefusalCode::Busy
        | RelayRefusalCode::RateLimited => Next::Close,
        _ => Next::Continue,
    };
    (RelayResponse::refused(code, message), next)
}

fn store_failure(error: StoreError) -> (RelayResponse, Next) {
    match error {
        StoreError::Refused(code, reason) => refused(code, reason),
        StoreError::StaleAdminCounter(last) => {
            (RelayResponse::stale_admin_counter(last), Next::Continue)
        }
        StoreError::Database(error) => {
            eprintln!("relay database error: {error}");
            (
                RelayResponse::refused(RelayRefusalCode::Busy, "relay storage failed"),
                Next::Close,
            )
        }
    }
}

fn is_unknown_space(error: &StoreError) -> bool {
    matches!(
        error,
        StoreError::Refused(RelayRefusalCode::UnknownSpace, _)
    )
}

/// The refusal for a credential below the current epoch.
fn stale_epoch() -> (RelayResponse, Next) {
    refused(
        RelayRefusalCode::StaleEpoch,
        "the space moved to a newer epoch; authenticate at it",
    )
}

/// A space's generation lock as one request holds it.
enum HeldGeneration<'a> {
    Read(RwLockReadGuard<'a, u64>),
    Write(RwLockWriteGuard<'a, u64>),
}

impl HeldGeneration<'_> {
    fn value(&self) -> u64 {
        match self {
            Self::Read(guard) => **guard,
            Self::Write(guard) => **guard,
        }
    }
}

/// The refusal for an admin request on a space the relay does not hold. It matches the store's
/// answer to an unknown signer on a hosted space, so the admin path does not reveal which
/// spaces exist.
fn not_an_admin() -> (RelayResponse, Next) {
    refused(RelayRefusalCode::AdminSignature, "signer is not an admin")
}

fn holder_text(holder: EpochHolder) -> RelayEpochHolder {
    RelayEpochHolder {
        key: encode_relay_bytes(holder.key.as_bytes()),
        term: holder.term,
    }
}

fn epoch_state_response(state: &EpochState) -> RelayResponse {
    RelayResponse::EpochState {
        current_epoch: state.current_epoch,
        entry: state.entry.as_deref().map(encode_relay_bytes),
        admins: state
            .admins
            .iter()
            .map(|admin| encode_relay_bytes(admin.as_bytes()))
            .collect(),
        admin_counter: state.admin_counter,
        epoch_holder: state.epoch_holder.map(holder_text),
    }
}

fn bad_request(message: &str) -> (RelayResponse, Next) {
    refused(RelayRefusalCode::BadRequest, message)
}

fn parse_vector(have: &[SyncSeq]) -> Result<HashMap<WriterId, u64>, String> {
    let mut vector = HashMap::with_capacity(have.len());
    for entry in have {
        let writer = decode_relay_writer(&entry.writer)?;
        if vector.insert(writer, entry.seq).is_some() {
            return Err("relay vector repeats a writer".to_string());
        }
    }
    Ok(vector)
}

impl Session {
    async fn run(&mut self, mut tls: TlsStream<TcpStream>) {
        loop {
            let incoming = if matches!(
                self.phase,
                Phase::Authenticated { .. } | Phase::MailboxOwner { .. } | Phase::Checkpoint(_)
            ) {
                self.read_authenticated(&mut tls).await
            } else {
                self.read_pending(&mut tls).await
            };
            let request = match incoming {
                Incoming::Request(request) => request,
                Incoming::Refuse(response) => {
                    let _ =
                        tokio::time::timeout(WRITE_TIMEOUT, write_frame(&mut tls, &response)).await;
                    break;
                }
                Incoming::Closed => break,
            };
            let (response, next) = self.handle(request).await;
            let written =
                tokio::time::timeout(WRITE_TIMEOUT, write_frame(&mut tls, &response)).await;
            self.reservation = None;
            if !matches!(written, Ok(Ok(()))) || next == Next::Close {
                break;
            }
        }
        let _ = tokio::time::timeout(WRITE_TIMEOUT, tls.shutdown()).await;
    }

    /// Reads one small frame before authentication, within the pre-auth deadline.
    async fn read_pending(&self, tls: &mut TlsStream<TcpStream>) -> Incoming {
        let left = self.deadline.saturating_duration_since(Instant::now());
        let wait = left.min(PRE_AUTH_FRAME_TIMEOUT);
        match tokio::time::timeout(
            wait,
            read_frame::<_, RelayRequest>(tls, MAX_UNAUTHENTICATED_CONTROL_BYTES),
        )
        .await
        {
            Ok(Ok(request)) => Incoming::Request(request),
            Ok(Err(error)) => Incoming::Refuse(bad_request(&error).0),
            Err(_) => Incoming::Closed,
        }
    }

    /// Reads one authenticated frame. Its memory is reserved from the global frame budget after
    /// the length arrives and before the body is allocated, and stays reserved until the
    /// response is written.
    async fn read_authenticated(&mut self, tls: &mut TlsStream<TcpStream>) -> Incoming {
        let length = match tokio::time::timeout(
            IDLE_TIMEOUT,
            read_frame_length::<_, RelayRequest>(tls, MAX_CONTROL_BYTES),
        )
        .await
        {
            Ok(Ok(length)) => length,
            Ok(Err(error)) => return Incoming::Refuse(bad_request(&error).0),
            Err(_) => return Incoming::Closed,
        };
        let Some(reservation) = self
            .shared
            .frame_memory
            .reserve(request_reservation(length), self.shared.frame_memory_wait)
            .await
        else {
            return Incoming::Refuse(RelayResponse::refused(
                RelayRefusalCode::Busy,
                "relay memory is busy; try again later",
            ));
        };
        self.reservation = Some(reservation);
        match tokio::time::timeout(
            FRAME_BODY_TIMEOUT,
            read_frame_body::<_, RelayRequest>(tls, length),
        )
        .await
        {
            Ok(Ok(request)) => Incoming::Request(request),
            Ok(Err(error)) => Incoming::Refuse(bad_request(&error).0),
            Err(_) => Incoming::Closed,
        }
    }

    fn binding(&self, space: SpaceId) -> RelayBinding {
        RelayBinding {
            exporter: self.exporter,
            space,
        }
    }

    fn space(&self) -> Option<SpaceId> {
        match self.phase {
            Phase::Start
            | Phase::Mailbox(_)
            | Phase::MailboxOwner { .. }
            | Phase::Checkpoint(_) => None,
            Phase::Space(space) | Phase::Authenticated { space, .. } => Some(space),
        }
    }

    async fn handle(&mut self, request: RelayRequest) -> (RelayResponse, Next) {
        match (&self.phase, request) {
            (
                Phase::Start,
                RelayRequest::Hello {
                    protocol_version,
                    space,
                },
            ) => {
                if let Err(gap) = check_relay_version(protocol_version) {
                    return (RelayResponse::version_refused(&gap), Next::Close);
                }
                match decode_relay_space(&space) {
                    Ok(space) => {
                        self.phase = Phase::Space(space);
                        (
                            RelayResponse::Welcome {
                                protocol_version: RELAY_PROTOCOL_VERSION,
                            },
                            Next::Continue,
                        )
                    }
                    Err(error) => bad_request(&error),
                }
            }
            (Phase::Space(space), RelayRequest::Auth { epoch, signature }) => {
                let space = *space;
                self.authenticate(space, epoch, &signature).await
            }
            (
                Phase::Space(space),
                RelayRequest::Claim {
                    token,
                    epoch,
                    access_key,
                    admins,
                    counter,
                    signer,
                    signature,
                },
            ) => {
                let space = *space;
                self.claim(
                    space,
                    &token,
                    epoch,
                    &access_key,
                    &admins,
                    counter,
                    &signer,
                    &signature,
                )
                .await
            }
            (
                Phase::Space(space),
                RelayRequest::ClaimAuthorized {
                    claimant,
                    claimant_signer,
                    claimant_signature,
                    epoch,
                    access_key,
                    admins,
                    counter,
                    signer,
                    signature,
                },
            ) => {
                let space = *space;
                self.claim_authorized(
                    space,
                    &claimant,
                    &claimant_signer,
                    &claimant_signature,
                    epoch,
                    &access_key,
                    &admins,
                    counter,
                    &signer,
                    &signature,
                )
                .await
            }
            (
                Phase::Space(_) | Phase::Authenticated { .. },
                RelayRequest::Admin {
                    action,
                    counter,
                    signer,
                    signature,
                },
            ) => {
                let Some(space) = self.space() else {
                    return bad_request("admin needs a space");
                };
                if matches!(self.phase, Phase::Space(_))
                    && !self
                        .shared
                        .admin_rate
                        .try_take(self.source, std::time::Instant::now())
                {
                    return refused(
                        RelayRefusalCode::RateLimited,
                        "too many admin requests; try again later",
                    );
                }
                self.admin(space, &action, counter, &signer, &signature)
                    .await
            }
            (
                Phase::Authenticated {
                    space,
                    epoch,
                    generation,
                },
                request,
            ) => {
                let (space, epoch, generation) = (*space, *epoch, *generation);
                self.authenticated(space, epoch, generation, request).await
            }
            (
                Phase::Start,
                RelayRequest::MailboxHello {
                    protocol_version,
                    mailbox,
                },
            ) => self.mailbox_hello(protocol_version, &mailbox),
            (
                Phase::Start,
                RelayRequest::CheckpointHello {
                    protocol_version,
                    locator,
                    secret,
                },
            ) => {
                self.checkpoint_hello(protocol_version, &locator, &secret)
                    .await
            }
            (Phase::Checkpoint(locator), request) => {
                let locator = *locator;
                self.checkpoint_reader(locator, request).await
            }
            (Phase::Mailbox(mailbox), request) => {
                let mailbox = *mailbox;
                self.mailbox_pending(mailbox, request).await
            }
            (Phase::MailboxOwner { mailbox, owner }, request) => {
                let (mailbox, owner) = (*mailbox, *owner);
                self.mailbox_owner(mailbox, owner, request).await
            }
            (Phase::Space(_), _) => refused(
                RelayRefusalCode::Unauthenticated,
                "authenticate before this request",
            ),
            (Phase::Start, _) => bad_request("send hello first"),
        }
    }

    async fn authenticate(
        &mut self,
        space: SpaceId,
        epoch: u32,
        signature: &str,
    ) -> (RelayResponse, Next) {
        let signature = match decode_relay_signature(signature) {
            Ok(signature) => signature,
            Err(error) => return bad_request(&error),
        };
        match self.shared.store.space_exists(&space).await {
            Ok(true) => {}
            Ok(false) => {
                return refused(RelayRefusalCode::UnknownSpace, "space is not on this relay");
            }
            Err(error) => return store_failure(error),
        }
        let lock = self.shared.generation(&space);
        let generation = lock.read().await;
        // The space can be removed between the check above and this read under the lock.
        let credential = match self.shared.store.credential(&space, epoch).await {
            Ok(credential) => credential,
            Err(error) => {
                if is_unknown_space(&error) {
                    drop(generation);
                    self.shared.release_removed(&space, lock);
                }
                return store_failure(error);
            }
        };
        let payload = self.binding(space).auth_payload(epoch);
        if !credential
            .access_key
            .verify(RELAY_AUTH_DOMAIN, &payload, &signature)
        {
            return refused(
                RelayRefusalCode::Authentication,
                "access signature is invalid",
            );
        }
        // A credential that catches up learns that its next epoch exists and nothing beyond it.
        let current_epoch = match self
            .shared
            .store
            .standing(&space, epoch, unix_time_ms())
            .await
        {
            Ok(EpochStanding::Current) => epoch,
            Ok(EpochStanding::CatchUp) => epoch.saturating_add(1),
            Ok(EpochStanding::Closed) => return stale_epoch(),
            Err(error) => return store_failure(error),
        };
        let Some(permit) = self.shared.authenticated.try_acquire(self.source) else {
            return refused(RelayRefusalCode::Busy, "relay is at its connection limit");
        };
        // Replacing the pending permit releases its slot.
        self.permit = permit;
        self.phase = Phase::Authenticated {
            space,
            epoch,
            generation: *generation,
        };
        (
            RelayResponse::Authenticated {
                epoch,
                current_epoch,
                stale: epoch < current_epoch,
                server_version: crate::config::RELEASE_VERSION.map(str::to_string),
            },
            Next::Continue,
        )
    }

    #[allow(clippy::too_many_arguments)]
    async fn claim(
        &mut self,
        space: SpaceId,
        token: &RelaySetupToken,
        epoch: u32,
        access_key: &str,
        admins: &[String],
        counter: u64,
        signer: &str,
        signature: &str,
    ) -> (RelayResponse, Next) {
        let parts = match ClaimParts::decode(access_key, admins, signer, signature) {
            Ok(parts) => parts,
            Err(error) => return bad_request(&error),
        };
        let payload = self.binding(space).admin_payload(
            counter,
            &RelayAdminCommand::Claim {
                epoch,
                access_key: &parts.access_key,
                admins: &parts.admins,
            },
        );
        if let Err(reason) = parts.verify(RELAY_ADMIN_DOMAIN, &payload) {
            return refused(RelayRefusalCode::AdminSignature, reason);
        }
        self.store_claim(ClaimRequest {
            space,
            authority: ClaimAuthority::SetupToken(token),
            epoch,
            access_key: parts.access_key,
            admins: &parts.admins,
            counter,
        })
        .await
    }

    /// Creates `space` on the authority of an admin of `claimant`. Both signatures verify before
    /// the store is read, and the store decides whether the claimant's signer is its admin.
    #[allow(clippy::too_many_arguments)]
    async fn claim_authorized(
        &mut self,
        space: SpaceId,
        claimant: &str,
        claimant_signer: &str,
        claimant_signature: &str,
        epoch: u32,
        access_key: &str,
        admins: &[String],
        counter: u64,
        signer: &str,
        signature: &str,
    ) -> (RelayResponse, Next) {
        let parsed = (|| -> Result<_, String> {
            Ok((
                ClaimParts::decode(access_key, admins, signer, signature)?,
                decode_relay_space(claimant)?,
                decode_relay_admin_key(claimant_signer)?,
                decode_relay_signature(claimant_signature)?,
            ))
        })();
        let (parts, claimant, claimant_signer, claimant_signature) = match parsed {
            Ok(parsed) => parsed,
            Err(error) => return bad_request(&error),
        };
        let payload = self
            .binding(space)
            .authorized_claim_payload(&RelayAuthorizedClaim {
                claimant: &claimant,
                epoch,
                access_key: &parts.access_key,
                admins: &parts.admins,
                counter,
            });
        if let Err(reason) = parts.verify(RELAY_CLAIM_ADMIN_DOMAIN, &payload) {
            return refused(RelayRefusalCode::AdminSignature, reason);
        }
        if !claimant_signer.verify(RELAY_CLAIM_DOMAIN, &payload, &claimant_signature) {
            return refused(
                RelayRefusalCode::AdminSignature,
                "claimant signature is invalid",
            );
        }
        self.store_claim(ClaimRequest {
            space,
            authority: ClaimAuthority::Claimant {
                space: claimant,
                signer: claimant_signer,
            },
            epoch,
            access_key: parts.access_key,
            admins: &parts.admins,
            counter,
        })
        .await
    }

    async fn store_claim(&self, claim: ClaimRequest<'_>) -> (RelayResponse, Next) {
        match self.shared.store.claim(&claim, unix_time_ms()).await {
            Ok(()) => (
                RelayResponse::Claimed { epoch: claim.epoch },
                Next::Continue,
            ),
            Err(error) => store_failure(error),
        }
    }

    async fn admin(
        &mut self,
        space: SpaceId,
        action: &RelayAdminAction,
        counter: u64,
        signer: &str,
        signature: &str,
    ) -> (RelayResponse, Next) {
        let parsed = (|| -> Result<_, String> {
            let change = match action {
                RelayAdminAction::AddKey { key } => {
                    AdminChange::AddKey(decode_relay_admin_key(key)?)
                }
                RelayAdminAction::RemoveKey { key } => {
                    AdminChange::RemoveKey(decode_relay_admin_key(key)?)
                }
                RelayAdminAction::Wipe => AdminChange::Wipe,
                RelayAdminAction::RemoveSpace => AdminChange::RemoveSpace,
                RelayAdminAction::RelayEpochRepair {
                    epoch,
                    access_key,
                    direction,
                    entry,
                    revoked_through,
                } => AdminChange::RelayEpochRepair {
                    epoch: *epoch,
                    access_key: decode_relay_access_key(access_key)?,
                    direction: *direction,
                    entry: entry
                        .as_deref()
                        .map(|entry| {
                            decode_relay_bytes(
                                "relay epoch entry",
                                entry,
                                MAX_RELAY_EPOCH_ENTRY_BYTES,
                            )
                        })
                        .transpose()?,
                    revoked_through: *revoked_through,
                },
                RelayAdminAction::EpochRead { epoch } => AdminChange::EpochRead { epoch: *epoch },
                RelayAdminAction::HoldEpochs { term } => AdminChange::HoldEpochs { term: *term },
            };
            Ok((
                change,
                decode_relay_admin_key(signer)?,
                decode_relay_signature(signature)?,
            ))
        })();
        let (change, signer, signature) = match parsed {
            Ok(parsed) => parsed,
            Err(error) => return bad_request(&error),
        };
        // An unknown space, a signer outside the admin set, and a spent counter cost no signature
        // check and no digest of the entry.
        match self
            .shared
            .store
            .check_admin(&space, &signer, counter)
            .await
        {
            Ok(()) => {}
            Err(error) if is_unknown_space(&error) => return not_an_admin(),
            Err(error) => return store_failure(error),
        }
        let command = match &change {
            AdminChange::EpochRead { epoch } => RelayAdminCommand::EpochRead { epoch: *epoch },
            AdminChange::HoldEpochs { term } => RelayAdminCommand::HoldEpochs { term: *term },
            AdminChange::AddKey(key) => RelayAdminCommand::AddKey(key),
            AdminChange::RemoveKey(key) => RelayAdminCommand::RemoveKey(key),
            AdminChange::Wipe => RelayAdminCommand::Wipe,
            AdminChange::RemoveSpace => RelayAdminCommand::RemoveSpace,
            AdminChange::RelayEpochRepair {
                epoch,
                access_key,
                direction,
                entry,
                revoked_through,
            } => RelayAdminCommand::RelayEpochRepair {
                epoch: *epoch,
                access_key,
                direction: *direction,
                entry: entry.as_deref(),
                revoked_through: *revoked_through,
            },
        };
        let payload = self.binding(space).admin_payload(counter, &command);
        if !signer.verify(RELAY_ADMIN_DOMAIN, &payload, &signature) {
            return refused(
                RelayRefusalCode::AdminSignature,
                "admin signature is invalid",
            );
        }
        let read_epoch = match change {
            AdminChange::EpochRead { epoch } => Some(epoch),
            _ => None,
        };
        let replaces_keys = matches!(
            change,
            AdminChange::RelayEpochRepair { .. } | AdminChange::RemoveSpace
        );
        let removes_space = matches!(change, AdminChange::RemoveSpace);
        let lock = self.shared.generation(&space);
        let mut generation = if replaces_keys {
            Some(lock.write().await)
        } else {
            None
        };
        let applied = self
            .shared
            .store
            .apply_admin(&space, &signer, counter, change, unix_time_ms())
            .await;
        match applied {
            Ok(()) => {
                if let Some(generation) = generation.as_mut() {
                    **generation = self.shared.fresh_generation();
                }
                drop(generation);
                if let Some(epoch) = read_epoch {
                    return match self.shared.store.epoch_state(&space, epoch).await {
                        Ok(state) => (epoch_state_response(&state), Next::Continue),
                        Err(error) if is_unknown_space(&error) => not_an_admin(),
                        Err(error) => store_failure(error),
                    };
                }
                if removes_space {
                    self.shared.release_removed(&space, lock);
                    self.shared.forget_waits(&space);
                } else {
                    self.shared.wake(&space);
                }
                (RelayResponse::AdminApplied { counter }, Next::Continue)
            }
            Err(error) if is_unknown_space(&error) => {
                drop(generation);
                self.shared.release_removed(&space, lock);
                not_an_admin()
            }
            Err(error) => store_failure(error),
        }
    }

    async fn authenticated(
        &mut self,
        space: SpaceId,
        epoch: u32,
        generation: u64,
        request: RelayRequest,
    ) -> (RelayResponse, Next) {
        // A missing entry means the space was removed after this session verified, so the
        // lookup never creates one.
        let Some(lock) = self.shared.existing_generation(&space) else {
            return refused(
                RelayRefusalCode::Authentication,
                "an admin replaced the space's epoch keys; authenticate again",
            );
        };
        // Registering moves the epoch, so it waits for every request a credential of the current
        // epoch already has running, and no request that passed the check below runs after it.
        let held = if matches!(request, RelayRequest::RegisterEpoch { .. }) {
            HeldGeneration::Write(lock.write().await)
        } else {
            HeldGeneration::Read(lock.read().await)
        };
        if held.value() != generation {
            return refused(
                RelayRefusalCode::Authentication,
                "an admin replaced the space's epoch keys; authenticate again",
            );
        }
        let standing = match self
            .shared
            .store
            .standing(&space, epoch, unix_time_ms())
            .await
        {
            Ok(standing) => standing,
            Err(error) => return store_failure(error),
        };
        match standing {
            EpochStanding::Current => {}
            EpochStanding::CatchUp => match &request {
                RelayRequest::Epochs { after } => {
                    let page = self
                        .shared
                        .store
                        .catch_up_entry(&space, epoch, *after)
                        .await;
                    return match page {
                        Ok(page) => (epochs_response(page), Next::Continue),
                        Err(error) => store_failure(error),
                    };
                }
                // The store accepts only the repeat of the registration that already happened.
                RelayRequest::RegisterEpoch { .. } => {}
                _ => return stale_epoch(),
            },
            EpochStanding::Closed => return stale_epoch(),
        }
        // A wait only reads, so it must not hold off an admin change or a registration for its
        // whole timeout.
        let _generation = (!matches!(request, RelayRequest::Wait { .. })).then_some(held);
        let store = &self.shared.store;
        let result = match request {
            RelayRequest::State => store.state(&space).await.map(|state| RelayResponse::State {
                current_epoch: state.current_epoch,
                entry_digest: state.entry_digest.map(|digest| encode_relay_bytes(&digest)),
                writers: state
                    .writers
                    .iter()
                    .map(|range| RelayWriterRange {
                        writer: range.writer.to_hex(),
                        floor: range.floor,
                        next: range.next,
                    })
                    .collect(),
                stored_bytes: state.stored_bytes,
                quota_bytes: state.quota_bytes,
                admins: state
                    .admins
                    .iter()
                    .map(|admin| encode_relay_bytes(admin.as_bytes()))
                    .collect(),
                admin_counter: state.admin_counter,
                epoch_holder: state.epoch_holder.map(holder_text).map(Box::new),
            }),
            RelayRequest::Push { records } => {
                let mut decoded = Vec::with_capacity(records.len());
                for text in &records {
                    let parsed = decode_relay_bytes("relay record", text, MAX_RELAY_RECORD_BYTES)
                        .and_then(|bytes| {
                            RelayRecord::decode(&bytes)
                                .map(|record| (*record.header(), bytes))
                                .map_err(|error| format!("relay record: {error}"))
                        });
                    match parsed {
                        Ok((header, bytes)) if header.space == space && header.epoch == epoch => {
                            decoded.push((header, bytes));
                        }
                        Ok(_) => {
                            return refused(
                                RelayRefusalCode::BadRecord,
                                "record names another space or epoch",
                            );
                        }
                        Err(error) => return refused(RelayRefusalCode::BadRecord, &error),
                    }
                }
                let result = store.push(&space, epoch, &decoded, unix_time_ms()).await;
                if result.is_ok() {
                    self.shared.wake(&space);
                }
                result.map(|outcomes| RelayResponse::Pushed { outcomes })
            }
            RelayRequest::Pull { have } => match parse_vector(&have) {
                Ok(have) => store.pull(&space, epoch, &have).await.map(records_response),
                Err(error) => return bad_request(&error),
            },
            RelayRequest::Wait {
                have,
                authorization_after,
                proposals_after,
            } => match parse_vector(&have) {
                Ok(have) => {
                    let lanes = LaneCursors {
                        authorization_after,
                        proposals_after,
                    };
                    self.wait(space, epoch, generation, &have, lanes).await
                }
                Err(error) => return bad_request(&error),
            },
            RelayRequest::ProposalDeposit { proof, records } => {
                return self
                    .proposal_deposit(space, epoch, proof.as_ref(), &records)
                    .await;
            }
            RelayRequest::ProposalPull {
                proof,
                after,
                handled,
            } => {
                return self
                    .proposal_pull(space, epoch, &proof, after, &handled)
                    .await;
            }
            RelayRequest::HeadPut { proof, record } => {
                return self.head_put(space, epoch, &proof, &record).await;
            }
            RelayRequest::HeadGet { id } => return self.head_get(space, epoch, &id).await,
            RelayRequest::AuthorizationPush {
                signer,
                signature,
                records,
            } => {
                return self
                    .authorization_push(space, epoch, &signer, &signature, &records)
                    .await;
            }
            RelayRequest::AuthorizationPull { after } => {
                return self.authorization_pull(space, epoch, after).await;
            }
            RelayRequest::Epochs { after } => {
                store.epochs(&space, after).await.map(epochs_response)
            }
            RelayRequest::RegisterEpoch {
                epoch: new_epoch,
                access_key,
                entry,
                signature,
            } => {
                let parsed = (|| -> Result<_, String> {
                    Ok((
                        decode_relay_access_key(&access_key)?,
                        decode_relay_bytes(
                            "relay epoch entry",
                            &entry,
                            MAX_RELAY_EPOCH_ENTRY_BYTES,
                        )?,
                        decode_relay_signature(&signature)?,
                    ))
                })();
                let (access_key, entry, signature) = match parsed {
                    Ok(parsed) => parsed,
                    Err(error) => return bad_request(&error),
                };
                let payload = self.binding(space).epoch_payload(new_epoch);
                if !access_key.verify(RELAY_EPOCH_DOMAIN, &payload, &signature) {
                    return refused(
                        RelayRefusalCode::Authentication,
                        "epoch signature does not prove the next key",
                    );
                }
                let result = store
                    .register_epoch(
                        &space,
                        epoch,
                        new_epoch,
                        &access_key,
                        &entry,
                        unix_time_ms(),
                    )
                    .await;
                if result.is_ok() && standing == EpochStanding::Current {
                    self.shared.wake(&space);
                }
                result.map(|()| RelayResponse::EpochRegistered { epoch: new_epoch })
            }
            RelayRequest::AssetQuery { assets } => {
                let parsed = assets
                    .iter()
                    .map(|asset| decode_relay_asset(asset))
                    .collect::<Result<Vec<_>, _>>();
                match parsed {
                    Ok(assets) => {
                        store
                            .complete_assets(&space, epoch, &assets)
                            .await
                            .map(|assets| RelayResponse::AssetPresence {
                                assets: assets.iter().map(encode_relay_asset).collect(),
                            })
                    }
                    Err(error) => return bad_request(&error),
                }
            }
            RelayRequest::AssetPut { chunk } => {
                let parsed =
                    decode_relay_bytes("relay asset chunk", &chunk, MAX_RELAY_ASSET_CHUNK_BYTES)
                        .and_then(|bytes| {
                            RelayAssetChunk::decode(&bytes)
                                .map(|chunk| (*chunk.header(), bytes))
                                .map_err(|error| format!("relay asset chunk: {error}"))
                        });
                match parsed {
                    Ok((header, bytes)) => store
                        .put_asset_chunk(&space, epoch, &header, &bytes, unix_time_ms())
                        .await
                        .map(|outcome| RelayResponse::AssetStored { outcome }),
                    Err(error) => return refused(RelayRefusalCode::BadRecord, &error),
                }
            }
            RelayRequest::AssetGet { asset, index } => match decode_relay_asset(&asset) {
                Ok(asset) => store
                    .asset_chunk(&space, epoch, &asset, index, unix_time_ms())
                    .await
                    .map(|chunk| RelayResponse::AssetChunk {
                        chunk: encode_relay_bytes(&chunk),
                    }),
                Err(error) => return bad_request(&error),
            },
            RelayRequest::Hello { .. }
            | RelayRequest::Auth { .. }
            | RelayRequest::Claim { .. }
            | RelayRequest::ClaimAuthorized { .. } => {
                return bad_request("the connection is already authenticated");
            }
            RelayRequest::Admin { .. } => return bad_request("admin is handled before"),
            RelayRequest::MailboxHello { .. }
            | RelayRequest::MailboxCreate { .. }
            | RelayRequest::MailboxCreateAuthorized { .. }
            | RelayRequest::MailboxDeposit { .. }
            | RelayRequest::MailboxAuth { .. }
            | RelayRequest::MailboxPoll { .. }
            | RelayRequest::MailboxAck { .. }
            | RelayRequest::MailboxRemove => {
                return bad_request("mailbox requests need their own connection");
            }
            RelayRequest::CheckpointOffer {
                locator,
                secret_digest,
                size,
                digest,
            } => {
                return self
                    .checkpoint_offer(space, epoch, &locator, &secret_digest, size, &digest)
                    .await;
            }
            RelayRequest::CheckpointPut {
                locator,
                offset,
                data,
            } => return self.checkpoint_put(space, &locator, offset, &data).await,
            RelayRequest::CheckpointHello { .. } | RelayRequest::CheckpointGet { .. } => {
                return bad_request("checkpoint reads need their own connection");
            }
        };
        match result {
            Ok(response) => (response, Next::Continue),
            Err(error) => store_failure(error),
        }
    }

    /// Answers whether records the device lacks are ready. The request's frame memory is
    /// released while it sleeps, so idle waits never hold the budget; after a wake the check
    /// runs only if memory is free now, and otherwise the device is told to pull. A wait whose
    /// credential went stale ends the same way without reading anything: the pull finds out.
    async fn wait(
        &mut self,
        space: SpaceId,
        epoch: u32,
        generation: u64,
        have: &HashMap<WriterId, u64>,
        lanes: LaneCursors,
    ) -> Result<RelayResponse, StoreError> {
        let notify = self.shared.notifier(&space);
        let notified = notify.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if self.has_new(&space, epoch, generation, have, lanes).await? {
            return Ok(RelayResponse::Waited { ready: true });
        }
        self.reservation = None;
        if tokio::time::timeout(RELAY_WAIT_TIMEOUT, notified)
            .await
            .is_err()
        {
            return Ok(RelayResponse::Waited { ready: false });
        }
        self.reservation = self.shared.frame_memory.try_reserve(request_reservation(0));
        if self.reservation.is_none() {
            return Ok(RelayResponse::Waited { ready: true });
        }
        let ready = self.has_new(&space, epoch, generation, have, lanes).await?;
        Ok(RelayResponse::Waited { ready })
    }

    /// Whether the relay holds records after `have`, or a lane record after `lanes`. Also true,
    /// without a look at either, for a session whose keys were replaced or whose epoch is no
    /// longer current.
    async fn has_new(
        &self,
        space: &SpaceId,
        epoch: u32,
        generation: u64,
        have: &HashMap<WriterId, u64>,
        lanes: LaneCursors,
    ) -> Result<bool, StoreError> {
        let Some(lock) = self.shared.existing_generation(space) else {
            return Ok(true);
        };
        let held = lock.read().await;
        let store = &self.shared.store;
        if *held != generation
            || store.standing(space, epoch, unix_time_ms()).await? != EpochStanding::Current
        {
            return Ok(true);
        }
        if let Some(after) = lanes.proposals_after
            && store.has_proposal_after(space, after).await?
        {
            return Ok(true);
        }
        let authorization_after = lanes.authorization_after;
        Ok(store
            .has_authorization_after(space, epoch, authorization_after)
            .await?
            || !store.pull(space, epoch, have).await?.records.is_empty())
    }
}

/// Lane positions a waiting device read up to.
#[derive(Clone, Copy)]
struct LaneCursors {
    authorization_after: u64,
    /// Absent for a device that does not read proposals.
    proposals_after: Option<u64>,
}

fn epochs_response(page: EpochPage) -> RelayResponse {
    RelayResponse::Epochs {
        current_epoch: page.current_epoch,
        entries: page
            .entries
            .iter()
            .map(|(epoch, entry)| RelayEpochEntry {
                epoch: *epoch,
                entry: encode_relay_bytes(entry),
            })
            .collect(),
        more: page.more,
    }
}

fn records_response(page: crate::store::PullPage) -> RelayResponse {
    RelayResponse::Records {
        records: page
            .records
            .iter()
            .map(|record| encode_relay_bytes(record))
            .collect(),
        behind_floor: page
            .behind_floor
            .iter()
            .map(|(writer, floor)| SyncSeq {
                writer: writer.to_hex(),
                seq: *floor,
            })
            .collect(),
        more: page.more,
    }
}
