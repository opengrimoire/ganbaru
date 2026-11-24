//! Two replicas, a coordinator and a linked computer, over an in-memory dialer: the pass
//! converges every space, leaves an idle space alone, stops a space that closed or removed the
//! device, keeps a failing or unreadable space from the others and from the personal schedule,
//! and never offers a space that does not show the coordinator.

use super::install_shared_charter;
use crate::assets::{AssetStore, ContentAddressedStore};
use crate::authority::{self, read_admin_key};
use crate::recovery::RecoveryRestorers;
use crate::service::host::SyncHost;
use crate::service::status::{SyncState, SyncStatusView};
use crate::service::transport::{DialFuture, SyncDialer};
use crate::service::{Next, ServiceState, SyncRuntime, acquire, ensure_device_key, sync_hub};
use crate::writer::{MemoryKeyStore, SyncKeyStore};
use ganbaru_contacts::{PersonKeyPair, PersonPublicKey};
use ganbaru_db::DatabasePoolRegistry;
use ganbaru_handoff::pairing::{Enrollment, PairingManager, encode_certificate};
use ganbaru_handoff::protocol::{self, ControlMessage, DeviceKind};
use ganbaru_sync::{Engine, SpaceContext};
use ganbaru_sync_contracts::{OrderKey, SignedCharter, SpaceId, sign_charter};
use sqlx::SqlitePool;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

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

fn person() -> PersonKeyPair {
    PersonKeyPair::from_seed(&[7; 32]).expect("test person seed")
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

/// The coordinator as the dialer of the linked device reaches it: each request goes to the
/// coordinator's hub, and the coordinator runs a pass whenever the hub asks for one.
struct HubDialer {
    device: Device,
    dialed: Arc<Mutex<Vec<Dialed>>>,
    /// A space whose requests fail before they reach the hub.
    unreachable: Arc<Mutex<Option<String>>>,
}

impl SyncDialer for HubDialer {
    fn coordinator<'a>(
        &'a self,
        _manager: &'a PairingManager,
        message: ControlMessage,
    ) -> DialFuture<'a> {
        Box::pin(async move {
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
            let response = hub.respond_paired(VAULT_ID, message);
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
        Ok(self.0.keys.clone())
    }

    fn engine(&self) -> Result<Engine, String> {
        Ok(Engine::vault())
    }

    fn dialer(&self) -> Arc<dyn SyncDialer> {
        self.0.dialer.clone()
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
        let person = person();
        Ok((person.public_key() == *public_key).then_some(person))
    }

    async fn create_identity(&self, _pool: &SqlitePool) -> Result<bool, String> {
        Ok(false)
    }

    async fn assert_converted(&self, _pool: &SqlitePool) -> Result<(), String> {
        Ok(())
    }

    async fn repair_notes(&self, _pool: &SqlitePool) -> Result<Vec<String>, String> {
        Ok(Vec::new())
    }

    fn request_person_key(&self) {}

    fn emit_status(&self, _view: &SyncStatusView) {}

    fn emit_applied(&self, _tables: Vec<String>) {}

    fn device_id(&self) -> Result<String, String> {
        Ok(self.0.device_id.clone())
    }

    fn active_vault_id(&self) -> Result<String, String> {
        Ok(VAULT_ID.to_string())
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
}

impl Device {
    /// A device with a migrated vault that holds the test person identity.
    async fn new(device_id: &str, dialer: Arc<dyn SyncDialer>) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "ganbaru-space-pass-{device_id}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("vault")).expect("create vault directory");
        std::fs::create_dir_all(root.join("config")).expect("create config directory");
        let pairing = PairingManager::default();
        pairing
            .initialize(root.join("config"), device_id.to_string())
            .expect("initialize pairing");
        let host = TestHost(Arc::new(HostParts {
            root,
            device_id: device_id.to_string(),
            pairing,
            pools: DatabasePoolRegistry::default(),
            keys: Arc::default(),
            dialer,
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
        .bind(person().public_key().to_text())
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
        }
    }

    async fn pass(&self) {
        self.pass_next().await;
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
            "INSERT INTO projects (id, name, created_at, updated_at, order_key)
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(id)
        .bind(id)
        .bind(TIMESTAMP)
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

/// A coordinator and a computer linked to it, with what the computer dialed.
struct Pair {
    coordinator: Device,
    member: Device,
    dialed: Arc<Mutex<Vec<Dialed>>>,
    unreachable: Arc<Mutex<Option<String>>>,
}

impl Pair {
    /// Links the two devices and runs passes until the member holds the personal space.
    async fn linked() -> Self {
        let coordinator = Device::new(COORDINATOR, Arc::new(NoDialer)).await;
        let dialed: Arc<Mutex<Vec<Dialed>>> = Arc::default();
        let unreachable: Arc<Mutex<Option<String>>> = Arc::default();
        let member = Device::new(
            MEMBER,
            Arc::new(HubDialer {
                device: coordinator.clone(),
                dialed: dialed.clone(),
                unreachable: unreachable.clone(),
            }),
        )
        .await;
        let now = i64::try_from(crate::now_ms().expect("clock")).expect("clock range");
        let invitation = coordinator
            .host
            .pairing()
            .create_invitation(
                "127.0.0.1:9".parse().expect("endpoint"),
                VAULT_ID.to_string(),
                protocol::test_compatibility(),
                now,
            )
            .expect("create invitation");
        let certificate = member.host.pairing().certificate().expect("certificate");
        let device_key = ensure_device_key(&member.host, VAULT_ID)
            .await
            .expect("member device key");
        coordinator
            .host
            .pairing()
            .enroll_peer(
                Enrollment {
                    invitation_id: &invitation.invitation_id,
                    secret: &invitation.secret,
                    vault_id: VAULT_ID,
                    device_id: MEMBER,
                    device_label: "Laptop",
                    device_kind: DeviceKind::Computer,
                    certificate_b64: &encode_certificate(&certificate),
                    sync_device_key: &protocol::encode_sync_device_key(&device_key),
                    sync_admin_key: None,
                },
                now,
            )
            .expect("enroll member");
        coordinator.pass().await;
        let charter = coordinator
            .runtime
            .pairing_charter()
            .expect("pairing charter")
            .expect("the coordinator founded the personal space");
        member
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
        let pair = Self {
            coordinator,
            member,
            dialed,
            unreachable,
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

    /// Founds a shared space rooted at `project` on the coordinator and installs its charter
    /// on the member once the member's personal log holds the bind.
    async fn share(&self, project: &str) -> SignedCharter {
        let answer = self
            .coordinator
            .runtime
            .request_shared_space(project.to_string())
            .expect("request shared space");
        self.coordinator.pass().await;
        let charter = answer
            .await
            .expect("founding answered")
            .expect("found shared space");
        for _ in 0..SETTLE_ROUNDS {
            self.member.pass().await;
            if install_shared_charter(&self.member.host, &charter)
                .await
                .expect("install shared charter")
            {
                return charter;
            }
        }
        panic!("the member never held the bind of {project}");
    }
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
    let pair = Pair::linked().await;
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
            let admin = read_admin_key(keys.as_ref(), VAULT_ID, &SpaceId::personal(VAULT_ID))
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
                MEMBER,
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
fn a_space_without_the_coordinator_is_never_offered() {
    block_on(|| async {
        let (pair, one, two) = pair_with_three_spaces().await;

        // A space this device holds whose charter names another anchor, and no log yet.
        let mut elsewhere = one.charter.clone();
        elsewhere.anchor_device_id = "device-elsewhere".to_string();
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
            Engine::vault()
                .install_charter(
                    &mut conn,
                    &SpaceContext {
                        space,
                        person_key: person().public_key(),
                    },
                    &elsewhere,
                )
                .await
                .expect("install charter");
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
