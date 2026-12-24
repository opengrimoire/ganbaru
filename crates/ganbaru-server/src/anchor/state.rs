//! What an anchor keeps in its data directory: the layout, the activation record that commits a
//! vault, the setup secret and the vault it is bound to, the published certificate fingerprint, and the key files.

use ganbaru_atomic_files::{
    FileAccess, FinalSymlink, read_regular_file_capped, write_file_atomically,
};
use ganbaru_sync_network::protocol::relay::RelaySetupToken;
use ganbaru_sync_replica::writer::{SyncKey, SyncKeyStore, key_reference};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// Largest small state file an anchor reads.
const MAX_STATE_FILE_BYTES: u64 = 16 * 1024;
const FINGERPRINT_BYTES: usize = 32;
/// Refusal for an activated vault whose database is gone.
const LOST_DATABASE_ERROR: &str = "the vault database is missing or empty, so it was not opened; move the data folder aside and set the server up again from an enrolled desktop";

/// Files of an anchor data directory.
#[derive(Clone, Debug)]
pub struct DataPaths {
    root: PathBuf,
}

impl DataPaths {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Device-local state: identity, pairing, and sync files.
    pub fn config(&self) -> PathBuf {
        self.root.join("config")
    }

    /// The installation's signing and encryption keys.
    pub fn keys(&self) -> PathBuf {
        self.config().join("keys")
    }

    /// Where the companion keeps its own files. The anchor never opens one of them.
    pub fn companion(&self) -> PathBuf {
        self.root.join("companion")
    }

    /// The replica's vault folder, in the layout a desktop vault has.
    pub fn vault(&self) -> PathBuf {
        self.root.join("vault")
    }

    pub fn database(&self) -> PathBuf {
        self.vault()
            .join(ganbaru_sync_replica::backup::DATABASE_FILE)
    }

    /// Refuses when the activated vault's database is missing or empty, so opening it never
    /// creates an empty one in its place. The activation record proves the vault had one.
    pub fn refuse_lost_database(&self) -> Result<(), String> {
        match std::fs::symlink_metadata(self.database()) {
            Ok(metadata) if metadata.len() > 0 => Ok(()),
            Ok(_) => Err(LOST_DATABASE_ERROR.to_string()),
            Err(error) if error.kind() == ErrorKind::NotFound => {
                Err(LOST_DATABASE_ERROR.to_string())
            }
            Err(error) => Err(format!("read the vault database: {error}")),
        }
    }

    /// The record that commits an activation.
    pub fn activation(&self) -> PathBuf {
        self.root.join("anchor.json")
    }

    pub fn setup_secret(&self) -> PathBuf {
        self.root.join("setup-secret")
    }

    /// The file whose lock serializes changes to the setup secret.
    pub fn setup_secret_lock(&self) -> PathBuf {
        self.root.join("setup-secret.lock")
    }

    /// The certificate fingerprint, readable while a server holds the data directory lock.
    pub fn fingerprint(&self) -> PathBuf {
        self.root.join("certificate.sha256")
    }

    /// Uploads in progress, cleared at startup.
    pub fn incoming(&self) -> PathBuf {
        self.root.join("incoming")
    }

    pub fn upload_archive(&self) -> PathBuf {
        self.incoming().join("upload.zip")
    }

    pub fn upload_staging(&self) -> PathBuf {
        self.incoming().join("vault")
    }

    /// Private staging of a backup file.
    pub fn backup_staging(&self) -> PathBuf {
        self.root.join("backup-staging")
    }
}

fn read_small(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match read_regular_file_capped(path, MAX_STATE_FILE_BYTES, FinalSymlink::Refuse) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("read {}: {error}", path.display())),
    }
}

fn write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    write_file_atomically(path, bytes, FileAccess::OwnerOnly)
        .map_err(|error| format!("write {}: {error}", path.display()))
}

fn remove_if_present(path: &Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("remove {}: {error}", path.display())),
    }
}

/// The vault an anchor runs. The file appears only after the vault passed every activation check,
/// so a crash during activation leaves an anchor that runs nothing.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Activation {
    pub vault_id: String,
    /// The anchor takes the anchor role once it can, until it holds it for the first time.
    pub take_anchor: bool,
}

impl Activation {
    pub fn load(paths: &DataPaths) -> Result<Option<Self>, String> {
        read_small(&paths.activation())?
            .map(|bytes| {
                serde_json::from_slice(&bytes)
                    .map_err(|error| format!("read the activation record: {error}"))
            })
            .transpose()
    }

    pub fn save(&self, paths: &DataPaths) -> Result<(), String> {
        let bytes = serde_json::to_vec(self)
            .map_err(|error| format!("encode the activation record: {error}"))?;
        write_private(&paths.activation(), &bytes)
    }
}

/// The stored form of a setup secret.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StoredSecret {
    token: String,
    expires_at_ms: i64,
    /// The vault the first proof of this code named, `None` until one did.
    bound_vault: Option<String>,
}

/// Replaces the setup secret with `token`, so only the newest printed code works. The new code
/// is bound to no vault yet.
pub fn store_setup_secret(
    paths: &DataPaths,
    token: &RelaySetupToken,
    expires_at_ms: i64,
) -> Result<(), String> {
    let _lock = SetupSecretLock::acquire(paths)?;
    write_secret(
        paths,
        &StoredSecret {
            token: token.to_text(),
            expires_at_ms,
            bound_vault: None,
        },
    )
}

/// An exclusive lock on the setup secret, released when dropped. Every read that leads to a write
/// or removal of the secret holds it, across processes, so `anchor setup` printing a new code
/// never interleaves with a running server binding or spending the older one.
struct SetupSecretLock {
    _file: std::fs::File,
}

impl SetupSecretLock {
    fn acquire(paths: &DataPaths) -> Result<Self, String> {
        let path = paths.setup_secret_lock();
        let file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .map_err(|error| format!("open {}: {error}", path.display()))?;
        file.lock()
            .map_err(|error| format!("lock {}: {error}", path.display()))?;
        Ok(Self { _file: file })
    }
}

fn write_secret(paths: &DataPaths, stored: &StoredSecret) -> Result<(), String> {
    let bytes =
        serde_json::to_vec(stored).map_err(|_| "encode the setup secret failed".to_string())?;
    write_private(&paths.setup_secret(), &bytes)
}

fn read_secret(paths: &DataPaths) -> Result<Option<StoredSecret>, String> {
    let Some(bytes) = read_small(&paths.setup_secret())? else {
        return Ok(None);
    };
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|_| "the stored setup secret is damaged".to_string())
}

/// Binds the stored setup secret `token` to `vault_id` on its first proof, and answers whether
/// the secret serves that vault: a bound secret serves only the vault it was bound to, and a
/// secret replaced since the proof serves none. The check and the write happen under the setup
/// secret lock, so a code printed meanwhile is never overwritten.
pub fn bind_setup_vault(
    paths: &DataPaths,
    token: &RelaySetupToken,
    vault_id: &str,
) -> Result<bool, String> {
    let _lock = SetupSecretLock::acquire(paths)?;
    let Some(mut stored) = read_secret(paths)? else {
        return Ok(false);
    };
    if stored.token != token.to_text() {
        return Ok(false);
    }
    match stored.bound_vault.as_deref() {
        Some(bound) => Ok(bound == vault_id),
        None => {
            stored.bound_vault = Some(vault_id.to_string());
            write_secret(paths, &stored)?;
            Ok(true)
        }
    }
}

/// The setup secret when one is stored and it has not expired.
pub fn live_setup_secret(
    paths: &DataPaths,
    now_ms: i64,
) -> Result<Option<RelaySetupToken>, String> {
    let Some(stored) = read_secret(paths)? else {
        return Ok(None);
    };
    if stored.expires_at_ms <= now_ms {
        return Ok(None);
    }
    RelaySetupToken::from_text(&stored.token)
        .map(Some)
        .map_err(|_| "the stored setup secret is damaged".to_string())
}

/// Whether `token` is still the stored setup secret, so a proof made before `anchor setup`
/// printed a newer code no longer admits a step that spends it.
pub fn setup_secret_is(paths: &DataPaths, token: &RelaySetupToken) -> Result<bool, String> {
    let _lock = SetupSecretLock::acquire(paths)?;
    Ok(read_secret(paths)?.is_some_and(|stored| stored.token == token.to_text()))
}

/// Spends the setup secret `token`, which makes its code useless, and answers whether it was
/// still the stored one. A secret replaced since the proof stays, so a newer printed code keeps
/// working.
pub fn consume_setup_secret(paths: &DataPaths, token: &RelaySetupToken) -> Result<bool, String> {
    let _lock = SetupSecretLock::acquire(paths)?;
    match read_secret(paths)? {
        Some(stored) if stored.token == token.to_text() => {
            remove_if_present(&paths.setup_secret())?;
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// Publishes the certificate fingerprint for `anchor setup`.
pub fn store_fingerprint(paths: &DataPaths, fingerprint: &str) -> Result<(), String> {
    write_private(&paths.fingerprint(), fingerprint.as_bytes())
}

/// The published certificate fingerprint, `None` before the anchor created its identity.
pub fn load_fingerprint(paths: &DataPaths) -> Result<Option<[u8; FINGERPRINT_BYTES]>, String> {
    read_small(&paths.fingerprint())?
        .map(|bytes| parse_fingerprint(&bytes))
        .transpose()
}

/// Decodes a fingerprint in lowercase hex.
pub fn parse_fingerprint(text: &[u8]) -> Result<[u8; FINGERPRINT_BYTES], String> {
    let damaged = || "the stored certificate fingerprint is damaged".to_string();
    if text.len() != FINGERPRINT_BYTES * 2 {
        return Err(damaged());
    }
    let mut bytes = [0_u8; FINGERPRINT_BYTES];
    let (pairs, _) = text.as_chunks::<2>();
    for (byte, pair) in bytes.iter_mut().zip(pairs) {
        let pair = std::str::from_utf8(pair).map_err(|_| damaged())?;
        *byte = u8::from_str_radix(pair, 16).map_err(|_| damaged())?;
    }
    Ok(bytes)
}

/// Sync secrets in private files. The data directory is the trust boundary of a headless server,
/// which has no operating system keyring. A file is named by the digest of its key reference.
pub struct KeyFiles {
    directory: PathBuf,
    device_id: String,
}

impl KeyFiles {
    /// The keys of the device `device_id` in `directory`.
    pub fn new(directory: PathBuf, device_id: String) -> Self {
        Self {
            directory,
            device_id,
        }
    }

    fn path(&self, vault_id: &str, key: SyncKey) -> PathBuf {
        let reference = key_reference(&self.device_id, vault_id, key);
        let digest = Sha256::digest(reference.as_bytes());
        let mut name = String::with_capacity(digest.len() * 2);
        for byte in digest {
            let _ = write!(name, "{byte:02x}");
        }
        self.directory.join(name)
    }
}

impl SyncKeyStore for KeyFiles {
    fn read(&self, vault_id: &str, key: SyncKey) -> Result<Option<Vec<u8>>, String> {
        read_small(&self.path(vault_id, key))
    }

    fn write(&self, vault_id: &str, key: SyncKey, secret: &[u8]) -> Result<(), String> {
        ganbaru_atomic_files::create_private_directories(&self.directory)
            .map_err(|error| format!("create key directory: {error}"))?;
        write_private(&self.path(vault_id, key), secret)
    }

    fn remove(&self, vault_id: &str, key: SyncKey) -> Result<(), String> {
        remove_if_present(&self.path(vault_id, key))
    }
}
