//! Carry-forward of locally stored operations and device state across a vault database
//! replacement.
//!
//! Before a snapshot replaces the vault, every operation the current database stores and the
//! replacement lacks is written to a device-local bundle, stored and applied in the staged
//! replacement, and the bundle is deleted. The receiver's `Local` rows and columns are then
//! copied from the current database into the replacement. The current database stays the vault
//! until the replacement is renamed into place, so a failure at any step loses nothing. A bundle
//! that a failure leaves behind is prepended to the next replacement's bundle, and a service
//! start imports it into the open vault, where its operations are already stored.

use super::writer::{SpaceFiles, SyncFiles};
use ganbaru_atomic_files::{FileAccess, StagedFile, create_directories_within};
use ganbaru_db::DatabasePoolRegistry;
use ganbaru_sync::assets::{AssetClass, CONTENT_TYPE_EXTENSIONS, UNKNOWN_EXTENSION, is_sha256_hex};
use ganbaru_sync::local::{
    self, MAX_BUNDLE_BYTES, StagedSharedSpace, decode_bundle, encode_bundle,
    verified_replacement_vector,
};
use ganbaru_sync::manifest::Manifest;
use ganbaru_sync::{CarryReport, Engine, LocalRestoreReport, ReverifyReport, SpaceContext};
use ganbaru_sync_contracts::{SignedCharter, SpaceId, WriterId};
use sha2::{Digest as _, Sha256};
use sqlx::{Connection as _, SqliteConnection};
use std::collections::BTreeSet;
use std::io::Read as _;
use std::path::Path;

/// Error for a carry bundle that is not a regular file within the bundle limit.
const BUNDLE_TOO_LARGE: &str = "carry-forward bundle is not a file within the size limit";
/// Bytes read at a time while an asset file is carried into a replacement.
const CARRY_BUFFER_BYTES: usize = 64 * 1024;

/// Exports the operations of `current` that `replacement` lacks into one carry bundle per
/// space, after any bundle an interrupted replacement left. Returns how many operations the
/// bundles hold. Pending captures refuse the export, because they would be lost, and so does a
/// shared space with operations to carry that `replacement` does not hold.
pub async fn export(
    engine: &Engine,
    current: &Path,
    replacement: &Path,
    files: &SyncFiles,
    own_device_id: &str,
) -> Result<usize, String> {
    Ok(
        export_spaces(engine, current, replacement, files, own_device_id)
            .await?
            .iter()
            .map(|exported| exported.count)
            .sum(),
    )
}

/// The carry bundle of one space written for a replacement.
struct Exported {
    /// The sync space of the current database.
    ctx: SpaceContext,
    /// Operations the bundle holds.
    count: usize,
    /// The writers the current database certifies to this device, which the replacement
    /// cannot relabel.
    own_writers: BTreeSet<WriterId>,
}

/// Carries the operations of `current` that the staged `replacement` lacks into it: exports
/// them into one carry bundle per space, stores and applies each bundle in the replacement,
/// personal space first, and deletes it. Returns the reports added together, or `None` when
/// `current` has no sync space, `replacement` holds other charters, or nothing was pending.
pub async fn carry_into_replacement(
    engine: &Engine,
    current: &Path,
    replacement: &Path,
    files: &SyncFiles,
    own_device_id: &str,
    now_ms: u64,
) -> Result<Option<CarryReport>, String> {
    let exported = export_spaces(engine, current, replacement, files, own_device_id).await?;
    if exported.is_empty() {
        return Ok(None);
    }
    let mut conn = open_staged(replacement).await?;
    let imported =
        import_exported(engine, &mut conn, &exported, files, own_device_id, now_ms).await;
    close_staged(conn, imported).await
}

/// Imports the bundle of every exported space into `conn` in order.
async fn import_exported(
    engine: &Engine,
    conn: &mut SqliteConnection,
    exported: &[Exported],
    files: &SyncFiles,
    own_device_id: &str,
    now_ms: u64,
) -> Result<Option<CarryReport>, String> {
    let mut total = None;
    for space in exported {
        let report = import_bundle(
            engine,
            conn,
            &space.ctx,
            files,
            own_device_id,
            &space.own_writers,
            now_ms,
        )
        .await?;
        total = add_reports(total, report);
    }
    Ok(total)
}

/// Adds two optional carry reports, `None` only when both are.
fn add_reports(total: Option<CarryReport>, report: Option<CarryReport>) -> Option<CarryReport> {
    match (total, report) {
        (Some(total), Some(report)) => Some(CarryReport {
            stored: total.stored + report.stored,
            refused_foreign: total.refused_foreign + report.refused_foreign,
            applied: total.applied + report.applied,
            pending_captures: total.pending_captures || report.pending_captures,
        }),
        (total, report) => total.or(report),
    }
}

/// Copies the `Local` rows and columns of `current` into the staged `replacement` and resolves
/// the references the copy leaves dangling. See [`local::restore_local_state`].
pub async fn restore_into_replacement(
    engine: &Engine,
    current: &Path,
    replacement: &Path,
) -> Result<LocalRestoreReport, String> {
    let mut conn = open_staged(replacement).await?;
    let restored = local::restore_local_state(&mut conn, engine.manifest(), current)
        .await
        .map_err(|error| format!("restore device state: {error}"));
    close_staged(conn, restored).await
}

/// Rebuilds the authorization record store of the staged `replacement` under `charter`, which the
/// receiving device trusts, and merges the verified envelopes of `live` when given. See
/// [`Engine::reverify_staged_authorization`].
pub async fn reverify_replacement(
    engine: &Engine,
    replacement: &Path,
    live: Option<&mut SqliteConnection>,
    ctx: &SpaceContext,
    charter: &SignedCharter,
    now_ms: u64,
) -> Result<ReverifyReport, String> {
    let mut conn = open_staged(replacement).await?;
    let report = reverify_all(engine, &mut conn, live, ctx, charter, now_ms).await;
    close_staged(conn, report).await
}

/// Rebuilds the personal space's record store of `staged` under `charter`, then every shared
/// space the copy holds. See [`reverify_staged_shared`].
async fn reverify_all(
    engine: &Engine,
    staged: &mut SqliteConnection,
    mut live: Option<&mut SqliteConnection>,
    ctx: &SpaceContext,
    charter: &SignedCharter,
    now_ms: u64,
) -> Result<ReverifyReport, String> {
    let report = engine
        .reverify_staged_authorization(staged, live.as_deref_mut(), ctx, charter, now_ms)
        .await
        .map_err(|error| format!("verify the copy's sync log: {error}"))?;
    reverify_staged_shared(engine, staged, live, ctx.space, now_ms).await?;
    Ok(report)
}

/// Rebuilds the record store of every active shared space of a staged copy whose personal space
/// `personal` was already rebuilt, parent first, and clears the device the copy names for the
/// local writer of each space. Returns how many shared spaces were rebuilt.
///
/// An active shared space is trusted when its verified parent binds its charter, or when `live`
/// already holds that same charter, whose records are then merged. One without a charter is
/// kept only while a verified bind names it and it stores no records, loses the binds the copy
/// holds for it, and verifies no child. Any other active shared space refuses the copy,
/// because nothing the receiver trusts vouches for its founder. A closed space neither seals
/// nor serves, so it is kept as the copy holds it, unless `live` holds it active under the
/// same charter.
pub async fn reverify_staged_shared(
    engine: &Engine,
    staged: &mut SqliteConnection,
    mut live: Option<&mut SqliteConnection>,
    personal: SpaceId,
    now_ms: u64,
) -> Result<usize, String> {
    local::forget_staged_local_devices(staged)
        .await
        .map_err(|error| format!("clear the copy's local devices: {error}"))?;
    let staged_spaces = local::staged_shared_spaces(staged)
        .await
        .map_err(|error| format!("read the copy's shared spaces: {error}"))?;
    if let Some(live) = live.as_deref_mut() {
        refuse_closed_live_spaces(&staged_spaces, live).await?;
    }
    let mut pending: Vec<StagedSharedSpace> = staged_spaces
        .into_iter()
        .filter(|space| space.active)
        .collect();
    let mut verified = BTreeSet::from([personal]);
    let mut rebuilt = 0;
    loop {
        let (ready, waiting): (Vec<_>, Vec<_>) = pending.into_iter().partition(|space| {
            space
                .parent
                .is_some_and(|parent| verified.contains(&parent))
        });
        pending = waiting;
        if ready.is_empty() {
            break;
        }
        for space in ready {
            // Only a space rebuilt under its charter vouches for its children: the binds of a
            // charterless one come from the sender alone.
            if reverify_shared(engine, staged, live.as_deref_mut(), &space, now_ms).await? {
                rebuilt += 1;
                verified.insert(space.space);
            }
        }
    }
    if pending.is_empty() {
        Ok(rebuilt)
    } else {
        Err(UNTRUSTED_SHARED_SPACE.to_string())
    }
}

/// Refuses a copy that marks closed a shared space the live vault holds active under the same
/// charter. Closing follows a bind the live log does not show dropped, so the sender would
/// otherwise stop this device taking part in a space it still belongs to.
async fn refuse_closed_live_spaces(
    staged: &[StagedSharedSpace],
    live: &mut SqliteConnection,
) -> Result<(), String> {
    let live_spaces = local::staged_shared_spaces(live)
        .await
        .map_err(|error| format!("read the live shared spaces: {error}"))?;
    for space in staged.iter().filter(|space| !space.active) {
        let held = live_spaces.iter().any(|held| {
            held.space == space.space
                && held.active
                && held.charter.is_some()
                && held.charter == space.charter
        });
        if held {
            return Err(
                "the copy closes a shared space this device still takes part in".to_string(),
            );
        }
    }
    Ok(())
}

/// Error for a staged active shared space nothing the receiver trusts vouches for.
const UNTRUSTED_SHARED_SPACE: &str = "the copy holds a shared space no verified bind names";

/// Rebuilds one staged shared space whose parent is verified. Returns whether it had a charter
/// to rebuild under, and refuses a space its parent does not vouch for.
async fn reverify_shared(
    engine: &Engine,
    staged: &mut SqliteConnection,
    live: Option<&mut SqliteConnection>,
    space: &StagedSharedSpace,
    now_ms: u64,
) -> Result<bool, String> {
    let Some(parent) = space.parent else {
        return Err(UNTRUSTED_SHARED_SPACE.to_string());
    };
    let bound = local::bound_charter_digests(staged, parent, space.space)
        .await
        .map_err(|error| format!("read the copy's binds: {error}"))?;
    let Some(charter) = &space.charter else {
        if bound.is_empty() || space.has_records {
            return Err(UNTRUSTED_SHARED_SPACE.to_string());
        }
        local::forget_staged_binds(staged, space.space)
            .await
            .map_err(|error| format!("clear the copy's unverified binds: {error}"))?;
        return Ok(false);
    };
    if charter.charter.space != space.space || charter.charter.shared_space_id().is_none() {
        return Err("the copy holds a shared space charter of another space".to_string());
    }
    let live = match live {
        Some(live) => {
            let installed = local::installed_charter(live, space.space)
                .await
                .map_err(|error| format!("read the live shared space charter: {error}"))?;
            (installed.as_ref() == Some(charter)).then_some(live)
        }
        None => None,
    };
    if live.is_none() && !bound.contains(&charter.hash()) {
        return Err(UNTRUSTED_SHARED_SPACE.to_string());
    }
    let ctx = SpaceContext {
        space: space.space,
        person_key: charter.charter.founder,
    };
    engine
        .reverify_staged_authorization(staged, live, &ctx, charter, now_ms)
        .await
        .map_err(|error| format!("verify the copy's shared space log: {error}"))?;
    Ok(true)
}

/// Opens a staged replacement database outside any pool registry, so it never shares a pool
/// with the vault it replaces.
async fn open_staged(path: &Path) -> Result<SqliteConnection, String> {
    let options = sqlx::sqlite::SqliteConnectOptions::new()
        .filename(path)
        .foreign_keys(true);
    SqliteConnection::connect_with(&options)
        .await
        .map_err(|error| format!("open replacement database: {error}"))
}

/// Closes a staged replacement connection, keeping the first error.
async fn close_staged<T>(conn: SqliteConnection, result: Result<T, String>) -> Result<T, String> {
    let closed = conn
        .close()
        .await
        .map_err(|error| format!("close replacement database: {error}"));
    let value = result?;
    closed?;
    Ok(value)
}

/// Exports the carry bundle of every space `current` takes part in, personal space first, or
/// none when `current` has no sync space or `replacement` holds another personal charter.
async fn export_spaces(
    engine: &Engine,
    current: &Path,
    replacement: &Path,
    files: &SyncFiles,
    own_device_id: &str,
) -> Result<Vec<Exported>, String> {
    let registry = DatabasePoolRegistry::default();
    let result = export_with(
        engine,
        &registry,
        current,
        replacement,
        files,
        own_device_id,
    )
    .await;
    let closed = registry.close_all().await;
    let exported = result?;
    closed?;
    Ok(exported)
}

async fn export_with(
    engine: &Engine,
    registry: &DatabasePoolRegistry,
    current: &Path,
    replacement: &Path,
    files: &SyncFiles,
    own_device_id: &str,
) -> Result<Vec<Exported>, String> {
    let current_pool = registry.connect_path_read_only(current).await?;
    let mut current_conn = acquire(&current_pool).await?;
    let contexts = local::space_contexts(&mut current_conn, &files.vault_id)
        .await
        .map_err(|error| format!("read sync spaces: {error}"))?;
    if contexts.is_empty() {
        return Ok(Vec::new());
    }
    if local::has_pending_captures(&mut current_conn)
        .await
        .map_err(|error| format!("read pending sync changes: {error}"))?
    {
        return Err("local synced changes are not sealed yet".to_string());
    }
    let replacement_pool = registry.connect_path_read_only(replacement).await?;
    let mut replacement_conn = acquire(&replacement_pool).await?;
    let mut exported = Vec::with_capacity(contexts.len());
    for (index, ctx) in contexts.iter().enumerate() {
        if !local::same_log(&mut current_conn, &mut replacement_conn, ctx.space)
            .await
            .map_err(|error| format!("read replacement charter: {error}"))?
        {
            // Operations of another log cannot apply under this charter, so nothing of the space
            // carries and a bundle left from the old log is dropped. Another personal log is
            // another vault, whose shared spaces this device's binds do not vouch for.
            if index == 0 {
                for ctx in &contexts {
                    remove_bundle(&files.space(&ctx.space))?;
                }
                return Ok(Vec::new());
            }
            remove_bundle(&files.space(&ctx.space))?;
            continue;
        }
        // The personal space is created by the import; a shared space the replacement lacks has
        // no charter to store its operations under.
        let lacks_space = index > 0
            && local::installed_charter(&mut replacement_conn, ctx.space)
                .await
                .map_err(|error| format!("read replacement charter: {error}"))?
                .is_none();
        exported.push(
            export_one(
                engine,
                &mut current_conn,
                &mut replacement_conn,
                ctx,
                lacks_space,
                files,
                own_device_id,
            )
            .await?,
        );
    }
    Ok(exported)
}

/// Writes the carry bundle of the space of `ctx`, which `replacement` holds under the same
/// charter or not at all. Operations to carry into a shared space the replacement lacks refuse
/// the replacement, because nothing would store them.
async fn export_one(
    engine: &Engine,
    current: &mut SqliteConnection,
    replacement: &mut SqliteConnection,
    ctx: &SpaceContext,
    lacks_space: bool,
    files: &SyncFiles,
    own_device_id: &str,
) -> Result<Exported, String> {
    let own_writers = engine
        .device_writers(current, ctx, own_device_id)
        .await
        .map_err(|error| format!("read this device's sync writers: {error}"))?;
    let staged = verified_replacement_vector(current, replacement, ctx.space, own_device_id)
        .await
        .map_err(|error| format!("read replacement sync state: {error}"))?;
    let mut ops = read_bundle(files, ctx)?.unwrap_or_default();
    ops.extend(
        engine
            .carry_forward_ops(current, ctx, &staged)
            .await
            .map_err(|error| format!("collect local sync operations: {error}"))?,
    );
    let exported = Exported {
        ctx: ctx.clone(),
        count: ops.len(),
        own_writers,
    };
    if ops.is_empty() {
        return Ok(exported);
    }
    if lacks_space {
        return Err("the replacement lacks a shared space with local synced changes".to_string());
    }
    let bytes = encode_bundle(ctx.space, &ops);
    if bytes.len() > MAX_BUNDLE_BYTES {
        return Err("local sync operations exceed the carry-forward limit".to_string());
    }
    let space_files = files.space(&ctx.space);
    space_files.create_directory()?;
    ganbaru_sync_network::pairing::write_private_file_atomically(
        &space_files.carry_path(),
        &bytes,
    )?;
    Ok(exported)
}

/// Imports the pending carry bundle of every space the open vault database takes part in,
/// personal space first, and deletes each. Returns the reports added together, or `None` when
/// no bundle is pending. A bundle of a space the vault no longer takes part in stays on disk.
pub async fn import_pending(
    engine: &Engine,
    conn: &mut SqliteConnection,
    files: &SyncFiles,
    own_device_id: &str,
    now_ms: u64,
) -> Result<Option<CarryReport>, String> {
    let contexts = local::space_contexts(conn, &files.vault_id)
        .await
        .map_err(|error| format!("read sync spaces: {error}"))?;
    let mut total = None;
    for ctx in &contexts {
        let report = import_bundle(
            engine,
            conn,
            ctx,
            files,
            own_device_id,
            &BTreeSet::new(),
            now_ms,
        )
        .await?;
        total = add_reports(total, report);
    }
    Ok(total)
}

/// Imports a pending carry bundle into `conn` and deletes it, treating `own_writers` as this
/// device's writers besides those `conn` and the bundle certify to it. Returns `None` when no
/// bundle is pending.
async fn import_bundle(
    engine: &Engine,
    conn: &mut SqliteConnection,
    ctx: &SpaceContext,
    files: &SyncFiles,
    own_device_id: &str,
    own_writers: &BTreeSet<WriterId>,
    now_ms: u64,
) -> Result<Option<CarryReport>, String> {
    let Some(ops) = read_bundle(files, ctx)? else {
        return Ok(None);
    };
    // Boxed: the engine future is about 11 KB in debug builds, see `crate::authority`.
    let report = Box::pin(engine.import_carried(
        conn,
        ctx,
        &files.vault_id,
        own_device_id,
        own_writers,
        &ops,
        now_ms,
    ))
    .await
    .map_err(|error| format!("import carried sync operations: {error}"))?;
    if report.refused_foreign > 0 {
        eprintln!(
            "sync carry-forward: the replacement refused {} operations of other devices",
            report.refused_foreign
        );
    }
    remove_bundle(&files.space(&ctx.space))?;
    Ok(Some(report))
}

/// Reads the carry bundle of the vault. A bundle of another space cannot apply and is an error.
/// The size is checked on the opened file before reading, and the read stops one byte past the
/// limit, so an oversized or growing file is refused without loading it.
fn read_bundle(files: &SyncFiles, ctx: &SpaceContext) -> Result<Option<Vec<Vec<u8>>>, String> {
    let file = match std::fs::File::open(files.space(&ctx.space).carry_path()) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("read carry-forward bundle: {error}")),
    };
    let limit = MAX_BUNDLE_BYTES as u64;
    let metadata = file
        .metadata()
        .map_err(|error| format!("read carry-forward bundle: {error}"))?;
    if !metadata.is_file() || metadata.len() > limit {
        return Err(BUNDLE_TOO_LARGE.to_string());
    }
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("read carry-forward bundle: {error}"))?;
    if bytes.len() as u64 > limit {
        return Err(BUNDLE_TOO_LARGE.to_string());
    }
    let (space, ops) =
        decode_bundle(&bytes).map_err(|error| format!("decode carry-forward bundle: {error}"))?;
    if space != ctx.space {
        return Err("carry-forward bundle belongs to another sync space".to_string());
    }
    Ok(Some(ops))
}

/// Copies the managed asset files of `current` that `replacement` lacks into `replacement`,
/// for every registered class, before a whole-vault replacement, so assets only this device
/// holds survive until sync sends them. Only regular `{sha256}.{ext}` files within their class
/// bound whose bytes match their digest are copied; others are left behind. Returns how many
/// files were copied.
pub fn carry_assets(
    manifest: &Manifest,
    current: &Path,
    replacement: &Path,
) -> Result<usize, String> {
    let mut copied = 0;
    for class in manifest.asset_classes() {
        copied += carry_class(class, current, replacement)?;
    }
    Ok(copied)
}

fn carry_class(class: &AssetClass, current: &Path, replacement: &Path) -> Result<usize, String> {
    let entries = match std::fs::read_dir(class.directory(current)) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(format!("list {} assets: {error}", class.name)),
    };
    let target = class.directory(replacement);
    let mut copied = 0;
    for entry in entries {
        let entry = entry.map_err(|error| format!("list {} assets: {error}", class.name))?;
        let Some(name) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        let Some(digest) = carried_digest(&name) else {
            continue;
        };
        let metadata = std::fs::symlink_metadata(entry.path())
            .map_err(|error| format!("inspect {} asset: {error}", class.name))?;
        if !metadata.is_file() || metadata.len() == 0 || metadata.len() > u64::from(class.max_bytes)
        {
            continue;
        }
        match std::fs::symlink_metadata(target.join(&name)) {
            Ok(_) => continue,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("inspect carried {} asset: {error}", class.name)),
        }
        create_directories_within(replacement, &target)
            .map_err(|error| format!("create {} asset directory: {error}", class.name))?;
        if copy_verified(&entry.path(), &target.join(&name), digest, class.max_bytes)
            .map_err(|error| format!("carry {} asset: {error}", class.name))?
        {
            copied += 1;
        }
    }
    Ok(copied)
}

/// Digest of an asset file name, when the name is `{sha256}.{ext}` with an extension the
/// engine names files with.
fn carried_digest(name: &str) -> Option<&str> {
    let (digest, extension) = name.split_once('.')?;
    let known = extension == UNKNOWN_EXTENSION
        || CONTENT_TYPE_EXTENSIONS
            .iter()
            .any(|(_, known)| *known == extension);
    (is_sha256_hex(digest) && known).then_some(digest)
}

/// Streams `source` into a temporary file beside `target` while hashing it, and moves it into
/// place only when the digest matches and the bytes stay within `max_bytes`. Returns whether
/// the file was copied.
fn copy_verified(
    source: &Path,
    target: &Path,
    digest: &str,
    max_bytes: u32,
) -> std::io::Result<bool> {
    let mut reader = std::fs::File::open(source)?.take(u64::from(max_bytes) + 1);
    let mut staged = StagedFile::create(target, FileAccess::Default)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; CARRY_BUFFER_BYTES];
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        staged.write_all(&buffer[..read])?;
        hasher.update(&buffer[..read]);
        if staged.written() > u64::from(max_bytes) {
            return Ok(false);
        }
    }
    let actual: String = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if actual != digest {
        return Ok(false);
    }
    staged.commit()?;
    Ok(true)
}

pub(crate) fn remove_bundle(files: &SpaceFiles) -> Result<(), String> {
    match std::fs::remove_file(files.carry_path()) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("remove carry-forward bundle: {error}")),
    }
}

async fn acquire(
    pool: &sqlx::SqlitePool,
) -> Result<sqlx::pool::PoolConnection<sqlx::Sqlite>, String> {
    pool.acquire()
        .await
        .map_err(|error| format!("acquire sync connection: {error}"))
}
