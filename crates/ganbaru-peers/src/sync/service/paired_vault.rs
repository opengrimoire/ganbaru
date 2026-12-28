//! Paired vault of the idle ledger: a phone enrolled with a served coordinator, whose service
//! passes run one at a time while the hub counts the requests it answers.

use super::SyncRuntime;
use crate::sync::domains::SyncDomains;
use crate::sync::host::HeadlessHost;
use crate::sync::hub::{HubContact, HubVault, OpenHubVault, SyncHub};
use crate::sync::lan::pairing::{PairingManager, PinnedCharter};
use crate::sync::lan::transport::test_pair::LocalPair;
use crate::sync::status::SyncState;
use ganbaru_contacts::PersonKeyPair;
use ganbaru_db::DatabasePoolRegistry;
use ganbaru_sync::{Engine, SpaceContext, local};
use ganbaru_sync_contracts::{
    AdminKeyPair, DeviceKeyPair, DeviceKind, DevicePublicKey, RecoverySeed, SignedCharter, SpaceId,
};
use ganbaru_sync_replica::assets::{AssetStore, ContentAddressedStore};
use ganbaru_sync_replica::authority::{self, AnchorKeys, Enrollment, Founding, ensure_charter};
use ganbaru_sync_replica::now_ms;
use ganbaru_sync_replica::service::test_support::{PassEnd, ServicePasses};
use ganbaru_sync_replica::service::{HeadlessPass, ensure_device_key, headless_pass_with};
use ganbaru_sync_replica::writer::{
    ActiveWriter, FileKeyStore, SuccessorPlan, SyncFiles, create_writer,
};
use ganbaru_vault::process_managers::ProcessManagers;
use ganbaru_vault::test_support::TestDirectory;
use sqlx::SqlitePool;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;
use tokio::sync::watch;

pub(crate) const VAULT_ID: &str = "vault-1";

/// Long enough for a pass over a local hub, short enough to fail a stuck test quickly.
pub(crate) const PASS_WAIT: Duration = Duration::from_secs(30);

/// Seed of the recovery kit the test anchor founds its space with.
pub(crate) const RECOVERY_SEED: [u8; 32] = [10; 32];

/// The device id the pairing identity under `config_dir` derives.
pub(crate) fn installation_device(config_dir: &Path) -> String {
    ganbaru_sync_network::pairing::ensure_device_identity(config_dir).expect("device id")
}

/// The TLS certificate fingerprint of the pairing identity under `config_dir`.
pub(crate) fn installation_fingerprint(config_dir: &Path) -> [u8; 32] {
    let manager = PairingManager::default();
    manager
        .initialize(config_dir.to_path_buf())
        .expect("open pairing identity");
    ganbaru_sync_contracts::tls_fingerprint(&manager.certificate().expect("certificate"))
}

pub(crate) async fn insert_identity(pool: &SqlitePool, person: &PersonKeyPair) {
    sqlx::query(
        "INSERT INTO contacts_local_identity
            (singleton, public_key, created_at)
         VALUES (1, ?, '2026-01-01T00:00:00Z')",
    )
    .bind(person.public_key().to_text())
    .execute(pool)
    .await
    .expect("insert person identity");
}

pub(crate) async fn insert_note(pool: &SqlitePool, id: &str) {
    sqlx::query("INSERT INTO quick_notes (id, title, order_key) VALUES (?, 'Note', 'a0')")
        .bind(id)
        .execute(pool)
        .await
        .expect("insert quick note");
}

/// The anchor keys of the coordinator.
pub(crate) fn anchor_keys() -> AnchorKeys {
    AnchorKeys {
        device: DeviceKeyPair::from_seed(&[8; 32]).expect("anchor device key"),
        admin: AdminKeyPair::from_seed(&[9; 32]).expect("anchor admin key"),
        recovery: RecoverySeed::from_bytes(RECOVERY_SEED)
            .public_keys()
            .expect("recovery kit keys"),
    }
}

/// The founded space of a coordinator vault and the writer its anchor seals with.
pub(crate) struct HubSpace {
    pub(super) coordinator: String,
    pub(super) ctx: SpaceContext,
    pub(super) charter: SignedCharter,
    pub(super) writer: ActiveWriter,
}

impl HubSpace {
    /// Enrolls the phone of `config_dir` with `device_key` through the anchor's writer.
    pub(crate) async fn enroll_phone(
        &mut self,
        pool: &SqlitePool,
        config_dir: &Path,
        device_key: DevicePublicKey,
    ) {
        self.enroll(
            pool,
            Enrollment {
                device_id: installation_device(config_dir),
                device_key,
                tls_fingerprint: installation_fingerprint(config_dir),
                label: "Phone".to_string(),
                device_kind: DeviceKind::Mobile,
            },
        )
        .await;
    }

    /// Enrolls the device `enrollment` names through the anchor's writer.
    pub(crate) async fn enroll(&mut self, pool: &SqlitePool, enrollment: Enrollment) {
        let mut conn = pool.acquire().await.expect("hub connection");
        authority::enroll(
            &Engine::vault(),
            &mut conn,
            &self.ctx,
            &anchor_keys().admin,
            &mut self.writer.local(),
            enrollment,
            now_ms().expect("clock"),
        )
        .await
        .expect("enroll the device");
    }
}

/// A coordinator vault at `directory`, founded with the coordinator as its anchor and
/// holding a note the anchor sealed.
pub(crate) async fn hub_vault(
    directory: &Path,
    desktop_config: &Path,
    registry: &DatabasePoolRegistry,
    person: &PersonKeyPair,
) -> (SqlitePool, HubSpace) {
    ganbaru_db::test_support::write_migrated_database(directory.join("ganbaru.sqlite"))
        .await
        .expect("write hub vault database");
    let pool = registry
        .connect_path(directory.join("ganbaru.sqlite"))
        .await
        .expect("migrate hub vault");
    insert_identity(&pool, person).await;
    let now = now_ms().expect("clock");
    let mut conn = pool.acquire().await.expect("hub connection");
    let engine = Engine::vault();
    engine
        .init_space(&mut conn, VAULT_ID, now)
        .await
        .expect("initialize hub space");
    let ctx = local::space_context(&mut conn, VAULT_ID)
        .await
        .expect("read hub space")
        .expect("hub space context");
    let coordinator = installation_device(desktop_config);
    let anchor = anchor_keys();
    let founding = Founding {
        device_id: &coordinator,
        tls_fingerprint: installation_fingerprint(desktop_config),
        discovery_key: [7; ganbaru_sync_network::protocol::DISCOVERY_KEY_BYTES],
        person,
        now_ms: now,
    };
    let charter = ensure_charter(&engine, &mut conn, &ctx, &anchor, &founding)
        .await
        .expect("found hub space");
    let mut writer = create_writer(
        &SyncFiles::new(directory.join("sync"), VAULT_ID)
            .expect("hub sync files")
            .space(&SpaceId::personal(VAULT_ID)),
        &FileKeyStore::new(
            directory.join("keys"),
            coordinator.clone(),
            ganbaru_vault::key_protection::test_wrapper(),
        ),
        SuccessorPlan::default(),
        &anchor.device,
        &coordinator,
        now,
    )
    .expect("create hub writer");
    drop(conn);
    insert_note(&pool, "note-hub").await;
    let mut conn = pool.acquire().await.expect("hub connection");
    let seq = engine
        .seal(&mut conn, &ctx, &mut writer.local(), now)
        .await
        .expect("seal hub note")
        .last_seq
        .expect("sealed hub operations");
    writer.committed(seq).expect("record hub commit");
    (
        pool,
        HubSpace {
            coordinator,
            ctx,
            charter,
            writer,
        },
    )
}

/// A hub over `pool` that adds each request it answers to `requests`: it opens its vault once per
/// request.
pub(crate) fn counting_hub(
    pool: SqlitePool,
    assets: PathBuf,
    device_id: &str,
    requests: Arc<AtomicUsize>,
) -> SyncHub {
    let assets: Arc<dyn AssetStore> = Arc::new(ContentAddressedStore::new(assets));
    let device_id = device_id.to_string();
    let open: OpenHubVault = Arc::new(move || {
        requests.fetch_add(1, Ordering::SeqCst);
        let pool = pool.clone();
        let device_id = device_id.clone();
        let assets = Arc::clone(&assets);
        Box::pin(async move {
            Ok(Some(HubVault {
                pool,
                vault_id: VAULT_ID.to_string(),
                assets,
                quarantined: std::collections::BTreeSet::new(),
                device_id,
            }))
        })
    });
    let contact = HubContact {
        members: vec![ganbaru_sync_network::protocol::MemberEndpoint {
            device_id: "device-hub".to_string(),
            endpoint: "192.168.1.20:43821".to_string(),
            observed_ms: 1,
        }],
    };
    SyncHub::new(open, watch::Sender::new(0))
        .with_contact(Arc::new(move |_: &str| Ok(contact.clone())))
}

/// Makes the synced vault active on the phone with a note of its own and the hub's charter, as
/// the vault bundle delivers it, and stores the person key where the phone keeps it.
pub(crate) async fn phone_vault(
    config_dir: &Path,
    person: &PersonKeyPair,
    person_pkcs8: &[u8],
    charter: &SignedCharter,
) -> PathBuf {
    let database = ganbaru_vault::test_support::activate_test_vault(
        config_dir,
        &config_dir.join("vault"),
        VAULT_ID,
        &installation_device(config_dir),
    )
    .expect("activate phone vault");
    ganbaru_db::test_support::write_migrated_database(&database)
        .await
        .expect("write phone vault database");
    let registry = DatabasePoolRegistry::default();
    let pool = registry
        .connect_path(&database)
        .await
        .expect("migrate phone vault");
    insert_identity(&pool, person).await;
    insert_note(&pool, "note-phone").await;
    let engine = Engine::vault();
    let mut conn = pool.acquire().await.expect("phone connection");
    engine
        .init_space(&mut conn, VAULT_ID, now_ms().expect("clock"))
        .await
        .expect("initialize phone space");
    let ctx = local::space_context(&mut conn, VAULT_ID)
        .await
        .expect("read phone space")
        .expect("phone space context");
    engine
        .install_charter(&mut conn, &ctx, charter)
        .await
        .expect("install the hub charter");
    drop(conn);
    drop(pool);
    registry.close_all().await.expect("close phone pools");
    let key_path = ganbaru_people::keys::person_key_path_in(config_dir, VAULT_ID);
    ganbaru_people::keys::write_key_file(
        ganbaru_vault::key_protection::test_wrapper().as_ref(),
        &key_path,
        VAULT_ID,
        person_pkcs8,
    )
    .expect("store person key");
    database
}

/// A phone enrolled with a coordinator serving `hub_pool`, after the passes that pushed its writer.
pub(crate) struct EnrolledPhone {
    _hub_directory: TestDirectory,
    hub_registry: DatabasePoolRegistry,
    pub(super) hub_pool: SqlitePool,
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) hub_space: HubSpace,
    _pair: LocalPair,
    pub(super) config_dir: PathBuf,
    pub(super) phone_database: PathBuf,
}

/// A phone enrolled with a coordinator that adds each request it answers to `requests`.
pub(crate) async fn enrolled_phone_counting(
    label: &str,
    requests: Arc<AtomicUsize>,
) -> EnrolledPhone {
    let (person_pkcs8, person) = PersonKeyPair::generate().expect("person key");
    let hub_directory = TestDirectory::new(label);
    let hub_registry = DatabasePoolRegistry::default();
    let desktop_root = TestDirectory::new("headless-desktop");
    let (hub_pool, mut hub_space) = hub_vault(
        hub_directory.path(),
        desktop_root.path(),
        &hub_registry,
        &person,
    )
    .await;
    let pair = LocalPair::start_with_hub_charter(
        desktop_root,
        Some(counting_hub(
            hub_pool.clone(),
            hub_directory.path().join("assets"),
            &hub_space.coordinator,
            requests,
        )),
        PinnedCharter {
            charter: ganbaru_sync_network::protocol::encode_sync_charter(&hub_space.charter),
            person_key: person.public_key().to_text(),
        },
    )
    .await;
    pair.enroll().await;
    let config_dir = pair.phone_config_dir().to_path_buf();
    let phone_database = phone_vault(&config_dir, &person, &person_pkcs8, &hub_space.charter).await;
    let phone_key = ensure_device_key(&open_host(&config_dir), VAULT_ID)
        .await
        .expect("phone device key");
    hub_space
        .enroll_phone(&hub_pool, &config_dir, phone_key)
        .await;
    for label in ["the priming pass", "the enrolled pass"] {
        let pass = run_pass(&config_dir, label).await;
        assert_eq!(pass.status.state(), SyncState::Idle, "{:?}", pass.status);
    }
    EnrolledPhone {
        _hub_directory: hub_directory,
        hub_registry,
        hub_pool,
        hub_space,
        _pair: pair,
        config_dir,
        phone_database,
    }
}

impl EnrolledPhone {
    pub(crate) async fn close(self) {
        drop(self.hub_pool);
        self.hub_registry
            .close_all()
            .await
            .expect("close hub pools");
    }
}

/// A host of the vault active in `config_dir` that serves the test domains.
pub(crate) fn open_host(config_dir: &Path) -> HeadlessHost {
    open_host_with(config_dir, &crate::test_support::SYNC_DOMAINS)
}

/// A host of the vault active in `config_dir` that serves `domains`.
fn open_host_with(config_dir: &Path, domains: &'static SyncDomains) -> HeadlessHost {
    HeadlessHost::open_with(
        config_dir,
        &ProcessManagers::for_tests(),
        crate::test_support::vault_pools(),
        domains,
        crate::test_support::APP_VERSION,
    )
    .expect("open headless host")
}

pub(crate) async fn run_pass(config_dir: &Path, label: &str) -> HeadlessPass {
    try_pass(config_dir, label)
        .await
        .unwrap_or_else(|error| panic!("{label}: {error}"))
}

pub(crate) async fn try_pass(config_dir: &Path, label: &str) -> Result<HeadlessPass, String> {
    let live = Mutex::new(Weak::new());
    let gate = tokio::sync::Mutex::new(());
    let host = open_host(config_dir);
    tokio::time::timeout(
        PASS_WAIT,
        headless_pass_with(async { Ok(host) }, &live, &gate, PASS_WAIT),
    )
    .await
    .unwrap_or_else(|_| panic!("{label} finishes"))
}

/// How one service pass ended.
#[derive(Debug, Clone, Copy)]
pub struct LedgerPass {
    /// What the service loop waits for next.
    pub end: PassEnd,
    /// Whether the status changed, which the app host emits to its windows.
    pub status_changed: bool,
}

/// The passes of one service run of `host`, with the status of each compared to the last.
pub struct LedgerService {
    host: HeadlessHost,
    runtime: SyncRuntime,
    passes: ServicePasses,
}

impl LedgerService {
    /// A service run of the vault active in `config_dir` that serves `domains` and has not run a
    /// pass.
    pub fn open(config_dir: &Path, domains: &'static SyncDomains) -> Self {
        let runtime = SyncRuntime::default();
        Self {
            host: open_host_with(config_dir, domains),
            passes: ServicePasses::new(&runtime),
            runtime,
        }
    }

    /// Tells the service whether the app is in the foreground.
    pub fn set_foreground(&self, visible: bool) {
        self.runtime.set_foreground(visible);
    }

    /// Runs the next pass.
    pub async fn pass(&mut self) -> LedgerPass {
        let before = self.runtime.status().expect("status before the pass");
        let end = tokio::time::timeout(PASS_WAIT, self.passes.pass(&self.host, &self.runtime))
            .await
            .expect("the pass finishes");
        let after = self.runtime.status().expect("status after the pass");
        LedgerPass {
            end,
            status_changed: before != after,
        }
    }

    /// Whether a commit after the last pass leaves the service loop waiting.
    pub async fn commit_quiet(&self) -> bool {
        self.passes.commit_quiet(&self.host).await
    }
}

/// A phone enrolled with a coordinator that serves it over the loopback listener.
pub struct PairedVault {
    phone: EnrolledPhone,
    requests: Arc<AtomicUsize>,
    domains: &'static SyncDomains,
}

impl PairedVault {
    /// Pairs and enrolls the phone and runs the passes that push its first writer. The service
    /// runs of the phone serve `domains`.
    pub async fn open(label: &str, domains: &'static SyncDomains) -> Self {
        let requests = Arc::new(AtomicUsize::new(0));
        let phone = enrolled_phone_counting(label, Arc::clone(&requests)).await;
        Self {
            phone,
            requests,
            domains,
        }
    }

    /// The vault connection the phone's passes and its other background owners share.
    pub async fn pool(&self) -> SqlitePool {
        crate::test_support::vault_pools()
            .connect_path(&self.phone.phone_database)
            .await
            .expect("open phone vault")
    }

    /// The id the phone's pairing identity derives.
    pub fn device_id(&self) -> String {
        installation_device(&self.phone.config_dir)
    }

    /// A service run of the phone.
    pub fn service(&self) -> LedgerService {
        LedgerService::open(&self.phone.config_dir, self.domains)
    }

    /// How many requests the hub answered so far. Each one is a network round trip.
    pub fn round_trips(&self) -> usize {
        self.requests.load(Ordering::SeqCst)
    }

    /// Closes the vaults of both devices.
    pub async fn close(self) {
        crate::test_support::vault_pools()
            .close_path(&self.phone.phone_database)
            .await
            .expect("close phone vault");
        self.phone.close().await;
    }
}
