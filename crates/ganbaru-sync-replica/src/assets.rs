//! Managed asset files between a replica and the hub. Operations carry only asset references,
//! so each pass uploads the referenced assets the hub lacks before pushing operations, and
//! downloads the referenced assets this device lacks after applying them.
//!
//! Transfers stream: a receiver writes each chunk to a temporary file beside the final path
//! while it hashes the bytes, so it holds one chunk in memory. It moves the file into place only
//! when the size and digest match the reference and the asset's class accepts the bytes, and an
//! aborted or refused transfer removes the temporary file. Paths come from the registered
//! [`AssetClass`] of a reference, never from wire text.
//!
//! [`collect_unreferenced_assets`] removes the files nothing references any more.

mod collection;
mod originals;

pub use collection::{
    AssetSweep, InFlightAssets, UNREFERENCED_ASSET_GRACE, collect_unreferenced_assets,
};
pub use originals::{AssetOriginal, AssetOriginals, FileStamp};

use self::originals::OriginalFiles;
use super::client::{PeerIds, SyncTransport, answer};
use super::service::volume_free_bytes;
use super::wire::{DEVICE_HELD, asset_key, asset_to_wire, bytes_from_wire, bytes_to_wire};
use ganbaru_atomic_files::{
    FileAccess, StagedFile, create_directories_within, is_temporary_file_name,
};
use ganbaru_sync::Engine;
use ganbaru_sync::assets::{AssetClass, AssetRef};
use ganbaru_sync_contracts::SpaceId;
use ganbaru_sync_network::protocol::{
    ControlMessage, MAX_SYNC_ASSETS, PROTOCOL_VERSION, SYNC_ASSET_CHUNK_BYTES, SyncAssetKey,
};
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{ErrorKind, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

/// Error code of a request for an asset the hub does not hold.
pub const ASSET_UNAVAILABLE: &str = "asset_unavailable";
/// Error code of uploaded bytes that do not match their reference.
pub const INVALID_ASSET: &str = "invalid_sync_asset";
/// Error code of an upload from a device that may not write the space it names.
pub const ASSET_REFUSED: &str = "sync_asset_refused";
/// Bound on asset bytes moved in one direction of one pass; the service runs the next pass
/// right away to continue.
pub const MAX_ASSET_PASS_BYTES: usize = 64 * 1024 * 1024;
/// How long an asset the hub confirmed or refused is not offered again. The hub may lose an
/// unreferenced upload to collection, so the confirmation expires.
const SETTLED_UPLOAD_TTL: Duration = Duration::from_secs(60 * 60);
/// How long an asset the hub lacked is not requested again, unless the hub log grows first.
const UNAVAILABLE_TTL: Duration = Duration::from_secs(2 * 60);
/// How long an asset the hub sent damaged is not requested again. New operations do not
/// repair a damaged hub file, so the hub log growing does not end the wait.
const REFUSED_DOWNLOAD_TTL: Duration = Duration::from_secs(60 * 60);
/// How long a staged temporary asset file stays unmodified before a store sweep treats it as
/// left by a stopped process. It exceeds how long the hub waits for the next chunk of an upload,
/// so a sweep spares every transfer still in progress.
pub const STALE_STAGING_AGE: Duration = Duration::from_secs(60 * 60);
/// Space a device keeps free on the volume of its vault. Bulk files stop arriving before a phone
/// or a small disk fills up.
const BULK_FREE_SPACE_FLOOR: u64 = 1024 * 1024 * 1024;
/// Times an upload may restart after the hub lost part of it.
const MAX_UPLOAD_RESTARTS: usize = 2;

/// A failed asset store call.
#[derive(Debug, PartialEq, Eq)]
pub enum AssetStoreError {
    /// The store does not hold the asset at its exact size.
    Unavailable,
    /// Received bytes do not match their reference, or their class refuses them.
    Mismatch(String),
    /// The volume has no room for a bulk file.
    NoSpace,
    /// A local fault, such as a failed write.
    Failed(String),
}

impl AssetStoreError {
    /// Diagnostic text of the outcome.
    pub fn describe(&self) -> String {
        match self {
            Self::Unavailable => "the asset is not held at its size".to_string(),
            Self::Mismatch(message) | Self::Failed(message) => message.clone(),
            Self::NoSpace => "the device is low on free space".to_string(),
        }
    }
}

fn io_failure(context: &str, error: std::io::Error) -> AssetStoreError {
    AssetStoreError::Failed(format!("{context}: {error}"))
}

/// A class-specific check of a fully received asset, given the temporary file that holds its
/// verified bytes. An error refuses the asset with its message.
pub type AssetCheck = fn(&AssetRef, &Path) -> Result<(), String>;

/// The managed asset files of the vault a sync side serves. Calls block on file IO.
pub trait AssetStore: Send + Sync {
    /// Whether the vault holds a regular file for the asset at its exact size. The digest is
    /// checked when the bytes arrive, not here, so the check stays cheap for every reference.
    /// A held file counts as touched by a transfer, so collection spares it within the grace.
    fn holds(&self, asset: &AssetRef) -> Result<bool, AssetStoreError>;
    /// Whether the vault holds a regular file for the asset at its exact size, as a read that
    /// leaves the collection grace of the file as it is. A peer's question must not keep a
    /// file alive.
    fn presence(&self, asset: &AssetRef) -> Result<bool, AssetStoreError>;
    /// At most `max_len` bytes of a held asset from `offset`. The receiver verifies the
    /// assembled bytes.
    fn read_chunk(
        &self,
        asset: &AssetRef,
        offset: u32,
        max_len: usize,
    ) -> Result<Vec<u8>, AssetStoreError>;
    /// Starts receiving an asset into a temporary file beside its final path.
    fn stage(&self, asset: &AssetRef) -> Result<StagedAsset, AssetStoreError>;
    /// Verifies a completely received asset and moves it into place. A held file with the
    /// verified digest is kept as it is, and a held file with other bytes of the same size is
    /// replaced.
    fn commit(&self, staged: StagedAsset) -> Result<(), AssetStoreError>;
}

/// An asset being received: the temporary file and the running digest of its bytes. Dropping
/// it before [`AssetStore::commit`] removes the temporary file.
#[derive(Debug)]
pub struct StagedAsset {
    asset: AssetRef,
    file: StagedFile,
    hasher: Sha256,
}

impl StagedAsset {
    /// The reference the bytes must match.
    pub fn asset(&self) -> &AssetRef {
        &self.asset
    }

    /// Bytes received so far, where the next chunk starts.
    pub fn received(&self) -> u32 {
        // Writes never pass the reference size, which is a u32.
        u32::try_from(self.file.written()).unwrap_or(u32::MAX)
    }

    /// Whether every byte of the asset arrived.
    pub fn is_complete(&self) -> bool {
        self.received() == self.asset.byte_size()
    }

    /// Appends the next chunk. A chunk that is empty or ends past the declared size refuses
    /// the transfer, and the caller drops the staged asset.
    pub fn write(&mut self, bytes: &[u8]) -> Result<u32, AssetStoreError> {
        let end = u64::from(self.received()) + bytes.len() as u64;
        if bytes.is_empty() || end > u64::from(self.asset.byte_size()) {
            return Err(AssetStoreError::Mismatch(
                "a chunk ends past the asset".to_string(),
            ));
        }
        self.file
            .write_all(bytes)
            .map_err(|error| io_failure("write asset", error))?;
        self.hasher.update(bytes);
        Ok(self.received())
    }

    /// Checks the size and digest of the received bytes and returns the file to commit.
    fn verified(self) -> Result<(AssetRef, StagedFile), AssetStoreError> {
        if !self.is_complete() {
            return Err(AssetStoreError::Mismatch(
                "the asset bytes do not match their reference".to_string(),
            ));
        }
        let digest = hex(&self.hasher.finalize());
        if digest != self.asset.sha256() {
            return Err(AssetStoreError::Mismatch(
                "the asset bytes do not match their reference".to_string(),
            ));
        }
        Ok((self.asset, self.file))
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The asset files under a fixed vault root, each at the path its class derives, with the
/// checks registered for some classes. Every asset it confirms holding for a transfer, stages,
/// or commits is recorded in its [`InFlightAssets`], so the asset sweep spares it within the
/// grace. A presence answer to a peer records nothing.
#[derive(Clone, Debug)]
pub struct ContentAddressedStore {
    root: PathBuf,
    checks: Vec<(&'static AssetClass, AssetCheck)>,
    in_flight: Arc<InFlightAssets>,
    originals: OriginalFiles,
}

impl ContentAddressedStore {
    /// A store with its own in-flight registry.
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            checks: Vec::new(),
            in_flight: Arc::default(),
            originals: OriginalFiles::default(),
        }
    }

    /// Adds a check that every received asset of `class` must pass before it is stored.
    pub fn with_check(mut self, class: &'static AssetClass, check: AssetCheck) -> Self {
        self.checks.push((class, check));
        self
    }

    /// Records touched assets in `in_flight`, the registry the asset sweep of the vault reads.
    pub fn with_in_flight(mut self, in_flight: Arc<InFlightAssets>) -> Self {
        self.in_flight = in_flight;
        self
    }

    /// Reads the bulk files that the list of `vault_id` below `config_dir` names in place, which
    /// counts as holding them.
    pub fn with_originals(mut self, config_dir: PathBuf, vault_id: String) -> Self {
        self.originals = OriginalFiles::new(config_dir, vault_id);
        self
    }

    /// The vault root the files live under.
    pub fn root(&self) -> &Path {
        &self.root
    }
}

impl AssetStore for ContentAddressedStore {
    fn holds(&self, asset: &AssetRef) -> Result<bool, AssetStoreError> {
        if self.holds_file(asset)? {
            self.in_flight.touch(asset);
            return Ok(true);
        }
        Ok(self.originals.find(asset).is_some())
    }

    fn presence(&self, asset: &AssetRef) -> Result<bool, AssetStoreError> {
        Ok(self.holds_file(asset)? || self.originals.find(asset).is_some())
    }

    fn read_chunk(
        &self,
        asset: &AssetRef,
        offset: u32,
        max_len: usize,
    ) -> Result<Vec<u8>, AssetStoreError> {
        if offset >= asset.byte_size() {
            return Err(AssetStoreError::Unavailable);
        }
        let path = if self.holds_file(asset)? {
            asset.path(&self.root)
        } else {
            self.originals
                .find(asset)
                .ok_or(AssetStoreError::Unavailable)?
                .to_path_buf()
        };
        let mut file = fs::File::open(path).map_err(|error| io_failure("open asset", error))?;
        file.seek(SeekFrom::Start(u64::from(offset)))
            .map_err(|error| io_failure("read asset", error))?;
        let len = max_len.min((asset.byte_size() - offset) as usize);
        let mut bytes = Vec::with_capacity(len);
        file.take(len as u64)
            .read_to_end(&mut bytes)
            .map_err(|error| io_failure("read asset", error))?;
        if bytes.len() != len {
            return Err(AssetStoreError::Unavailable);
        }
        Ok(bytes)
    }

    fn stage(&self, asset: &AssetRef) -> Result<StagedAsset, AssetStoreError> {
        if asset.class().bulk && !has_bulk_space(&self.root, asset.byte_size()) {
            return Err(AssetStoreError::NoSpace);
        }
        create_directories_within(&self.root, &asset.class().directory(&self.root))
            .map_err(|error| io_failure("create asset directory", error))?;
        let file = StagedFile::create(&asset.path(&self.root), FileAccess::Default)
            .map_err(|error| io_failure("stage asset", error))?;
        self.in_flight.touch(asset);
        Ok(StagedAsset {
            asset: asset.clone(),
            file,
            hasher: Sha256::new(),
        })
    }

    fn commit(&self, staged: StagedAsset) -> Result<(), AssetStoreError> {
        let (asset, file) = staged.verified()?;
        for (class, check) in &self.checks {
            if *class == asset.class() {
                check(&asset, file.staged_path()).map_err(AssetStoreError::Mismatch)?;
            }
        }
        // Recorded before the held file is inspected, so a sweep either removed the file
        // already, and the commit places it again, or spares it.
        self.in_flight.touch(&asset);
        if self.holds_file(&asset)? && self.held_digest(&asset)? == asset.sha256() {
            return Ok(());
        }
        file.commit()
            .map_err(|error| io_failure("store asset", error))
    }
}

/// Whether the volume of `vault_root` has room for a bulk file of `size` bytes.
pub fn has_bulk_space(vault_root: &Path, size: u32) -> bool {
    leaves_free_space(volume_free_bytes(vault_root), size)
}

/// Whether a volume with `free` bytes keeps [`BULK_FREE_SPACE_FLOOR`] after a file of `size`. A
/// volume whose free space is unknown accepts the file.
fn leaves_free_space(free: Option<u64>, size: u32) -> bool {
    free.is_none_or(|free| free >= BULK_FREE_SPACE_FLOOR + u64::from(size))
}

/// Moves bulk assets behind the others, so large files never delay an image or an attachment.
fn bulk_last(asset: &AssetRef) -> bool {
    asset.class().bulk
}

impl ContentAddressedStore {
    /// Whether a regular file of the asset's exact size is at its path.
    fn holds_file(&self, asset: &AssetRef) -> Result<bool, AssetStoreError> {
        match fs::symlink_metadata(asset.path(&self.root)) {
            Ok(metadata) => {
                Ok(metadata.is_file() && metadata.len() == u64::from(asset.byte_size()))
            }
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
            Err(error) => Err(io_failure("inspect asset", error)),
        }
    }

    /// Removes the temporary files that transfers into the directories of `classes` left behind
    /// when the process stopped before it could clean them up, and returns how many it removed.
    /// Only regular files named like a staged temporary file and unmodified for at least
    /// `older_than` go, so a transfer still in progress keeps its file and every other entry
    /// stays.
    pub fn remove_stale_staging<'a>(
        &self,
        classes: impl IntoIterator<Item = &'a AssetClass>,
        older_than: Duration,
    ) -> Result<usize, AssetStoreError> {
        let now = SystemTime::now();
        let mut removed = 0;
        for class in classes {
            let directory = class.directory(&self.root);
            let entries = match fs::read_dir(&directory) {
                Ok(entries) => entries,
                Err(error) if error.kind() == ErrorKind::NotFound => continue,
                Err(error) => return Err(io_failure("list asset directory", error)),
            };
            for entry in entries {
                let entry = entry.map_err(|error| io_failure("list asset directory", error))?;
                if !is_temporary_file_name(&entry.file_name()) {
                    continue;
                }
                let path = entry.path();
                let metadata = match fs::symlink_metadata(&path) {
                    Ok(metadata) => metadata,
                    Err(error) if error.kind() == ErrorKind::NotFound => continue,
                    Err(error) => return Err(io_failure("inspect staged asset", error)),
                };
                let modified = metadata
                    .modified()
                    .map_err(|error| io_failure("inspect staged asset", error))?;
                let age = now.duration_since(modified).unwrap_or(Duration::ZERO);
                if !metadata.is_file() || age < older_than {
                    continue;
                }
                match fs::remove_file(&path) {
                    Ok(()) => removed += 1,
                    Err(error) if error.kind() == ErrorKind::NotFound => {}
                    Err(error) => return Err(io_failure("remove staged asset", error)),
                }
            }
        }
        Ok(removed)
    }

    /// SHA-256 of the held file of `asset`, read in chunks.
    fn held_digest(&self, asset: &AssetRef) -> Result<String, AssetStoreError> {
        let mut file = fs::File::open(asset.path(&self.root))
            .map_err(|error| io_failure("open asset", error))?;
        let mut hasher = Sha256::new();
        let mut buffer = vec![0_u8; SYNC_ASSET_CHUNK_BYTES];
        loop {
            let read = file
                .read(&mut buffer)
                .map_err(|error| io_failure("read asset", error))?;
            if read == 0 {
                return Ok(hex(&hasher.finalize()));
            }
            hasher.update(&buffer[..read]);
        }
    }
}

/// Runs store work off the async runtime.
pub(crate) async fn blocking<T, F>(
    store: &Arc<dyn AssetStore>,
    work: F,
) -> Result<T, AssetStoreError>
where
    T: Send + 'static,
    F: FnOnce(&dyn AssetStore) -> Result<T, AssetStoreError> + Send + 'static,
{
    let store = Arc::clone(store);
    tokio::task::spawn_blocking(move || work(store.as_ref()))
        .await
        .map_err(|error| AssetStoreError::Failed(format!("asset worker: {error}")))?
}

/// Appends a chunk to a staged asset off the async runtime. On an error the staged asset is
/// dropped there, which removes its temporary file.
pub(crate) async fn write_staged(
    mut staged: StagedAsset,
    chunk: Vec<u8>,
) -> Result<StagedAsset, AssetStoreError> {
    tokio::task::spawn_blocking(move || staged.write(&chunk).map(|_| staged))
        .await
        .map_err(|error| AssetStoreError::Failed(format!("asset worker: {error}")))?
}

/// Splits assets into those the store holds and those it lacks, keeping their order.
pub(crate) async fn partition_held(
    store: &Arc<dyn AssetStore>,
    references: Vec<AssetRef>,
) -> Result<(Vec<AssetRef>, Vec<AssetRef>), AssetStoreError> {
    blocking(store, move |store| {
        let mut held = Vec::new();
        let mut missing = Vec::new();
        for asset in references {
            if store.holds(&asset)? {
                held.push(asset);
            } else {
                missing.push(asset);
            }
        }
        Ok((held, missing))
    })
    .await
}

/// The assets the store holds, keeping their order, read through [`AssetStore::presence`] so
/// answering a peer leaves every collection grace as it is.
pub(crate) async fn partition_present(
    store: &Arc<dyn AssetStore>,
    references: Vec<AssetRef>,
) -> Result<Vec<AssetRef>, AssetStoreError> {
    blocking(store, move |store| {
        let mut present = Vec::new();
        for asset in references {
            if store.presence(&asset)? {
                present.push(asset);
            }
        }
        Ok(present)
    })
    .await
}

/// The memory key of an asset: its whole reference, so references that share a digest but
/// disagree on content type or size are remembered apart.
type MemoryKey = (&'static str, String, String, u32);

fn memory_key(asset: &AssetRef) -> MemoryKey {
    (
        asset.class().name,
        asset.sha256().to_string(),
        asset.content_type().to_string(),
        asset.byte_size(),
    )
}

/// Assets remembered until a deadline.
#[derive(Debug, Default)]
struct AssetDeadlines {
    until: HashMap<MemoryKey, Instant>,
}

impl AssetDeadlines {
    fn remembers(&mut self, asset: &AssetRef, now: Instant) -> bool {
        let key = memory_key(asset);
        match self.until.get(&key) {
            Some(until) if *until > now => true,
            Some(_) => {
                self.until.remove(&key);
                false
            }
            None => false,
        }
    }

    fn remember(&mut self, asset: &AssetRef, ttl: Duration, now: Instant) {
        self.until.insert(memory_key(asset), now + ttl);
    }
}

/// What the asset steps remember between passes over one vault, so a pass does not query or
/// request the same files again.
#[derive(Debug, Default)]
pub struct AssetMemory {
    /// Assets the hub holds or refused.
    settled_uploads: AssetDeadlines,
    /// Assets the hub lacked.
    unavailable: AssetDeadlines,
    /// Assets the hub sent damaged.
    refused_downloads: AssetDeadlines,
}

impl AssetMemory {
    /// Forgets which assets the hub lacked, after its log grew and another device may have
    /// uploaded them.
    pub fn hub_changed(&mut self) {
        self.unavailable.until.clear();
    }
}

/// What one pass of the asset steps moved.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AssetTransfer {
    pub uploaded: usize,
    pub downloaded: usize,
    /// A direction stopped at its byte bound with files left to move.
    pub more: bool,
    /// An asset the hub or this device refused.
    pub problem: Option<String>,
    /// The hub holds this device for data during an anchor handover contest, so asset moves
    /// wait until the contest resolves. This is no problem to report.
    pub held: bool,
}

enum Upload {
    Stored,
    /// The local file changed or vanished since the presence check.
    Missing,
    Refused(String),
    /// The hub holds this device, so no asset moves until the contest resolves.
    Held,
}

enum Download {
    Stored,
    Unavailable,
    Refused(String),
    /// The hub holds this device, so no asset moves until the contest resolves.
    Held,
}

/// One replica's view for the asset steps of a pass.
pub struct AssetSession<'a, T: SyncTransport> {
    pub transport: &'a T,
    pub ids: &'a PeerIds,
    pub engine: &'a Engine,
    pub pool: &'a SqlitePool,
    pub store: &'a Arc<dyn AssetStore>,
    /// Bytes after which a direction stops, normally [`MAX_ASSET_PASS_BYTES`].
    pub max_bytes: usize,
}

impl<T: SyncTransport> AssetSession<'_, T> {
    /// Uploads the referenced assets this device holds and the hub lacks. Runs before the
    /// operations that reference them are pushed, so other devices find them on the hub.
    pub async fn upload(
        &self,
        memory: &mut AssetMemory,
        transfer: &mut AssetTransfer,
    ) -> Result<(), String> {
        let now = Instant::now();
        let references = self
            .referenced()
            .await?
            .into_iter()
            .filter(|asset| !memory.settled_uploads.remembers(asset, now))
            .collect();
        let (held, _) = partition_held(self.store, references)
            .await
            .map_err(|error| error.describe())?;
        let mut lacking = Vec::new();
        for batch in held.chunks(MAX_SYNC_ASSETS) {
            let Some(on_hub) = self.query(batch).await? else {
                transfer.held = true;
                return Ok(());
            };
            for asset in batch {
                if on_hub.contains(&asset_key(asset)) {
                    memory
                        .settled_uploads
                        .remember(asset, SETTLED_UPLOAD_TTL, now);
                } else {
                    lacking.push(asset);
                }
            }
        }
        lacking.sort_by_key(|asset| bulk_last(asset));
        let mut moved = 0usize;
        for asset in lacking {
            if moved >= self.max_bytes {
                transfer.more = true;
                break;
            }
            match self.upload_one(asset, &mut moved).await? {
                Upload::Stored => transfer.uploaded += 1,
                Upload::Missing => continue,
                Upload::Refused(message) => {
                    transfer.problem = Some(format!(
                        "the hub refused {} asset {}: {message}",
                        asset.class().name,
                        asset.sha256()
                    ));
                }
                Upload::Held => {
                    transfer.held = true;
                    break;
                }
            }
            memory
                .settled_uploads
                .remember(asset, SETTLED_UPLOAD_TTL, now);
        }
        Ok(())
    }

    /// Downloads the referenced assets this device lacks from the hub. Nothing is asked for
    /// once the hub answered this pass that it holds this device.
    pub async fn download(
        &self,
        memory: &mut AssetMemory,
        transfer: &mut AssetTransfer,
    ) -> Result<(), String> {
        if transfer.held {
            return Ok(());
        }
        let now = Instant::now();
        let references = self
            .referenced()
            .await?
            .into_iter()
            .filter(|asset| {
                !memory.unavailable.remembers(asset, now)
                    && !memory.refused_downloads.remembers(asset, now)
            })
            .collect();
        let (_, mut missing) = partition_held(self.store, references)
            .await
            .map_err(|error| error.describe())?;
        missing.sort_by_key(bulk_last);
        let mut moved = 0usize;
        for asset in &missing {
            if moved >= self.max_bytes {
                transfer.more = true;
                break;
            }
            match self.download_one(asset, &mut moved).await? {
                Download::Stored => {
                    transfer.downloaded += 1;
                    continue;
                }
                Download::Unavailable => {
                    memory.unavailable.remember(asset, UNAVAILABLE_TTL, now);
                }
                Download::Refused(message) => {
                    transfer.problem = Some(format!(
                        "this device refused {} asset {} from the hub: {message}",
                        asset.class().name,
                        asset.sha256()
                    ));
                    memory
                        .refused_downloads
                        .remember(asset, REFUSED_DOWNLOAD_TTL, now);
                }
                Download::Held => {
                    transfer.held = true;
                    break;
                }
            }
        }
        Ok(())
    }

    /// Every asset the session's space reaches, see [`Engine::space_assets`]. Assets of other
    /// spaces never move through this peer, so a device uploads to a space only what its
    /// members may read.
    async fn referenced(&self) -> Result<Vec<AssetRef>, String> {
        let space = SpaceId::from_hex(&self.ids.space_id)
            .ok_or_else(|| "the asset session names a malformed space id".to_string())?;
        let mut conn = self
            .pool
            .acquire()
            .await
            .map_err(|error| format!("open asset references: {error}"))?;
        self.engine
            .space_assets(&mut conn, space)
            .await
            .map_err(|error| format!("load asset references: {error}"))
    }

    /// The assets of the batch that the hub holds, or `None` when the hub holds this device.
    async fn query(&self, batch: &[AssetRef]) -> Result<Option<HashSet<SyncAssetKey>>, String> {
        let request = ControlMessage::SyncAssetQuery {
            protocol_version: PROTOCOL_VERSION,
            space_id: self.ids.space_id.clone(),
            device_id: self.ids.device_id.clone(),
            assets: batch.iter().map(asset_to_wire).collect(),
        };
        let response = self.transport.request(request).await?;
        if is_held_refusal(&response) {
            return Ok(None);
        }
        let held = answer(response, "SyncAssetPresence", |response| match response {
            ControlMessage::SyncAssetPresence { held } => Some(held),
            _ => None,
        })?;
        Ok(Some(held.into_iter().collect()))
    }

    async fn upload_one(&self, asset: &AssetRef, moved: &mut usize) -> Result<Upload, String> {
        let size = asset.byte_size();
        let mut offset = 0u32;
        let mut restarts = 0usize;
        while offset < size {
            let chunk = {
                let asset = asset.clone();
                blocking(self.store, move |store| {
                    store.read_chunk(&asset, offset, SYNC_ASSET_CHUNK_BYTES)
                })
                .await
            };
            let chunk = match chunk {
                Ok(chunk) => chunk,
                Err(AssetStoreError::Unavailable) => return Ok(Upload::Missing),
                Err(error) => return Err(error.describe()),
            };
            let request = ControlMessage::SyncAssetPut {
                protocol_version: PROTOCOL_VERSION,
                space_id: self.ids.space_id.clone(),
                device_id: self.ids.device_id.clone(),
                asset: asset_to_wire(asset),
                offset,
                data: bytes_to_wire(&chunk),
            };
            let response = self.transport.request(request).await?;
            if let ControlMessage::Error { code, message, .. } = &response
                && (code == INVALID_ASSET || code == ASSET_REFUSED)
            {
                return Ok(Upload::Refused(message.clone()));
            }
            if is_held_refusal(&response) {
                return Ok(Upload::Held);
            }
            let received = answer(response, "SyncAssetReceived", |response| match response {
                ControlMessage::SyncAssetReceived { received } => Some(received),
                _ => None,
            })?;
            *moved += chunk.len();
            let expected = offset + chunk.len() as u32;
            if received > size {
                return Err("the hub reported more asset bytes than were sent".to_string());
            }
            if received != expected && received != size {
                restarts += 1;
                if restarts > MAX_UPLOAD_RESTARTS {
                    return Err(format!(
                        "the hub did not keep the upload of {} asset {}",
                        asset.class().name,
                        asset.sha256()
                    ));
                }
            }
            offset = received;
        }
        Ok(Upload::Stored)
    }

    async fn download_one(&self, asset: &AssetRef, moved: &mut usize) -> Result<Download, String> {
        let size = asset.byte_size();
        let staged = {
            let asset = asset.clone();
            blocking(self.store, move |store| store.stage(&asset)).await
        };
        let mut staged = match staged {
            Ok(staged) => staged,
            Err(AssetStoreError::NoSpace) => {
                return Ok(Download::Refused(AssetStoreError::NoSpace.describe()));
            }
            Err(error) => return Err(error.describe()),
        };
        while !staged.is_complete() {
            let request = ControlMessage::SyncAssetGet {
                protocol_version: PROTOCOL_VERSION,
                space_id: self.ids.space_id.clone(),
                device_id: self.ids.device_id.clone(),
                asset: asset_to_wire(asset),
                offset: staged.received(),
            };
            let response = self.transport.request(request).await?;
            if let ControlMessage::Error { code, .. } = &response
                && code == ASSET_UNAVAILABLE
            {
                return Ok(Download::Unavailable);
            }
            if is_held_refusal(&response) {
                return Ok(Download::Held);
            }
            let data = answer(response, "SyncAssetChunk", |response| match response {
                ControlMessage::SyncAssetChunk { data } => Some(data),
                _ => None,
            })?;
            let chunk = bytes_from_wire(&data)?;
            if chunk.is_empty()
                || u64::from(staged.received()) + chunk.len() as u64 > u64::from(size)
            {
                return Ok(Download::Refused(
                    "a chunk does not fit the asset".to_string(),
                ));
            }
            *moved += chunk.len();
            staged = match write_staged(staged, chunk).await {
                Ok(staged) => staged,
                Err(AssetStoreError::Failed(message)) => return Err(message),
                Err(error) => return Ok(Download::Refused(error.describe())),
            };
        }
        match blocking(self.store, move |store| store.commit(staged)).await {
            Ok(()) => Ok(Download::Stored),
            Err(AssetStoreError::Failed(message)) => Err(message),
            Err(error) => Ok(Download::Refused(error.describe())),
        }
    }
}

/// Whether the hub refused an asset request because it holds this device.
fn is_held_refusal(response: &ControlMessage) -> bool {
    matches!(response, ControlMessage::Error { code, .. } if code == DEVICE_HELD)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ganbaru_sync::assets::MAX_ASSET_BYTES;

    static CLASS: AssetClass = AssetClass {
        name: "test/files",
        max_bytes: 100,
        bulk: false,
    };

    fn asset(sha256: char) -> AssetRef {
        AssetRef::new(
            &CLASS,
            sha256.to_string().repeat(64),
            "image/png".into(),
            10,
        )
        .expect("asset reference")
    }

    #[test]
    fn bulk_files_leave_the_free_space_floor() {
        assert!(leaves_free_space(None, 1));
        assert!(leaves_free_space(Some(BULK_FREE_SPACE_FLOOR + 10), 10));
        assert!(!leaves_free_space(Some(BULK_FREE_SPACE_FLOOR + 9), 10));
        assert!(!leaves_free_space(Some(0), 1));
    }

    #[test]
    fn remembered_assets_expire() {
        let start = Instant::now();
        let mut memory = AssetDeadlines::default();
        memory.remember(&asset('a'), Duration::from_secs(10), start);
        assert!(memory.remembers(&asset('a'), start + Duration::from_secs(9)));
        assert!(!memory.remembers(&asset('a'), start + Duration::from_secs(10)));
        assert!(!memory.remembers(&asset('a'), start));
        assert!(!memory.remembers(&asset('b'), start));
    }

    #[test]
    fn remembered_assets_are_told_apart_by_class() {
        static OTHER: AssetClass = AssetClass {
            name: "test/other",
            max_bytes: 100,
            bulk: false,
        };
        let now = Instant::now();
        let mut memory = AssetDeadlines::default();
        memory.remember(&asset('a'), Duration::from_secs(10), now);
        let other =
            AssetRef::new(&OTHER, "a".repeat(64), "image/png".into(), 10).expect("asset reference");
        assert!(!memory.remembers(&other, now));
        assert!(memory.remembers(&asset('a'), now));
    }

    #[test]
    fn hub_changes_forget_only_unavailable_assets() {
        let now = Instant::now();
        let mut memory = AssetMemory::default();
        memory
            .settled_uploads
            .remember(&asset('a'), SETTLED_UPLOAD_TTL, now);
        memory
            .unavailable
            .remember(&asset('b'), UNAVAILABLE_TTL, now);
        memory
            .refused_downloads
            .remember(&asset('c'), REFUSED_DOWNLOAD_TTL, now);
        memory.hub_changed();
        assert!(memory.settled_uploads.remembers(&asset('a'), now));
        assert!(!memory.unavailable.remembers(&asset('b'), now));
        assert!(memory.refused_downloads.remembers(&asset('c'), now));
    }

    #[test]
    fn assets_bound_matches_the_sync_wire_bound() {
        assert_eq!(
            MAX_ASSET_BYTES,
            ganbaru_sync_network::protocol::MAX_SYNC_ASSET_BYTES
        );
    }
}
