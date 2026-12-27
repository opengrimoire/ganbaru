//! Epochs a relay and the chain disagree on, and passes a rotation overtakes: a running pass seals
//! nothing once a rotation committed, only the anchor moves the relay back and pushes nothing in
//! that pass, a lagging admin or an anchor replaced by a later one leaves the relay alone, a
//! removal without its epoch blocks every repair, a demoted admin and a zero catch-up window lock
//! nobody out, and no epoch is registered past a wrong record (security invariants 5, 8, and 15).

use super::epoch::{entry_after, entry_of, records_of, settled};
use super::*;
use ganbaru_sync::Engine;
use ganbaru_sync_contracts::SpaceId;
use ganbaru_sync_network::protocol::relay::MAX_RELAY_EPOCH_ENTRY_BYTES;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::watch;

/// Bytes to the relay after which a [`Gate`] closes: past every request of a pass but the first
/// page or chunk of content.
const GATE_BYTES: usize = 100_000;

/// A proxy to a relay that holds back the relay's answers once the device sent content.
struct Gate {
    target: RelayTarget,
    closed: watch::Receiver<bool>,
    control: Arc<watch::Sender<bool>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Gate {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Gate {
    async fn before(relay: &TestRelay) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind gate");
        let address = listener.local_addr().expect("gate address");
        let upstream = relay.target.endpoints[0].clone();
        let (control, closed) = watch::channel(false);
        let control = Arc::new(control);
        let closing = Arc::clone(&control);
        let sent = Arc::new(AtomicUsize::new(0));
        let task = tokio::spawn(async move {
            while let Ok((client, _)) = listener.accept().await {
                let server = tokio::net::TcpStream::connect(&upstream)
                    .await
                    .expect("reach the relay");
                let (mut from_client, mut to_client) = client.into_split();
                let (mut from_server, mut to_server) = server.into_split();
                let (control, sent) = (Arc::clone(&closing), Arc::clone(&sent));
                tokio::spawn(async move {
                    let mut buffer = vec![0; 16 * 1024];
                    while let Ok(len @ 1..) = from_client.read(&mut buffer).await {
                        let before = sent.fetch_add(len, Ordering::SeqCst);
                        if before < GATE_BYTES && before + len >= GATE_BYTES {
                            control.send_replace(true);
                        }
                        if to_server.write_all(&buffer[..len]).await.is_err() {
                            break;
                        }
                    }
                });
                let mut gate = closing.subscribe();
                tokio::spawn(async move {
                    let mut buffer = vec![0; 16 * 1024];
                    while let Ok(len @ 1..) = from_server.read(&mut buffer).await {
                        gate.wait_for(|closed| !closed).await.expect("gate");
                        if to_client.write_all(&buffer[..len]).await.is_err() {
                            break;
                        }
                    }
                });
            }
        });
        Self {
            target: RelayTarget {
                endpoints: vec![address.to_string()],
                certificate_fingerprint: relay.target.certificate_fingerprint,
            },
            closed,
            control,
            task,
        }
    }

    async fn reached(&mut self) {
        tokio::time::timeout(
            Duration::from_secs(60),
            self.closed.wait_for(|closed| *closed),
        )
        .await
        .expect("the device sends content")
        .expect("gate");
    }

    fn open(&self) {
        self.control.send_replace(false);
    }
}

/// What a running pass uses of a device, apart from the device, which the test changes meanwhile.
struct Running {
    engine: Engine,
    pool: sqlx::SqlitePool,
    ctx: ganbaru_sync::SpaceContext,
    device_id: String,
    keys: Arc<SpaceKeys>,
    assets: Arc<dyn AssetStore>,
    records: RecordExchange,
    writers: BTreeSet<WriterId>,
    quarantined: BTreeSet<String>,
}

impl Running {
    fn of(keyed: &Keyed) -> Self {
        Self {
            engine: Engine::vault(),
            pool: keyed.replica.pool.clone(),
            ctx: keyed.replica.ctx.clone(),
            device_id: keyed.replica.device_id.clone(),
            keys: Arc::clone(&keyed.keys),
            assets: Arc::clone(&keyed.replica.assets),
            records: RecordExchange::default(),
            writers: keyed.replica.writer.own_writers(),
            quarantined: BTreeSet::new(),
        }
    }

    fn session<'a>(&'a self, admin: Option<&'a AdminKeyPair>) -> RelaySession<'a> {
        RelaySession {
            engine: &self.engine,
            pool: &self.pool,
            ctx: &self.ctx,
            own_device_id: &self.device_id,
            records: &self.records,
            holder: self.keys.as_ref(),
            admin,
            own_writers: &self.writers,
            quarantined: &self.quarantined,
            assets: Some(&self.assets),
            proposals: ProposalRole::Idle,
            limits: RelayLimits {
                max_bytes: MAX_EXCHANGE_BYTES,
                max_asset_bytes: UNMETERED_MAX_ASSET_BYTES,
                loopback: LoopbackPolicy::Allow,
            },
        }
    }
}

#[test]
fn a_rotation_between_two_pages_keeps_later_content_from_the_relay() {
    block_on(async {
        let relay = start_relay("relay-page-fence").await;
        let (mut hub_device, phone, tablet) = settled(&relay, "page-fence").await;
        for index in 0..LARGE_NOTES {
            let id = format!("large-note-{index}");
            seal_large_note(&mut hub_device.replica, &id, index).await;
        }
        let pool = relay_database(&relay).await;
        let writer = hub_device.replica.writer.id();
        let before = records_of(&pool, writer).await;
        let mut gate = Gate::before(&relay).await;
        let running = Running::of(&hub_device);
        let admin = hub_keys().admin;
        let target = gate.target.clone();
        let mut pass = RelayPass::default();
        let session = running.session(Some(&admin));
        let (ended, stored) = tokio::join!(session.pass(&target, &mut pass), async {
            gate.reached().await;
            remove_and_rotate(&mut hub_device, TABLET_DEVICE).await;
            hub_device.replica.seal_note("note-after-removal").await;
            gate.open();
            hub_device.replica.stored().await.get(&writer)
        });
        ended.expect("the pass ends without failure");
        assert!(pass.more, "{pass:?}");
        assert_eq!(pass.epoch, 1, "{pass:?}");
        let pushed = records_of(&pool, writer).await;
        assert!(pushed > before, "{pass:?}");
        let newest: i64 =
            sqlx::query_scalar("SELECT MAX(seq) FROM relay_records WHERE writer_id = ?")
                .bind(writer.as_bytes().as_slice())
                .fetch_one(&pool)
                .await
                .expect("newest record");
        assert!(
            u64::try_from(newest).expect("a sequence") + 1 < stored,
            "{newest} of {stored}: {pass:?}"
        );
        // The next pass takes everything under the new epoch, which the removed tablet never has.
        assert_eq!(hub_device.pass(&relay).await.registered, vec![2]);
        assert_eq!(tablet.pass(&relay).await.pulled, 0);
        assert_eq!(phone.pass(&relay).await.epoch, 2);
        pool.close().await;
        hub_device.close().await;
        phone.close().await;
        tablet.close().await;
    });
}

/// An asset store that hands control to the test from inside the second chunk read of a pass.
struct PausesBetweenChunks {
    inner: Arc<dyn AssetStore>,
    calls: AtomicUsize,
    hook: Mutex<Option<(oneshot::Sender<()>, mpsc::Receiver<()>)>>,
}

impl AssetStore for PausesBetweenChunks {
    fn holds(&self, asset: &AssetRef) -> Result<bool, AssetStoreError> {
        self.inner.holds(asset)
    }

    fn presence(&self, asset: &AssetRef) -> Result<bool, AssetStoreError> {
        self.inner.presence(asset)
    }

    fn read_chunk(
        &self,
        asset: &AssetRef,
        offset: u32,
        max_len: usize,
    ) -> Result<Vec<u8>, AssetStoreError> {
        if self.calls.fetch_add(1, Ordering::SeqCst) == 1
            && let Some((paused, resume)) = self.hook.lock().expect("hook").take()
        {
            paused.send(()).expect("signal the pause");
            resume
                .recv_timeout(Duration::from_secs(60))
                .expect("the test resumes the pass");
        }
        self.inner.read_chunk(asset, offset, max_len)
    }

    fn stage(&self, asset: &AssetRef) -> Result<StagedAsset, AssetStoreError> {
        self.inner.stage(asset)
    }

    fn commit(&self, staged: StagedAsset) -> Result<(), AssetStoreError> {
        self.inner.commit(staged)
    }
}

#[test]
fn a_rotation_between_two_asset_chunks_ends_the_upload() {
    block_on(async {
        let relay = start_relay("relay-chunk-fence").await;
        let (mut hub_device, phone, tablet) = settled(&relay, "chunk-fence").await;
        add_note(&mut *acquire(&hub_device.replica.pool).await, "note-image").await;
        let image = png(RELAY_ASSET_CHUNK_BYTES * 2 + 17, 5);
        hub_device.replica.add_image("note-image", 0, &image).await;
        hub_device.replica.seal().await;
        let (paused, on_pause) = oneshot::channel();
        let (resume, on_resume) = mpsc::channel();
        let mut running = Running::of(&hub_device);
        running.assets = Arc::new(PausesBetweenChunks {
            inner: Arc::clone(&hub_device.replica.assets),
            calls: AtomicUsize::new(0),
            hook: Mutex::new(Some((paused, on_resume))),
        });
        let admin = hub_keys().admin;
        let mut pass = RelayPass::default();
        let session = running.session(Some(&admin));
        let (ended, ()) = tokio::join!(session.pass(&relay.target, &mut pass), async {
            on_pause.await.expect("the pass pauses");
            remove_and_rotate(&mut hub_device, TABLET_DEVICE).await;
            resume.send(()).expect("resume the pass");
        });
        ended.expect("the pass ends without failure");
        assert!(pass.more, "{pass:?}");
        let pool = relay_database(&relay).await;
        let chunks: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM relay_assets")
            .fetch_one(&pool)
            .await
            .expect("count chunks");
        assert_eq!((chunks, pass.uploaded), (1, 0), "{pass:?}");
        pool.close().await;
        hub_device.close().await;
        phone.close().await;
        tablet.close().await;
    });
}

#[test]
fn a_rotation_between_two_checkpoint_chunks_ends_the_upload() {
    block_on(async {
        let relay = start_relay("relay-checkpoint-fence").await;
        let (mut hub_device, phone, tablet) = settled(&relay, "checkpoint-fence").await;
        let mut gate = Gate::before(&relay).await;
        let running = Running::of(&hub_device);
        let target = gate.target.clone();
        let bytes =
            vec![7; ganbaru_sync_network::protocol::relay::RELAY_CHECKPOINT_CHUNK_BYTES * 2 + 17];
        let session = running.session(None);
        let (ended, ()) = tokio::join!(session.upload_checkpoint(&target, &bytes), async {
            gate.reached().await;
            remove_and_rotate(&mut hub_device, TABLET_DEVICE).await;
            gate.open();
        });
        let error = ended.expect_err("the upload ends");
        assert_eq!(error.problem, RelayProblem::EpochUnsettled, "{error:?}");
        let pool = relay_database(&relay).await;
        let chunks: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM relay_checkpoint_chunks")
            .fetch_one(&pool)
            .await
            .expect("count chunks");
        assert_eq!(chunks, 1);
        pool.close().await;
        hub_device.close().await;
        phone.close().await;
        tablet.close().await;
    });
}

/// Registers the epoch after `at` with `access` and `entry`, as the holder of the credential of
/// epoch `at` can.
async fn register(
    relay: &TestRelay,
    keyed: &Keyed,
    at: u32,
    access: &RelayAccessKeyPair,
    entry: &[u8],
) {
    let own = keyed.access(at).await;
    let answer = register_with(relay, keyed.replica.ctx.space, (at, &own), access, entry).await;
    assert_eq!(answer, RelayResponse::EpochRegistered { epoch: at + 1 });
}

/// The relay's answer when the holder of `own`, the credential of epoch `at`, registers the epoch
/// after it with `access` and `entry`.
async fn register_with(
    relay: &TestRelay,
    space: SpaceId,
    (at, own): (u32, &RelayAccessKeyPair),
    access: &RelayAccessKeyPair,
    entry: &[u8],
) -> RelayResponse {
    let mut connection = Connection::open(&relay.target, space, LoopbackPolicy::Allow)
        .await
        .expect("connect");
    connection.hello().await.expect("hello");
    let signature = own.sign(RELAY_AUTH_DOMAIN, &connection.binding().auth_payload(at));
    let answer = connection
        .request(&RelayRequest::Auth {
            epoch: at,
            signature: encode_relay_bytes(&signature),
        })
        .await
        .expect("auth");
    assert!(matches!(answer, RelayResponse::Authenticated { .. }));
    let epoch = at + 1;
    let payload = connection.binding().epoch_payload(epoch);
    connection
        .request(&RelayRequest::RegisterEpoch {
            epoch,
            access_key: encode_relay_bytes(access.public_key().as_bytes()),
            entry: encode_relay_bytes(entry),
            signature: encode_relay_bytes(&access.sign(RELAY_EPOCH_DOMAIN, &payload)),
        })
        .await
        .expect("register")
}

/// Registers an epoch after `at` under a key only the caller of this function knows.
async fn squat(relay: &TestRelay, keyed: &Keyed, at: u32, entry: &[u8]) {
    let key = SpaceKey::generate(at + 1).expect("forged key");
    let access = key
        .relay_access_key(&keyed.replica.ctx.space)
        .expect("forged access");
    register(relay, keyed, at, &access, entry).await;
}

async fn set(pool: &sqlx::SqlitePool, statement: &'static str) {
    sqlx::query(statement)
        .execute(pool)
        .await
        .expect("change the relay");
}

async fn close_all(devices: [Keyed; 3]) {
    for device in devices {
        device.close().await;
    }
}

#[test]
fn invariant_15_a_lagging_admin_never_restores_a_removed_devices_credential() {
    block_on(async {
        let relay = start_relay("relay-lagging-repair").await;
        let (mut hub_device, phone, mut tablet) = settled(&relay, "lagging-repair").await;
        let (mut laptop, admin) =
            second_desktop(&mut hub_device, &relay, "lagging-repair-laptop").await;
        assert_eq!(pass_of(&laptop, &admin, &relay).await.problem, None);
        remove_and_rotate(&mut hub_device, TABLET_DEVICE).await;
        // A member that already holds epoch 2 registers it with the right key and a wrong record.
        let access = hub_device.access(2).await;
        register(&relay, &hub_device, 1, &access, &[7; 64]).await;
        let pool = relay_database(&relay).await;
        let genuine = {
            let mut conn = acquire(&hub_device.replica.pool).await;
            let replica = &hub_device.replica;
            replica
                .engine
                .key_epoch_entry(&mut conn, &replica.ctx, 2)
                .await
                .expect("read the record")
        };
        laptop.replica.seal_note("note-of-the-lagging-admin").await;
        let writer = laptop.replica.writer.id();
        let before = records_of(&pool, writer).await;
        for absent in [false, true] {
            if absent {
                set(
                    &pool,
                    "UPDATE relay_epochs SET entry = NULL WHERE epoch = 2",
                )
                .await;
            }
            let stopped = pass_of(&laptop, &admin, &relay).await;
            assert_eq!(
                (stopped.problem, stopped.repaired, stopped.pushed),
                (Some(RelayProblem::EpochDisputed), None, 0),
                "{stopped:?}"
            );
            assert_eq!(relay_epoch(&pool).await, 2);
        }
        assert_eq!(records_of(&pool, writer).await, before);
        let removed = tablet.pass(&relay).await;
        assert_eq!((removed.pulled, removed.epoch), (0, 1), "{removed:?}");

        // The anchor replaces the record at the same epoch, and the lagging admin catches up.
        let healed = hub_device.pass(&relay).await;
        assert_eq!((healed.problem, healed.epoch), (None, 2), "{healed:?}");
        assert_eq!(entry_of(&pool, 2).await, genuine);
        let caught_up = pass_of(&laptop, &admin, &relay).await;
        assert_eq!(
            (caught_up.problem, caught_up.epoch),
            (None, 2),
            "{caught_up:?}"
        );
        assert_eq!(tablet.pass(&relay).await.pulled, 0);
        tablet.replica.apply().await;
        assert!(!tablet.replica.has_note("note-of-the-lagging-admin").await);
        pool.close().await;
        laptop.close().await;
        close_all([hub_device, phone, tablet]).await;
    });
}

#[test]
fn a_wrong_access_key_is_repaired_by_the_anchor_alone() {
    block_on(async {
        let relay = start_relay("relay-key-mismatch").await;
        let (mut hub_device, phone, tablet) = settled(&relay, "key-mismatch").await;
        // The first epoch reaches the laptop with its checkpoint alone, so a rotation brings it one.
        let (mut laptop, admin) =
            second_desktop(&mut hub_device, &relay, "key-mismatch-laptop").await;
        remove_and_rotate(&mut hub_device, TABLET_DEVICE).await;
        assert_eq!(hub_device.pass(&relay).await.registered, vec![2]);
        link(&hub_device, &mut laptop).await;
        assert_eq!(phone.pass(&relay).await.problem, None);
        let pool = relay_database(&relay).await;
        let stranger = SpaceKey::generate(2)
            .expect("key")
            .relay_access_key(&hub_device.replica.ctx.space)
            .expect("access key");
        sqlx::query("UPDATE relay_epochs SET access_key = ? WHERE epoch = 2")
            .bind(stranger.public_key().as_bytes().as_slice())
            .execute(&pool)
            .await
            .expect("replace the access key");
        let refused = try_pass_of(&laptop, &admin, &relay)
            .await
            .expect_err("an admin that is not the anchor");
        assert_eq!(refused.problem, RelayProblem::AccessRefused, "{refused:?}");
        let repaired = hub_device.pass(&relay).await;
        assert_eq!(repaired.repaired, Some(2), "{repaired:?}");
        assert_eq!(phone.pass(&relay).await.problem, None);
        pool.close().await;
        laptop.close().await;
        close_all([hub_device, phone, tablet]).await;
    });
}

#[test]
fn a_pass_that_moves_the_relay_back_pushes_nothing() {
    block_on(async {
        let relay = start_relay("relay-lower").await;
        let (mut hub_device, phone, tablet) = settled(&relay, "lower").await;
        squat(&relay, &phone, 1, &[7; 64]).await;
        let pool = relay_database(&relay).await;
        let writer = hub_device.replica.writer.id();
        hub_device.replica.seal_note("note-after-squat").await;
        let before = records_of(&pool, writer).await;
        let lowered = hub_device.pass(&relay).await;
        assert_eq!(
            (lowered.repaired, lowered.pushed, lowered.more),
            (Some(1), 0, true),
            "{lowered:?}"
        );
        assert_eq!(records_of(&pool, writer).await, before);
        assert_eq!(relay_epoch(&pool).await, 1);
        let next = hub_device.pass(&relay).await;
        assert_eq!((next.problem, next.repaired), (None, None), "{next:?}");
        assert!(next.pushed > 0, "{next:?}");
        pool.close().await;
        close_all([hub_device, phone, tablet]).await;
    });
}

/// The relay is at its limit of key epoch entries, none of which the chain explains.
#[test]
fn a_removal_brings_a_relay_with_full_epoch_entries_back_to_the_chain() {
    block_on(async {
        let relay = start_relay("relay-full-epochs").await;
        let (mut hub_device, phone, tablet) = settled(&relay, "full-epochs").await;
        let space = tablet.replica.ctx.space;
        let entry = vec![7; MAX_RELAY_EPOCH_ENTRY_BYTES];
        let mut at = 1;
        let mut own = tablet.access(at).await;
        loop {
            let access = SpaceKey::generate(at + 1)
                .expect("key")
                .relay_access_key(&space)
                .expect("access key");
            match register_with(&relay, space, (at, &own), &access, &entry).await {
                RelayResponse::EpochRegistered { epoch } => (at, own) = (epoch, access),
                RelayResponse::Refused { code, .. } => {
                    assert_eq!(code, RelayRefusalCode::AuthorizationFull);
                    break;
                }
                other => panic!("unexpected answer {other:?}"),
            }
        }
        let pool = relay_database(&relay).await;
        assert_eq!(relay_epoch(&pool).await, i64::from(at));

        remove_and_rotate(&mut hub_device, TABLET_DEVICE).await;
        let repaired = hub_device.pass(&relay).await;
        assert!(repaired.repaired.is_some(), "{repaired:?}");
        let next = hub_device.pass(&relay).await;
        assert_eq!((next.problem, next.epoch), (None, 2), "{next:?}");
        assert_eq!(relay_epoch(&pool).await, 2);
        let genuine = {
            let mut conn = acquire(&hub_device.replica.pool).await;
            let replica = &hub_device.replica;
            replica
                .engine
                .key_epoch_entry(&mut conn, &replica.ctx, 2)
                .await
                .expect("read the record")
        };
        assert_eq!(entry_of(&pool, 2).await, genuine);
        let caught_up = phone.pass(&relay).await;
        assert_eq!(
            (caught_up.problem, caught_up.epoch),
            (None, 2),
            "{caught_up:?}"
        );
        pool.close().await;
        close_all([hub_device, phone, tablet]).await;
    });
}

#[test]
fn nothing_is_repaired_while_a_removal_waits_for_its_key_epoch() {
    block_on(async {
        let relay = start_relay("relay-pending-repair").await;
        let (mut hub_device, phone, tablet) = settled(&relay, "pending-repair").await;
        squat(&relay, &phone, 1, &[7; 64]).await;
        let removal = super::authorization::unsealed_removal(&hub_device, TABLET_DEVICE).await;
        hub_device.replica.hold_records(&removal).await;
        hub_device.replica.apply().await;
        assert!(hub_device.view().await.pending_removal.is_some());
        let stopped = hub_device.pass(&relay).await;
        assert_eq!(
            (stopped.problem, stopped.repaired),
            (Some(RelayProblem::EpochDisputed), None),
            "{stopped:?}"
        );
        let pool = relay_database(&relay).await;
        assert_eq!(relay_epoch(&pool).await, 2);
        pool.close().await;
        close_all([hub_device, phone, tablet]).await;
    });
}

/// An anchor a forced handover replaced before it learned so: the anchor after it took the epochs
/// at its own authorization epoch.
#[test]
fn an_anchor_a_later_one_replaced_leaves_the_relay_alone() {
    block_on(async {
        let relay = start_relay("relay-replaced-anchor").await;
        let (mut hub_device, phone, tablet) = settled(&relay, "replaced-anchor").await;
        let pool = relay_database(&relay).await;
        let space = hub_device.replica.ctx.space;
        let successor = AdminKeyPair::from_seed(&[64; 32]).expect("admin seed");
        let mut connection = Connection::open(&relay.target, space, LoopbackPolicy::Allow)
            .await
            .expect("connect");
        connection.hello().await.expect("hello");
        let added = RelayAdminCommand::AddKey(&successor.public_key());
        connection
            .admin(&hub_keys().admin, 1, &added)
            .await
            .expect("the relay learns the successor");
        let term = hub_device.view().await.epoch + 1;
        let held = RelayAdminCommand::HoldEpochs { term };
        connection
            .admin(&successor, 1, &held)
            .await
            .expect("the successor takes the epochs");
        squat(&relay, &phone, 1, &[7; 64]).await;
        hub_device.replica.seal_note("note-of-the-old-anchor").await;
        let stopped = hub_device.pass(&relay).await;
        assert_eq!(
            (stopped.problem, stopped.repaired, stopped.pushed),
            (Some(RelayProblem::AdminRefused), None, 0),
            "{stopped:?}"
        );
        assert_eq!(relay_epoch(&pool).await, 2);
        pool.close().await;
        close_all([hub_device, phone, tablet]).await;
    });
}

/// A record whose chain the anchor does not store may be a later anchor's, unless this anchor held
/// the epochs as it was registered.
#[test]
fn an_undecidable_record_is_repaired_only_by_the_anchor_that_held_the_epochs() {
    block_on(async {
        let relay = start_relay("relay-undecided").await;
        let (hub_device, phone, tablet) = settled(&relay, "undecided").await;
        let space = hub_device.replica.ctx.space;
        let key = SpaceKey::generate(2).expect("key");
        let access = key.relay_access_key(&space).expect("access key");
        let named = access.public_key();
        let entry = entry_after(&hub_device, &key, &phone, named, Some([9; 32])).await;
        register(&relay, &phone, 1, &access, &entry).await;
        let pool = relay_database(&relay).await;
        set(
            &pool,
            "UPDATE relay_spaces SET epoch_holder_key = NULL, epoch_holder_term = 0",
        )
        .await;
        let stopped = hub_device.pass(&relay).await;
        assert_eq!(
            (stopped.problem, stopped.repaired),
            (Some(RelayProblem::EpochAhead), None),
            "{stopped:?}"
        );
        assert_eq!(relay_epoch(&pool).await, 2);
        // It holds the epochs since that pass.
        let repaired = hub_device.pass(&relay).await;
        assert_eq!(repaired.repaired, Some(1), "{repaired:?}");
        pool.close().await;
        close_all([hub_device, phone, tablet]).await;
    });
}

/// Enrolls [`SECOND_ADMIN_DEVICE`] with `admin` as its admin key.
async fn promote(hub_device: &mut Keyed, admin: &AdminKeyPair) {
    let enroll = authority::enroll_entry(Enrollment {
        device_id: SECOND_ADMIN_DEVICE.to_string(),
        device_key: device_key(SECOND_ADMIN_DEVICE).public_key(),
        tls_fingerprint: [61; 32],
        label: SECOND_ADMIN_DEVICE.to_string(),
        device_kind: DeviceKind::Desktop,
    });
    let promote = authority::promote_entry(SECOND_ADMIN_DEVICE, admin.public_key());
    for entry in [enroll, promote] {
        sequence(hub_device, entry).await;
    }
}

async fn sequence(hub_device: &mut Keyed, entry: Entry) {
    let space = hub_device.replica.ctx.space;
    let charter = hub_device.replica.charter().await;
    let proposal = authority::propose(space, charter, &hub_keys().admin, entry, NOW_MS)
        .expect("sign proposal");
    sequence_here(&mut hub_device.replica, &proposal).await;
}

#[test]
fn a_demoted_admin_that_moved_the_relay_first_locks_nobody_out() {
    block_on(async {
        let relay = start_relay("relay-demoted-lockout").await;
        let (mut hub_device, phone, tablet) = settled(&relay, "demoted-lockout").await;
        let demoted = AdminKeyPair::from_seed(&[63; 32]).expect("admin seed");
        promote(&mut hub_device, &demoted).await;
        assert_eq!(hub_device.pass(&relay).await.problem, None);
        let pool = relay_database(&relay).await;
        assert!(relay_holds_admin(&pool, &demoted).await);
        let demotion = Entry::SetRole(SetRole::Device {
            device_id: SECOND_ADMIN_DEVICE.to_string(),
            role: DeviceRole::Member,
        });
        sequence(&mut hub_device, demotion).await;

        let space = hub_device.replica.ctx.space;
        let stranger = SpaceKey::generate(2)
            .expect("key")
            .relay_access_key(&space)
            .expect("access key");
        let mut connection = Connection::open(&relay.target, space, LoopbackPolicy::Allow)
            .await
            .expect("connect");
        connection.hello().await.expect("hello");
        let term = hub_device.view().await.epoch + 5;
        let held = RelayAdminCommand::HoldEpochs { term };
        connection
            .admin(&demoted, 1, &held)
            .await
            .expect("the relay still lists the demoted admin");
        let raise = RelayAdminCommand::RelayEpochRepair {
            epoch: 2,
            access_key: &stranger.public_key(),
            direction: RelayRepairDirection::Raise,
            entry: None,
            revoked_through: 1,
        };
        connection
            .admin(&demoted, 1, &raise)
            .await
            .expect("the demoted admin moves the relay");
        assert_eq!(relay_epoch(&pool).await, 2);

        let repaired = hub_device.pass(&relay).await;
        assert_eq!(repaired.repaired, Some(1), "{repaired:?}");
        assert!(!relay_holds_admin(&pool, &demoted).await);
        assert_eq!(relay_epoch(&pool).await, 1);
        let next = hub_device.pass(&relay).await;
        assert_eq!((next.problem, next.epoch), (None, 1), "{next:?}");
        assert_eq!(phone.pass(&relay).await.problem, None);
        pool.close().await;
        close_all([hub_device, phone, tablet]).await;
    });
}

#[test]
fn a_squat_with_no_catch_up_window_locks_nobody_out() {
    block_on(async {
        let relay = start_relay_with_epochs(
            "relay-squat-window",
            EpochPolicy {
                catch_up_window: Duration::ZERO,
            },
        )
        .await;
        let (mut hub_device, mut phone, tablet) = settled(&relay, "squat-window").await;
        squat(&relay, &phone, 1, &[7; 64]).await;
        let stopped = phone.admin_pass(&relay, MAX_EXCHANGE_BYTES).await;
        assert_eq!(
            (stopped.problem, stopped.repaired),
            (Some(RelayProblem::EpochAhead), None),
            "{stopped:?}"
        );
        let repaired = hub_device.pass(&relay).await;
        assert_eq!(
            (repaired.repaired, repaired.pushed),
            (Some(1), 0),
            "{repaired:?}"
        );
        hub_device.replica.seal_note("note-after-repair").await;
        assert_eq!(hub_device.pass(&relay).await.problem, None);
        assert_eq!(phone.pass(&relay).await.problem, None);
        phone.replica.apply().await;
        assert!(phone.replica.has_note("note-after-repair").await);

        // The anchor moved on, and the next squat closes its own epoch to everyone but a repair.
        remove_and_rotate(&mut hub_device, TABLET_DEVICE).await;
        assert_eq!(hub_device.pass(&relay).await.registered, vec![2]);
        squat(&relay, &hub_device, 2, &[8; 64]).await;
        let repaired = hub_device.pass(&relay).await;
        assert_eq!(repaired.repaired, Some(2), "{repaired:?}");
        assert_eq!(tablet.pass(&relay).await.pulled, 0);
        close_all([hub_device, phone, tablet]).await;
    });
}

/// Seals epochs 2 and 3 on the hub and gives the phone both over a direct link, with the relay
/// still at epoch 1.
async fn two_epochs_ahead(hub_device: &mut Keyed, phone: &mut Keyed) {
    let spare = AdminKeyPair::from_seed(&[66; 32]).expect("admin seed");
    promote(hub_device, &spare).await;
    remove_and_rotate(hub_device, SECOND_ADMIN_DEVICE).await;
    remove_and_rotate(hub_device, TABLET_DEVICE).await;
    link(hub_device, phone).await;
    assert_eq!(phone.relay_keys().await.newest_epoch(), Some(3));
}

#[test]
fn a_wrong_record_is_replaced_before_the_next_epoch_registers() {
    block_on(async {
        let relay = start_relay("relay-intermediate").await;
        let (mut hub_device, mut phone, tablet) = settled(&relay, "intermediate").await;
        two_epochs_ahead(&mut hub_device, &mut phone).await;
        let access = hub_device.access(2).await;
        register(&relay, &hub_device, 1, &access, &[7; 64]).await;
        let pool = relay_database(&relay).await;
        // A member moves the relay on past no record it knows to be wrong, admin or not.
        for admin in [false, true] {
            let stopped = phone
                .pass_as(&relay, admin, MAX_EXCHANGE_BYTES, UNMETERED_MAX_ASSET_BYTES)
                .await
                .expect("relay pass");
            assert_eq!(
                stopped.problem,
                Some(RelayProblem::EpochDisputed),
                "{stopped:?}"
            );
            assert!(stopped.registered.is_empty(), "{stopped:?}");
        }
        let healed = hub_device.pass(&relay).await;
        assert_eq!(healed.registered, vec![3], "{healed:?}");
        let genuine = {
            let mut conn = acquire(&hub_device.replica.pool).await;
            let replica = &hub_device.replica;
            replica
                .engine
                .key_epoch_entry(&mut conn, &replica.ctx, 2)
                .await
                .expect("read the record")
        };
        assert_eq!(entry_of(&pool, 2).await, genuine);
        assert_eq!(phone.pass(&relay).await.problem, None);
        pool.close().await;
        close_all([hub_device, phone, tablet]).await;
    });
}

#[test]
fn a_wrong_access_key_of_an_epoch_between_is_repaired_on_the_way() {
    block_on(async {
        let relay = start_relay("relay-between-key").await;
        let (mut hub_device, mut phone, tablet) = settled(&relay, "between-key").await;
        two_epochs_ahead(&mut hub_device, &mut phone).await;
        squat(&relay, &phone, 1, &[7; 64]).await;
        let refused = phone
            .pass_as(&relay, true, MAX_EXCHANGE_BYTES, UNMETERED_MAX_ASSET_BYTES)
            .await
            .expect_err("an admin that is not the anchor");
        assert_eq!(refused.problem, RelayProblem::AccessRefused, "{refused:?}");
        let repaired = hub_device.pass(&relay).await;
        assert_eq!(
            (repaired.repaired, repaired.registered.clone()),
            (Some(2), vec![3]),
            "{repaired:?}"
        );
        assert_eq!(phone.pass(&relay).await.epoch, 3);
        pool_holds_no_gap(&relay).await;
        close_all([hub_device, phone, tablet]).await;
    });
}

async fn pool_holds_no_gap(relay: &TestRelay) {
    let pool = relay_database(relay).await;
    for epoch in [2, 3] {
        assert!(entry_of(&pool, epoch).await.is_some(), "epoch {epoch}");
    }
    pool.close().await;
}

#[test]
fn a_member_registers_nothing_before_its_anchor_took_the_epochs() {
    block_on(async {
        let relay = start_relay("relay-holder-term").await;
        let (mut hub_device, mut phone, tablet) = settled(&relay, "holder-term").await;
        let (mut laptop, admin) =
            second_desktop(&mut hub_device, &relay, "holder-term-laptop").await;
        remove_and_rotate(&mut hub_device, TABLET_DEVICE).await;
        link(&hub_device, &mut laptop).await;

        // The second desktop takes the anchor, and the relay still names the hub.
        let stored = laptop.replica.stored().await;
        {
            let mut conn = acquire(&laptop.replica.pool).await;
            authority::seal_handover_here(
                &laptop.replica.engine,
                &mut conn,
                &laptop.replica.ctx,
                &admin,
                &mut laptop.replica.writer.local(),
                Some(stored),
                NOW_MS,
            )
            .await
            .expect("seal handover")
            .expect("the promoted desktop takes the anchor");
        }
        commit_sequenced(&mut laptop.replica).await;
        link(&laptop, &mut phone).await;
        assert_eq!(phone.view().await.epoch, 1);
        assert_eq!(phone.relay_keys().await.newest_epoch(), Some(2));
        let waiting = phone.pass(&relay).await;
        assert_eq!(
            waiting.problem,
            Some(RelayProblem::EpochUnsettled),
            "{waiting:?}"
        );
        assert!(waiting.registered.is_empty(), "{waiting:?}");
        let pool = relay_database(&relay).await;
        assert_eq!(relay_epoch(&pool).await, 1);

        let running = Running::of(&laptop);
        let mut pass = RelayPass::default();
        running
            .session(Some(&admin))
            .pass(&relay.target, &mut pass)
            .await
            .expect("pass of the new anchor");
        assert_eq!((pass.problem, pass.epoch), (None, 2), "{pass:?}");
        assert_eq!(phone.pass(&relay).await.problem, None);
        pool.close().await;
        drop(running);
        laptop.close().await;
        close_all([hub_device, phone, tablet]).await;
    });
}

/// Enrolls and promotes [`SECOND_ADMIN_DEVICE`], publishes its device key, and adds its admin key
/// to the relay. Returns it up to date, with that key.
async fn second_desktop(
    hub_device: &mut Keyed,
    relay: &TestRelay,
    label: &str,
) -> (Keyed, AdminKeyPair) {
    let admin = AdminKeyPair::from_seed(&[63; 32]).expect("admin seed");
    promote(hub_device, &admin).await;
    let mut desktop = Keyed {
        replica: Replica::new(&format!("relay-{label}"), SECOND_ADMIN_DEVICE).await,
        keys: new_space_keys(SECOND_ADMIN_DEVICE),
        records: RecordExchange::default(),
    };
    let published = authority::device_key_proposal(
        hub_device.replica.ctx.space,
        hub_device.replica.charter().await,
        SECOND_ADMIN_DEVICE,
        desktop.keys.as_ref(),
        NOW_MS,
    )
    .expect("sign the device key");
    sequence_here(&mut hub_device.replica, &published).await;
    desktop.replica.writer.attach_keys(desktop.keys.clone());
    assert_eq!(hub_device.pass(relay).await.problem, None);
    link(hub_device, &mut desktop).await;
    (desktop, admin)
}

/// Runs a pass of `device` with its own admin key.
async fn pass_of(device: &Keyed, admin: &AdminKeyPair, relay: &TestRelay) -> RelayPass {
    try_pass_of(device, admin, relay).await.expect("relay pass")
}

async fn try_pass_of(
    device: &Keyed,
    admin: &AdminKeyPair,
    relay: &TestRelay,
) -> Result<RelayPass, RelayError> {
    let running = Running::of(device);
    let mut pass = RelayPass::default();
    running
        .session(Some(admin))
        .pass(&relay.target, &mut pass)
        .await
        .map(|()| pass)
}

/// Brings `member` up to date with `source` over a direct link.
async fn link(source: &Keyed, member: &mut Keyed) {
    let (transport, _changes) = hub(&source.replica);
    let own = ids(&member.replica.device_id);
    done(
        member
            .replica
            .exchange(&transport, &own)
            .await
            .expect("link over the LAN"),
    );
    member.replica.apply().await;
}
