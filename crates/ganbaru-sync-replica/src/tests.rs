use super::access::vault_connection_hook;
use super::authority::{AnchorKeys, Founding, ensure_charter};
use super::carry_forward;
use super::writer::{
    FileKeyStore, RESERVATION_BLOCK, SpaceFiles, SuccessorPlan, SyncFiles, SyncKey, SyncKeyStore,
    WriterCheck, WriterRecord, check_writer, create_writer, ensure_device_key, read_record,
    read_stored_writer, record_matches,
};
use ganbaru_contacts::PersonKeyPair;
use ganbaru_db::{DatabaseAccessMode, DatabasePoolRegistry};
use ganbaru_sync::local::{self, LocalWriterHead};
use ganbaru_sync::{Engine, SpaceContext, WriterState};
use ganbaru_sync_contracts::{AdminKeyPair, DeviceKeyPair, RecoverySeed, SpaceId};
use ganbaru_sync_network::key_wrap::{KeyWrapper, TestKeyWrapper, is_key_protection_lost};
use sqlx::SqliteConnection;
use sqlx::pool::PoolConnection;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::sync::Notify;

mod assets;
mod backup;
mod exchange;
mod founding;
mod keys;
mod outbox;
mod peers;
mod people;
mod quarantine;

fn block_on<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("sync replica test runtime should initialize")
        .block_on(future)
}

const VAULT_ID: &str = "vault-sync-test";
const DEVICE_ID: &str = "d-1bcynrfymaytymkqjmefn530nhp4typh";
const NOW_MS: u64 = 1_800_000_000_000;

/// The platform key stand-in every test key store of this process shares, so a store opened
/// again reads what an earlier one wrote.
fn test_wrapper() -> Arc<TestKeyWrapper> {
    static WRAPPER: std::sync::LazyLock<Arc<TestKeyWrapper>> =
        std::sync::LazyLock::new(|| Arc::new(TestKeyWrapper::default()));
    WRAPPER.clone()
}

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new(label: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "ganbaru-sync-{label}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("create test directory");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }

    /// The files of the vault's personal space.
    fn files(&self) -> SpaceFiles {
        self.vault_files().space(&SpaceId::personal(VAULT_ID))
    }

    fn vault_files(&self) -> SyncFiles {
        SyncFiles::new(self.0.join("sync"), VAULT_ID).expect("valid vault id")
    }

    fn keys(&self) -> FileKeyStore {
        self.keys_of(DEVICE_ID)
    }

    /// The keys this installation holds as `device_id`.
    fn keys_of(&self, device_id: &str) -> FileKeyStore {
        FileKeyStore::new(self.0.join("keys"), device_id.to_string(), test_wrapper())
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn person() -> PersonKeyPair {
    PersonKeyPair::from_seed(&[7; 32]).expect("test person seed")
}

/// The test device key of the anchor [`DEVICE_ID`].
fn device() -> DeviceKeyPair {
    DeviceKeyPair::from_seed(&[8; 32]).expect("test device seed")
}

/// The anchor keys of [`DEVICE_ID`].
fn anchor_keys() -> AnchorKeys {
    AnchorKeys {
        device: device(),
        admin: AdminKeyPair::from_seed(&[9; 32]).expect("test admin seed"),
        recovery: RecoverySeed::from_bytes([10; 32])
            .public_keys()
            .expect("test recovery keys"),
    }
}

/// Creates a migrated vault database at `path` holding the test person identity.
async fn create_vault(registry: &DatabasePoolRegistry, path: &Path) -> sqlx::SqlitePool {
    ganbaru_db::test_support::write_migrated_database(path)
        .await
        .expect("write migrated database");
    let pool = registry
        .connect_path(path)
        .await
        .expect("open migrated vault");
    sqlx::query(
        "INSERT INTO contacts_local_identity
            (singleton, public_key, created_at)
         VALUES (1, ?, '2026-01-01T00:00:00Z')",
    )
    .bind(person().public_key().to_text())
    .execute(&pool)
    .await
    .expect("insert person identity");
    pool
}

/// Initializes the test space, founded by [`DEVICE_ID`] as its anchor.
async fn context(conn: &mut SqliteConnection) -> SpaceContext {
    context_founded(conn, [12; 32]).await
}

/// Initializes the test space, founded by [`DEVICE_ID`] as its anchor under `discovery_key`.
/// Another discovery key founds another charter for the same space.
async fn context_founded(conn: &mut SqliteConnection, discovery_key: [u8; 32]) -> SpaceContext {
    Engine::vault()
        .init_space(conn, VAULT_ID, NOW_MS)
        .await
        .expect("initialize space");
    let ctx = local::space_context(conn, VAULT_ID)
        .await
        .expect("read space")
        .expect("space context");
    let founding = Founding {
        device_id: DEVICE_ID,
        tls_fingerprint: [11; 32],
        discovery_key,
        person: &person(),
        now_ms: NOW_MS,
    };
    ensure_charter(&Engine::vault(), conn, &ctx, &anchor_keys(), &founding)
        .await
        .expect("found space");
    ctx
}

async fn add_note(conn: &mut SqliteConnection, id: &str) {
    sqlx::query("INSERT INTO quick_notes (id, title, order_key) VALUES (?, 'Note', 'a0')")
        .bind(id)
        .execute(&mut *conn)
        .await
        .expect("insert quick note");
}

async fn acquire(pool: &sqlx::SqlitePool) -> PoolConnection<sqlx::Sqlite> {
    pool.acquire().await.expect("acquire connection")
}

async fn check(
    engine: &Engine,
    conn: &mut SqliteConnection,
    ctx: &SpaceContext,
    directory: &TestDirectory,
) -> WriterCheck {
    let files = directory.files();
    let stored = read_stored_writer(&files, &directory.keys()).expect("read stored writer");
    let device_key = device().public_key();
    check_writer(engine, conn, ctx, &files, (DEVICE_ID, &device_key), stored)
        .await
        .expect("check writer")
}

fn record(last_committed_seq: u64, reserved_through: u64) -> WriterRecord {
    WriterRecord {
        schema_version: 1,
        writer_id: "00".repeat(16),
        certificate: String::new(),
        reserved_through,
        last_committed_seq,
        paused: false,
        key_index: 0,
        sequenced: None,
    }
}

#[test]
fn record_matches_only_the_recorded_chain() {
    let active = |stored| LocalWriterHead::Genuine {
        stored,
        state: WriterState::Active,
    };
    let cases = [
        (record(0, 0), LocalWriterHead::Absent, true),
        (record(3, 256), LocalWriterHead::Absent, false),
        (record(3, 256), active(3), true),
        (record(3, 256), active(200), true),
        (record(3, 256), active(256), true),
        (record(3, 256), active(2), false),
        (record(3, 256), active(257), false),
        (record(3, 256), LocalWriterHead::Mismatch, false),
        (
            record(3, 256),
            LocalWriterHead::Genuine {
                stored: 3,
                state: WriterState::Revoked { cutoff: 3 },
            },
            false,
        ),
    ];
    for (record, head, expected) in cases {
        assert_eq!(
            record_matches(&record, head),
            expected,
            "{head:?} with committed {} and reserved {}",
            record.last_committed_seq,
            record.reserved_through
        );
    }
}

#[test]
fn reservations_grow_in_blocks() {
    let directory = TestDirectory::new("reservation");
    let files = directory.files();
    let keys = directory.keys();
    let mut writer = create_writer(
        &files,
        &keys,
        SuccessorPlan::default(),
        &device(),
        DEVICE_ID,
        NOW_MS,
    )
    .expect("create writer");
    let mut reserve = |seq| {
        let local = writer.local();
        local.reservation.ensure_reserved(seq).expect("reserve");
        read_record(&files.record_path())
            .expect("read record")
            .expect("record")
            .reserved_through
    };
    assert_eq!(reserve(1), RESERVATION_BLOCK);
    assert_eq!(reserve(RESERVATION_BLOCK), RESERVATION_BLOCK);
    assert_eq!(reserve(RESERVATION_BLOCK + 1), 2 * RESERVATION_BLOCK);
}

#[test]
fn records_naming_a_non_canonical_writer_id_are_refused() {
    let directory = TestDirectory::new("record-ids");
    let files = directory.files();
    let keys = directory.keys();
    files.create_directory().expect("create sync directory");
    let outside = directory.path().join("outside.key");
    std::fs::write(&outside, b"not a writer key").expect("write outside file");
    let canonical = "ab".repeat(16);
    for writer_id in ["../outside".to_string(), "AB".repeat(16), "ab".repeat(15)] {
        let mut stored = record(0, 0);
        stored.writer_id = writer_id.clone();
        std::fs::write(
            files.record_path(),
            serde_json::to_vec(&stored).expect("encode record"),
        )
        .expect("write record");
        let error = read_stored_writer(&files, &keys)
            .err()
            .unwrap_or_else(|| panic!("{writer_id} was accepted"));
        assert_eq!(error, "sync writer record names an invalid writer id");
    }
    let mut stored = record(0, 0);
    stored.writer_id = canonical;
    std::fs::write(
        files.record_path(),
        serde_json::to_vec(&stored).expect("encode record"),
    )
    .expect("write record");
    assert!(read_record(&files.record_path()).expect("read").is_some());
    assert!(outside.exists());
}

#[test]
fn file_key_store_keeps_only_sealed_keys_and_reports_unopenable_ones_as_lost() {
    let directory = TestDirectory::new("sealed-keys");
    let wrapper = Arc::new(TestKeyWrapper::default());
    let keys = FileKeyStore::new(
        directory.path().join("keys"),
        DEVICE_ID.to_string(),
        wrapper.clone(),
    );
    let (pkcs8, _) = DeviceKeyPair::generate().expect("device key");
    keys.write(VAULT_ID, SyncKey::Device, pkcs8.as_slice())
        .expect("store device key");
    let path = directory
        .path()
        .join("keys")
        .join(format!("device-key-{VAULT_ID}-{DEVICE_ID}.key"));
    let stored = std::fs::read(&path).expect("stored file");
    assert!(ganbaru_sync_network::key_wrap::is_envelope(&stored));
    assert!(
        !stored
            .windows(pkcs8.as_slice().len())
            .any(|window| window == pkcs8.as_slice())
    );
    assert_eq!(
        keys.read(VAULT_ID, SyncKey::Device).expect("read"),
        Some(pkcs8.as_slice().to_vec())
    );

    wrapper.set_unavailable(true);
    let offline = keys.read(VAULT_ID, SyncKey::Device).expect_err("offline");
    assert!(!is_key_protection_lost(&offline), "{offline}");
    wrapper.set_unavailable(false);

    std::fs::write(&path, pkcs8.as_slice()).expect("plaintext copy");
    let plaintext = keys.read(VAULT_ID, SyncKey::Device).expect_err("plaintext");
    assert!(is_key_protection_lost(&plaintext), "{plaintext}");

    keys.write(VAULT_ID, SyncKey::Device, pkcs8.as_slice())
        .expect("store again");
    wrapper
        .forget(&ganbaru_sync_network::key_wrap::vault_keys_alias(VAULT_ID))
        .expect("forget platform key");
    let forgotten = keys.read(VAULT_ID, SyncKey::Device).expect_err("forgotten");
    assert!(is_key_protection_lost(&forgotten), "{forgotten}");
    keys.remove(VAULT_ID, SyncKey::Device).expect("remove");
    assert_eq!(keys.read(VAULT_ID, SyncKey::Device).expect("removed"), None);
}

#[test]
fn writer_survives_restarts_and_rotates_after_a_restore() {
    block_on(async {
        let directory = TestDirectory::new("writer");
        let registry = DatabasePoolRegistry::default();
        let engine = Engine::vault();
        let files = directory.files();
        let keys = directory.keys();

        let first = create_vault(&registry, &directory.path().join("first.sqlite")).await;
        let mut conn = acquire(&first).await;
        let ctx = context(&mut conn).await;
        let WriterCheck::Successor(plan) = check(&engine, &mut conn, &ctx, &directory).await else {
            panic!("a vault without a record needs a writer");
        };
        assert_eq!(plan, SuccessorPlan::default());
        let mut writer =
            create_writer(&files, &keys, plan, &device(), DEVICE_ID, NOW_MS).expect("create");
        let original = writer.id();
        let original_index = writer.record().key_index;

        add_note(&mut conn, "note-1").await;
        let report = engine
            .seal(&mut conn, &ctx, &mut writer.local(), NOW_MS)
            .await
            .expect("seal");
        let last = report.last_seq.expect("sealed operations");
        writer.committed(last).expect("record commit");
        drop(writer);

        let WriterCheck::Ready(writer) = check(&engine, &mut conn, &ctx, &directory).await else {
            panic!("the recorded writer still matches the database");
        };
        assert_eq!(writer.id(), original);
        assert_eq!(writer.record().last_committed_seq, last);
        drop(writer);
        drop(conn);

        // A restored database lacks the committed chain of the recorded writer.
        let restored = create_vault(&registry, &directory.path().join("restored.sqlite")).await;
        let mut conn = acquire(&restored).await;
        context(&mut conn).await;
        let WriterCheck::Successor(plan) = check(&engine, &mut conn, &ctx, &directory).await else {
            panic!("a restored database needs a successor");
        };
        let successor =
            create_writer(&files, &keys, plan, &device(), DEVICE_ID, NOW_MS).expect("successor");
        assert_ne!(successor.id(), original);
        let stored = read_record(&files.record_path())
            .expect("read record")
            .expect("record");
        assert_eq!(stored.writer_id, successor.id().to_hex());
        assert_ne!(
            stored.key_index, original_index,
            "a successor derives its key at a new index"
        );
        drop(conn);
        registry.close_all().await.expect("close pools");
    });
}

#[test]
fn another_device_never_seals_with_the_writer_of_a_replaced_identity() {
    block_on(async {
        let directory = TestDirectory::new("replaced-identity");
        let registry = DatabasePoolRegistry::default();
        let engine = Engine::vault();
        let files = directory.files();
        let keys = directory.keys();
        let pool = create_vault(&registry, &directory.path().join("vault.sqlite")).await;
        let mut conn = acquire(&pool).await;
        let ctx = context(&mut conn).await;
        let mut writer = create_writer(
            &files,
            &keys,
            SuccessorPlan::default(),
            &device(),
            DEVICE_ID,
            NOW_MS,
        )
        .expect("create writer");
        let original = writer.id();
        writer.set_paused(true).expect("pause");
        add_note(&mut conn, "note-1").await;
        let report = engine
            .seal(&mut conn, &ctx, &mut writer.local(), NOW_MS)
            .await
            .expect("seal");
        writer
            .committed(report.last_seq.expect("sealed operations"))
            .expect("record commit");
        drop(writer);
        assert!(matches!(
            check(&engine, &mut conn, &ctx, &directory).await,
            WriterCheck::Ready(_)
        ));

        // The device key is the recorded one, so only the id tells the devices apart.
        let device_key = device().public_key();
        let stored = read_stored_writer(&files, &keys).expect("read stored writer");
        let replaced = check_writer(
            &engine,
            &mut conn,
            &ctx,
            &files,
            ("device-replacement", &device_key),
            stored,
        )
        .await
        .expect("check writer");
        let WriterCheck::Successor(plan) = replaced else {
            panic!("the writer belongs to the replaced identity");
        };
        let fresh = directory.keys_of("device-replacement");
        let replacement =
            ensure_device_key(&fresh, VAULT_ID).expect("device key of the replacement");
        assert_ne!(
            replacement.public_key(),
            ensure_device_key(&keys, VAULT_ID)
                .expect("device key of the replaced identity")
                .public_key(),
            "a replaced identity shares no device key"
        );
        let successor = create_writer(
            &files,
            &fresh,
            plan,
            &replacement,
            "device-replacement",
            NOW_MS,
        )
        .expect("create successor");
        assert_ne!(successor.id(), original);
        assert_eq!(successor.record().sequenced, None);
        assert!(successor.record().paused, "the person's pause is kept");
        drop(conn);
        registry.close_all().await.expect("close pools");
    });
}

#[test]
fn carried_operations_reach_the_replacement_once() {
    block_on(async {
        let directory = TestDirectory::new("carry");
        let registry = DatabasePoolRegistry::default();
        let engine = Engine::vault();
        let files = directory.files();
        let keys = directory.keys();
        let current_path = directory.path().join("current.sqlite");
        let replacement_path = directory.path().join("replacement.sqlite");

        let current = create_vault(&registry, &current_path).await;
        create_vault(&registry, &replacement_path).await;
        let mut conn = acquire(&current).await;
        let ctx = context(&mut conn).await;
        let mut writer = create_writer(
            &files,
            &keys,
            SuccessorPlan::default(),
            &device(),
            DEVICE_ID,
            NOW_MS,
        )
        .expect("create writer");

        add_note(&mut conn, "note-unsealed").await;
        drop(conn);
        registry.close_all().await.expect("close pools");
        let refused = carry_forward::export(
            &engine,
            &current_path,
            &replacement_path,
            files.vault(),
            DEVICE_ID,
        )
        .await
        .expect_err("pending captures refuse the export");
        assert!(refused.contains("not sealed"));

        let current = registry.connect_path(&current_path).await.expect("reopen");
        let mut conn = acquire(&current).await;
        let last = engine
            .seal(&mut conn, &ctx, &mut writer.local(), NOW_MS)
            .await
            .expect("seal")
            .last_seq
            .expect("sealed operations");
        drop(conn);
        registry.close_all().await.expect("close pools");

        let exported = carry_forward::export(
            &engine,
            &current_path,
            &replacement_path,
            files.vault(),
            DEVICE_ID,
        )
        .await
        .expect("export");
        assert_eq!(u64::try_from(exported).expect("count"), last);
        assert!(files.carry_path().exists());

        let replacement = registry
            .connect_path(&replacement_path)
            .await
            .expect("open replacement");
        let mut conn = acquire(&replacement).await;
        context(&mut conn).await;
        let report =
            carry_forward::import_pending(&engine, &mut conn, files.vault(), DEVICE_ID, NOW_MS)
                .await
                .expect("import")
                .expect("a pending bundle");
        assert_eq!(report.stored, exported);
        assert_eq!(report.refused_foreign, 0);
        assert!(!files.carry_path().exists());
        let title: String = sqlx::query_scalar("SELECT title FROM quick_notes WHERE id = ?")
            .bind("note-unsealed")
            .fetch_one(&mut *conn)
            .await
            .expect("carried note");
        assert_eq!(title, "Note");
        let head = engine
            .local_writer_head(&mut conn, ctx.space, &writer.local().key.public_key())
            .await
            .expect("writer head");
        assert_eq!(
            head,
            LocalWriterHead::Genuine {
                stored: last,
                state: WriterState::Active
            }
        );
        assert!(
            carry_forward::import_pending(&engine, &mut conn, files.vault(), DEVICE_ID, NOW_MS)
                .await
                .expect("second import")
                .is_none()
        );
        drop(conn);
        drop(replacement);
        registry.close_all().await.expect("close pools");
    });
}

#[test]
fn carry_forward_aborts_when_the_replacement_lacks_compacted_operations() {
    block_on(async {
        let directory = TestDirectory::new("carry-compacted");
        let registry = DatabasePoolRegistry::default();
        let engine = Engine::vault();
        let files = directory.files();
        let current_path = directory.path().join("current.sqlite");
        let behind_path = directory.path().join("behind.sqlite");
        let caught_up_path = directory.path().join("caught-up.sqlite");

        let current = create_vault(&registry, &current_path).await;
        create_vault(&registry, &behind_path).await;
        let mut conn = acquire(&current).await;
        let ctx = context(&mut conn).await;
        let mut writer = create_writer(
            &files,
            &directory.keys(),
            SuccessorPlan::default(),
            &device(),
            DEVICE_ID,
            NOW_MS,
        )
        .expect("create writer");
        for id in ["note-1", "note-2", "note-3"] {
            add_note(&mut conn, id).await;
            engine
                .seal(&mut conn, &ctx, &mut writer.local(), NOW_MS)
                .await
                .expect("seal");
        }
        sqlx::query("VACUUM INTO ?")
            .bind(caught_up_path.to_string_lossy().into_owned())
            .execute(&mut *conn)
            .await
            .expect("copy the caught-up replacement");
        add_note(&mut conn, "note-4").await;
        let last = engine
            .seal(&mut conn, &ctx, &mut writer.local(), NOW_MS)
            .await
            .expect("seal")
            .last_seq
            .expect("sealed operations");
        let stored = engine.stored_vector(&mut conn, &ctx).await.expect("stored");
        let report = engine
            .compact(&mut conn, &ctx, &stored)
            .await
            .expect("compact");
        assert_eq!(report.compacted, usize::try_from(last - 2).expect("count"));
        drop(conn);
        registry.close_all().await.expect("close pools");

        let refused = carry_forward::export(
            &engine,
            &current_path,
            &behind_path,
            files.vault(),
            DEVICE_ID,
        )
        .await
        .expect_err("compacted operations cannot be carried");
        assert!(refused.contains("compacted"), "{refused}");
        assert!(!files.carry_path().exists());

        let exported = carry_forward::export(
            &engine,
            &current_path,
            &caught_up_path,
            files.vault(),
            DEVICE_ID,
        )
        .await
        .expect("a replacement holding the compacted operations takes the rest");
        assert_eq!(exported, 1);
        registry.close_all().await.expect("close pools");
    });
}

#[test]
fn oversized_carry_bundles_are_refused_before_reading() {
    block_on(async {
        let directory = TestDirectory::new("carry-oversized");
        let registry = DatabasePoolRegistry::default();
        let engine = Engine::vault();
        let files = directory.files();
        let pool = create_vault(&registry, &directory.path().join("vault.sqlite")).await;
        let mut conn = acquire(&pool).await;
        context(&mut conn).await;
        files.create_directory().expect("create sync directory");
        let bundle = std::fs::File::create(files.carry_path()).expect("create bundle");
        bundle
            .set_len(ganbaru_sync::local::MAX_BUNDLE_BYTES as u64 + 1)
            .expect("size bundle");
        drop(bundle);

        let error =
            carry_forward::import_pending(&engine, &mut conn, files.vault(), DEVICE_ID, NOW_MS)
                .await
                .expect_err("an oversized bundle is refused");
        assert_eq!(
            error,
            "carry-forward bundle is not a file within the size limit"
        );
        assert!(files.carry_path().exists());
        drop(conn);
        drop(pool);
        registry.close_all().await.expect("close pools");
    });
}

/// Creates a vault at `path` that holds one note sealed by a new writer of [`DEVICE_ID`], and
/// returns its space.
async fn sealed_vault(
    registry: &DatabasePoolRegistry,
    directory: &TestDirectory,
    path: &Path,
) -> SpaceContext {
    let engine = Engine::vault();
    let pool = create_vault(registry, path).await;
    let mut conn = acquire(&pool).await;
    let ctx = context(&mut conn).await;
    let mut writer = create_writer(
        &directory.files(),
        &directory.keys(),
        SuccessorPlan::default(),
        &device(),
        DEVICE_ID,
        NOW_MS,
    )
    .expect("create writer");
    add_note(&mut conn, "note-carried").await;
    engine
        .seal(&mut conn, &ctx, &mut writer.local(), NOW_MS)
        .await
        .expect("seal");
    drop(conn);
    registry.close_all().await.expect("close pools");
    ctx
}

#[test]
fn own_refusal_keeps_the_carry_bundle_and_fails() {
    block_on(async {
        let directory = TestDirectory::new("carry-own-refused");
        let registry = DatabasePoolRegistry::default();
        let engine = Engine::vault();
        let files = directory.files();
        let current_path = directory.path().join("current.sqlite");
        let replacement_path = directory.path().join("replacement.sqlite");
        sealed_vault(&registry, &directory, &current_path).await;
        create_vault(&registry, &replacement_path).await;
        carry_forward::export(
            &engine,
            &current_path,
            &replacement_path,
            files.vault(),
            DEVICE_ID,
        )
        .await
        .expect("export");
        let bundle = std::fs::read(files.carry_path()).expect("read bundle");

        // The replacement holds another key for this device, so it refuses its writer.
        let replacement = registry
            .connect_path(&replacement_path)
            .await
            .expect("open replacement");
        let mut conn = acquire(&replacement).await;
        context(&mut conn).await;
        sqlx::query("UPDATE sync_devices SET device_key = zeroblob(32) WHERE device_id = ?")
            .bind(DEVICE_ID)
            .execute(&mut *conn)
            .await
            .expect("replace the device key");
        let error =
            carry_forward::import_pending(&engine, &mut conn, files.vault(), DEVICE_ID, NOW_MS)
                .await
                .expect_err("a refused own operation fails the import");
        assert!(error.contains("refused this device's operation"), "{error}");
        assert_eq!(
            std::fs::read(files.carry_path()).expect("the bundle stays"),
            bundle
        );
        drop(conn);
        drop(replacement);
        registry.close_all().await.expect("close pools");
    });
}

#[test]
fn relabeled_own_writer_fails_the_carry_and_keeps_the_bundle() {
    block_on(async {
        let directory = TestDirectory::new("carry-relabeled");
        let other = TestDirectory::new("carry-relabeled-other");
        let registry = DatabasePoolRegistry::default();
        let engine = Engine::vault();
        let files = directory.files();
        let current_path = directory.path().join("current.sqlite");
        let replacement_path = directory.path().join("replacement.sqlite");
        let other_path = other.path().join("other.sqlite");
        sealed_vault(&registry, &other, &other_path).await;
        let other_pool = registry
            .connect_path(&other_path)
            .await
            .expect("open other");
        let mut other_conn = acquire(&other_pool).await;
        let other_key: Vec<u8> = sqlx::query_scalar("SELECT public_key FROM sync_writers")
            .fetch_one(&mut *other_conn)
            .await
            .expect("read another writer key");
        drop(other_conn);
        drop(other_pool);

        let current = create_vault(&registry, &current_path).await;
        let mut conn = acquire(&current).await;
        let ctx = context(&mut conn).await;
        let mut writer = create_writer(
            &files,
            &directory.keys(),
            SuccessorPlan::default(),
            &device(),
            DEVICE_ID,
            NOW_MS,
        )
        .expect("create writer");
        add_note(&mut conn, "note-sent").await;
        engine
            .seal(&mut conn, &ctx, &mut writer.local(), NOW_MS)
            .await
            .expect("seal");
        sqlx::query("VACUUM INTO ?")
            .bind(replacement_path.to_string_lossy().into_owned())
            .execute(&mut *conn)
            .await
            .expect("copy the replacement at a genuine head");
        add_note(&mut conn, "note-unsent").await;
        engine
            .seal(&mut conn, &ctx, &mut writer.local(), NOW_MS)
            .await
            .expect("seal");
        drop(conn);
        drop(current);
        registry.close_all().await.expect("close pools");
        carry_forward::export(
            &engine,
            &current_path,
            &replacement_path,
            files.vault(),
            DEVICE_ID,
        )
        .await
        .expect("export");
        let bundle = std::fs::read(files.carry_path()).expect("read bundle");

        // The copy keeps the genuine head of this device's writer but names another device and
        // key for it, so the replacement would refuse the unsent operations as foreign.
        let replacement = registry
            .connect_path(&replacement_path)
            .await
            .expect("open replacement");
        let mut conn = acquire(&replacement).await;
        sqlx::query("UPDATE sync_writers SET device_id = 'other-device', public_key = ?")
            .bind(&other_key)
            .execute(&mut *conn)
            .await
            .expect("relabel the writer");
        drop(conn);
        drop(replacement);
        registry.close_all().await.expect("close pools");

        let error = carry_forward::carry_into_replacement(
            &engine,
            &current_path,
            &replacement_path,
            files.vault(),
            DEVICE_ID,
            NOW_MS,
        )
        .await
        .expect_err("a relabeled writer fails the carry");
        assert!(error.contains("cannot confirm"), "{error}");
        assert_eq!(
            std::fs::read(files.carry_path()).expect("the bundle stays"),
            bundle
        );
        registry.close_all().await.expect("close pools");
    });
}

#[test]
fn carry_across_a_charter_change_exports_nothing_and_drops_the_bundle() {
    block_on(async {
        let directory = TestDirectory::new("carry-charter");
        let registry = DatabasePoolRegistry::default();
        let engine = Engine::vault();
        let files = directory.files();
        let current_path = directory.path().join("current.sqlite");
        let replacement_path = directory.path().join("replacement.sqlite");
        sealed_vault(&registry, &directory, &current_path).await;
        let replacement = create_vault(&registry, &replacement_path).await;
        let mut conn = acquire(&replacement).await;
        context_founded(&mut conn, [13; 32]).await;
        drop(conn);
        drop(replacement);
        registry.close_all().await.expect("close pools");

        // A bundle of the old log cannot apply under another charter, whatever it holds.
        files.create_directory().expect("create sync directory");
        let bundle = std::fs::File::create(files.carry_path()).expect("create bundle");
        bundle
            .set_len(ganbaru_sync::local::MAX_BUNDLE_BYTES as u64 + 1)
            .expect("size bundle");
        drop(bundle);

        let report = carry_forward::carry_into_replacement(
            &engine,
            &current_path,
            &replacement_path,
            files.vault(),
            DEVICE_ID,
            NOW_MS,
        )
        .await
        .expect("a copy of another log carries nothing");
        assert!(report.is_none());
        assert!(!files.carry_path().exists());
        let replacement = registry
            .connect_path(&replacement_path)
            .await
            .expect("open replacement");
        let mut conn = acquire(&replacement).await;
        let carried: i64 =
            sqlx::query_scalar("SELECT count(*) FROM quick_notes WHERE id = 'note-carried'")
                .fetch_one(&mut *conn)
                .await
                .expect("count notes");
        assert_eq!(carried, 0);
        drop(conn);
        drop(replacement);
        registry.close_all().await.expect("close pools");
    });
}

#[test]
fn writable_connections_accept_every_domain_and_signal_commits() {
    block_on(async {
        let directory = TestDirectory::new("commit-signal");
        let path = directory.path().join("vault.sqlite");
        let setup = DatabasePoolRegistry::default();
        create_vault(&setup, &path).await;
        setup.close_all().await.expect("close setup pools");

        let commits = Arc::new(Notify::new());
        let registry = DatabasePoolRegistry::default();
        registry.set_connection_hook(Some(vault_connection_hook(commits.clone())));
        let pool = registry.connect_path(&path).await.expect("open vault");
        assert_eq!(
            registry.access(&path).await,
            Some(DatabaseAccessMode::ReadWrite)
        );

        sqlx::query("INSERT INTO notes_pages (id, parent_type, title) VALUES ('page-1', 'workspace', 'Page')")
            .execute(&pool)
            .await
            .expect("every device writes Notes tables");

        let mut conn = acquire(&pool).await;
        add_note(&mut conn, "note-commit").await;
        drop(conn);
        tokio::time::timeout(Duration::from_secs(5), commits.notified())
            .await
            .expect("a commit signals the sync service");
        drop(pool);
        registry.close_all().await.expect("close pools");
    });
}

#[test]
fn reading_the_pass_inputs_signals_no_commit_and_a_local_edit_moves_them() {
    use super::service::commit_wake::PassInputs;
    block_on(async {
        let directory = TestDirectory::new("pass-inputs");
        let path = directory.path().join("vault.sqlite");
        let setup = DatabasePoolRegistry::default();
        create_vault(&setup, &path).await;
        setup.close_all().await.expect("close setup pools");

        let commits = Arc::new(Notify::new());
        let registry = DatabasePoolRegistry::default();
        registry.set_connection_hook(Some(vault_connection_hook(commits.clone())));
        let pool = registry.connect_path(&path).await.expect("open vault");
        // Opening the vault may commit, and the stored wake of that commit is not the read's.
        let _ = tokio::time::timeout(Duration::from_millis(50), commits.notified()).await;
        let before = PassInputs::read(&pool).await.expect("read inputs");
        let again = PassInputs::read(&pool).await.expect("read inputs again");
        assert!(again.quiet_since(&before, Some(0)));
        assert!(
            tokio::time::timeout(Duration::from_millis(50), commits.notified())
                .await
                .is_err(),
            "reading the inputs commits nothing"
        );

        let mut conn = acquire(&pool).await;
        add_note(&mut conn, "note-captured").await;
        drop(conn);
        let after = PassInputs::read(&pool)
            .await
            .expect("read inputs after an edit");
        assert!(!after.quiet_since(&before, Some(0)));
        drop(pool);
        registry.close_all().await.expect("close pools");
    });
}

#[test]
fn a_kept_founding_that_is_cut_short_padded_or_damaged_is_unusable() {
    use super::writer::KeptFounding;
    let directory = TestDirectory::new("founding-malformed");
    let files = directory.files();
    let charter = ganbaru_sync_contracts::sign_charter(
        &ganbaru_sync_contracts::Charter {
            space: SpaceId::personal(VAULT_ID),
            founder: person().public_key(),
            kind: ganbaru_sync_contracts::SpaceKind::Personal,
            anchor_device_id: DEVICE_ID.to_string(),
            anchor_device_key: device().public_key(),
            anchor_tls_fingerprint: [11; 32],
            anchor_admin_key: anchor_keys().admin.public_key(),
            recovery_admin_key: anchor_keys().recovery.admin,
            discovery_key: [12; 32],
            created_at_ms: NOW_MS as i64,
        },
        &person(),
    )
    .expect("sign charter");
    assert_eq!(files.read_founding(), Ok(KeptFounding::None));
    files.write_founding(&charter).expect("keep the charter");
    assert_eq!(
        files.read_founding(),
        Ok(KeptFounding::Charter(Box::new(charter.clone())))
    );
    let bytes = charter.encode();
    let mut damaged: Vec<Vec<u8>> = (0..bytes.len())
        .map(|length| bytes[..length].to_vec())
        .collect();
    damaged.push([&bytes[..], &[0]].concat());
    // The reader decodes without verifying, as the founding pass verifies the founder's
    // signature before it resumes, so a damaged byte inside a field must fail that check.
    let mut flipped = bytes.clone();
    flipped[bytes.len() / 2] ^= 1;
    std::fs::write(files.founding_path(), &flipped).expect("keep damaged bytes");
    match files.read_founding() {
        Ok(KeptFounding::Charter(kept)) => {
            assert!(kept.verify(&person().public_key()).is_err());
        }
        other => assert!(matches!(other, Ok(KeptFounding::Unusable(_))), "{other:?}"),
    }
    damaged.push(vec![
        0xff;
        ganbaru_sync_contracts::bounds::MAX_CHARTER_BYTES
    ]);
    damaged.push(vec![
        0;
        ganbaru_sync_contracts::bounds::MAX_CHARTER_BYTES + 1
    ]);
    for (index, kept) in damaged.iter().enumerate() {
        std::fs::write(files.founding_path(), kept).expect("keep damaged bytes");
        assert!(
            matches!(files.read_founding(), Ok(KeptFounding::Unusable(_))),
            "damaged founding {index} of {} bytes: {:?}",
            kept.len(),
            files.read_founding()
        );
    }
    files.remove_founding().expect("remove the founding");
    std::fs::create_dir(files.founding_path()).expect("a directory at the founding path");
    assert!(!matches!(
        files.read_founding(),
        Ok(KeptFounding::Charter(_)) | Ok(KeptFounding::None)
    ));
}
