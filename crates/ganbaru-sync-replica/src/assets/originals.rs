//! Files outside the vault that this device already keeps for a bulk asset class, such as the
//! user's own music files. A store reads such a file in place, so the device that shares a large
//! file never keeps a second copy of it and never downloads it back.
//!
//! The list is device-local state in the app config folder, one JSON file per vault. A listed
//! file counts only while its size and modification time are the recorded ones, and the receiver
//! checks the digest of every transfer, so a file that changed is never taken for its older
//! bytes. A list of another schema version, or a damaged one, reads as empty: its owner hashes
//! the files again.

use ganbaru_atomic_files::{
    FileAccess, FinalSymlink, read_regular_file_capped, write_file_atomically,
};
use ganbaru_sync::assets::AssetRef;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::UNIX_EPOCH;

/// Schema version of the stored list.
const SCHEMA_VERSION: u32 = 1;

/// Folder of the lists in the app config folder.
const DIRECTORY: &str = "asset-originals";

/// Largest list this device reads, far above a library of tens of thousands of tracks.
const MAX_LIST_BYTES: u64 = 64 * 1024 * 1024;

/// Size and modification time of a file, which tell whether it changed since it was hashed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileStamp {
    /// Bytes in the file.
    pub byte_size: u64,
    /// Modification time in milliseconds since the Unix epoch, zero for an earlier time.
    pub modified_ms: u64,
}

impl FileStamp {
    /// The stamp of the regular file at `path`, or `None` when there is no such file.
    pub fn read(path: &Path) -> io::Result<Option<Self>> {
        let metadata = match fs::metadata(path) {
            Ok(metadata) => metadata,
            Err(error)
                if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) =>
            {
                return Ok(None);
            }
            Err(error) => return Err(error),
        };
        if !metadata.is_file() {
            return Ok(None);
        }
        let modified_ms = metadata
            .modified()?
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|elapsed| u64::try_from(elapsed.as_millis()).ok())
            .unwrap_or(0);
        Ok(Some(Self {
            byte_size: metadata.len(),
            modified_ms,
        }))
    }
}

/// A file of this device that holds the bytes of an asset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetOriginal {
    /// Absolute path of the file.
    pub path: PathBuf,
    /// The state of the file when it was hashed.
    pub stamp: FileStamp,
    /// Lowercase hex SHA-256 of the file bytes.
    pub sha256: String,
}

#[derive(Serialize, Deserialize)]
struct StoredList {
    version: u32,
    originals: BTreeMap<String, AssetOriginal>,
}

/// The listed originals of one vault on this device, by the row that names them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AssetOriginals {
    originals: BTreeMap<String, AssetOriginal>,
}

impl AssetOriginals {
    /// The list of `vault_id` below `config_dir`.
    pub fn load(config_dir: &Path, vault_id: &str) -> Result<Self, String> {
        let path = list_path(config_dir, vault_id)?;
        let bytes = match read_regular_file_capped(&path, MAX_LIST_BYTES, FinalSymlink::Refuse) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(format!("read the asset originals: {error}")),
        };
        Ok(match serde_json::from_slice::<StoredList>(&bytes) {
            Ok(list) if list.version == SCHEMA_VERSION => Self {
                originals: list.originals,
            },
            _ => Self::default(),
        })
    }

    /// Replaces the stored list of `vault_id` below `config_dir`.
    pub fn save(&self, config_dir: &Path, vault_id: &str) -> Result<(), String> {
        let path = list_path(config_dir, vault_id)?;
        fs::create_dir_all(config_dir.join(DIRECTORY))
            .map_err(|error| format!("create the asset originals folder: {error}"))?;
        let bytes = serde_json::to_vec(&StoredList {
            version: SCHEMA_VERSION,
            originals: self.originals.clone(),
        })
        .map_err(|error| format!("encode the asset originals: {error}"))?;
        write_file_atomically(&path, &bytes, FileAccess::OwnerOnly)
            .map_err(|error| format!("write the asset originals: {error}"))
    }

    /// The original listed for `row`.
    pub fn get(&self, row: &str) -> Option<&AssetOriginal> {
        self.originals.get(row)
    }

    /// Lists `original` for `row`.
    pub fn insert(&mut self, row: String, original: AssetOriginal) {
        self.originals.insert(row, original);
    }

    /// Keeps the rows for which `keep` is true.
    pub fn retain(&mut self, mut keep: impl FnMut(&str) -> bool) {
        self.originals.retain(|row, _| keep(row));
    }
}

/// The originals by digest, as a store looks them up. The list is read at the first lookup of a
/// bulk asset, because a hub opens a store for every request and few requests need it.
#[derive(Debug, Clone, Default)]
pub(super) struct OriginalFiles {
    source: Option<(PathBuf, String)>,
    by_digest: OnceLock<HashMap<String, Vec<AssetOriginal>>>,
}

impl OriginalFiles {
    /// The originals of `vault_id` below `config_dir`.
    pub(super) fn new(config_dir: PathBuf, vault_id: String) -> Self {
        Self {
            source: Some((config_dir, vault_id)),
            by_digest: OnceLock::new(),
        }
    }

    fn by_digest(&self) -> &HashMap<String, Vec<AssetOriginal>> {
        self.by_digest.get_or_init(|| {
            let Some((config_dir, vault_id)) = &self.source else {
                return HashMap::new();
            };
            let list = AssetOriginals::load(config_dir, vault_id).unwrap_or_else(|error| {
                eprintln!("sync: {error}");
                AssetOriginals::default()
            });
            let mut by_digest: HashMap<String, Vec<AssetOriginal>> = HashMap::new();
            for original in list.originals.into_values() {
                by_digest
                    .entry(original.sha256.clone())
                    .or_default()
                    .push(original);
            }
            by_digest
        })
    }

    /// An unchanged file of this device with the bytes of `asset`. A file that cannot be
    /// inspected, such as one on a drive that went away, counts as absent.
    pub(super) fn find(&self, asset: &AssetRef) -> Option<&Path> {
        if !asset.class().bulk {
            return None;
        }
        self.by_digest()
            .get(asset.sha256())?
            .iter()
            .find(|original| {
                original.stamp.byte_size == u64::from(asset.byte_size())
                    && matches!(FileStamp::read(&original.path), Ok(Some(stamp)) if stamp == original.stamp)
            })
            .map(|original| original.path.as_path())
    }
}

fn list_path(config_dir: &Path, vault_id: &str) -> Result<PathBuf, String> {
    ganbaru_sync_network::protocol::validate_identifier("Ganbaru folder id", vault_id)?;
    Ok(config_dir.join(DIRECTORY).join(format!("{vault_id}.json")))
}
