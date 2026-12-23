//! Two replicas, a coordinator and an enrolled computer, over an in-memory dialer: the pass
//! converges every space, leaves an idle space alone, stops a space that closed or removed the
//! device, keeps a failing or unreadable space from the others and from the personal schedule,
//! never offers a space that does not show the coordinator, starts key epochs of every shared
//! space, and moves the files each space reaches in both directions.

mod budgets;
mod enrollment;
mod follow_anchor;
mod identity;
mod idle;
mod name_relay;
mod own_devices;
mod two_people;

use super::{shared_anchors, unknown_proposal_space};
use crate::assets::{AssetStore, ContentAddressedStore};
use crate::authority::{self, read_admin_key};
use crate::recovery::RecoveryRestorers;
use crate::relay::{RelayTarget, claim_space};
#[cfg(desktop)]
use crate::service::ProposalOrigin;
use crate::service::host::SyncHost;
use crate::service::status::{SyncState, SyncStatusView};
use crate::service::transport::{DialFuture, SyncDialer};
use crate::service::{Next, ServiceState, SyncRuntime, acquire, ensure_device_key, sync_hub};
use crate::writer::{MemoryKeyStore, SyncKeyStore};
use ganbaru_collaboration::ChildSpaces;
use ganbaru_contacts::{PersonKeyPair, PersonPublicKey};
use ganbaru_db::DatabasePoolRegistry;
use ganbaru_server::identity::RelayIdentity;
use ganbaru_server::server::{ConnectionLimits, RelayServer, unix_time_ms};
use ganbaru_server::store::{RelayStore, RetentionPolicy};
use ganbaru_sync::RelayKeys;
use ganbaru_sync::assets::AssetRef;
use ganbaru_sync::domains::projects::{icon_path, parse_icon_path};
use ganbaru_sync::{Engine, SpaceContext};
use ganbaru_sync_contracts::{AdminKeyPair, Companion, Entry, Server, ServerMode, SpaceKey};
use ganbaru_sync_contracts::{
    OrderKey, SignedCharter, SpaceId, SpaceKind, SpaceMembership, device_id_for_fingerprint,
    sign_charter,
};
#[cfg(desktop)]
use ganbaru_sync_contracts::{ProposalRejection, SignedProposal};
use ganbaru_sync_network::dial::LoopbackPolicy;
use ganbaru_sync_network::pairing::{Enrollment, PairingManager, encode_certificate};
use ganbaru_sync_network::protocol::relay::{RELAY_SETUP_TOKEN_LIFETIME, RelaySetupToken};
use ganbaru_sync_network::protocol::{self, ControlMessage, DeviceKind};
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use tokio::net::TcpListener;

const VAULT_ID: &str = "vault-space-pass";
const COORDINATOR: &str = "device-desk";
const MEMBER: &str = "device-laptop";
const TIMESTAMP: &str = "2027-01-01T00:00:00.000Z";
/// Passes two devices may take to settle before a test gives up.
const SETTLE_ROUNDS: usize = 12;

static NO_RESTORERS: LazyLock<RecoveryRestorers> = LazyLock::new(RecoveryRestorers::new);

/// The stack of a test thread. The dialer runs a pass of the coordinator inside the poll of a
/// pass of the member, which is deeper than either device goes on its own.
const TEST_STACK_BYTES: usize = 32 * 1024 * 1024;

fn block_on<F, T>(test: T)
where
    F: std::future::Future<Output = ()>,
    T: FnOnce() -> F + Send + 'static,
{
    std::thread::Builder::new()
        .stack_size(TEST_STACK_BYTES)
        .spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("test runtime")
                .block_on(test());
        })
        .expect("spawn test thread")
        .join()
        .expect("the test passes");
}

/// Seed of the person every device of a test belongs to unless it names another.
const PERSON_SEED: [u8; 32] = [7; 32];

fn person() -> PersonKeyPair {
    PersonKeyPair::from_seed(&PERSON_SEED).expect("test person seed")
}

/// What a dial named: the space handshake, or a request for one space.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Dialed {
    Handshake(Vec<String>),
    Space(String),
}

/// A dialer that reaches nobody.
struct NoDialer;

impl SyncDialer for NoDialer {
    fn coordinator<'a>(
        &'a self,
        _manager: &'a PairingManager,
        _message: ControlMessage,
    ) -> DialFuture<'a> {
        Box::pin(async { Err("no coordinator".to_string()) })
    }

    fn member<'a>(
        &'a self,
        _manager: &'a PairingManager,
        _endpoints: &'a [String],
        _fingerprint: &'a str,
        _message: ControlMessage,
    ) -> DialFuture<'a> {
        Box::pin(async { Err("no member listener".to_string()) })
    }
}

/// The coordinator as the dialer of the enrolled device reaches it: each request goes to the
/// coordinator's hub, and the coordinator runs a pass whenever the hub asks for one.
struct HubDialer {
    device: Device,
    dialed: Arc<Mutex<Vec<Dialed>>>,
    /// A space whose requests fail before they reach the hub.
    unreachable: Arc<Mutex<Option<String>>>,
    /// Every request fails, as if the coordinator were switched off.
    offline: Arc<AtomicBool>,
}

impl SyncDialer for HubDialer {
    fn coordinator<'a>(
        &'a self,
        _manager: &'a PairingManager,
        message: ControlMessage,
    ) -> DialFuture<'a> {
        Box::pin(async move {
            if self.offline.load(Ordering::Relaxed) {
                return Err("the coordinator is switched off".to_string());
            }
            let dialed = match &message {
                ControlMessage::SyncSpaces { spaces, .. } => Some(Dialed::Handshake(
                    spaces.iter().map(|head| head.space_id.clone()).collect(),
                )),
                other => other
                    .sync_peer()
                    .map(|(space, _)| Dialed::Space(space.to_string())),
            };
            let unreachable = self.unreachable.lock().expect("unreachable space").clone();
            if let (Some(Dialed::Space(space)), Some(unreachable)) = (&dialed, &unreachable)
                && space == unreachable
            {
                return Err("the space is unreachable".to_string());
            }
            if let Some(dialed) = dialed {
                self.dialed.lock().expect("dial log").push(dialed);
            }
            let hub = sync_hub(&self.device.host, &self.device.runtime).with_contact(Arc::new(
                |_: &str| {
                    Ok(crate::hub::HubContact {
                        members: Vec::new(),
                    })
                },
            ));
            let response = hub.respond_paired(&self.device.host.0.vault_id, message);
            tokio::pin!(response);
            loop {
                tokio::select! {
                    answer = &mut response => return Ok(answer),
                    () = self.device.runtime.now.notified() => self.device.pass().await,
                }
            }
        })
    }

    fn member<'a>(
        &'a self,
        _manager: &'a PairingManager,
        _endpoints: &'a [String],
        _fingerprint: &'a str,
        _message: ControlMessage,
    ) -> DialFuture<'a> {
        Box::pin(async { Err("no member listener".to_string()) })
    }
}

struct HostParts {
    root: PathBuf,
    device_id: String,
    pairing: PairingManager,
    pools: DatabasePoolRegistry,
    keys: Arc<MemoryKeyStore>,
    dialer: Arc<dyn SyncDialer>,
    /// Whether the host opens the person key, as a desktop does and a server never does.
    holds_person_key: bool,
    /// Seed of the person key the vault's identity names.
    person_seed: [u8; 32],
    /// The vault the device replicates.
    vault_id: String,
    /// The tables the service told the host to refresh.
    applied: std::sync::Mutex<BTreeSet<String>>,
    /// The endpoints the device's member listener answers at, none unless a test sets them.
    listening: std::sync::Mutex<Vec<String>>,
}

impl HostParts {
    /// The tables reported since the last call.
    fn take_applied(&self) -> BTreeSet<String> {
        std::mem::take(&mut self.applied.lock().expect("applied tables lock"))
    }

    fn person(&self) -> PersonKeyPair {
        PersonKeyPair::from_seed(&self.person_seed).expect("test person seed")
    }
}

impl Drop for HostParts {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[derive(Clone)]
struct TestHost(Arc<HostParts>);

impl TestHost {
    fn vault(&self) -> PathBuf {
        self.0.root.join("vault")
    }
}

impl SyncHost for TestHost {
    type WritablePath = PathBuf;

    fn config_dir(&self) -> Result<PathBuf, String> {
        Ok(self.0.root.join("config"))
    }

    fn pairing(&self) -> PairingManager {
        self.0.pairing.clone()
    }

    fn key_store(&self) -> Result<Arc<dyn SyncKeyStore>, String> {
        Ok(Arc::new(self.0.keys.for_device(self.device_id()?)))
    }

    /// The vault engine with the Notes hooks the app registers, so a replicated page arrives
    /// with the derived columns its edits need.
    fn engine(&self) -> Result<Engine, String> {
        Engine::with(
            &ganbaru_sync::manifest::vault::VAULT_MANIFEST,
            ganbaru_sync::domains::vault_adapters(),
            ganbaru_notes::sync_apply::with_hooks(ganbaru_sync::domains::vault_hooks()),
        )
        .map_err(|error| format!("build the test vault engine: {error}"))
    }

    fn dialer(&self) -> Arc<dyn SyncDialer> {
        self.0.dialer.clone()
    }

    async fn serve_members(&self) -> Vec<String> {
        self.0.listening.lock().expect("listening lock").clone()
    }

    fn asset_store(&self, _vault_id: &str) -> Result<Arc<dyn AssetStore>, String> {
        Ok(Arc::new(ContentAddressedStore::new(self.vault())))
    }

    fn restorers(&self) -> &'static RecoveryRestorers {
        &NO_RESTORERS
    }

    async fn person_key(
        &self,
        public_key: &PersonPublicKey,
    ) -> Result<Option<PersonKeyPair>, String> {
        let person = self.0.person();
        Ok((self.0.holds_person_key && person.public_key() == *public_key).then_some(person))
    }

    async fn create_identity(&self, _pool: &SqlitePool) -> Result<bool, String> {
        Ok(false)
    }

    async fn repair_notes(&self, _pool: &SqlitePool) -> Result<Vec<String>, String> {
        Ok(Vec::new())
    }

    fn request_person_key(&self) {}

    fn emit_status(&self, _view: &SyncStatusView) {}

    fn emit_applied(&self, tables: Vec<String>) {
        self.0
            .applied
            .lock()
            .expect("applied tables lock")
            .extend(tables);
    }

    fn device_id(&self) -> Result<String, String> {
        Ok(self.0.device_id.clone())
    }

    fn active_vault_id(&self) -> Result<String, String> {
        Ok(self.0.vault_id.clone())
    }

    fn active_vault_path(&self) -> Result<PathBuf, String> {
        Ok(self.vault())
    }

    fn active_database_path(&self) -> Result<PathBuf, String> {
        Ok(self.vault().join("ganbaru.sqlite"))
    }

    async fn connect_for_sync(&self) -> Result<SqlitePool, String> {
        self.0
            .pools
            .connect_path(self.active_database_path()?)
            .await
    }

    fn replicated_asset_path(&self) -> Result<PathBuf, String> {
        Ok(self.vault())
    }
}

/// One device: its host, the runtime its hub and pass share, and the state of its service run.
#[derive(Clone)]
struct Device {
    host: TestHost,
    runtime: SyncRuntime,
    state: Arc<tokio::sync::Mutex<ServiceState>>,
    gate: Arc<tokio::sync::Mutex<()>>,
    pool: SqlitePool,
    /// Signaled after each commit on the vault, as the app's commit hook wakes the service.
    commits: Arc<tokio::sync::Notify>,
}

impl Device {
    /// A device with a migrated vault that holds the test person identity. `name` only labels
    /// its directory.
    async fn new(name: &str, dialer: Arc<dyn SyncDialer>) -> Self {
        Self::with_person_key(name, dialer, true).await
    }

    /// A device with a migrated vault that holds the test person identity, and opens the
    /// person key when `holds_person_key`.
    async fn with_person_key(
        name: &str,
        dialer: Arc<dyn SyncDialer>,
        holds_person_key: bool,
    ) -> Self {
        Self::of_person(name, dialer, holds_person_key, PERSON_SEED, VAULT_ID).await
    }

    /// The id the device's TLS certificate derives.
    fn id(&self) -> &str {
        &self.host.0.device_id
    }

    /// A device of the person `person_seed` derives, with a migrated vault `vault_id` that
    /// holds that person's identity, opening the person key when `holds_person_key`.
    async fn of_person(
        name: &str,
        dialer: Arc<dyn SyncDialer>,
        holds_person_key: bool,
        person_seed: [u8; 32],
        vault_id: &str,
    ) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "ganbaru-space-pass-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("vault")).expect("create vault directory");
        std::fs::create_dir_all(root.join("config")).expect("create config directory");
        let pairing = PairingManager::default();
        let device_id = pairing
            .initialize(root.join("config"))
            .expect("initialize pairing");
        let commits = Arc::new(tokio::sync::Notify::new());
        let pools = DatabasePoolRegistry::default();
        pools.set_connection_hook(Some(crate::access::vault_connection_hook(commits.clone())));
        let host = TestHost(Arc::new(HostParts {
            root,
            device_id,
            pairing,
            pools,
            keys: Arc::default(),
            dialer,
            holds_person_key,
            person_seed,
            vault_id: vault_id.to_string(),
            applied: std::sync::Mutex::default(),
            listening: std::sync::Mutex::default(),
        }));
        let database = host.active_database_path().expect("database path");
        ganbaru_db::test_support::write_migrated_database(&database)
            .await
            .expect("write migrated database");
        let pool = host.connect_for_sync().await.expect("open vault");
        sqlx::query(
            "INSERT INTO contacts_local_identity (singleton, public_key, created_at)
             VALUES (1, ?, '2026-01-01T00:00:00Z')",
        )
        .bind(host.0.person().public_key().to_text())
        .execute(&pool)
        .await
        .expect("insert person identity");
        let runtime = SyncRuntime::default();
        Self {
            state: Arc::new(tokio::sync::Mutex::new(ServiceState::for_runtime(&runtime))),
            host,
            runtime,
            gate: Arc::default(),
            pool,
            commits,
        }
    }

    async fn pass(&self) {
        self.pass_next().await;
    }

    /// Runs one pass unless one already runs here, as when the pass of the device this one
    /// dialed dials back. A service runs one pass at a time, and its listener answers each
    /// connection on a task of its own that waits on the pass only for a proposal, and then
    /// at most `DELEGATED_PASS_TIMEOUT`.
    async fn pass_unless_running(&self) {
        if let Ok(mut state) = self.state.try_lock() {
            state.pass(&self.host, &self.runtime, &self.gate).await;
        }
    }

    /// Runs one pass and returns what the service waits for after it.
    async fn pass_next(&self) -> Next {
        let mut state = self.state.lock().await;
        state.pass(&self.host, &self.runtime, &self.gate).await
    }

    fn status(&self) -> SyncStatusView {
        self.runtime.status().expect("sync status")
    }

    async fn count(&self, table: &'static str, id: &str) -> i64 {
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT COUNT(*) FROM {table} WHERE id = ?"
        )))
        .bind(id)
        .fetch_one(&self.pool)
        .await
        .expect("count rows")
    }

    /// A project with one section and one status.
    async fn add_project(&self, id: &str, position: u32) {
        let order_key = OrderKey::rank(position).expect("order key").into_string();
        sqlx::query(
            "INSERT INTO projects (id, name, created_at, updated_at)
             VALUES (?1, ?1, ?2, ?2);
             INSERT INTO collaboration_placements (id, order_key, created_at, updated_at)
             VALUES (?1, ?3, ?2, ?2)",
        )
        .bind(id)
        .bind(TIMESTAMP)
        .bind(&order_key)
        .execute(&self.pool)
        .await
        .expect("insert project");
        sqlx::query(
            "INSERT INTO project_sections (id, project_id, name, created_at, updated_at, order_key)
             VALUES (?, ?, 'Section', ?, ?, ?)",
        )
        .bind(format!("{id}-section"))
        .bind(id)
        .bind(TIMESTAMP)
        .bind(TIMESTAMP)
        .bind(&order_key)
        .execute(&self.pool)
        .await
        .expect("insert section");
        sqlx::query(
            "INSERT INTO project_statuses
                (id, project_id, name, category, terminal, created_at, updated_at, order_key)
             VALUES (?, ?, 'Open', 'not_started', 0, ?, ?, ?)",
        )
        .bind(format!("{id}-status"))
        .bind(id)
        .bind(TIMESTAMP)
        .bind(TIMESTAMP)
        .bind(&order_key)
        .execute(&self.pool)
        .await
        .expect("insert status");
    }

    async fn add_task(&self, project: &str, id: &str, position: u32) {
        let order_key = OrderKey::rank(position).expect("order key").into_string();
        sqlx::query(
            "INSERT INTO project_tasks
                (id, project_id, section_id, status_id, title, section_order_key,
                 status_order_key, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(id)
        .bind(project)
        .bind(format!("{project}-section"))
        .bind(format!("{project}-status"))
        .bind(id)
        .bind(&order_key)
        .bind(&order_key)
        .bind(TIMESTAMP)
        .bind(TIMESTAMP)
        .execute(&self.pool)
        .await
        .expect("insert task");
    }
}

/// What a device enrolled with the coordinator dials through, so a test can watch or cut it.
struct Link {
    dialed: Arc<Mutex<Vec<Dialed>>>,
    unreachable: Arc<Mutex<Option<String>>>,
    offline: Arc<AtomicBool>,
}

impl Link {
    fn new() -> Self {
        Self {
            dialed: Arc::default(),
            unreachable: Arc::default(),
            offline: Arc::default(),
        }
    }

    fn dialer(&self, coordinator: &Device) -> Arc<dyn SyncDialer> {
        Arc::new(HubDialer {
            device: coordinator.clone(),
            dialed: self.dialed.clone(),
            unreachable: self.unreachable.clone(),
            offline: self.offline.clone(),
        })
    }
}

/// Pairs `device` with `coordinator` as a computer named `label`, the way the enrollment flow
/// does: the coordinator enrolls it in the personal space and the device pins the coordinator.
async fn link_to(coordinator: &Device, device: &Device, label: &str) {
    let now = i64::try_from(crate::now_ms().expect("clock")).expect("clock range");
    let invitation = coordinator
        .host
        .pairing()
        .create_invitation(
            "127.0.0.1:9".parse().expect("endpoint"),
            coordinator.host.0.vault_id.clone(),
            protocol::test_compatibility(),
            now,
        )
        .expect("create invitation");
    let certificate = device.host.pairing().certificate().expect("certificate");
    let device_key = ensure_device_key(&device.host, &coordinator.host.0.vault_id)
        .await
        .expect("device key");
    // A desktop sends the public half of its personal admin key, so an admin can promote it.
    let admin_key = authority::ensure_admin_key(
        device.host.key_store().expect("key store").as_ref(),
        &coordinator.host.0.vault_id,
        &SpaceId::personal(&coordinator.host.0.vault_id),
    )
    .expect("admin key");
    coordinator
        .host
        .pairing()
        .enroll_peer(
            Enrollment {
                invitation_id: &invitation.invitation_id,
                secret: &invitation.secret,
                vault_id: &coordinator.host.0.vault_id,
                device_id: &device.host.0.device_id,
                device_label: label,
                device_kind: DeviceKind::Computer,
                certificate_b64: &encode_certificate(&certificate),
                sync_device_key: &protocol::encode_sync_device_key(&device_key),
                sync_admin_key: Some(&protocol::encode_sync_admin_key(&admin_key.public_key())),
            },
            now,
        )
        .expect("enroll device");
    coordinator.pass().await;
    let charter = coordinator
        .runtime
        .pairing_charter()
        .expect("pairing charter")
        .expect("the coordinator founded the personal space");
    device
        .host
        .pairing()
        .record_enrolled(
            &invitation,
            coordinator
                .host
                .pairing()
                .certificate()
                .expect("coordinator certificate")
                .as_ref(),
            None,
            Some(charter),
        )
        .expect("pin coordinator");
}

/// A coordinator and a computer enrolled with it, with what the computer dialed.
struct Pair {
    coordinator: Device,
    member: Device,
    dialed: Arc<Mutex<Vec<Dialed>>>,
    unreachable: Arc<Mutex<Option<String>>>,
    offline: Arc<AtomicBool>,
}

impl Pair {
    /// Links the two devices and runs passes until the member holds the personal space.
    async fn enrolled() -> Self {
        Self::enrolled_with(true).await
    }

    /// Links the two devices, the member opening the person key when `member_holds_person_key`,
    /// and runs passes until the member holds the personal space.
    async fn enrolled_with(member_holds_person_key: bool) -> Self {
        let coordinator = Device::new(COORDINATOR, Arc::new(NoDialer)).await;
        let link = Link::new();
        let member =
            Device::with_person_key(MEMBER, link.dialer(&coordinator), member_holds_person_key)
                .await;
        link_to(&coordinator, &member, "Laptop").await;
        let pair = Self {
            coordinator,
            member,
            dialed: link.dialed,
            unreachable: link.unreachable,
            offline: link.offline,
        };
        pair.settle().await;
        pair
    }

    /// Runs passes on both devices until neither reports a problem and both are idle, which
    /// two rounds in a row without a shared space exchange show.
    async fn settle(&self) {
        let mut quiet = 0;
        for _ in 0..SETTLE_ROUNDS {
            self.dialed.lock().expect("dial log").clear();
            self.coordinator.pass().await;
            self.member.pass().await;
            let personal = SpaceId::personal(VAULT_ID).to_hex();
            let shared = self
                .dialed()
                .iter()
                .any(|dialed| matches!(dialed, Dialed::Space(space) if *space != personal));
            quiet = if shared { 0 } else { quiet + 1 };
            if quiet == 2 {
                return;
            }
        }
        panic!(
            "the devices did not settle: coordinator {:?}, member {:?}, spaces {:?}",
            self.coordinator.status().state(),
            self.member.status().state(),
            self.member.runtime.space_statuses(),
        );
    }

    fn dialed(&self) -> Vec<Dialed> {
        self.dialed.lock().expect("dial log").clone()
    }

    /// Founds a shared space rooted at `project` on the coordinator, and runs passes until the
    /// personal enrollment rows deliver its charter to the member, which the founding enrolled.
    async fn share(&self, project: &str) -> SignedCharter {
        let answer = self
            .coordinator
            .runtime
            .request_shared_space(project_root(project))
            .expect("request shared space");
        self.coordinator.pass().await;
        let charter = answer
            .await
            .expect("founding answered")
            .expect("found shared space");
        for _ in 0..SETTLE_ROUNDS {
            self.coordinator.pass().await;
            self.member.pass().await;
            if holds_space(&self.member, charter.charter.space).await {
                return charter;
            }
        }
        panic!("the member never received the charter of {project}");
    }
}

/// The epoch keys of the personal space or of `space` that `device` opens.
async fn relay_keys_of(device: &Device, space: SpaceId) -> RelayKeys {
    let state = device.state.lock().await;
    let writer = if space == SpaceId::personal(&device.host.0.vault_id) {
        state.writer.as_ref()
    } else {
        state
            .spaces
            .states
            .get(&space)
            .and_then(|space| space.writer.as_ref())
    };
    let holder = writer
        .and_then(|writer| writer.space_keys())
        .expect("space keys");
    let ctx = SpaceContext {
        space,
        person_key: device.host.0.person().public_key(),
    };
    let mut conn = acquire(&device.pool).await.expect("connection");
    let stored = Engine::vault()
        .space_keys(&mut conn, &ctx)
        .await
        .expect("stored space keys");
    RelayKeys::open(space, &stored, holder.as_ref())
}

/// The server a shared space names while `relay` is its sharer's relay.
fn relay_server(relay: &TestRelay) -> Server {
    Server {
        mode: ServerMode::Relay,
        endpoints: relay.target.endpoints.clone(),
        certificate_fingerprint: relay.target.certificate_fingerprint,
        companion: None,
    }
}

/// Claims `space` on `relay` with a fresh setup token, under `key` and `admin`.
async fn claim_with_token(relay: &TestRelay, space: SpaceId, key: &SpaceKey, admin: &AdminKeyPair) {
    let token = RelaySetupToken::generate().expect("setup token");
    let lifetime = i64::try_from(RELAY_SETUP_TOKEN_LIFETIME.as_millis()).expect("lifetime");
    relay
        .store
        .add_setup_token(&token, unix_time_ms() + lifetime)
        .await
        .expect("issue setup token");
    claim_space(
        &relay.target,
        space,
        LoopbackPolicy::Allow,
        &token,
        key,
        admin,
        &[admin.public_key()],
    )
    .await
    .expect("claim the space");
}

/// Puts `device`, which anchors its personal space, on `relay` as adding one in Settings does:
/// claims the personal space with a setup token and names the relay in the personal log. A relay
/// beside a full copy is put there as turning it on does: it learns the admin of the vault, and
/// the personal log names it as the companion. The pass then names it on the shared spaces the
/// device anchors.
async fn name_relay_on(device: &Device, relay: &TestRelay) {
    if relay.full_copy.is_some() {
        relay.answer_vault_of(device).await;
    } else {
        let (space, admin) = personal_admin(device);
        let keys = relay_keys_of(device, space).await;
        let newest = keys.newest_epoch().expect("a personal key epoch");
        claim_with_token(relay, space, keys.key(newest).expect("newest key"), &admin).await;
    }
    let server = relay
        .full_copy
        .clone()
        .unwrap_or_else(|| relay_server(relay));
    set_server(device, Some(server)).await;
}

/// The personal space of the vault on `device` and the admin key the device holds in it.
fn personal_admin(device: &Device) -> (SpaceId, AdminKeyPair) {
    let vault_id = &device.host.0.vault_id;
    let space = SpaceId::personal(vault_id);
    let store = device.host.key_store().expect("key store");
    let admin = read_admin_key(store.as_ref(), vault_id, &space)
        .expect("read admin key")
        .expect("admin key");
    (space, admin)
}

/// Puts `server` in the personal log of `device`, which anchors it, and runs one more pass.
async fn set_server(device: &Device, server: Option<Server>) {
    let mut named = device
        .runtime
        .request_authority(crate::service::AuthorityAction::SetServer(server))
        .expect("request the server configuration");
    for _ in 0..SETTLE_ROUNDS {
        device.pass().await;
        if let Ok(answer) = named.try_recv() {
            answer.expect("set the server");
            device.pass().await;
            return;
        }
    }
    panic!("the personal space never took the server configuration");
}

/// The spaces each space handshake in `dialed` named.
fn offers(dialed: &[Dialed]) -> Vec<&Vec<String>> {
    dialed
        .iter()
        .filter_map(|dialed| match dialed {
            Dialed::Handshake(spaces) => Some(spaces),
            Dialed::Space(_) => None,
        })
        .collect()
}

/// A pair with the projects `one` and `two`, each rooted in its own shared space, settled.
async fn pair_with_three_spaces() -> (Pair, SignedCharter, SignedCharter) {
    let pair = Pair::enrolled().await;
    pair.coordinator.add_project("one", 0).await;
    pair.coordinator.add_project("two", 1).await;
    pair.coordinator.add_project("three", 2).await;
    pair.settle().await;
    let one = pair.share("one").await;
    let two = pair.share("two").await;
    pair.settle().await;
    (pair, one, two)
}

#[test]
fn two_replicas_with_three_spaces_converge() {
    block_on(|| async {
        let (pair, one, two) = pair_with_three_spaces().await;
        assert_ne!(one.charter.space, two.charter.space);
        pair.coordinator.add_task("one", "one-task", 0).await;
        pair.coordinator.add_task("two", "two-task", 0).await;
        pair.coordinator.add_task("three", "three-task", 0).await;
        pair.settle().await;
        for (table, id) in [
            ("projects", "one"),
            ("projects", "two"),
            ("projects", "three"),
            ("project_tasks", "one-task"),
            ("project_tasks", "two-task"),
            ("project_tasks", "three-task"),
        ] {
            assert_eq!(pair.member.count(table, id).await, 1, "{table} {id}");
        }
        pair.member.add_task("one", "one-reply", 1).await;
        pair.member.add_task("two", "two-reply", 1).await;
        pair.settle().await;
        assert_eq!(
            pair.coordinator.count("project_tasks", "one-reply").await,
            1
        );
        assert_eq!(
            pair.coordinator.count("project_tasks", "two-reply").await,
            1
        );

        let statuses = pair.member.runtime.space_statuses();
        let spaces: Vec<SpaceId> = statuses.iter().map(|status| status.space).collect();
        let mut expected = vec![one.charter.space, two.charter.space];
        expected.sort();
        assert_eq!(spaces, expected);
        for status in &statuses {
            assert_eq!(status.problem, None);
            assert_eq!(status.in_step, Some(true));
            assert_eq!(status.waiting, 0);
            assert!(status.last_exchange_at_ms.is_some());
        }
        assert_eq!(pair.member.status().state(), SyncState::Idle);
        // The coordinator reports its spaces without a handshake of its own.
        let hub_statuses = pair.coordinator.runtime.space_statuses();
        assert_eq!(hub_statuses.len(), 2);
        assert!(hub_statuses.iter().all(|status| status.in_step.is_none()));
    });
}

#[test]
fn an_idle_space_does_no_exchange() {
    block_on(|| async {
        let (pair, one, two) = pair_with_three_spaces().await;
        pair.dialed.lock().expect("dial log").clear();
        pair.member.pass().await;
        let dialed = pair.dialed();
        assert_eq!(
            dialed
                .iter()
                .filter(|dialed| matches!(dialed, Dialed::Handshake(_)))
                .count(),
            1
        );
        for space in [one.charter.space, two.charter.space] {
            assert!(!dialed.contains(&Dialed::Space(space.to_hex())));
        }

        // A change in one space exchanges that space alone.
        pair.member.add_task("one", "one-task", 0).await;
        pair.dialed.lock().expect("dial log").clear();
        pair.member.pass().await;
        let dialed = pair.dialed();
        assert!(dialed.contains(&Dialed::Space(one.charter.space.to_hex())));
        assert!(!dialed.contains(&Dialed::Space(two.charter.space.to_hex())));
    });
}

#[test]
fn a_removed_space_stops() {
    block_on(|| async {
        let (pair, one, two) = pair_with_three_spaces().await;

        // A space that closed on this device leaves the pass.
        sqlx::query("UPDATE sync_spaces SET state = 'closed' WHERE space_id = ?")
            .bind(one.charter.space.as_bytes().as_slice())
            .execute(&pair.member.pool)
            .await
            .expect("close space");
        pair.member.add_task("two", "two-task", 0).await;
        pair.dialed.lock().expect("dial log").clear();
        pair.member.pass().await;
        let dialed = pair.dialed();
        assert!(!dialed.contains(&Dialed::Space(one.charter.space.to_hex())));
        assert!(dialed.contains(&Dialed::Space(two.charter.space.to_hex())));
        let spaces: Vec<SpaceId> = pair
            .member
            .runtime
            .space_statuses()
            .iter()
            .map(|status| status.space)
            .collect();
        assert_eq!(spaces, vec![two.charter.space]);
        pair.settle().await;

        // A space whose log removed this device is not answered, so nothing is exchanged.
        let ctx = SpaceContext {
            space: two.charter.space,
            person_key: person().public_key(),
        };
        {
            let keys = pair.coordinator.host.key_store().expect("key store");
            let admin = read_admin_key(keys.as_ref(), VAULT_ID, &two.charter.space)
                .expect("read admin key")
                .expect("admin key");
            let mut state = pair.coordinator.state.lock().await;
            let writer = state
                .spaces
                .states
                .get_mut(&two.charter.space)
                .and_then(|space| space.writer.as_mut())
                .expect("shared writer");
            let mut conn = acquire(&pair.coordinator.pool).await.expect("connection");
            authority::remove(
                &Engine::vault(),
                &mut conn,
                &ctx,
                &admin,
                &mut writer.local(),
                pair.member.id(),
                crate::now_ms().expect("clock"),
            )
            .await
            .expect("remove member");
        }
        pair.coordinator.pass().await;
        pair.member.add_task("two", "two-late", 1).await;
        // The coordinator refuses the operations and hands over the records that tell the
        // member it was removed.
        pair.settle().await;
        assert_eq!(pair.coordinator.count("project_tasks", "two-late").await, 0);
        let status = pair
            .member
            .runtime
            .space_statuses()
            .into_iter()
            .find(|status| status.space == two.charter.space)
            .expect("space status");
        assert!(status.removed);
        pair.member.add_task("two", "two-later", 2).await;
        pair.dialed.lock().expect("dial log").clear();
        pair.member.pass().await;
        pair.coordinator.pass().await;
        pair.member.pass().await;
        let dialed = pair.dialed();
        assert!(!offers(&dialed).is_empty());
        assert!(!dialed.contains(&Dialed::Space(two.charter.space.to_hex())));
        assert_eq!(
            pair.coordinator.count("project_tasks", "two-later").await,
            0
        );
    });
}

/// Stop sharing leaves the space open to its owner: the rows stay and keep syncing between the
/// owner's devices.
#[test]
fn a_space_that_stopped_sharing_keeps_syncing_between_the_owners_devices() {
    block_on(|| async {
        let (pair, one, _) = pair_with_three_spaces().await;
        pair.coordinator.add_task("one", "one-task", 0).await;
        pair.settle().await;
        assert_eq!(pair.member.count("project_tasks", "one-task").await, 1);

        pair.coordinator
            .runtime
            .request_stop_sharing(one.charter.space)
            .expect("request stop sharing");
        pair.settle().await;
        for (device, name) in [(&pair.coordinator, "coordinator"), (&pair.member, "member")] {
            let status = device
                .runtime
                .space_statuses()
                .into_iter()
                .find(|status| status.space == one.charter.space)
                .expect("space status");
            assert!(!status.closed, "the {name} reports the space closed");
            assert_eq!(device.count("projects", "one").await, 1, "{name}");
            assert_eq!(device.count("project_tasks", "one-task").await, 1, "{name}");
        }

        assert!(!pair.coordinator.runtime.stopping(one.charter.space));
        pair.member.add_task("one", "one-late", 1).await;
        pair.settle().await;
        assert_eq!(pair.coordinator.count("project_tasks", "one-late").await, 1);
    });
}

#[test]
fn a_failing_space_leaves_the_personal_schedule() {
    block_on(|| async {
        let (pair, one, two) = pair_with_three_spaces().await;
        assert!(matches!(pair.member.pass_next().await, Next::Online(_)));

        *pair.unreachable.lock().expect("unreachable space") = Some(one.charter.space.to_hex());
        pair.member.add_task("one", "one-task", 0).await;
        pair.member.add_task("two", "two-task", 0).await;
        for _ in 0..3 {
            let next = pair.member.pass_next().await;
            assert!(matches!(next, Next::Online(_) | Next::Continue));
        }
        assert!(matches!(pair.member.pass_next().await, Next::Online(_)));
        let statuses = pair.member.runtime.space_statuses();
        let problem = |space: SpaceId| {
            statuses
                .iter()
                .find(|status| status.space == space)
                .expect("space status")
                .problem
                .clone()
        };
        assert!(problem(one.charter.space).is_some());
        assert_eq!(problem(two.charter.space), None);
        pair.coordinator.pass().await;
        assert_eq!(pair.coordinator.count("project_tasks", "one-task").await, 0);
        assert_eq!(pair.coordinator.count("project_tasks", "two-task").await, 1);
    });
}

#[test]
fn a_member_links_the_live_desktop_anchor_of_a_shared_space_it_lives_in() {
    block_on(|| async {
        let (pair, one, _) = pair_with_three_spaces().await;
        let view = view_of(&pair.member, one.charter.space).await;
        let enrolled: std::collections::BTreeSet<String> =
            [pair.coordinator.id().to_string()].into();
        // The coordinator is reached through its pin, and a device never links itself.
        assert!(
            shared_anchors(std::slice::from_ref(&view), pair.member.id(), &enrolled).is_empty()
        );
        assert!(
            shared_anchors(
                std::slice::from_ref(&view),
                pair.coordinator.id(),
                &Default::default()
            )
            .is_empty()
        );
        let anchor = view
            .devices
            .iter()
            .find(|device| device.device_id == pair.coordinator.id())
            .expect("the anchor is enrolled")
            .clone();
        let fingerprint = crate::peers::admission::fingerprint_hex(&anchor.tls_fingerprint);
        // An anchor that is not the coordinator is enrolled by the certificate the log enrolled.
        assert_eq!(
            shared_anchors(
                std::slice::from_ref(&view),
                pair.member.id(),
                &Default::default()
            ),
            [(pair.coordinator.id().to_string(), fingerprint)].into()
        );
        // A removed anchor, a mobile anchor, and a space that removed this device link nobody.
        let mut removed = view.clone();
        for device in &mut removed.devices {
            if device.device_id == pair.coordinator.id() {
                device.removed_revision = Some(view.revision);
            }
        }
        let mut phone = view.clone();
        for device in &mut phone.devices {
            if device.device_id == pair.coordinator.id() {
                device.kind = ganbaru_sync_contracts::DeviceKind::Mobile;
            }
        }
        let mut gone = view.clone();
        for device in &mut gone.devices {
            if device.device_id == pair.member.id() {
                device.removed_revision = Some(view.revision);
            }
        }
        assert!(
            shared_anchors(
                &[removed, phone, gone],
                pair.member.id(),
                &Default::default()
            )
            .is_empty()
        );
    });
}

#[test]
fn a_space_without_the_coordinator_is_never_offered() {
    block_on(|| async {
        let (pair, one, two) = pair_with_three_spaces().await;

        // A space this device holds whose charter names another anchor, and no log yet.
        let mut elsewhere = one.charter.clone();
        elsewhere.anchor_tls_fingerprint = [99; 32];
        elsewhere.anchor_device_id =
            device_id_for_fingerprint(&elsewhere.anchor_tls_fingerprint).expect("device id");
        elsewhere.space = elsewhere.shared_space_id().expect("shared space id");
        let elsewhere = sign_charter(&elsewhere, &person()).expect("sign charter");
        let space = elsewhere.charter.space;
        assert!(![one.charter.space, two.charter.space].contains(&space));
        {
            let mut conn = acquire(&pair.member.pool).await.expect("connection");
            sqlx::query(
                "INSERT INTO sync_spaces (space_id, vault_id, kind, parent_space_id, created_at_ms)
                 VALUES (?, ?, 'shared', ?, 0)",
            )
            .bind(space.as_bytes().as_slice())
            .bind(VAULT_ID)
            .bind(SpaceId::personal(VAULT_ID).as_bytes().as_slice())
            .execute(&mut *conn)
            .await
            .expect("insert space");
            // A bind row naming the charter stands in for the personal log's child space entry
            // while the charter installs.
            let SpaceKind::Shared { parent, root } = &elsewhere.charter.kind else {
                panic!("the charter founds a shared space");
            };
            sqlx::query(
                "INSERT INTO sync_binds
                    (space_id, revision, child_space_id, scope_kind, root_key, charter_digest)
                 SELECT ?1, COALESCE(MAX(revision), 0) + 1, ?2, ?3, ?4, ?5
                 FROM sync_binds WHERE space_id = ?1",
            )
            .bind(parent.as_bytes().as_slice())
            .bind(space.as_bytes().as_slice())
            .bind(root.kind.as_str())
            .bind(root.key.as_str())
            .bind(elsewhere.hash().as_slice())
            .execute(&mut *conn)
            .await
            .expect("record the bind");
            let installed = Engine::vault()
                .install_charter(
                    &mut conn,
                    &SpaceContext {
                        space,
                        person_key: person().public_key(),
                    },
                    &elsewhere,
                )
                .await;
            sqlx::query("DELETE FROM sync_binds WHERE space_id = ? AND child_space_id = ?")
                .bind(parent.as_bytes().as_slice())
                .bind(space.as_bytes().as_slice())
                .execute(&mut *conn)
                .await
                .expect("drop the bind");
            installed.expect("install charter");
        }

        pair.dialed.lock().expect("dial log").clear();
        pair.member.add_task("one", "one-task", 0).await;
        pair.member.pass().await;
        pair.member.pass().await;
        assert!(
            pair.member
                .runtime
                .space_statuses()
                .iter()
                .any(|status| status.space == space),
            "the pass covers the space"
        );
        let dialed = pair.dialed();
        let offers = offers(&dialed);
        assert!(!offers.is_empty());
        for offer in offers {
            assert!(offer.contains(&one.charter.space.to_hex()));
            assert!(offer.contains(&two.charter.space.to_hex()));
            assert!(!offer.contains(&space.to_hex()));
        }
        assert!(!dialed.contains(&Dialed::Space(space.to_hex())));
    });
}

#[test]
fn an_unreadable_space_leaves_the_others_offered() {
    block_on(|| async {
        let (pair, one, two) = pair_with_three_spaces().await;
        sqlx::query("UPDATE sync_auth_envelopes SET envelope = X'00' WHERE space_id = ?")
            .bind(one.charter.space.as_bytes().as_slice())
            .execute(&pair.member.pool)
            .await
            .expect("damage records");
        pair.member.add_task("two", "two-task", 0).await;
        pair.dialed.lock().expect("dial log").clear();
        pair.member.pass().await;
        let dialed = pair.dialed();
        let offers = offers(&dialed);
        assert!(!offers.is_empty());
        for offer in offers {
            assert!(!offer.contains(&one.charter.space.to_hex()));
            assert!(offer.contains(&two.charter.space.to_hex()));
        }
        pair.member.pass().await;
        pair.coordinator.pass().await;
        assert_eq!(pair.coordinator.count("project_tasks", "two-task").await, 1);
        let statuses = pair.member.runtime.space_statuses();
        let damaged = statuses
            .iter()
            .find(|status| status.space == one.charter.space)
            .expect("space status");
        assert!(damaged.problem.is_some());
    });
}

#[test]
fn shared_spaces_start_key_epochs_every_device_opens() {
    block_on(|| async {
        let (pair, one, two) = pair_with_three_spaces().await;
        pair.settle().await;
        for (device, name) in [(&pair.coordinator, "coordinator"), (&pair.member, "member")] {
            let state = device.state.lock().await;
            for space in [one.charter.space, two.charter.space] {
                let writer = state
                    .spaces
                    .states
                    .get(&space)
                    .and_then(|space| space.writer.as_ref())
                    .expect("shared writer");
                assert!(
                    writer.space_keys().is_some(),
                    "the {name} holds no keys of {}",
                    space.to_hex()
                );
            }
        }
    });
}

#[test]
fn a_share_whose_baseline_could_not_restate_a_row_is_refused_naming_it() {
    block_on(|| async {
        let pair = Pair::enrolled().await;
        pair.coordinator.add_project("one", 0).await;
        let order_key = OrderKey::rank(1).expect("order key").into_string();
        let statements = [
            "INSERT INTO chat_participants
                (id, participant_kind, display_name, created_at, updated_at)
             VALUES ('agent-1', 'ai_agent', 'Agent', ?1, ?1)",
            "INSERT INTO chat_conversations
                (id, project_id, conversation_kind, last_activity_at, created_at, updated_at)
             VALUES ('conversation-a', 'one', 'channel', ?1, ?1, ?1)",
            "INSERT INTO chat_conversation_items
                (id, conversation_id, item_kind, order_key, created_at)
             VALUES ('message-a', 'conversation-a', 'message', ?2, ?1)",
            "INSERT INTO chat_communication_messages
                (item_id, author_participant_id, created_at, author_label_snapshot)
             VALUES ('message-a', 'agent-1', ?1, 'Agent')",
        ];
        for statement in statements {
            sqlx::query(statement)
                .bind(TIMESTAMP)
                .bind(&order_key)
                .execute(&pair.coordinator.pool)
                .await
                .expect("insert an agent's message");
        }
        pair.settle().await;
        let before = view_of(&pair.coordinator, SpaceId::personal(VAULT_ID)).await;
        let answer = pair
            .coordinator
            .runtime
            .request_shared_space(project_root("one"))
            .expect("request shared space");
        pair.coordinator.pass().await;
        let refusal = answer
            .await
            .expect("founding answered")
            .expect_err("the share is refused");
        assert!(refusal.contains("message-a"), "{refusal}");
        let after = view_of(&pair.coordinator, SpaceId::personal(VAULT_ID)).await;
        assert_eq!(after.revision, before.revision, "nothing was proposed");
    });
}

/// The membership the replica of `device` records for `space`, from the bind that founded it.
async fn recorded_membership(device: &Device, space: SpaceId) -> Option<(SpaceId, String)> {
    let row: Option<(Option<Vec<u8>>, String)> =
        sqlx::query_as("SELECT parent_space_id, membership FROM sync_spaces WHERE space_id = ?")
            .bind(space.as_bytes().as_slice())
            .fetch_optional(&device.pool)
            .await
            .expect("read the space");
    row.and_then(|(parent, membership)| {
        Some((
            SpaceId::from_slice(&parent?).expect("parent id"),
            membership,
        ))
    })
}

/// How many shared spaces the replica of `device` records.
async fn shared_space_count(device: &Device) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM sync_spaces WHERE kind = 'shared'")
        .fetch_one(&device.pool)
        .await
        .expect("count the shared spaces")
}

#[test]
fn a_child_space_founds_in_the_log_of_the_shared_space_its_root_lives_in() {
    block_on(|| async {
        let pair = Pair::enrolled().await;
        pair.coordinator.add_project("one", 0).await;
        for folder in ["folder-a", "folder-b"] {
            sqlx::query(
                "INSERT INTO notes_folders (id, project_id, name, created_time, last_edited_time)
                 VALUES (?1, 'one', ?1, ?2, ?2)",
            )
            .bind(folder)
            .bind(TIMESTAMP)
            .execute(&pair.coordinator.pool)
            .await
            .expect("insert a notes folder");
        }
        pair.settle().await;
        let project = pair.share("one").await;
        pair.settle().await;
        let parent = project.charter.space;
        let before = view_of(&pair.coordinator, parent).await;
        let folder_root = |key: &str| ganbaru_sync_contracts::ScopeRoot {
            kind: ganbaru_sync_contracts::ScopeKind::NotesFolder,
            key: ganbaru_sync_contracts::RowKey::new(key.to_string()).expect("row key"),
        };
        // A closed switch founds no child space and queues nothing.
        let closed = pair.coordinator.runtime.request_child_space(
            folder_root("folder-a"),
            parent,
            SpaceMembership::Inherit,
            ChildSpaces::closed(),
        );
        assert!(closed.is_err(), "a closed switch refuses the request");
        pair.coordinator.pass().await;
        assert_eq!(
            view_of(&pair.coordinator, parent).await.revision,
            before.revision,
            "a refused child founding binds nothing"
        );
        assert_eq!(
            shared_space_count(&pair.coordinator).await,
            1,
            "no child space row exists"
        );
        for (folder, membership, stored) in [
            ("folder-a", SpaceMembership::Inherit, "inherit"),
            ("folder-b", SpaceMembership::Explicit, "explicit"),
        ] {
            let answer = pair
                .coordinator
                .runtime
                .request_child_space(
                    folder_root(folder),
                    parent,
                    membership,
                    ChildSpaces::released(),
                )
                .expect("request a child space");
            pair.coordinator.pass().await;
            let child = answer
                .await
                .expect("founding answered")
                .expect("found the child space");
            assert!(
                matches!(
                    &child.charter.kind,
                    SpaceKind::Shared { parent: named, .. } if *named == parent
                ),
                "the child's charter names the shared space as its parent"
            );
            pair.settle().await;
            assert_eq!(
                recorded_membership(&pair.coordinator, child.charter.space).await,
                Some((parent, stored.to_string())),
                "the parent's log binds {folder} with its membership"
            );
        }
        let after = view_of(&pair.coordinator, parent).await;
        assert!(
            after.revision >= before.revision + 2,
            "the shared log sequenced both binds"
        );
        let personal = view_of(&pair.coordinator, SpaceId::personal(VAULT_ID)).await;

        // A root that lives in the personal space is not a child of the shared space.
        pair.coordinator.add_project("two", 1).await;
        sqlx::query(
            "INSERT INTO notes_folders (id, project_id, name, created_time, last_edited_time)
             VALUES ('folder-c', 'two', 'folder-c', ?1, ?1)",
        )
        .bind(TIMESTAMP)
        .execute(&pair.coordinator.pool)
        .await
        .expect("insert a notes folder");
        pair.settle().await;
        let answer = pair
            .coordinator
            .runtime
            .request_child_space(
                folder_root("folder-c"),
                parent,
                SpaceMembership::Inherit,
                ChildSpaces::released(),
            )
            .expect("request a child space");
        pair.coordinator.pass().await;
        let refusal = answer
            .await
            .expect("founding answered")
            .expect_err("a root outside the parent is refused");
        assert!(refusal.contains("bind the shared space"), "{refusal}");
        // A parent this device holds no log of is refused without waiting.
        let answer = pair
            .coordinator
            .runtime
            .request_child_space(
                folder_root("folder-c"),
                SpaceId::from_bytes([0x5a; 16]),
                SpaceMembership::Inherit,
                ChildSpaces::released(),
            )
            .expect("request a child space");
        pair.coordinator.pass().await;
        answer
            .await
            .expect("founding answered")
            .expect_err("an unknown parent is refused");
        assert_eq!(
            view_of(&pair.coordinator, SpaceId::personal(VAULT_ID))
                .await
                .revision,
            personal.revision,
            "a child founding proposes nothing in the personal log"
        );
    });
}

/// An enrolled pair whose coordinator shares the project `one` holding the notes folders
/// `folders`, settled, with the shared space of `one`.
async fn pair_with_folders(folders: &[&str]) -> (Pair, SpaceId) {
    let pair = Pair::enrolled().await;
    pair.coordinator.add_project("one", 0).await;
    for folder in folders {
        sqlx::query(
            "INSERT INTO notes_folders (id, project_id, name, created_time, last_edited_time)
             VALUES (?1, 'one', ?1, ?2, ?2)",
        )
        .bind(folder)
        .bind(TIMESTAMP)
        .execute(&pair.coordinator.pool)
        .await
        .expect("insert a notes folder");
    }
    pair.settle().await;
    let parent = pair.share("one").await.charter.space;
    pair.settle().await;
    (pair, parent)
}

fn folder_root(key: &str) -> ganbaru_sync_contracts::ScopeRoot {
    ganbaru_sync_contracts::ScopeRoot {
        kind: ganbaru_sync_contracts::ScopeKind::NotesFolder,
        key: ganbaru_sync_contracts::RowKey::new(key.to_string()).expect("row key"),
    }
}

/// Asks the coordinator for an inherit child of `parent` rooted at the folder `key`, runs one
/// pass, and returns the answer.
async fn found_child(pair: &Pair, parent: SpaceId, key: &str) -> Result<SignedCharter, String> {
    let answer = pair
        .coordinator
        .runtime
        .request_child_space(
            folder_root(key),
            parent,
            SpaceMembership::Inherit,
            ChildSpaces::released(),
        )
        .expect("request a child space");
    pair.coordinator.pass().await;
    answer.await.expect("founding answered")
}

/// The founding charters the coordinator keeps, by space.
fn kept_foundings(device: &Device) -> Vec<SpaceId> {
    let files = device.host.sync_files(VAULT_ID).expect("sync files");
    files
        .stored_spaces()
        .expect("stored spaces")
        .into_iter()
        .filter(|space| files.space(space).founding_path().exists())
        .collect()
}

/// The child space the log of `parent` binds at the folder `key` on `device`.
async fn bound_child(device: &Device, parent: SpaceId, key: &str) -> Option<SpaceId> {
    let child: Option<Vec<u8>> = sqlx::query_scalar(
        "SELECT child_space_id FROM sync_binds WHERE space_id = ? AND root_key = ?",
    )
    .bind(parent.as_bytes().as_slice())
    .bind(key)
    .fetch_optional(&device.pool)
    .await
    .expect("read the binds");
    child.map(|child| SpaceId::from_slice(&child).expect("child space id"))
}

#[test]
fn a_founding_cut_short_after_its_bind_resumes_with_the_kept_charter() {
    block_on(|| async {
        let (pair, parent) = pair_with_folders(&["folder-cut"]).await;
        super::founding::cut::AFTER_BIND
            .lock()
            .expect("cut lock")
            .insert("folder-cut".to_string());
        let refusal = found_child(&pair, parent, "folder-cut").await;
        super::founding::cut::AFTER_BIND
            .lock()
            .expect("cut lock")
            .remove("folder-cut");
        assert!(refusal.expect_err("cut short").contains("cut short"));
        let child = bound_child(&pair.coordinator, parent, "folder-cut")
            .await
            .expect("the bind is sequenced");
        assert_eq!(kept_foundings(&pair.coordinator), vec![child]);
        let installed = |device: &Device| {
            let pool = device.pool.clone();
            async move {
                let mut conn = acquire(&pool).await.expect("connection");
                ganbaru_sync::local::installed_charter(&mut conn, child)
                    .await
                    .expect("read the charter")
            }
        };
        assert!(installed(&pair.coordinator).await.is_none());

        // The next pass finishes the founding with the charter the bind names.
        pair.coordinator.pass().await;
        let charter = installed(&pair.coordinator)
            .await
            .expect("the resumed founding installs the charter");
        let mut conn = acquire(&pair.coordinator.pool).await.expect("connection");
        let bound = ganbaru_sync::local::bound_charter_digests(&mut conn, parent, child)
            .await
            .expect("read the bound digests");
        drop(conn);
        assert!(bound.contains(&charter.hash()));
        assert!(kept_foundings(&pair.coordinator).is_empty());
        let member = pair.member.host.device_id().expect("member device id");
        assert!(
            view_of(&pair.coordinator, child)
                .await
                .devices
                .iter()
                .any(|device| device.device_id == member),
            "the resumed founding enrolls the enrolled devices"
        );
        // A later pass finds nothing left to resume.
        pair.coordinator.pass().await;
        assert!(kept_foundings(&pair.coordinator).is_empty());
    });
}

#[test]
fn a_founding_cut_short_before_its_bind_is_dropped_and_founds_again() {
    block_on(|| async {
        let (pair, parent) = pair_with_folders(&["folder-early"]).await;
        let before = view_of(&pair.coordinator, parent).await.revision;
        super::founding::cut::BEFORE_BIND
            .lock()
            .expect("cut lock")
            .insert("folder-early".to_string());
        let refusal = found_child(&pair, parent, "folder-early").await;
        super::founding::cut::BEFORE_BIND
            .lock()
            .expect("cut lock")
            .remove("folder-early");
        assert!(refusal.expect_err("cut short").contains("cut short"));
        assert_eq!(kept_foundings(&pair.coordinator).len(), 1);
        assert_eq!(view_of(&pair.coordinator, parent).await.revision, before);

        // The next pass drops the charter no bind names, and the scope founds again.
        pair.coordinator.pass().await;
        assert!(kept_foundings(&pair.coordinator).is_empty());
        let child = found_child(&pair, parent, "folder-early")
            .await
            .expect("found the child space");
        assert_eq!(
            bound_child(&pair.coordinator, parent, "folder-early").await,
            Some(child.charter.space)
        );
        assert!(kept_foundings(&pair.coordinator).is_empty());
    });
}

#[test]
fn a_top_level_founding_cut_short_after_its_bind_resumes_under_the_personal_space() {
    block_on(|| async {
        let pair = Pair::enrolled().await;
        pair.coordinator.add_project("cut-top", 0).await;
        pair.settle().await;
        super::founding::cut::AFTER_BIND
            .lock()
            .expect("cut lock")
            .insert("cut-top".to_string());
        let answer = pair
            .coordinator
            .runtime
            .request_shared_space(project_root("cut-top"))
            .expect("request shared space");
        pair.coordinator.pass().await;
        super::founding::cut::AFTER_BIND
            .lock()
            .expect("cut lock")
            .remove("cut-top");
        let refusal = answer.await.expect("founding answered");
        assert!(refusal.expect_err("cut short").contains("cut short"));
        let personal = SpaceId::personal(VAULT_ID);
        let space = bound_child(&pair.coordinator, personal, "cut-top")
            .await
            .expect("the personal log binds the space");
        assert_eq!(kept_foundings(&pair.coordinator), vec![space]);

        pair.coordinator.pass().await;
        let mut conn = acquire(&pair.coordinator.pool).await.expect("connection");
        let charter = ganbaru_sync::local::installed_charter(&mut conn, space)
            .await
            .expect("read the charter")
            .expect("the resumed founding installs the charter");
        let bound = ganbaru_sync::local::bound_charter_digests(&mut conn, personal, space)
            .await
            .expect("read the bound digests");
        drop(conn);
        assert!(bound.contains(&charter.hash()));
        assert!(kept_foundings(&pair.coordinator).is_empty());
    });
}

/// Keeps `bytes` as the founding charter of `space` on `device`.
fn keep_founding_bytes(device: &Device, space: SpaceId, bytes: &[u8]) -> PathBuf {
    let files = device
        .host
        .sync_files(VAULT_ID)
        .expect("sync files")
        .space(&space);
    files.create_directory().expect("space directory");
    std::fs::write(files.founding_path(), bytes).expect("keep the founding bytes");
    files.founding_path()
}

#[test]
#[cfg(unix)]
fn a_kept_founding_that_cannot_finish_is_dropped_and_installs_nothing() {
    block_on(|| async {
        let (pair, parent) = pair_with_folders(&[]).await;
        let mut conn = acquire(&pair.coordinator.pool).await.expect("connection");
        let base = ganbaru_sync::local::installed_charter(&mut conn, parent)
            .await
            .expect("read the charter")
            .expect("the parent charter")
            .charter;
        drop(conn);
        let resign = |mut charter: ganbaru_sync_contracts::Charter, signer: &PersonKeyPair| {
            charter.founder = signer.public_key();
            charter.space = charter.shared_space_id().expect("shared space id");
            sign_charter(&charter, signer).expect("sign charter")
        };
        let mut elsewhere = base.clone();
        elsewhere.anchor_tls_fingerprint = [99; 32];
        elsewhere.anchor_device_id =
            device_id_for_fingerprint(&elsewhere.anchor_tls_fingerprint).expect("device id");
        let elsewhere = resign(elsewhere, &person());
        let stranger = PersonKeyPair::from_seed(&[0x33; 32]).expect("stranger");
        let foreign = resign(base.clone(), &stranger);
        let own = sign_charter(&base, &person()).expect("sign charter");
        let misplaced = SpaceId::from_bytes([0x61; 16]);
        let garbage = SpaceId::from_bytes([0x62; 16]);
        let oversized = SpaceId::from_bytes([0x63; 16]);
        let enrolled = SpaceId::from_bytes([0x64; 16]);
        keep_founding_bytes(
            &pair.coordinator,
            elsewhere.charter.space,
            &elsewhere.encode(),
        );
        keep_founding_bytes(&pair.coordinator, foreign.charter.space, &foreign.encode());
        keep_founding_bytes(&pair.coordinator, misplaced, &own.encode());
        keep_founding_bytes(&pair.coordinator, garbage, b"not a charter");
        keep_founding_bytes(
            &pair.coordinator,
            oversized,
            &vec![0u8; ganbaru_sync_contracts::bounds::MAX_CHARTER_BYTES + 1],
        );
        let target = pair.coordinator.host.0.root.join("founding-target");
        std::fs::write(&target, own.encode()).expect("symlink target");
        let link = keep_founding_bytes(&pair.coordinator, enrolled, b"");
        std::fs::remove_file(&link).expect("remove the placeholder");
        std::os::unix::fs::symlink(&target, &link).expect("symlink the founding");
        assert_eq!(kept_foundings(&pair.coordinator).len(), 6);

        pair.coordinator.pass().await;
        assert!(kept_foundings(&pair.coordinator).is_empty());
        assert!(target.exists(), "the symlink is removed, never its target");
        let mut conn = acquire(&pair.coordinator.pool).await.expect("connection");
        for space in [
            elsewhere.charter.space,
            foreign.charter.space,
            misplaced,
            garbage,
            oversized,
            enrolled,
        ] {
            assert!(
                ganbaru_sync::local::installed_charter(&mut conn, space)
                    .await
                    .expect("read the charter")
                    .is_none()
            );
        }
        drop(conn);
        // Dropped once, they are not reported again.
        pair.coordinator.pass().await;
        assert!(kept_foundings(&pair.coordinator).is_empty());
    });
}

/// The refusal `bind_log` gives `device` founding an inherit child of `parent` for `person`,
/// or `None` when it would sequence the bind.
async fn bind_log_refusal(
    device: &Device,
    parent: SpaceId,
    person: &PersonPublicKey,
) -> Option<String> {
    let session = crate::service::Session::open(
        &device.host,
        device.pool.clone(),
        VAULT_ID,
        crate::service::KeyRelease::Skip,
    )
    .await
    .expect("open the personal session")
    .expect("personal session");
    let personal_view = view_of(device, session.ctx.space).await;
    let own_device_id = device.host.device_id().expect("device id");
    super::Spaces::bind_log(
        &session,
        &personal_view,
        &own_device_id,
        person,
        &super::founding::BindIn::Shared(super::founding::ChildOf {
            parent,
            membership: SpaceMembership::Inherit,
        }),
    )
    .await
    .err()
}

/// A shared log binds a child only for its anchor, while it is open, and for its owner.
#[test]
fn a_child_bind_is_refused_off_the_anchor_in_a_closed_parent_and_for_another_person() {
    block_on(|| async {
        let (pair, parent) = pair_with_folders(&[]).await;
        let owner = person().public_key();
        assert_eq!(
            bind_log_refusal(&pair.coordinator, parent, &owner).await,
            None
        );

        let refusal = bind_log_refusal(&pair.member, parent, &owner).await;
        assert!(
            refusal.expect("refused").contains("does not anchor"),
            "a member device does not bind in the parent's log"
        );
        let stranger = PersonKeyPair::from_seed(&[9; 32])
            .expect("stranger seed")
            .public_key();
        let refusal = bind_log_refusal(&pair.coordinator, parent, &stranger).await;
        assert!(
            refusal.expect("refused").contains("only the owner"),
            "a person who does not own the parent does not bind in it"
        );

        let charter = view_of(&pair.coordinator, parent).await.charter;
        queue_close(&pair.coordinator, VAULT_ID, parent, charter);
        pair.settle().await;
        let refusal = bind_log_refusal(&pair.coordinator, parent, &owner).await;
        assert!(
            refusal.expect("refused").contains("closed"),
            "a closed parent binds no child"
        );
    });
}

/// Queues the close of `space`, whose charter digest is `charter`, in the outbox of `device`,
/// its anchor, whose next pass sequences it once nobody but the owner holds the space.
fn queue_close(
    device: &Device,
    vault_id: &str,
    space: SpaceId,
    charter: ganbaru_sync_contracts::Digest32,
) {
    let keys = device.host.key_store().expect("key store");
    let key = crate::writer::ensure_device_key(keys.as_ref(), vault_id).expect("device key");
    let close = ganbaru_sync_contracts::sign_device_proposal(
        &ganbaru_sync_contracts::Proposal {
            space,
            charter,
            author: ganbaru_sync_contracts::AdminPublicKey::from_bytes(
                *key.public_key().as_bytes(),
            ),
            created_at_ms: unix_time_ms(),
            entry: Entry::SpaceClose,
        },
        &key,
    )
    .expect("sign the close");
    let path = crate::service::sync_files(&device.host, vault_id)
        .expect("sync files")
        .space(&space)
        .outbox_path();
    crate::outbox::Outbox::load(&path)
        .expect("outbox")
        .add(close)
        .expect("queue the close");
}

/// The selected log of `space` on `device`.
async fn view_of(device: &Device, space: SpaceId) -> ganbaru_sync::AuthorizationView {
    let mut conn = acquire(&device.pool).await.expect("connection");
    Engine::vault()
        .authorization(
            &mut conn,
            &SpaceContext {
                space,
                person_key: person().public_key(),
            },
        )
        .await
        .expect("read authorization")
        .expect("selected log")
}

#[test]
fn a_shared_space_takes_the_recovery_kit_the_personal_log_names_now() {
    block_on(|| async {
        let pair = Pair::enrolled().await;
        pair.coordinator.add_project("one", 0).await;
        pair.settle().await;
        // The user saved the first kit, which a regeneration needs.
        let founded = view_of(&pair.coordinator, SpaceId::personal(VAULT_ID)).await;
        let keys = pair.coordinator.host.key_store().expect("key store");
        authority::forget_recovery_seed(keys.as_ref(), VAULT_ID, &founded)
            .expect("forget the saved seed");
        let answer = pair
            .coordinator
            .runtime
            .request_authority(crate::service::AuthorityAction::RegenerateRecoveryKit)
            .expect("request a new recovery kit");
        pair.settle().await;
        answer
            .await
            .expect("regeneration answered")
            .expect("regenerate the recovery kit");
        pair.settle().await;
        let personal = view_of(&pair.coordinator, SpaceId::personal(VAULT_ID)).await;
        assert_ne!(personal.recovery_admin_key, personal.kit_admin_key);
        let one = pair.share("one").await;
        pair.settle().await;
        assert_eq!(one.charter.recovery_admin_key, personal.kit_admin_key);
        for device in [&pair.coordinator, &pair.member] {
            let shared = view_of(device, one.charter.space).await;
            assert_eq!(shared.kit_admin_key, personal.kit_admin_key);
            assert_eq!(shared.recovery_admin_key, personal.recovery_admin_key);
            assert_eq!(
                shared.recovery_encryption_key,
                personal.recovery_encryption_key
            );
            assert!(shared.key_epoch > 0, "the shared space opened no key epoch");
        }
    });
}

/// Stores `bytes` as a project icon in the vault of `device` and names it on `project`.
async fn set_icon(device: &Device, project: &str, bytes: &[u8]) -> AssetRef {
    let sha256: String = Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let path = icon_path(&sha256, "image/webp").expect("icon path");
    let asset = parse_icon_path(&path)
        .expect("parse icon path")
        .asset(u32::try_from(bytes.len()).expect("icon size"))
        .expect("icon asset");
    let file = asset.path(&device.host.vault());
    std::fs::create_dir_all(file.parent().expect("icon folder")).expect("create icon folder");
    std::fs::write(&file, bytes).expect("write icon");
    sqlx::query("UPDATE projects SET image_path = ?, image_byte_size = ? WHERE id = ?")
        .bind(&path)
        .bind(i64::try_from(bytes.len()).expect("icon size"))
        .bind(project)
        .execute(&device.pool)
        .await
        .expect("name icon");
    asset
}

#[test]
fn the_files_of_a_shared_space_move_between_its_devices() {
    block_on(|| async {
        let (pair, _one, _two) = pair_with_three_spaces().await;
        let sent = b"coordinator icon".to_vec();
        let sent_icon = set_icon(&pair.coordinator, "one", &sent).await;
        let replied = b"member icon".to_vec();
        let replied_icon = set_icon(&pair.member, "two", &replied).await;
        pair.settle().await;
        // An extra round lets a file that follows its operations finish moving.
        pair.member.pass().await;
        pair.coordinator.pass().await;
        assert_eq!(
            std::fs::read(sent_icon.path(&pair.member.host.vault())).ok(),
            Some(sent)
        );
        assert_eq!(
            std::fs::read(replied_icon.path(&pair.coordinator.host.vault())).ok(),
            Some(replied)
        );
        for status in pair.member.runtime.space_statuses() {
            assert_eq!(status.problem, None);
        }
    });
}

/// A relay server on a loopback port for one test, stopped and removed on drop.
struct TestRelay {
    root: PathBuf,
    store: RelayStore,
    /// Where people reach it.
    target: RelayTarget,
    /// The full copy it runs beside, as the personal log names that server, or `None` for a
    /// relay of its own.
    full_copy: Option<Server>,
    /// The relay with the mailboxes of the people a vault with a full copy shares with, whom
    /// the companion gives none.
    guests: Option<Box<TestRelay>>,
    task: tokio::task::JoinHandle<()>,
}

impl TestRelay {
    /// Makes `address`, which leads here, the one place people reach this relay at.
    fn people_come_through(&mut self, address: std::net::SocketAddr) {
        self.target.endpoints = vec![address.to_string()];
        if let Some(companion) = self
            .full_copy
            .as_mut()
            .and_then(|server| server.companion.as_mut())
        {
            companion.endpoints.clone_from(&self.target.endpoints);
            companion.port = address.port();
        }
    }

    /// Tells a relay beside a full copy which vault it serves: the one on `device`.
    async fn answer_vault_of(&self, device: &Device) {
        let (space, admin) = personal_admin(device);
        self.store
            .set_vault_claimant(&space, &[admin.public_key()])
            .await
            .expect("set the vault the companion answers");
    }

    /// Moves the address people reach this companion at to one where nothing listens, as behind
    /// a router that hides its public address from inside the network.
    fn hide_public_address(&mut self) {
        let hidden = vec!["127.0.0.1:1".to_string()];
        self.target.endpoints.clone_from(&hidden);
        self.full_copy
            .as_mut()
            .and_then(|server| server.companion.as_mut())
            .expect("a relay beside a full copy")
            .endpoints = hidden;
    }

    /// Stops listening, so every new connection is refused.
    async fn stop(&mut self) {
        self.task.abort();
        let _ = (&mut self.task).await;
    }

    /// Listens again at the same address with the store as it stands, after [`Self::stop`].
    async fn restart(&mut self) {
        let identity = RelayIdentity::load_or_create(&self.root).expect("relay identity");
        let server = relay_server_at(&self.target.endpoints[0], &identity, &self.store).await;
        self.task = tokio::spawn(server.run());
    }
}

impl Drop for TestRelay {
    fn drop(&mut self) {
        self.task.abort();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

async fn start_relay() -> TestRelay {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let root = std::env::temp_dir().join(format!(
        "ganbaru-space-relay-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("create relay directory");
    let identity = RelayIdentity::load_or_create(&root).expect("relay identity");
    let store = RelayStore::open(&root.join("relay.sqlite"), RetentionPolicy::default())
        .await
        .expect("relay store");
    let server = relay_server_at("127.0.0.1:0", &identity, &store).await;
    let address = server.local_addr().expect("relay address");
    TestRelay {
        task: tokio::spawn(server.run()),
        root,
        store,
        target: RelayTarget {
            endpoints: vec![address.to_string()],
            certificate_fingerprint: identity.fingerprint_bytes(),
        },
        full_copy: None,
        guests: None,
    }
}

/// The address of the full copy in [`start_companion`], where nothing listens.
const FULL_COPY_ENDPOINT: &str = "127.0.0.1:9";
const FULL_COPY_FINGERPRINT: [u8; 32] = [0xfc; 32];

/// A relay that runs beside a full copy of the vault.
async fn start_companion() -> TestRelay {
    let mut relay = start_relay().await;
    relay.guests = Some(Box::new(start_relay().await));
    let port = relay.target.endpoints[0]
        .parse::<std::net::SocketAddr>()
        .expect("relay address")
        .port();
    relay.full_copy = Some(Server {
        mode: ServerMode::Anchor,
        endpoints: vec![FULL_COPY_ENDPOINT.to_string()],
        certificate_fingerprint: FULL_COPY_FINGERPRINT,
        companion: Some(Companion {
            endpoints: relay.target.endpoints.clone(),
            certificate_fingerprint: relay.target.certificate_fingerprint,
            port,
        }),
    });
    relay
}

async fn relay_server_at(
    address: &str,
    identity: &RelayIdentity,
    store: &RelayStore,
) -> RelayServer {
    RelayServer::new(
        TcpListener::bind(address).await.expect("bind relay"),
        identity.server_config().expect("relay TLS"),
        store.clone(),
        // Every simulated person reaches the relay from the same loopback address, so the
        // per-source mailbox rate of one real person would throttle the whole test.
        ConnectionLimits {
            mailbox_rate_burst: u32::MAX,
            ..ConnectionLimits::default()
        },
    )
}

#[test]
fn every_space_moves_through_the_relay_while_the_coordinator_is_away() {
    block_on(|| async {
        let (pair, _one, _two) = pair_with_three_spaces().await;
        let relay = start_relay().await;
        name_relay_on(&pair.coordinator, &relay).await;
        // The member learns of the relay over the LAN.
        pair.settle().await;
        pair.offline.store(true, Ordering::Relaxed);

        pair.coordinator.add_task("one", "one-task", 0).await;
        pair.coordinator.add_task("two", "two-task", 0).await;
        pair.coordinator.pass().await;
        pair.member.pass().await;
        pair.member.pass().await;
        assert_eq!(pair.member.count("project_tasks", "one-task").await, 1);
        assert_eq!(pair.member.count("project_tasks", "two-task").await, 1);

        pair.member.add_task("one", "one-reply", 1).await;
        pair.member.add_task("two", "two-reply", 1).await;
        pair.member.pass().await;
        pair.coordinator.pass().await;
        pair.coordinator.pass().await;
        assert_eq!(
            pair.coordinator.count("project_tasks", "one-reply").await,
            1
        );
        assert_eq!(
            pair.coordinator.count("project_tasks", "two-reply").await,
            1
        );
        pair.member.add_task("three", "three-task", 0).await;
        pair.member.pass().await;
        pair.coordinator.pass().await;
        pair.coordinator.pass().await;
        assert_eq!(
            pair.coordinator.count("project_tasks", "three-task").await,
            1
        );
        for status in pair.member.runtime.space_statuses() {
            let relay = status.relay.expect("a relay status of every shared space");
            assert_eq!(relay.problem, None, "{}", status.space.to_hex());
        }
    });
}

#[test]
fn only_proposals_of_spaces_no_pass_runs_are_refused_at_once() {
    let personal = SpaceId::personal(VAULT_ID);
    let shared = SpaceId::from_bytes([7; 16]);
    let unknown = SpaceId::from_bytes([9; 16]);
    let known = std::collections::BTreeSet::from([personal, shared]);
    assert!(!unknown_proposal_space(&personal, &personal, &known));
    assert!(!unknown_proposal_space(&shared, &personal, &known));
    assert!(unknown_proposal_space(&unknown, &personal, &known));
    // A pass that ends before it lists its spaces still keeps the personal proposals.
    let none = std::collections::BTreeSet::new();
    assert!(!unknown_proposal_space(&personal, &personal, &none));
    assert!(unknown_proposal_space(&shared, &personal, &none));
}

#[test]
fn a_shared_space_restored_behind_its_own_log_sequences_nothing_while_members_return_it() {
    block_on(|| async {
        let pair = Pair::enrolled().await;
        pair.coordinator.add_project("one", 0).await;
        pair.settle().await;
        let one = pair.share("one").await;
        pair.settle().await;
        let space = one.charter.space;
        let before = view_of(&pair.coordinator, space).await;
        // The space's writer record names entries past its log, as a database restored behind
        // what this anchor sealed in the space leaves it, while the personal record matches.
        let path = crate::service::sync_files(&pair.coordinator.host, VAULT_ID)
            .expect("sync files")
            .space(&space)
            .record_path();
        let mut record = crate::writer::read_record(&path)
            .expect("read writer record")
            .expect("writer record");
        record
            .sequenced
            .as_mut()
            .expect("the anchor recorded what it sealed")
            .revision += 5;
        crate::writer::write_record(&path, &record).expect("write writer record");
        *pair.coordinator.state.lock().await = ServiceState::for_runtime(&pair.coordinator.runtime);

        pair.coordinator.add_task("one", "one-task", 0).await;
        for _ in 0..3 {
            pair.coordinator.pass().await;
            pair.member.pass().await;
        }
        let status = pair
            .coordinator
            .runtime
            .space_statuses()
            .into_iter()
            .find(|status| status.space == space)
            .expect("space status");
        assert!(
            status
                .problem
                .as_deref()
                .is_some_and(|problem| problem.contains("sequences nothing")),
            "{status:?}"
        );
        let after = view_of(&pair.coordinator, space).await;
        assert_eq!(
            (after.epoch, after.revision),
            (before.epoch, before.revision)
        );
        // The space's content still moves while its sequencing waits.
        assert_eq!(pair.member.count("project_tasks", "one-task").await, 1);
    });
}

/// Makes the member the anchor of the personal space: the coordinator promotes it with the
/// admin key it sent at pairing, and the member takes the anchor after an exchange.
async fn hand_personal_anchor_to_member(pair: &Pair) {
    use crate::service::{AuthorityAction, AuthorityAnswer};
    let promoted = pair
        .coordinator
        .runtime
        .request_authority(AuthorityAction::Promote(pair.member.id().to_string()))
        .expect("request the promotion");
    pair.settle().await;
    assert!(matches!(
        promoted.await.expect("promotion answered"),
        Ok(AuthorityAnswer::Proposed)
    ));
    pair.settle().await;
    let mut taken = pair
        .member
        .runtime
        .request_authority(AuthorityAction::TakeAnchor)
        .expect("request the anchor");
    for _ in 0..SETTLE_ROUNDS {
        pair.member.pass().await;
        if let Ok(answer) = taken.try_recv() {
            assert!(
                matches!(answer, Ok(AuthorityAnswer::Anchored(_))),
                "take the anchor: {answer:?}"
            );
            return;
        }
    }
    panic!("the member never took the personal anchor");
}

#[test]
fn a_shared_space_follows_a_planned_handover_of_the_personal_anchor() {
    block_on(|| async {
        let (pair, one, _) = pair_with_three_spaces().await;
        let space = one.charter.space;
        assert_eq!(
            view_of(&pair.coordinator, space).await.anchor_device_id,
            pair.coordinator.id()
        );
        hand_personal_anchor_to_member(&pair).await;
        let personal = SpaceId::personal(VAULT_ID);
        assert_eq!(
            view_of(&pair.member, personal).await.anchor_device_id,
            pair.member.id()
        );
        pair.settle().await;
        assert_eq!(
            view_of(&pair.coordinator, personal).await.anchor_device_id,
            pair.member.id()
        );
        let mut followed = false;
        for _ in 0..SETTLE_ROUNDS {
            pair.coordinator.pass().await;
            pair.member.pass().await;
            if view_of(&pair.coordinator, space).await.anchor_device_id == pair.member.id()
                && view_of(&pair.member, space).await.anchor_device_id == pair.member.id()
            {
                followed = true;
                break;
            }
        }
        assert!(
            followed,
            "the space stayed with its old anchor: {:?}",
            pair.member.runtime.space_statuses()
        );
        // The new anchor signs with its own admin key of the space, which the old anchor
        // promoted after the nomination that key signed.
        let keys = pair.member.host.key_store().expect("key store");
        let admin = read_admin_key(keys.as_ref(), VAULT_ID, &space)
            .expect("read admin key")
            .expect("space admin key");
        let view = view_of(&pair.member, space).await;
        assert!(authority::is_admin(
            &view,
            pair.member.id(),
            &admin.public_key()
        ));
        assert!(authority::is_admin(&view, pair.coordinator.id(), &{
            let keys = pair.coordinator.host.key_store().expect("key store");
            read_admin_key(keys.as_ref(), VAULT_ID, &space)
                .expect("read admin key")
                .expect("space admin key")
                .public_key()
        }));
        // The nomination left the outbox once it was answered.
        pair.settle().await;
        let outbox = crate::outbox::Outbox::load(
            &crate::service::sync_files(&pair.member.host, VAULT_ID)
                .expect("sync files")
                .space(&space)
                .outbox_path(),
        )
        .expect("load outbox");
        assert!(
            outbox
                .find(|entry| matches!(entry, Entry::SetRole(_)))
                .is_none()
        );
        // Content still moves both ways.
        pair.coordinator
            .add_task("one", "after-coordinator", 1)
            .await;
        pair.member.add_task("one", "after-member", 2).await;
        pair.settle().await;
        assert_eq!(
            pair.member
                .count("project_tasks", "after-coordinator")
                .await,
            1
        );
        assert_eq!(
            pair.coordinator
                .count("project_tasks", "after-member")
                .await,
            1
        );
        // The handover is stable: later passes neither seal another one nor nominate again.
        let settled = view_of(&pair.member, space).await;
        pair.settle().await;
        let later = view_of(&pair.member, space).await;
        assert_eq!(settled.epoch, later.epoch);
    });
}

/// Hands `proposal` to the pass of `device` as one that reached it by `origin`, and returns how
/// the anchor answered.
#[cfg(desktop)]
async fn propose_by(
    device: &Device,
    origin: ProposalOrigin,
    proposal: SignedProposal,
) -> Result<u64, ProposalRejection> {
    let answer = device
        .runtime
        .request_proposal(origin, proposal)
        .expect("queue proposal");
    device.pass().await;
    answer
        .await
        .expect("the pass answered")
        .expect("the proposal reached the anchor")
}

#[cfg(desktop)]
fn space_admin(device: &Device, space: SpaceId) -> AdminKeyPair {
    let keys = device.host.key_store().expect("key store");
    read_admin_key(keys.as_ref(), VAULT_ID, &space)
        .expect("read admin key")
        .expect("space admin key")
}

/// Invariant 7: while a shared space follows the personal anchor, a self-nomination is answered
/// only over the link the nominee authenticated. Anyone who names that desktop and a key of their
/// own by another path, or over another device's link, is promoted to nothing.
#[cfg(desktop)]
#[test]
fn invariant_7_a_nomination_the_nominee_did_not_carry_promotes_no_key() {
    block_on(|| async {
        let (pair, one, _) = pair_with_three_spaces().await;
        let space = one.charter.space;
        hand_personal_anchor_to_member(&pair).await;
        let personal = SpaceId::personal(VAULT_ID);
        let charter = view_of(&pair.coordinator, space).await.charter;
        let forged = AdminKeyPair::generate().expect("admin key").1;
        let mut exposed = 0;
        for _ in 0..SETTLE_ROUNDS {
            let follows = super::follow_anchor::follows_personal_anchor(
                &view_of(&pair.coordinator, personal).await,
                &view_of(&pair.coordinator, space).await,
            );
            exposed += usize::from(follows);
            if exposed > 1 {
                break;
            }
            for origin in [
                ProposalOrigin::Relayed,
                ProposalOrigin::Enrollment,
                ProposalOrigin::Direct {
                    device_id: "another-device".to_string(),
                },
            ] {
                let nomination = authority::propose(
                    space,
                    charter,
                    &forged,
                    authority::promote_entry(pair.member.id(), forged.public_key()),
                    crate::now_ms().expect("clock"),
                )
                .expect("sign the nomination");
                assert_eq!(
                    propose_by(&pair.coordinator, origin.clone(), nomination).await,
                    Err(ProposalRejection::NotAdmin),
                    "{origin:?}"
                );
            }
            let view = view_of(&pair.coordinator, space).await;
            assert!(!authority::is_admin(
                &view,
                pair.member.id(),
                &forged.public_key()
            ));
            if !follows {
                pair.member.pass().await;
            }
        }
        assert!(exposed > 0, "the space never waited for its new anchor");
        // The nominee's own link is answered.
        let key = AdminKeyPair::generate().expect("admin key").1;
        let nomination = authority::propose(
            space,
            charter,
            &key,
            authority::promote_entry(pair.member.id(), key.public_key()),
            crate::now_ms().expect("clock"),
        )
        .expect("sign the nomination");
        let own = ProposalOrigin::Direct {
            device_id: pair.member.id().to_string(),
        };
        assert!(propose_by(&pair.coordinator, own, nomination).await.is_ok());
    });
}

/// Invariant 7: an admin desktop the anchor quarantined changes nothing over the relay, and
/// neither does the recovery kit, whose key names no device a direct link would have checked.
#[cfg(desktop)]
#[test]
fn invariant_7_a_relayed_admin_entry_needs_a_device_a_direct_link_would_admit() {
    block_on(|| async {
        let (pair, one, _) = pair_with_three_spaces().await;
        let space = one.charter.space;
        hand_personal_anchor_to_member(&pair).await;
        for _ in 0..SETTLE_ROUNDS {
            pair.coordinator.pass().await;
            pair.member.pass().await;
        }
        let anchor = &pair.member;
        let view = view_of(anchor, space).await;
        assert_eq!(view.anchor_device_id, anchor.id());
        let admin = space_admin(&pair.coordinator, space);
        assert!(authority::is_admin(
            &view,
            pair.coordinator.id(),
            &admin.public_key()
        ));
        let demote = |signer: &AdminKeyPair| {
            authority::propose(
                space,
                view.charter,
                signer,
                Entry::SetRole(ganbaru_sync_contracts::SetRole::Device {
                    device_id: pair.coordinator.id().to_string(),
                    role: ganbaru_sync_contracts::DeviceRole::Member,
                }),
                crate::now_ms().expect("clock"),
            )
            .expect("sign the demotion")
        };
        let keys = pair.coordinator.host.key_store().expect("key store");
        let kit = authority::pending_recovery_seed(keys.as_ref(), VAULT_ID)
            .expect("read the recovery seed")
            .expect("the printed kit")
            .kit_code();
        let kit = authority::kit_admin(&kit).expect("kit admin");
        assert_eq!(view.recovery_admin_key, kit.public_key());
        let stranger = AdminKeyPair::generate().expect("admin key").1;
        for signer in [&kit, &stranger] {
            assert_eq!(
                propose_by(anchor, ProposalOrigin::Relayed, demote(signer)).await,
                Err(ProposalRejection::NotAdmin)
            );
        }
        let path = crate::service::sync_files(&anchor.host, VAULT_ID)
            .expect("sync files")
            .quarantine_path();
        let mut quarantine = crate::quarantine::Quarantine::load(&path).expect("quarantine");
        assert!(quarantine.add(pair.coordinator.id()).expect("quarantine"));
        assert_eq!(
            propose_by(anchor, ProposalOrigin::Relayed, demote(&admin)).await,
            Err(ProposalRejection::DeviceQuarantined)
        );
        assert_eq!(view_of(anchor, space).await.devices, view.devices);
        assert!(quarantine.lift(pair.coordinator.id()).expect("lift"));
        assert!(
            propose_by(anchor, ProposalOrigin::Relayed, demote(&admin))
                .await
                .is_ok()
        );
    });
}

#[test]
fn the_recovery_kit_moves_a_shared_space_of_the_lost_anchor_with_the_personal_space() {
    block_on(|| async {
        let (pair, one, _) = pair_with_three_spaces().await;
        let space = one.charter.space;
        let keys = pair.coordinator.host.key_store().expect("key store");
        let kit = authority::pending_recovery_seed(keys.as_ref(), VAULT_ID)
            .expect("read the recovery seed")
            .expect("the printed kit")
            .kit_code();
        assert_eq!(
            view_of(&pair.member, space).await.recovery_admin_key,
            authority::kit_admin(&kit).expect("kit admin").public_key()
        );
        // The coordinator is lost: only the member runs from here on.
        let forced = pair
            .member
            .runtime
            .request_authority(crate::service::AuthorityAction::ForceAnchor(
                crate::service::ForceRequest {
                    kit: Some(kit),
                    point: None,
                    removals: Vec::new(),
                },
            ))
            .expect("request the kit recovery");
        pair.member.pass().await;
        let answer = forced.await.expect("kit recovery answered");
        assert!(
            matches!(
                answer,
                Ok(crate::service::AuthorityAnswer::ForcedAnchor { .. })
            ),
            "{answer:?}"
        );
        let personal = view_of(&pair.member, SpaceId::personal(VAULT_ID)).await;
        assert_eq!(personal.anchor_device_id, pair.member.id());
        for _ in 0..3 {
            pair.member.pass().await;
        }
        let view = view_of(&pair.member, space).await;
        assert_eq!(
            view.anchor_device_id,
            pair.member.id(),
            "{:?}",
            pair.member.runtime.space_statuses()
        );
        let member_keys = pair.member.host.key_store().expect("key store");
        let admin = read_admin_key(member_keys.as_ref(), VAULT_ID, &space)
            .expect("read admin key")
            .expect("space admin key");
        assert!(authority::is_admin(
            &view,
            pair.member.id(),
            &admin.public_key()
        ));
        // The kit removed the lost anchor from the space as well.
        assert!(view.devices.iter().any(|device| {
            device.device_id == pair.coordinator.id() && device.removed_revision.is_some()
        }));
        // The member still writes to the space its new anchor sequences.
        pair.member.add_task("one", "after-recovery", 3).await;
        pair.member.pass().await;
        assert_eq!(
            pair.member.count("project_tasks", "after-recovery").await,
            1
        );
    });
}

/// Stores an ended join of `space` on `device`, as a join that ended before its purge ran
/// leaves it.
async fn end_join(device: &Device, space: SpaceId) {
    use ganbaru_collaboration::{
        CollaborationRecords, InvitationId, JoinEnd, JoinRecord, JoinStatus,
    };
    let record = JoinRecord {
        invitation: InvitationId::generate().expect("invitation id"),
        device: device.host.device_id().expect("device id"),
        space,
        charter: [0x42; 32],
        scope: None,
        enroll_by_ms: 0,
        status: JoinStatus::Ended(JoinEnd::Left),
    };
    let mut records = CollaborationRecords::default();
    records.joins.insert(record.invitation, record);
    crate::service::join::save_records(&device.pool, &records)
        .await
        .expect("save the ended join");
}

async fn holds_space(device: &Device, space: SpaceId) -> bool {
    let mut conn = device.pool.acquire().await.expect("acquire");
    ganbaru_sync::local::space_contexts(&mut conn, VAULT_ID)
        .await
        .expect("read spaces")
        .iter()
        .any(|ctx| ctx.space == space)
}

async fn pending_captures(device: &Device) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM sync_capture")
        .fetch_one(&device.pool)
        .await
        .expect("count captures")
}

fn space_status(device: &Device, space: SpaceId) -> super::SpaceStatus {
    device
        .runtime
        .space_statuses()
        .into_iter()
        .find(|status| status.space == space)
        .expect("space status")
}

/// Runs a pass on `device` while `writes` tasks are inserted into the project `one` one after
/// another. The vault has one connection that waiting callers get in turn, so an insert lands
/// in each gap between the transactions of the pass, and each count of writes ends in another
/// gap.
async fn pass_during_writes(device: &Device, round: usize, writes: usize) {
    let writer = device.clone();
    let writing = tokio::spawn(async move {
        for write in 0..writes {
            writer
                .add_task("one", &format!("task-{round}-{write}"), 0)
                .await;
        }
    });
    device.pass().await;
    writing.await.expect("write tasks");
}

#[test]
fn a_change_committed_while_a_seal_ends_seals_on_the_next_pass() {
    block_on(|| async {
        let pair = Pair::enrolled().await;
        let device = &pair.coordinator;
        device.add_project("one", 0).await;
        pair.settle().await;
        for writes in 1..=15 {
            pass_during_writes(device, writes, writes).await;
            device.pass().await;
            assert_eq!(pending_captures(device).await, 0, "after {writes} writes");
        }
    });
}

#[test]
fn a_change_committed_between_the_seals_of_two_spaces_seals_on_a_later_pass() {
    block_on(|| async {
        let (pair, _one, _two) = pair_with_three_spaces().await;
        let device = &pair.coordinator;
        for writes in 1..=30 {
            pass_during_writes(device, writes, writes).await;
            // The first pass seals what arrived, and the second whatever that one left open.
            device.pass().await;
            device.pass().await;
            assert_eq!(pending_captures(device).await, 0, "after {writes} writes");
        }
    });
}
#[test]
fn a_joining_space_keeps_its_captures_until_the_join_is_confirmed() {
    block_on(|| async {
        let (pair, one, _two) = pair_with_three_spaces().await;
        let space = one.charter.space;
        sqlx::query(
            "INSERT INTO sync_space_joins (space_id, revision, entry_hash) VALUES (?, 1, ?)",
        )
        .bind(space.as_bytes().as_slice())
        .bind([7u8; 32].as_slice())
        .execute(&pair.member.pool)
        .await
        .expect("mark the space joining");
        pair.member.add_task("one", "gated-task", 0).await;
        for _ in 0..3 {
            pair.member.pass().await;
            pair.coordinator.pass().await;
        }
        assert_eq!(pending_captures(&pair.member).await, 1);
        assert_eq!(
            pair.coordinator.count("project_tasks", "gated-task").await,
            0
        );
        let status = space_status(&pair.member, space);
        assert!(status.joining);
        assert_eq!(status.problem, None);

        sqlx::query("DELETE FROM sync_space_joins WHERE space_id = ?")
            .bind(space.as_bytes().as_slice())
            .execute(&pair.member.pool)
            .await
            .expect("confirm the join");
        pair.settle().await;
        assert_eq!(pending_captures(&pair.member).await, 0);
        assert_eq!(
            pair.coordinator.count("project_tasks", "gated-task").await,
            1
        );
    });
}

#[test]
fn a_left_space_the_engine_refuses_to_purge_stops_and_reports_why() {
    block_on(|| async {
        let (pair, one, two) = pair_with_three_spaces().await;
        let space = one.charter.space;
        end_join(&pair.coordinator, space).await;
        pair.coordinator.pass().await;
        let status = space_status(&pair.coordinator, space);
        assert!(status.left);
        assert_eq!(
            status.purge_refusal,
            Some(ganbaru_sync::PurgeRefusal::Anchor)
        );
        assert!(holds_space(&pair.coordinator, space).await);

        // The coordinator neither serves the left space nor seals into it, while the other
        // shared space still moves.
        pair.member.add_task("one", "member-task", 0).await;
        pair.member.add_task("two", "two-task", 0).await;
        pair.coordinator.add_task("one", "desk-task", 1).await;
        for _ in 0..4 {
            pair.member.pass().await;
            pair.coordinator.pass().await;
        }
        assert_eq!(
            pair.coordinator.count("project_tasks", "member-task").await,
            0
        );
        assert_eq!(pair.member.count("project_tasks", "desk-task").await, 0);
        assert_eq!(pair.coordinator.count("project_tasks", "two-task").await, 1);
        assert_ne!(two.charter.space, space);
        // The purge is retried every pass and refused each time.
        let status = space_status(&pair.coordinator, space);
        assert_eq!(
            status.purge_refusal,
            Some(ganbaru_sync::PurgeRefusal::Anchor)
        );
    });
}

#[test]
fn an_ended_join_whose_purge_never_ran_is_purged_on_the_next_pass() {
    block_on(|| async {
        let (pair, one, _two) = pair_with_three_spaces().await;
        let space = one.charter.space;
        let files = pair
            .member
            .host
            .sync_files(VAULT_ID)
            .expect("sync files")
            .space(&space);
        assert!(files.space_directory().exists());
        assert!(files.record_path().exists());
        // The ended join was saved, and the device stopped before the purge ran.
        end_join(&pair.member, space).await;
        pair.member.host.0.take_applied();
        pair.member.pass().await;
        assert!(
            pair.member.host.0.take_applied().contains("projects"),
            "open views are told the space's rows are gone"
        );
        assert!(!holds_space(&pair.member, space).await);
        assert!(!files.record_path().exists());
        assert!(!files.space_directory().exists());
        assert_eq!(pair.member.count("projects", "one").await, 0);
        assert!(
            pair.member
                .runtime
                .space_statuses()
                .iter()
                .all(|status| status.space != space)
        );
        // A purge with nothing left to remove succeeds again.
        pair.member.pass().await;
        assert_eq!(pair.member.status().state(), SyncState::Idle);
    });
}

/// An enrolled pair whose shared space holds an inherit child space founded on folder `folder-a`,
/// settled so the member records both. Returns the pair, the parent, and the child.
async fn pair_with_bound_child() -> (Pair, SpaceId, SpaceId) {
    let pair = Pair::enrolled().await;
    pair.coordinator.add_project("one", 0).await;
    sqlx::query(
        "INSERT INTO notes_folders (id, project_id, name, created_time, last_edited_time)
         VALUES ('folder-a', 'one', 'folder-a', ?1, ?1)",
    )
    .bind(TIMESTAMP)
    .execute(&pair.coordinator.pool)
    .await
    .expect("insert a notes folder");
    pair.settle().await;
    let parent = pair.share("one").await.charter.space;
    pair.settle().await;
    let answer = pair
        .coordinator
        .runtime
        .request_child_space(
            ganbaru_sync_contracts::ScopeRoot {
                kind: ganbaru_sync_contracts::ScopeKind::NotesFolder,
                key: ganbaru_sync_contracts::RowKey::new("folder-a").expect("row key"),
            },
            parent,
            SpaceMembership::Inherit,
            ChildSpaces::released(),
        )
        .expect("request a child space");
    pair.coordinator.pass().await;
    let child = answer
        .await
        .expect("founding answered")
        .expect("found the child space")
        .charter
        .space;
    pair.settle().await;
    assert_eq!(
        recorded_membership(&pair.member, child).await,
        Some((parent, "inherit".to_string())),
        "the member records the child its parent's log binds"
    );
    (pair, parent, child)
}

/// Records on `device` a space `space` under `parent` that only a bind names, as a grandchild
/// whose charter never arrived.
async fn record_bound_space(device: &Device, space: SpaceId, parent: SpaceId) {
    sqlx::query(
        "INSERT INTO sync_spaces
            (space_id, vault_id, kind, parent_space_id, membership, created_at_ms)
         SELECT ?, vault_id, 'shared', space_id, 'explicit', 0 FROM sync_spaces
         WHERE space_id = ?",
    )
    .bind(space.as_bytes().as_slice())
    .bind(parent.as_bytes().as_slice())
    .execute(&device.pool)
    .await
    .expect("record a bound space");
}

/// Stores an open join of `space` on `device`, as a join of the space through its own
/// invitation that still waits.
async fn open_join(device: &Device, space: SpaceId) {
    use ganbaru_collaboration::{CollaborationRecords, InvitationId, JoinRecord, JoinStatus};
    let record = JoinRecord {
        invitation: InvitationId::generate().expect("invitation id"),
        device: device.host.device_id().expect("device id"),
        space,
        charter: [0x43; 32],
        scope: None,
        enroll_by_ms: i64::MAX,
        status: JoinStatus::Waiting,
    };
    let mut records = CollaborationRecords::default();
    records.joins.insert(record.invitation, record);
    crate::service::join::save_records(&device.pool, &records)
        .await
        .expect("save the open join");
}

#[test]
fn a_left_parent_is_purged_with_the_child_spaces_its_log_binds() {
    block_on(|| async {
        let (pair, parent, child) = pair_with_bound_child().await;
        let grandchild = SpaceId::from_bytes([0x5a; 16]);
        record_bound_space(&pair.member, grandchild, child).await;
        // The child's row alone would make the engine refuse the parent with HasChildren.
        end_join(&pair.member, parent).await;
        pair.member.pass().await;
        assert!(!holds_space(&pair.member, parent).await);
        assert_eq!(recorded_membership(&pair.member, child).await, None);
        assert_eq!(recorded_membership(&pair.member, grandchild).await, None);
        assert_eq!(shared_space_count(&pair.member).await, 0);
        let status = pair
            .member
            .runtime
            .space_statuses()
            .into_iter()
            .find(|status| status.space == parent);
        assert!(status.is_none_or(|status| status.purge_refusal.is_none()));
    });
}

#[test]
fn a_child_an_open_join_keeps_stays_with_every_space_below_it() {
    block_on(|| async {
        let (pair, parent, child) = pair_with_bound_child().await;
        let grandchild = SpaceId::from_bytes([0x5b; 16]);
        record_bound_space(&pair.member, grandchild, child).await;
        open_join(&pair.member, child).await;
        end_join(&pair.member, parent).await;
        pair.member.pass().await;
        assert!(holds_space(&pair.member, parent).await);
        assert_eq!(
            recorded_membership(&pair.member, child).await,
            Some((parent, "inherit".to_string()))
        );
        assert_eq!(
            recorded_membership(&pair.member, grandchild).await,
            Some((child, "explicit".to_string())),
            "a space below a kept child is kept with it"
        );
        assert_eq!(
            space_status(&pair.member, parent).purge_refusal,
            Some(ganbaru_sync::PurgeRefusal::HasChildren)
        );
    });
}

#[test]
fn a_purge_interrupted_after_a_child_is_finished_from_the_parent() {
    block_on(|| async {
        let (pair, parent, child) = pair_with_bound_child().await;
        let files = pair.member.host.sync_files(VAULT_ID).expect("sync files");
        let child_files = files.space(&child);
        child_files.create_directory().expect("child directory");
        std::fs::write(child_files.outbox_path(), b"[]").expect("child outbox");
        // The crash came after the child's engine purge committed and before its files went.
        {
            let mut conn = pair.member.pool.acquire().await.expect("acquire");
            let personal = ganbaru_sync::local::space_context(&mut conn, VAULT_ID)
                .await
                .expect("personal space")
                .expect("personal context");
            Engine::vault()
                .purge_space(
                    &mut conn,
                    &SpaceContext {
                        space: child,
                        person_key: personal.person_key,
                    },
                    pair.member.id(),
                )
                .await
                .expect("purge the child")
                .expect("the child purges");
        }
        assert!(child_files.space_directory().exists());
        end_join(&pair.member, parent).await;
        pair.member.pass().await;
        assert!(!holds_space(&pair.member, parent).await);
        assert!(!child_files.space_directory().exists());
        assert!(!files.space(&parent).space_directory().exists());
        // Another pass with nothing left to remove succeeds.
        pair.member.pass().await;
        assert_eq!(shared_space_count(&pair.member).await, 0);
    });
}

/// The scope root of the project row `key`.
fn project_root(key: &str) -> ganbaru_sync_contracts::ScopeRoot {
    ganbaru_sync_contracts::ScopeRoot {
        kind: ganbaru_sync_contracts::ScopeKind::Project,
        key: ganbaru_sync_contracts::RowKey::new(key).expect("project row key"),
    }
}
