//! The two-device sync history of a paired seeded vault.
//!
//! A paired build turns the seeded vault into an enrolled member of its own personal space and
//! writes a second vault for the space's anchor, the coordinator desktop the member syncs with.
//! Both go through the real calls a linked vault makes. The anchor starts as a copy of the
//! seeded vault: it founds the space with a charter the seeded person signs, seals every seeded
//! row into signed operations, publishes its device encryption key, opens the first key epoch
//! from the vault's recovery kit, and enrolls the member. The member then adopts a snapshot copy
//! of the anchor's database, verified against the charter, with the device state the seeded
//! vault already held carried into it, and queues its own device key for the anchor. The two
//! exchange records and operations the way one replica session does (record pages, operation
//! lanes with apply and acknowledgement, wanted records, anchor marks, and the member's outbox),
//! through the engine with no network, which is the simulation harness the idle measurements
//! reach the hub through.
//!
//! The history then grows to the profile's counts: server configuration changes the anchor
//! sequences (set, change, and remove, ending with no server) bring the authorization records
//! to [`super::SeedCounts::sync_auth_records`], and single Quick note edits on both devices,
//! spread over the history and exchanged once per round, bring the member's stored operations
//! to [`super::SeedCounts::sync_ops`]. Every write passes the triggers, constraints, and
//! signature checks a live write passes.
//!
//! # What is and is not deterministic
//!
//! Device ids, times, the recovery kit, every replicated row, and each device's stored keys (root
//! secret, device signing key, device encryption key, written to the key store before the sync
//! calls read them) derive from the seed and the anchor, so the admin keys and the charter do
//! too. Writer key indexes and encryption nonces are random, because the engine draws them with
//! no seam for a seed, so writer ids and operation and record bytes differ between builds. Two
//! builds therefore hold the same replicated rows and the same counts, not the same bytes.
//!
//! # Layout
//!
//! The member is the seeded vault database, with device id
//! [`super::names::SEEDED_DEVICE_ID`]. The device folder holds the member's sync files and key
//! store, and [`HUB_DIR`] holds the anchor: its vault database, sync files, and key store. Key
//! stores seal with [`SeededKeyWrapper`], which any process opens again, so a cached build
//! stays usable. Device ids derive from fixed TLS certificate fingerprints, as a LAN pairing
//! derives them, without certificates: no network identity exists here.

use super::{DATABASE_FILE, PhaseTimer, Progress, Seed, SeedOptions, seeding_pool};
use super::{rng, seal_order};
use ganbaru_sync::{Engine, RecordCursor, SpaceContext, StoreOutcome, local};
use ganbaru_sync_contracts::{
    DeviceKeyPair, DeviceKind, Entry, RecoveryPublicKeys, RecoverySeed, Server, ServerConfig,
    ServerMode, SignedCharter, SpaceId,
};
use ganbaru_sync_network::key_wrap::{KeyWrapper, NONCE_BYTES, TAG_BYTES, WrapError};
use ganbaru_sync_replica::authority::{
    self, AnchorKeys, DeviceKeyPublication, Enrollment, Founding,
};
use ganbaru_sync_replica::backup;
use ganbaru_sync_replica::carry_forward;
use ganbaru_sync_replica::keys::SpaceKeys;
use ganbaru_sync_replica::outbox::Outbox;
use ganbaru_sync_replica::writer::{
    ActiveWriter, FileKeyStore, SpaceFiles, SuccessorPlan, SyncFiles, SyncKey, SyncKeyStore,
    create_writer, ensure_device_key,
};
use sqlx::SqlitePool;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Device id of the anchor, the coordinator desktop the seeded member syncs with.
pub(crate) const HUB_DEVICE_ID: &str = "d-p3fe3jes857hn88p973re9jdhj58k3t8";

/// The certificate fingerprint [`HUB_DEVICE_ID`] derives from.
pub(crate) const HUB_TLS_FINGERPRINT: [u8; 32] = [0x5e; 32];

/// Folder under a paired build's device folder that holds the anchor.
pub(crate) const HUB_DIR: &str = "hub";

/// Folder under a device folder that holds its sync files.
const SYNC_DIR: &str = "sync";

/// Folder under a device folder that holds its key store.
const KEYS_DIR: &str = "keys";

/// Operations one page of a lane carries at most, as a replica session's byte budget does.
const PAGE_BYTES: usize = 4 * 1024 * 1024;

/// Records one record page carries at most.
const RECORD_PAGE: usize = 256;

/// Rounds an exchange runs at most before it reports that the two devices never settled.
const EXCHANGE_ROUNDS: usize = 64;

/// Quick note edit rounds the operation history is spread over, one per day of history at most.
const EDIT_ROUNDS_PER_YEAR: u32 = 365;

/// A key store wrapper for seeded device folders: it stores secrets as they are, between an empty
/// nonce and tag, so any process opens a cached build's keys again. Production wrappers seal with
/// a platform key that a later test process never holds; seeded vaults guard nothing.
pub(crate) struct SeededKeyWrapper;

impl KeyWrapper for SeededKeyWrapper {
    fn wrap(&self, _alias: &str, _aad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, WrapError> {
        let mut sealed = vec![0; NONCE_BYTES];
        sealed.extend_from_slice(plaintext);
        sealed.resize(sealed.len() + TAG_BYTES, 0);
        Ok(sealed)
    }

    fn unwrap(&self, _alias: &str, _aad: &[u8], sealed: &[u8]) -> Result<Vec<u8>, WrapError> {
        sealed
            .get(NONCE_BYTES..sealed.len().saturating_sub(TAG_BYTES))
            .map(<[u8]>::to_vec)
            .ok_or_else(|| WrapError::Invalidated("the seeded key is truncated".to_string()))
    }

    fn forget(&self, _alias: &str) -> Result<(), WrapError> {
        Ok(())
    }
}

/// The key store of the device folder `device_dir` for `device_id`.
pub(crate) fn seeded_key_store(device_dir: &Path, device_id: &str) -> FileKeyStore {
    FileKeyStore::new(
        device_dir.join(KEYS_DIR),
        device_id.to_string(),
        Arc::new(SeededKeyWrapper),
    )
}

/// Stores the root secret, device signing key, and device encryption key of `device_id`,
/// derived from the seed, before any sync call reads them: the calls create a missing key at
/// random and keep a stored one.
fn store_seeded_keys(
    seed: &Seed<'_>,
    keys: &dyn SyncKeyStore,
    device_id: &str,
) -> Result<(), String> {
    let vault_id = super::SEEDED_VAULT_ID;
    keys.write(
        vault_id,
        SyncKey::DeviceRoot,
        &seed_bytes(seed, &format!("{device_id}-root")),
    )?;
    let device_seed = seed_bytes(seed, &format!("{device_id}-device"));
    keys.write(vault_id, SyncKey::Device, &device_key_pkcs8(&device_seed)?)?;
    keys.write(
        vault_id,
        SyncKey::DeviceEncryption,
        &seed_bytes(seed, &format!("{device_id}-encryption")),
    )
}

/// The PKCS#8 v2 document of the Ed25519 device key that `seed` derives, the encoding the key
/// store keeps a generated device key in: the private seed and the public key it derives.
pub(super) fn device_key_pkcs8(seed: &[u8; 32]) -> Result<Vec<u8>, String> {
    const PREFIX: [u8; 16] = [
        0x30, 0x53, 0x02, 0x01, 0x01, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04,
        0x20,
    ];
    const PUBLIC_PREFIX: [u8; 5] = [0xa1, 0x23, 0x03, 0x21, 0x00];
    let public = DeviceKeyPair::from_seed(seed)
        .map_err(|e| format!("derive the seeded device key: {e:?}"))?
        .public_key();
    let mut document = Vec::with_capacity(85);
    document.extend_from_slice(&PREFIX);
    document.extend_from_slice(seed);
    document.extend_from_slice(&PUBLIC_PREFIX);
    document.extend_from_slice(public.as_bytes());
    DeviceKeyPair::from_pkcs8(&document)
        .map_err(|e| format!("encode the seeded device key: {e:?}"))?;
    Ok(document)
}

/// The sync files of the personal space of the seeded vault in the device folder `device_dir`.
pub(crate) fn seeded_space_files(device_dir: &Path) -> Result<SpaceFiles, String> {
    Ok(
        SyncFiles::new(device_dir.join(SYNC_DIR), super::SEEDED_VAULT_ID)?
            .space(&SpaceId::personal(super::SEEDED_VAULT_ID)),
    )
}

/// One device of the paired history.
struct Device {
    device_id: &'static str,
    pool: SqlitePool,
    ctx: SpaceContext,
    files: SpaceFiles,
    writer: ActiveWriter,
}

/// The paired history's clock: deterministic instants between the history start and the
/// anchor, always moving forward.
struct Clock {
    now_ms: u64,
    end_ms: u64,
}

impl Clock {
    /// Advances by `step_ms`, never past the anchor, and returns the new time.
    fn advance(&mut self, step_ms: u64) -> u64 {
        self.now_ms = (self.now_ms + step_ms).min(self.end_ms);
        self.now_ms
    }

    /// Moves to `at_ms` when that is later, never past the anchor, and returns the time.
    fn reach(&mut self, at_ms: u64) -> u64 {
        self.now_ms = self.now_ms.max(at_ms.min(self.end_ms));
        self.now_ms
    }
}

/// Turns the seeded vault into the member of a two-device space and writes the anchor's vault
/// under `device_dir`, then grows the history to the profile's counts.
pub(crate) async fn seed(seed: &Seed<'_>, device_dir: &Path) -> Result<(), String> {
    let engine = Engine::vault();
    let mut clock = Clock {
        now_ms: millis_u64(seed.history_start())?,
        end_ms: millis_u64(seed.anchor())?,
    };
    let member_path = member_path(seed)?;
    let member_root = member_path
        .parent()
        .ok_or_else(|| "the seeded database has no folder".to_string())?;
    let mut timer = PhaseTimer::new(seed.options);
    convert_for_sync(seed.pool, member_root).await?;
    let hub_dir = device_dir.join(HUB_DIR);
    std::fs::create_dir_all(&hub_dir).map_err(|e| format!("create {}: {e}", hub_dir.display()))?;
    let hub_path = hub_dir.join(DATABASE_FILE);
    backup::vacuum_database(seed.pool, &hub_path).await?;
    let hub_pool = seeding_pool(&hub_path).await?;
    timer.lap("sync conversions and copy for the anchor");
    let result = async {
        let (mut hub, charter) = found_hub(
            seed,
            &engine,
            hub_pool.clone(),
            &hub_dir,
            &mut clock,
            &mut timer,
        )
        .await?;
        timer.lap("sync device key and first key epoch");
        let mut member = join_member(
            seed,
            &engine,
            device_dir,
            &member_path,
            &mut hub,
            &charter,
            &mut clock,
        )
        .await?;
        timer.lap("sync snapshot copy and enrollment");
        grow_records(seed, &engine, &mut hub, &mut member, device_dir, &mut clock).await?;
        timer.lap("sync authorization records");
        grow_operations(seed, &engine, &mut hub, &mut member, &mut clock).await?;
        timer.lap("sync operations");
        assert_settled(&engine, &mut hub, &mut member, &mut clock).await
    }
    .await;
    let finished = super::finish_seeding_pool(&hub_pool).await;
    hub_pool.close().await;
    result?;
    finished
}

/// The member's database file.
fn member_path(seed: &Seed<'_>) -> Result<PathBuf, String> {
    Ok(seed.pool.connect_options().get_filename().to_path_buf())
}

/// Runs the sync key conversions the vault open path runs before a vault syncs.
async fn convert_for_sync(pool: &SqlitePool, vault_root: &Path) -> Result<(), String> {
    ganbaru_projects::conversion::convert(pool, vault_root).await?;
    ganbaru_calendar::conversion::convert(pool).await?;
    ganbaru_notes::sync_keys::convert(pool).await?;
    ganbaru_chat::conversion::convert(pool).await?;
    ganbaru_chat::attachment_files::convert(pool, vault_root).await?;
    Ok(())
}

/// The recovery kit the anchor founds the space with, derived from the seed.
fn recovery_seed(seed: &Seed<'_>) -> RecoverySeed {
    RecoverySeed::from_bytes(seed_bytes(seed, "recovery-kit"))
}

/// 32 bytes from the seed's stream for `domain`.
fn seed_bytes(seed: &Seed<'_>, domain: &str) -> [u8; 32] {
    let mut stream = seed.rng(domain);
    let mut bytes = [0_u8; 32];
    for chunk in bytes.chunks_mut(8) {
        chunk.copy_from_slice(&stream.next_u64().to_le_bytes());
    }
    bytes
}

/// A device that founded the personal space and captured its rows but sealed none of them.
struct Founded {
    device: Device,
    charter: SignedCharter,
    anchor: AnchorKeys,
    kit: RecoveryPublicKeys,
    space_keys: Arc<SpaceKeys>,
}

/// Founds the personal space on the anchor: recovery kit, charter, and writer, with every row
/// captured for the first seal.
async fn found_space(
    seed: &Seed<'_>,
    engine: &Engine,
    pool: SqlitePool,
    hub_dir: &Path,
    now: u64,
) -> Result<Founded, String> {
    let vault_id = super::SEEDED_VAULT_ID;
    let keys = seeded_key_store(hub_dir, HUB_DEVICE_ID);
    store_seeded_keys(seed, &keys, HUB_DEVICE_ID)?;
    let files = seeded_space_files(hub_dir)?;
    let person = super::person_key(seed.options)?;
    let mut conn = pool.acquire().await.map_err(|e| e.to_string())?;
    let kit = local::store_recovery_kit_keys_if_absent(
        &mut conn,
        &recovery_public_keys(&recovery_seed(seed))?,
        now,
    )
    .await
    .map_err(|e| format!("store the recovery kit: {e}"))?;
    engine
        .init_space(&mut conn, vault_id, now)
        .await
        .map_err(|e| format!("initialize the anchor's space: {e}"))?;
    let ctx = local::space_context(&mut conn, vault_id)
        .await
        .map_err(|e| format!("read the anchor's space: {e}"))?
        .ok_or_else(|| "the anchor's space has no context".to_string())?;
    let anchor: AnchorKeys = authority::ensure_anchor_keys(&keys, vault_id, &ctx.space, Some(kit))?;
    let founding = Founding {
        device_id: HUB_DEVICE_ID,
        tls_fingerprint: HUB_TLS_FINGERPRINT,
        discovery_key: seed_bytes(seed, "discovery"),
        person: &person,
        now_ms: now,
    };
    let charter = authority::ensure_charter(engine, &mut conn, &ctx, &anchor, &founding).await?;
    let mut writer = create_writer(
        &files,
        &keys,
        SuccessorPlan::default(),
        &anchor.device,
        HUB_DEVICE_ID,
        now,
    )?;
    let space_keys = Arc::new(SpaceKeys::load(&keys, vault_id)?);
    writer.attach_keys(Arc::clone(&space_keys));
    sqlx::query("UPDATE sync_capture SET captured_at_ms = ?")
        .bind(i64::try_from(now).map_err(|e| e.to_string())?)
        .execute(&mut *conn)
        .await
        .map_err(|e| format!("stamp the anchor's captures: {e}"))?;
    engine
        .seed_captures(&mut conn, now)
        .await
        .map_err(|e| format!("capture the anchor's rows: {e}"))?;
    drop(conn);
    Ok(Founded {
        device: Device {
            device_id: HUB_DEVICE_ID,
            pool,
            ctx,
            files,
            writer,
        },
        charter,
        anchor,
        kit,
        space_keys,
    })
}

/// Founds the personal space on the anchor, seals the seeded rows, publishes the device key, and
/// opens the first key epoch.
async fn found_hub(
    seed: &Seed<'_>,
    engine: &Engine,
    pool: SqlitePool,
    hub_dir: &Path,
    clock: &mut Clock,
    timer: &mut PhaseTimer,
) -> Result<(Device, SignedCharter), String> {
    let Founded {
        device: mut hub,
        charter,
        anchor,
        kit,
        space_keys,
    } = found_space(seed, engine, pool, hub_dir, clock.now_ms).await?;
    timer.lap("sync founding and capture of the seeded rows");
    seal_backlog(engine, seed.options, &mut hub, clock.advance(1_000), timer).await?;
    let mut conn = hub.pool.acquire().await.map_err(|e| e.to_string())?;
    let mut outbox = Outbox::load(&hub.files.outbox_path())?;
    let now = clock.advance(1_000);
    match authority::publish_device_key(
        engine,
        &mut conn,
        &hub.ctx,
        &mut hub.writer.local(),
        space_keys.as_ref(),
        &mut outbox,
        now,
    )
    .await?
    {
        DeviceKeyPublication::Sequenced(_) => {}
        other => {
            return Err(format!(
                "the anchor did not publish its device key: {other:?}"
            ));
        }
    }
    let now = clock.advance(1_000);
    authority::start_key_epochs(
        engine,
        &mut conn,
        &hub.ctx,
        &anchor.admin,
        &mut hub.writer.local(),
        &kit,
        now,
    )
    .await?
    .map_err(|rejection| format!("open the first key epoch: {rejection}"))?
    .ok_or_else(|| "the recovery kit opened no key epoch".to_string())?;
    space_keys.open_epochs(engine, &mut conn, &hub.ctx).await?;
    drop(conn);
    commit_head(engine, &mut hub).await?;
    Ok((hub, charter))
}

fn recovery_public_keys(seed: &RecoverySeed) -> Result<RecoveryPublicKeys, String> {
    authority::recovery_public_keys(seed)
}

/// Replaces the member's database with a snapshot copy of the anchor's, as an enrollment does:
/// the copy drops the anchor's device state, its authorization records are verified against the
/// charter, and the member's own device state is carried into it before it takes the file's
/// place.
async fn adopt_snapshot_copy(
    seed: &Seed<'_>,
    engine: &Engine,
    hub: &Device,
    charter: &SignedCharter,
    member_path: &Path,
    now_ms: u64,
) -> Result<(), String> {
    let staged = member_path.with_extension("staged");
    backup::vacuum_database(&hub.pool, &staged).await?;
    backup::prepare_snapshot_copy(&staged).await?;
    let verified =
        carry_forward::reverify_replacement(engine, &staged, None, &hub.ctx, charter, now_ms)
            .await?;
    if verified.dropped > 0 {
        return Err(format!("the snapshot copy lost records: {verified:?}"));
    }
    carry_forward::restore_into_replacement(engine, member_path, &staged).await?;
    // The seeding pool holds one connection and reopens the file at its path when asked again.
    seed.pool
        .acquire()
        .await
        .map_err(|e| e.to_string())?
        .close()
        .await
        .map_err(|e| format!("close the member's database: {e}"))?;
    for suffix in ["-wal", "-shm", "-journal"] {
        let mut leftover = staged.clone().into_os_string();
        leftover.push(suffix);
        if Path::new(&leftover).exists() {
            return Err(format!("the snapshot copy was not closed: {leftover:?}"));
        }
    }
    std::fs::rename(&staged, member_path)
        .map_err(|e| format!("put the snapshot copy in place: {e}"))
}

/// Enrolls the seeded vault as a member of the anchor's space and settles its device key.
async fn join_member(
    seed: &Seed<'_>,
    engine: &Engine,
    device_dir: &Path,
    member_path: &Path,
    hub: &mut Device,
    charter: &SignedCharter,
    clock: &mut Clock,
) -> Result<Device, String> {
    let vault_id = super::SEEDED_VAULT_ID;
    let device_id = super::names::SEEDED_DEVICE_ID;
    let keys = seeded_key_store(device_dir, device_id);
    store_seeded_keys(seed, &keys, device_id)?;
    let files = seeded_space_files(device_dir)?;
    let device_key = ensure_device_key(&keys, vault_id)?;
    let now = clock.advance(60_000);
    let admin = authority::read_admin_key(
        &seeded_key_store(&device_dir.join(HUB_DIR), HUB_DEVICE_ID),
        vault_id,
        &hub.ctx.space,
    )?
    .ok_or_else(|| "the anchor has no admin key".to_string())?;
    {
        let mut conn = hub.pool.acquire().await.map_err(|e| e.to_string())?;
        authority::enroll(
            engine,
            &mut conn,
            &hub.ctx,
            &admin,
            &mut hub.writer.local(),
            Enrollment {
                device_id: device_id.to_string(),
                device_key: device_key.public_key(),
                tls_fingerprint: super::names::SEEDED_TLS_FINGERPRINT,
                label: "Desktop".to_string(),
                device_kind: DeviceKind::Desktop,
            },
            now,
        )
        .await?;
    }
    commit_head(engine, hub).await?;
    adopt_snapshot_copy(
        seed,
        engine,
        hub,
        charter,
        member_path,
        clock.advance(1_000),
    )
    .await?;
    let ctx = local::space_context(
        &mut *seed.pool.acquire().await.map_err(|e| e.to_string())?,
        vault_id,
    )
    .await
    .map_err(|e| format!("read the member's space: {e}"))?
    .ok_or_else(|| "the member's space has no context".to_string())?;
    let mut writer = create_writer(
        &files,
        &keys,
        SuccessorPlan::default(),
        &device_key,
        device_id,
        now,
    )?;
    let space_keys = Arc::new(SpaceKeys::load(&keys, vault_id)?);
    writer.attach_keys(Arc::clone(&space_keys));
    let mut member = Device {
        device_id,
        pool: seed.pool.clone(),
        ctx,
        files,
        writer,
    };
    exchange(engine, hub, &mut member, clock.advance(1_000)).await?;
    {
        let mut conn = member.pool.acquire().await.map_err(|e| e.to_string())?;
        let mut outbox = Outbox::load(&member.files.outbox_path())?;
        match authority::publish_device_key(
            engine,
            &mut conn,
            &member.ctx,
            &mut member.writer.local(),
            space_keys.as_ref(),
            &mut outbox,
            clock.advance(1_000),
        )
        .await?
        {
            DeviceKeyPublication::Queued => {}
            other => {
                return Err(format!(
                    "the member did not queue its device key: {other:?}"
                ));
            }
        }
    }
    exchange(engine, hub, &mut member, clock.advance(1_000)).await?;
    let mut conn = member.pool.acquire().await.map_err(|e| e.to_string())?;
    space_keys
        .open_epochs(engine, &mut conn, &member.ctx)
        .await?
        .ok_or_else(|| "the member opened no key epoch".to_string())?;
    Ok(member)
}

/// Seals every capture of `device` at `now_ms`, one bounded batch of the backlog at a time, see
/// [`seal_order`].
async fn seal_backlog(
    engine: &Engine,
    options: SeedOptions,
    device: &mut Device,
    now_ms: u64,
    timer: &mut PhaseTimer,
) -> Result<(), String> {
    let batches = {
        let mut conn = device.pool.acquire().await.map_err(|e| e.to_string())?;
        let batches = seal_order::seal_batches(engine, &mut conn).await?;
        seal_order::hold_all(&mut conn).await?;
        batches
    };
    timer.lap("sync order of the first seal");
    let calls = batches.len();
    let rows: usize = batches.iter().map(Vec::len).sum();
    let mut progress = Progress::new(options, "batch of the first seal", calls as u64);
    for batch in batches {
        {
            let mut conn = device.pool.acquire().await.map_err(|e| e.to_string())?;
            seal_order::release(&mut conn, &batch).await?;
        }
        seal_all(engine, device, now_ms).await?;
        progress.step();
    }
    timer.lap(&format!(
        "sync first seal of {rows} rows in {calls} batches"
    ));
    Ok(())
}

/// Seals every capture of `device` at `now_ms`, one seal call after another until none remain.
async fn seal_all(engine: &Engine, device: &mut Device, now_ms: u64) -> Result<(), String> {
    let mut conn = device.pool.acquire().await.map_err(|e| e.to_string())?;
    loop {
        let report = engine
            .seal(&mut conn, &device.ctx, &mut device.writer.local(), now_ms)
            .await
            .map_err(|e| format!("seal on {}: {e}", device.device_id))?;
        if !report.invalid_rows.is_empty() || report.denied_changes > 0 {
            return Err(format!(
                "sealing on {} refused rows: {:?}, {} denied",
                device.device_id, report.invalid_rows, report.denied_changes
            ));
        }
        if report.suspended || report.joining {
            return Err(format!("{} cannot seal yet: {report:?}", device.device_id));
        }
        if let Some(seq) = report.last_seq {
            device.writer.committed(seq)?;
        }
        if !report.more {
            return Ok(());
        }
    }
}

/// Records the stored head of a device's own writer as committed, after calls that seal
/// without reporting a sequence.
async fn commit_head(engine: &Engine, device: &mut Device) -> Result<(), String> {
    let mut conn = device.pool.acquire().await.map_err(|e| e.to_string())?;
    let head = engine
        .stored_vector(&mut conn, &device.ctx)
        .await
        .map_err(|e| format!("read the stored vector: {e}"))?
        .get(&device.writer.id());
    device.writer.committed(head)
}

/// One replica session between the anchor and the member at `now_ms`, repeated until neither
/// side stores anything new: record pages both ways, the operation lanes both ways with apply
/// and acknowledgement, wanted records, anchor marks on the member, and the member's outbox
/// sequenced by the anchor.
async fn exchange(
    engine: &Engine,
    hub: &mut Device,
    member: &mut Device,
    now_ms: u64,
) -> Result<(), String> {
    for _ in 0..EXCHANGE_ROUNDS {
        let mut changed = false;
        if pull_records(engine, hub, member, now_ms).await? {
            apply_all(engine, member, now_ms).await?;
            changed = true;
        }
        if pull_records(engine, member, hub, now_ms).await? {
            apply_all(engine, hub, now_ms).await?;
            changed = true;
        }
        changed |= forward(engine, hub, member, now_ms).await?;
        changed |= forward(engine, member, hub, now_ms).await?;
        if fetch_wanted_records(engine, hub, member, now_ms).await? {
            apply_all(engine, member, now_ms).await?;
            changed = true;
        }
        if fetch_wanted_records(engine, member, hub, now_ms).await? {
            apply_all(engine, hub, now_ms).await?;
            changed = true;
        }
        record_anchor_marks(engine, hub, member).await?;
        changed |= sequence_member_outbox(engine, hub, member, now_ms).await?;
        commit_head(engine, hub).await?;
        commit_head(engine, member).await?;
        if !changed {
            return Ok(());
        }
    }
    Err("the anchor and the member never settled".to_string())
}

/// Stores every record `from` holds in `to`. Returns whether `to` admitted any.
async fn pull_records(
    engine: &Engine,
    from: &mut Device,
    to: &mut Device,
    now_ms: u64,
) -> Result<bool, String> {
    let mut from_conn = from.pool.acquire().await.map_err(|e| e.to_string())?;
    let mut to_conn = to.pool.acquire().await.map_err(|e| e.to_string())?;
    let mut cursor = RecordCursor::default();
    let mut admitted = false;
    loop {
        let page = engine
            .record_page(&mut from_conn, &from.ctx, &cursor, PAGE_BYTES, RECORD_PAGE)
            .await
            .map_err(|e| format!("read records of {}: {e}", from.device_id))?;
        let envelopes: Vec<Vec<u8>> = page.envelopes.into_iter().map(|e| e.bytes).collect();
        let admission = engine
            .admit_records(&mut to_conn, &to.ctx, &envelopes, now_ms)
            .await
            .map_err(|e| format!("admit records on {}: {e}", to.device_id))?;
        admitted |= admission.admitted > 0;
        cursor = page.cursor;
        if !page.more {
            return Ok(admitted);
        }
    }
}

/// Answers the records and certificates `to` wants from `from`. Returns whether `to` admitted
/// any.
async fn fetch_wanted_records(
    engine: &Engine,
    from: &mut Device,
    to: &mut Device,
    now_ms: u64,
) -> Result<bool, String> {
    let mut from_conn = from.pool.acquire().await.map_err(|e| e.to_string())?;
    let mut to_conn = to.pool.acquire().await.map_err(|e| e.to_string())?;
    let mut admitted = false;
    for _ in 0..EXCHANGE_ROUNDS {
        let wants = engine
            .record_wants(&mut to_conn, &to.ctx, RECORD_PAGE, &BTreeSet::new())
            .await
            .map_err(|e| format!("read wanted records of {}: {e}", to.device_id))?;
        if wants.hashes.is_empty() && wants.writers.is_empty() {
            break;
        }
        let mut found = engine
            .records_by_hash(
                &mut from_conn,
                &from.ctx,
                &wants.hashes,
                PAGE_BYTES,
                RECORD_PAGE,
            )
            .await
            .map_err(|e| format!("read records by hash: {e}"))?;
        found.extend(
            engine
                .certificates_of(
                    &mut from_conn,
                    &from.ctx,
                    &wants.writers,
                    PAGE_BYTES,
                    RECORD_PAGE,
                )
                .await
                .map_err(|e| format!("read writer certificates: {e}"))?,
        );
        let envelopes: Vec<Vec<u8>> = found.into_iter().map(|e| e.bytes).collect();
        let admission = engine
            .admit_records(&mut to_conn, &to.ctx, &envelopes, now_ms)
            .await
            .map_err(|e| format!("admit wanted records on {}: {e}", to.device_id))?;
        if admission.admitted == 0 {
            break;
        }
        admitted = true;
    }
    Ok(admitted)
}

/// Sends `to` every operation `from` stores past `to`'s stored vector, the pages of writers
/// that carry authorization entries first, then applies and acknowledges on `to`. Returns
/// whether `to` stored anything new.
async fn forward(
    engine: &Engine,
    from: &mut Device,
    to: &mut Device,
    now_ms: u64,
) -> Result<bool, String> {
    let mut stored = false;
    loop {
        let page = {
            let mut to_conn = to.pool.acquire().await.map_err(|e| e.to_string())?;
            let known = engine
                .stored_vector(&mut to_conn, &to.ctx)
                .await
                .map_err(|e| format!("read the stored vector of {}: {e}", to.device_id))?;
            drop(to_conn);
            let mut from_conn = from.pool.acquire().await.map_err(|e| e.to_string())?;
            engine
                .ops_after(&mut from_conn, &from.ctx, &known, PAGE_BYTES)
                .await
                .map_err(|e| format!("read operations of {}: {e}", from.device_id))?
        };
        if page.ops.is_empty() {
            break;
        }
        let mut to_conn = to.pool.acquire().await.map_err(|e| e.to_string())?;
        let outcomes = engine
            .store_many(&mut to_conn, &to.ctx, &page.ops, now_ms)
            .await
            .map_err(|e| format!("store operations on {}: {e}", to.device_id))?;
        drop(to_conn);
        let mut progressed = false;
        for outcome in outcomes {
            match outcome {
                StoreOutcome::Stored { held: None } => progressed = true,
                StoreOutcome::Duplicate => {}
                other => {
                    return Err(format!(
                        "{} refused an operation of {}: {other:?}",
                        to.device_id, from.device_id
                    ));
                }
            }
        }
        stored |= progressed;
        apply_all(engine, to, now_ms).await?;
        if !page.more || !progressed {
            break;
        }
    }
    let mut to_conn = to.pool.acquire().await.map_err(|e| e.to_string())?;
    let report = engine
        .acknowledge(&mut to_conn, &to.ctx, &mut to.writer.local(), now_ms)
        .await
        .map_err(|e| format!("acknowledge on {}: {e}", to.device_id))?;
    drop(to_conn);
    if let Some(seq) = report.last_seq {
        to.writer.committed(seq)?;
    }
    Ok(stored)
}

/// Applies on `device` until nothing ready remains.
async fn apply_all(engine: &Engine, device: &mut Device, now_ms: u64) -> Result<(), String> {
    let mut conn = device.pool.acquire().await.map_err(|e| e.to_string())?;
    for _ in 0..100_000 {
        let report = engine
            .apply(
                &mut conn,
                &device.ctx,
                Some(&mut device.writer.local()),
                now_ms,
            )
            .await
            .map_err(|e| format!("apply on {}: {e}", device.device_id))?;
        if report.local_writer_frozen {
            return Err(format!("the writer of {} froze", device.device_id));
        }
        if report.held > 0 {
            return Err(format!(
                "{} held {} operations",
                device.device_id, report.held
            ));
        }
        if let Some(seq) = report.seal.as_ref().and_then(|seal| seal.last_seq) {
            device.writer.committed(seq)?;
        }
        if !report.more {
            return Ok(());
        }
    }
    Err(format!("{} never finished applying", device.device_id))
}

/// Records on the member which operations the anchor stores, as a session with the anchor does.
async fn record_anchor_marks(
    engine: &Engine,
    hub: &mut Device,
    member: &mut Device,
) -> Result<(), String> {
    let mut hub_conn = hub.pool.acquire().await.map_err(|e| e.to_string())?;
    let stored = engine
        .stored_vector(&mut hub_conn, &hub.ctx)
        .await
        .map_err(|e| format!("read the anchor's stored vector: {e}"))?;
    drop(hub_conn);
    let mut conn = member.pool.acquire().await.map_err(|e| e.to_string())?;
    engine
        .record_anchor_marks(&mut conn, &member.ctx, hub.device_id, &stored)
        .await
        .map(|_| ())
        .map_err(|e| format!("record anchor marks: {e}"))
}

/// Sequences on the anchor every proposal waiting in the member's outbox and settles the
/// outbox with the answers. Returns whether the anchor sequenced any.
async fn sequence_member_outbox(
    engine: &Engine,
    hub: &mut Device,
    member: &mut Device,
    now_ms: u64,
) -> Result<bool, String> {
    let mut outbox = Outbox::load(&member.files.outbox_path())?;
    {
        let mut conn = member.pool.acquire().await.map_err(|e| e.to_string())?;
        outbox.prune(engine, &mut conn, &member.ctx).await?;
    }
    let pending = outbox.pending();
    if pending.is_empty() {
        return Ok(false);
    }
    let mut sequenced = false;
    let mut hub_conn = hub.pool.acquire().await.map_err(|e| e.to_string())?;
    for proposal in pending {
        let outcome = authority::sequence(
            engine,
            &mut hub_conn,
            &hub.ctx,
            &mut hub.writer.local(),
            &proposal,
            now_ms,
        )
        .await?;
        sequenced |= outcome.is_ok();
        outbox.settle(&proposal.hash(), outcome)?;
    }
    Ok(sequenced)
}

/// Brings the stored authorization records to the profile's count with server configuration
/// changes the anchor sequences, spread over the first half of the history and ending with no
/// server configured.
async fn grow_records(
    seed: &Seed<'_>,
    engine: &Engine,
    hub: &mut Device,
    member: &mut Device,
    member_dir: &Path,
    clock: &mut Clock,
) -> Result<(), String> {
    let target = i64::from(seed.counts.sync_auth_records);
    let present = auth_records(&member.pool).await?;
    let missing = target - present;
    let changes = server_config_changes(missing)?;
    if changes.is_empty() {
        return Ok(());
    }
    let admin = authority::read_admin_key(
        &seeded_key_store(&member_dir.join(HUB_DIR), HUB_DEVICE_ID),
        super::SEEDED_VAULT_ID,
        &hub.ctx.space,
    )?
    .ok_or_else(|| "the anchor has no admin key".to_string())?;
    let span = clock.end_ms.saturating_sub(clock.now_ms) / 2;
    let step = span / u64::try_from(changes.len() + 1).unwrap_or(1);
    for server in changes {
        let now = clock.advance(step);
        let charter = engine
            .charter(
                &mut *hub.pool.acquire().await.map_err(|e| e.to_string())?,
                &hub.ctx,
            )
            .await
            .map_err(|e| format!("read the charter: {e}"))?
            .ok_or_else(|| "the anchor has no charter".to_string())?;
        let proposal = authority::propose(
            hub.ctx.space,
            charter.hash(),
            &admin,
            Entry::ServerConfig(ServerConfig { server }),
            now,
        )?;
        let mut conn = hub.pool.acquire().await.map_err(|e| e.to_string())?;
        authority::sequence(
            engine,
            &mut conn,
            &hub.ctx,
            &mut hub.writer.local(),
            &proposal,
            now,
        )
        .await?
        .map_err(|rejection| format!("sequence a server configuration: {rejection}"))?;
        drop(conn);
        exchange(engine, hub, member, now).await?;
    }
    let present = auth_records(&member.pool).await?;
    if present != target {
        return Err(format!(
            "the member stores {present} authorization records, not {target}"
        ));
    }
    Ok(())
}

/// Server configurations whose sequencing adds `missing` records and leaves no server: pairs of
/// a relay and its removal, with one relay change first when `missing` is odd.
fn server_config_changes(missing: i64) -> Result<Vec<Option<Server>>, String> {
    if missing < 0 || missing == 1 {
        return Err(format!(
            "the paired history cannot reach the profile's authorization records ({missing} \
             missing)"
        ));
    }
    let relay = |port: u16| {
        Some(Server {
            mode: ServerMode::Relay,
            endpoints: vec![format!("relay.seeded.invalid:{port}")],
            certificate_fingerprint: [port.to_le_bytes()[0]; 32],
        })
    };
    let mut changes = Vec::new();
    let mut remaining = missing;
    if remaining % 2 == 1 {
        changes.extend([relay(8443), relay(9443), None]);
        remaining -= 3;
    }
    for index in 0..remaining / 2 {
        changes.extend([
            relay(10_000 + u16::try_from(index % 50_000).unwrap_or(0)),
            None,
        ]);
    }
    Ok(changes)
}

/// Authorization records `pool` stores, certificates and evidence left out.
async fn auth_records(pool: &SqlitePool) -> Result<i64, String> {
    sqlx::query_scalar("SELECT COUNT(*) FROM sync_auth_envelopes WHERE role = 'record'")
        .fetch_one(pool)
        .await
        .map_err(|e| format!("count authorization records: {e}"))
}

/// Operations `pool` stores.
async fn stored_ops(pool: &SqlitePool) -> Result<i64, String> {
    sqlx::query_scalar("SELECT COUNT(*) FROM sync_ops")
        .fetch_one(pool)
        .await
        .map_err(|e| format!("count operations: {e}"))
}

/// Brings the member's stored operations to the profile's count with single Quick note edits
/// on both devices, spread over the rest of the history and exchanged once per round, then
/// with edits on the member alone, each exchanged right away, until the count is exact.
async fn grow_operations(
    seed: &Seed<'_>,
    engine: &Engine,
    hub: &mut Device,
    member: &mut Device,
    clock: &mut Clock,
) -> Result<(), String> {
    let target = i64::from(seed.counts.sync_ops);
    let notes: Vec<String> =
        sqlx::query_scalar("SELECT id FROM quick_notes WHERE trashed_at IS NULL ORDER BY id")
            .fetch_all(&member.pool)
            .await
            .map_err(|e| format!("list Quick notes: {e}"))?;
    if notes.len() < 2 {
        return Err("the paired history needs two Quick notes to edit".to_string());
    }
    let (hub_notes, member_notes) = notes.split_at(notes.len() / 2);
    let mut hub_rng = seed.rng("sync-history-anchor");
    let mut member_rng = seed.rng("sync-history-member");
    let rounds = u64::from(EDIT_ROUNDS_PER_YEAR) * u64::from(seed.counts.span_days) / 365;
    // Each round also seals up to one acknowledgement per device; the last rounds leave room
    // for them.
    let reserve = 4;
    let first_ms = clock.now_ms;
    let finish_ms = clock.end_ms.saturating_sub(60 * 60 * 1000);
    let mut edit = 0_u64;
    let before = stored_ops(&member.pool).await?;
    let grown = |stored: i64| u64::try_from(stored - before).unwrap_or(0);
    let mut progress = Progress::new(seed.options, "sync operation", grown(target));
    for round in 0..rounds {
        let missing = target - stored_ops(&member.pool).await? - reserve;
        let left = i64::try_from(rounds - round).unwrap_or(1);
        let this_round = (missing / left).max(0);
        if this_round == 0 && missing <= 0 {
            break;
        }
        clock.reach(first_ms + finish_ms.saturating_sub(first_ms) * round / rounds.max(1));
        let (mut hub_edits, mut member_edits) = (Vec::new(), Vec::new());
        for index in 0..this_round {
            edit += 1;
            let planned = (edit, clock.advance(1_000));
            if index % 2 == 0 {
                member_edits.push(planned);
            } else {
                hub_edits.push(planned);
            }
        }
        // Each device writes its own database, so both edit at once.
        tokio::try_join!(
            edit_notes(engine, hub, hub_notes, &mut hub_rng, &hub_edits),
            edit_notes(engine, member, member_notes, &mut member_rng, &member_edits),
        )?;
        exchange(engine, hub, member, clock.now_ms).await?;
        progress.reach(grown(stored_ops(&member.pool).await?));
    }
    loop {
        let present = stored_ops(&member.pool).await?;
        if present >= target {
            if present > target {
                return Err(format!(
                    "the member stores {present} operations, past {target}"
                ));
            }
            return Ok(());
        }
        edit += 1;
        edit_note(
            engine,
            member,
            member_notes,
            &mut member_rng,
            edit,
            clock.advance(1_000),
        )
        .await?;
        exchange(engine, hub, member, clock.now_ms).await?;
    }
}

/// Makes the planned edits of one round on `device`, each given by its number and time.
async fn edit_notes(
    engine: &Engine,
    device: &mut Device,
    ids: &[String],
    rng: &mut rng::SplitMix64,
    edits: &[(u64, u64)],
) -> Result<(), String> {
    for (edit, now_ms) in edits {
        edit_note(engine, device, ids, rng, *edit, *now_ms).await?;
    }
    Ok(())
}

/// Renames one of `ids` on `device` and seals it as one operation. The title is the one Quick
/// note field no other column derives from, so the edit keeps the note's runs and plain text in
/// agreement without the domain write, which stamps the wall clock.
async fn edit_note(
    engine: &Engine,
    device: &mut Device,
    ids: &[String],
    rng: &mut rng::SplitMix64,
    edit: u64,
    now_ms: u64,
) -> Result<(), String> {
    let id = rng.pick(ids).clone();
    let at = chrono::DateTime::<chrono::Utc>::from_timestamp_millis(
        i64::try_from(now_ms).map_err(|e| e.to_string())?,
    )
    .ok_or_else(|| "edit time out of range".to_string())?;
    sqlx::query(
        "UPDATE quick_notes SET title = ?, revision = revision + 1, updated_at = ? WHERE id = ?",
    )
    .bind(format!("{} ({edit})", rng.sentence(2, 8)))
    .bind(rng::stamp(at))
    .bind(&id)
    .execute(&device.pool)
    .await
    .map_err(|e| format!("edit a Quick note: {e}"))?;
    let mut conn = device.pool.acquire().await.map_err(|e| e.to_string())?;
    let report = engine
        .seal(&mut conn, &device.ctx, &mut device.writer.local(), now_ms)
        .await
        .map_err(|e| format!("seal an edit on {}: {e}", device.device_id))?;
    drop(conn);
    match report.last_seq {
        Some(seq) if report.sealed_ops == 1 => device.writer.committed(seq),
        _ => Err(format!("an edit on {} sealed {report:?}", device.device_id)),
    }
}

/// Checks the end state: two live devices, every key epoch complete, nothing captured, held,
/// or queued, and one more session at the final time changes nothing.
async fn assert_settled(
    engine: &Engine,
    hub: &mut Device,
    member: &mut Device,
    clock: &mut Clock,
) -> Result<(), String> {
    let now = clock.now_ms;
    let before = (
        stored_ops(&member.pool).await?,
        auth_records(&member.pool).await?,
    );
    exchange(engine, hub, member, now).await?;
    let after = (
        stored_ops(&member.pool).await?,
        auth_records(&member.pool).await?,
    );
    if before != after {
        return Err(format!(
            "a final session still moved operations: {before:?} to {after:?}"
        ));
    }
    for device in [&*hub, &*member] {
        let captured: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sync_capture")
            .fetch_one(&device.pool)
            .await
            .map_err(|e| e.to_string())?;
        if captured != 0 {
            return Err(format!(
                "{} still holds {captured} captures",
                device.device_id
            ));
        }
        let ops = stored_ops(&device.pool).await?;
        if ops != after.0 {
            return Err(format!(
                "{} stores {ops} operations, the member {}",
                device.device_id, after.0
            ));
        }
    }
    let outbox = Outbox::load(&member.files.outbox_path())?;
    if !outbox.pending().is_empty() {
        return Err("the member's outbox still holds proposals".to_string());
    }
    let mut conn = member.pool.acquire().await.map_err(|e| e.to_string())?;
    let view = engine
        .authorization(&mut conn, &member.ctx)
        .await
        .map_err(|e| format!("read the member's authorization: {e}"))?
        .ok_or_else(|| "the member has no charter".to_string())?;
    let live: Vec<&str> = view
        .devices
        .iter()
        .filter(|device| device.removed_revision.is_none())
        .map(|device| device.device_id.as_str())
        .collect();
    if live != [HUB_DEVICE_ID, super::names::SEEDED_DEVICE_ID]
        && live != [super::names::SEEDED_DEVICE_ID, HUB_DEVICE_ID]
    {
        return Err(format!("the space's live devices are {live:?}"));
    }
    Ok(())
}

/// Milliseconds since the Unix epoch of `at`.
fn millis_u64(at: chrono::DateTime<chrono::Utc>) -> Result<u64, String> {
    u64::try_from(rng::millis(at)).map_err(|_| "a seeded time precedes 1970".to_string())
}

#[cfg(test)]
mod first_seal;
