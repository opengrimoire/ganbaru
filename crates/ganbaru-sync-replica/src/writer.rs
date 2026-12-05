//! The local writer of a space: its signing key, derived from the device root secret, its
//! device-local record, and the high-water check that detects a restored or copied database.

use super::keys::SpaceKeys;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync::local::LocalWriterHead;
use ganbaru_sync::{
    Engine, LocalWriter, SequenceReservation, SpaceContext, SpaceKeyHolder, WriterState,
};
use ganbaru_sync_contracts::{
    AdminKeyPair, DeviceKeyPair, DevicePublicKey, DeviceRootSecret, Digest32, SignedCertificate,
    SignedCharter, SpaceId, WriterCertificate, WriterId, WriterKeyPair, generate_writer_index,
    sign_certificate,
};
use ganbaru_sync_network::key_wrap::{self, KeyWrapper};
use serde::{Deserialize, Serialize};
use sqlx::SqliteConnection;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use zeroize::Zeroizing;

const RECORD_SCHEMA_VERSION: u32 = 2;
/// Sequences one reservation write makes durable ahead of sealing.
pub(super) const RESERVATION_BLOCK: u64 = 256;

/// Device-local state of the writer this installation seals one space with.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WriterRecord {
    pub schema_version: u32,
    /// Hex writer id.
    pub writer_id: String,
    /// Index the writer key derives at from the device root secret, chosen at random when the
    /// writer is created.
    pub key_index: u64,
    /// Encoded certificate of the writer, base64url without padding.
    pub certificate: String,
    /// Highest sequence made durable before signing.
    pub reserved_through: u64,
    /// Highest sequence known to be committed in the vault database.
    pub last_committed_seq: u64,
    /// Exchanges are paused on this device; sealing continues.
    pub paused: bool,
    /// The last authorization entry this installation reserved as the anchor, kept across
    /// successor writers of the same charter, so a database restored behind it can be detected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sequenced: Option<SequencedEntry>,
}

/// An authorization revision the anchor reserved before sealing its entry.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SequencedEntry {
    /// Hash of the charter the log starts from, base64url without padding.
    pub charter: String,
    /// Epoch of the entry; a handover the anchor seals opens the next one.
    #[serde(default)]
    pub epoch: u32,
    /// Revision of the entry.
    pub revision: u64,
    /// Entry hash, base64url without padding.
    pub entry_hash: String,
    /// When the first writer that kept this entry was retired because the database lost part
    /// of its chain or of the log, in Unix milliseconds. A selected head one revision behind is
    /// then a restore, not a rolled back seal, and the restored anchor waits for its members to
    /// return the log from this time on, across restarts and later successors.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restored_at_ms: Option<u64>,
}

impl SequencedEntry {
    /// Whether a writer that kept this entry was retired by a restore.
    pub const fn restored(&self) -> bool {
        self.restored_at_ms.is_some()
    }

    /// The decoded entry hash, or `None` when the record holds a malformed one.
    pub fn hash(&self) -> Option<Digest32> {
        decode_digest(&self.entry_hash)
    }

    /// The decoded charter hash, or `None` when the record holds a malformed one.
    pub fn charter(&self) -> Option<Digest32> {
        decode_digest(&self.charter)
    }
}

fn decode_digest(text: &str) -> Option<Digest32> {
    URL_SAFE_NO_PAD
        .decode(text)
        .ok()
        .and_then(|bytes| bytes.try_into().ok())
}

/// How the anchor's recorded high-water compares with the selected log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SequencedCheck {
    /// The log holds the recorded entry, or nothing is recorded.
    Current,
    /// The record is ahead by exactly the entry it reserved last: that seal rolled back.
    RolledBack,
    /// The record is ahead by more than one entry, or names an epoch the selected log never
    /// reached, so the database is older than the log this installation sequenced: it was
    /// restored from a backup or copied.
    Restored {
        /// The revision the record reached.
        recorded: u64,
    },
}

/// The selected head the recorded high-water is compared with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SelectedHead {
    /// Hash of the charter the selected chain starts from.
    pub charter: Digest32,
    /// Epoch of the selected head.
    pub epoch: u32,
    /// Revision of the selected head.
    pub revision: u64,
}

/// Compares the recorded high-water with the selected head. A reservation is written before its
/// seal commits, so being ahead by one is a rolled back seal, not a restore, unless the writer
/// that reserved it was retired because the database lost part of its chain. A record of another
/// charter belongs to a log a Reset cleared and is current. Every chain this installation sealed
/// an epoch of stays stored, and selection prefers the highest epoch, so a selected head of a
/// lower epoch than the record means the database lost that epoch. A record of an earlier
/// epoch than the selected head is current: a handover sealed elsewhere continued the log, and
/// entries this installation sealed past its starting revision were superseded, not lost.
pub fn sequenced_check(
    sequenced: Option<&SequencedEntry>,
    selected: SelectedHead,
) -> SequencedCheck {
    let Some(entry) = sequenced.filter(|entry| entry.charter() == Some(selected.charter)) else {
        return SequencedCheck::Current;
    };
    if entry.epoch < selected.epoch {
        return SequencedCheck::Current;
    }
    let next = selected.revision.saturating_add(1);
    if entry.revision == next && !entry.restored() {
        SequencedCheck::RolledBack
    } else if entry.revision >= next || entry.epoch > selected.epoch {
        SequencedCheck::Restored {
            recorded: entry.revision,
        }
    } else {
        SequencedCheck::Current
    }
}

/// Where an anchor stands with a database restored behind the log it sequenced. The writer
/// record holds the persisted part, so a restart resumes the same catch-up window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestorePhase {
    /// The log holds what this installation sequenced, so the anchor may sequence.
    Ready,
    /// A restore was found while the writer was active: it is replaced before anything else.
    Rotate {
        /// The revision the record reached.
        recorded: u64,
    },
    /// The anchor sequences nothing while its members push back what it lost.
    CatchingUp {
        /// The revision the record reached.
        recorded: u64,
        /// When the first writer was retired by the restore, in Unix milliseconds.
        since_ms: u64,
    },
    /// The window passed, or no member can return the log: the anchor seals a handover to
    /// itself so the next epoch supersedes the entries it never got back.
    HandOver {
        /// The revision the record reached.
        recorded: u64,
    },
}

/// The restore phase of an anchor from its restore check, its recorded high-water, the time,
/// and whether members can return entries. A clock that went back before the recorded start
/// counts as no time passed.
pub fn restore_phase(
    check: SequencedCheck,
    sequenced: Option<&SequencedEntry>,
    now_ms: u64,
    members_reachable: bool,
    window_ms: u64,
) -> RestorePhase {
    let SequencedCheck::Restored { recorded } = check else {
        return RestorePhase::Ready;
    };
    let Some(since_ms) = sequenced.and_then(|entry| entry.restored_at_ms) else {
        return RestorePhase::Rotate { recorded };
    };
    if members_reachable && now_ms.saturating_sub(since_ms) < window_ms {
        RestorePhase::CatchingUp { recorded, since_ms }
    } else {
        RestorePhase::HandOver { recorded }
    }
}

/// A secret the sync key store holds for one vault.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncKey {
    /// The device root secret, which the writer and admin keys of every space derive from.
    /// Only the derived accessors of [`SyncKeyStore`] read it.
    DeviceRoot,
    /// The installation's device signing key, which certifies its writers.
    Device,
    /// The recovery seed, kept until the user saves the recovery kit.
    RecoverySeed,
    /// The installation's static X25519 device encryption key, which space key envelopes
    /// name.
    DeviceEncryption,
}

/// Storage of sync secrets outside the vault. The stored-key methods keep the device identity
/// and the root secret; the derived accessors hand out the writer and admin keys of a space,
/// so the root itself stays behind the store. A store belongs to one device id and reads only
/// that device's keys, so an installation whose identity was replaced starts with fresh ones: a
/// space's log refuses for life a device key it enrolled under another id.
pub trait SyncKeyStore: Send + Sync {
    fn read(&self, vault_id: &str, key: SyncKey) -> Result<Option<Vec<u8>>, String>;
    fn write(&self, vault_id: &str, key: SyncKey, secret: &[u8]) -> Result<(), String>;
    fn remove(&self, vault_id: &str, key: SyncKey) -> Result<(), String>;

    /// The writer key of `space` at `index`, or `None` when the vault has no root secret.
    fn writer_key(
        &self,
        vault_id: &str,
        space: &SpaceId,
        index: u64,
    ) -> Result<Option<WriterKeyPair>, String> {
        read_root(self, vault_id)?
            .map(|root| derive_writer_key(&root, space, index))
            .transpose()
    }

    /// The writer key of `space` at `index`, creating the vault's root secret when it is
    /// missing.
    fn ensure_writer_key(
        &self,
        vault_id: &str,
        space: &SpaceId,
        index: u64,
    ) -> Result<WriterKeyPair, String> {
        derive_writer_key(&ensure_root(self, vault_id)?, space, index)
    }

    /// The admin key this installation signs proposals of `space` with, or `None` when the
    /// vault has no root secret.
    fn admin_key(&self, vault_id: &str, space: &SpaceId) -> Result<Option<AdminKeyPair>, String> {
        read_root(self, vault_id)?
            .map(|root| derive_admin_key(&root, space))
            .transpose()
    }

    /// The admin key this installation signs proposals of `space` with, creating the vault's
    /// root secret when it is missing.
    fn ensure_admin_key(&self, vault_id: &str, space: &SpaceId) -> Result<AdminKeyPair, String> {
        derive_admin_key(&ensure_root(self, vault_id)?, space)
    }
}

/// Serializes the creation of root secrets in this process, so two tasks that find none store
/// one root between them. The vault lock keeps other processes out.
static ROOT_CREATION: Mutex<()> = Mutex::new(());

fn read_root<S: SyncKeyStore + ?Sized>(
    keys: &S,
    vault_id: &str,
) -> Result<Option<DeviceRootSecret>, String> {
    let Some(stored) = keys
        .read(vault_id, SyncKey::DeviceRoot)?
        .map(Zeroizing::new)
    else {
        return Ok(None);
    };
    let bytes = Zeroizing::new(
        <[u8; 32]>::try_from(stored.as_slice())
            .map_err(|_| "stored sync root secret has the wrong length".to_string())?,
    );
    Ok(Some(DeviceRootSecret::from_bytes(*bytes)))
}

fn ensure_root<S: SyncKeyStore + ?Sized>(
    keys: &S,
    vault_id: &str,
) -> Result<DeviceRootSecret, String> {
    let _creation = ROOT_CREATION
        .lock()
        .map_err(|_| "sync root secret creation is poisoned".to_string())?;
    if let Some(root) = read_root(keys, vault_id)? {
        return Ok(root);
    }
    let root = DeviceRootSecret::generate()
        .map_err(|error| format!("create sync root secret: {error}"))?;
    keys.write(vault_id, SyncKey::DeviceRoot, root.as_bytes())?;
    Ok(root)
}

fn derive_writer_key(
    root: &DeviceRootSecret,
    space: &SpaceId,
    index: u64,
) -> Result<WriterKeyPair, String> {
    root.writer_key(space, index)
        .map_err(|error| format!("derive sync writer key: {error}"))
}

fn derive_admin_key(root: &DeviceRootSecret, space: &SpaceId) -> Result<AdminKeyPair, String> {
    root.admin_key(space)
        .map_err(|error| format!("derive sync admin key: {error}"))
}

/// The name a sync secret of the device `device_id` is stored under. Every key names the device
/// it belongs to except the recovery seed, which belongs to the vault.
pub fn key_reference(device_id: &str, vault_id: &str, key: SyncKey) -> String {
    match key {
        SyncKey::DeviceRoot => format!("device-root:{vault_id}:{device_id}"),
        SyncKey::Device => format!("device-key:{vault_id}:{device_id}"),
        SyncKey::RecoverySeed => format!("recovery-seed:{vault_id}"),
        SyncKey::DeviceEncryption => format!("device-encryption-key:{vault_id}:{device_id}"),
    }
}

/// Desktop key store in the operating-system keyring.
#[cfg(desktop)]
pub struct KeyringStore {
    device_id: String,
}

#[cfg(desktop)]
impl KeyringStore {
    const SERVICE: &'static str = "com.ganbaru.sync";

    /// The keys of the device `device_id`.
    pub fn new(device_id: String) -> Self {
        Self { device_id }
    }

    fn entry(&self, vault_id: &str, key: SyncKey) -> Result<keyring::Entry, String> {
        keyring::Entry::new(
            Self::SERVICE,
            &key_reference(&self.device_id, vault_id, key),
        )
        .map_err(|error| format!("open sync key store: {error}"))
    }
}

#[cfg(desktop)]
impl SyncKeyStore for KeyringStore {
    fn read(&self, vault_id: &str, key: SyncKey) -> Result<Option<Vec<u8>>, String> {
        match self.entry(vault_id, key)?.get_password() {
            Ok(encoded) => URL_SAFE_NO_PAD
                .decode(encoded)
                .map(Some)
                .map_err(|error| format!("decode stored sync key: {error}")),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(format!("read sync key: {error}")),
        }
    }

    fn write(&self, vault_id: &str, key: SyncKey, secret: &[u8]) -> Result<(), String> {
        self.entry(vault_id, key)?
            .set_password(&URL_SAFE_NO_PAD.encode(secret))
            .map_err(|error| format!("store sync key: {error}"))
    }

    fn remove(&self, vault_id: &str, key: SyncKey) -> Result<(), String> {
        match self.entry(vault_id, key)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(format!("remove sync key: {error}")),
        }
    }
}

/// Key store of one private file per secret, used on Android and in tests. Each file holds only
/// the envelope the vault's platform key sealed, never the secret itself; a file that does not
/// open reports [`ganbaru_sync_network::key_wrap::KEY_PROTECTION_LOST_ERROR`].
pub struct FileKeyStore {
    directory: PathBuf,
    device_id: String,
    wrapper: Arc<dyn KeyWrapper>,
}

impl FileKeyStore {
    /// The keys of the device `device_id` in `directory`.
    pub fn new(directory: PathBuf, device_id: String, wrapper: Arc<dyn KeyWrapper>) -> Self {
        Self {
            directory,
            device_id,
            wrapper,
        }
    }

    fn path(&self, vault_id: &str, key: SyncKey) -> PathBuf {
        self.directory.join(format!(
            "{}.{}",
            key_reference(&self.device_id, vault_id, key).replace(':', "-"),
            key_wrap::KEY_FILE_EXTENSION
        ))
    }
}

impl SyncKeyStore for FileKeyStore {
    fn read(&self, vault_id: &str, key: SyncKey) -> Result<Option<Vec<u8>>, String> {
        key_wrap::read_protected_file(
            self.wrapper.as_ref(),
            &key_wrap::vault_keys_alias(vault_id),
            &key_reference(&self.device_id, vault_id, key),
            &self.path(vault_id, key),
        )
        .map_err(|error| format!("read sync key: {error}"))
    }

    fn write(&self, vault_id: &str, key: SyncKey, secret: &[u8]) -> Result<(), String> {
        key_wrap::write_protected_file(
            self.wrapper.as_ref(),
            &key_wrap::vault_keys_alias(vault_id),
            &key_reference(&self.device_id, vault_id, key),
            &self.path(vault_id, key),
            secret,
        )
        .map_err(|error| format!("store sync key: {error}"))
    }

    fn remove(&self, vault_id: &str, key: SyncKey) -> Result<(), String> {
        key_wrap::remove_key_file(&self.path(vault_id, key))
            .map_err(|error| format!("remove sync key: {error}"))
    }
}

/// Key store that keeps secrets in memory only, for tests and hosts without a keyring.
#[derive(Debug, Default)]
pub struct MemoryKeyStore {
    device_id: String,
    secrets: Arc<Mutex<HashMap<String, Vec<u8>>>>,
}

impl MemoryKeyStore {
    /// A store of the device `device_id` over the same secrets.
    pub fn for_device(&self, device_id: String) -> Self {
        Self {
            device_id,
            secrets: self.secrets.clone(),
        }
    }

    fn secrets(&self) -> Result<std::sync::MutexGuard<'_, HashMap<String, Vec<u8>>>, String> {
        self.secrets
            .lock()
            .map_err(|_| "sync memory key store is poisoned".to_string())
    }
}

impl SyncKeyStore for MemoryKeyStore {
    fn read(&self, vault_id: &str, key: SyncKey) -> Result<Option<Vec<u8>>, String> {
        Ok(self
            .secrets()?
            .get(&key_reference(&self.device_id, vault_id, key))
            .cloned())
    }

    fn write(&self, vault_id: &str, key: SyncKey, secret: &[u8]) -> Result<(), String> {
        self.secrets()?.insert(
            key_reference(&self.device_id, vault_id, key),
            secret.to_vec(),
        );
        Ok(())
    }

    fn remove(&self, vault_id: &str, key: SyncKey) -> Result<(), String> {
        self.secrets()?
            .remove(&key_reference(&self.device_id, vault_id, key));
        Ok(())
    }
}

/// The installation's device key for a vault, or `None` before the installation paired or
/// founded the vault's space. Key stores may block, so callers run this off the async runtime.
pub fn read_device_key(
    keys: &dyn SyncKeyStore,
    vault_id: &str,
) -> Result<Option<DeviceKeyPair>, String> {
    keys.read(vault_id, SyncKey::Device)?
        .map(|pkcs8| {
            DeviceKeyPair::from_pkcs8(&pkcs8)
                .map_err(|error| format!("decode sync device key: {error}"))
        })
        .transpose()
}

/// The installation's device key for a vault, created once per device id and never replaced
/// while the id lasts, because the space's log enrolls its public half with the id. Key stores
/// may block, so callers run this off the async runtime.
pub fn ensure_device_key(keys: &dyn SyncKeyStore, vault_id: &str) -> Result<DeviceKeyPair, String> {
    if let Some(device) = read_device_key(keys, vault_id)? {
        return Ok(device);
    }
    let (pkcs8, device) =
        DeviceKeyPair::generate().map_err(|error| format!("create sync device key: {error}"))?;
    keys.write(vault_id, SyncKey::Device, &pkcs8)?;
    Ok(device)
}

/// Device-local sync files of one vault under the app config directory.
#[derive(Clone, Debug)]
pub struct SyncFiles {
    pub directory: PathBuf,
    pub vault_id: String,
}

impl SyncFiles {
    pub fn new(directory: PathBuf, vault_id: &str) -> Result<Self, String> {
        let valid = !vault_id.is_empty()
            && vault_id.len() <= 128
            && vault_id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_');
        if !valid {
            return Err("vault id cannot name sync files".to_string());
        }
        Ok(Self {
            directory,
            vault_id: vault_id.to_string(),
        })
    }

    /// The files this installation keeps for `space` of the vault.
    pub fn space(&self, space: &SpaceId) -> SpaceFiles {
        SpaceFiles {
            vault: self.clone(),
            space: *space,
        }
    }

    /// The charter this device keeps for a founding of a shared space rooted at `root` that has
    /// not finished, see [`SpaceFiles::founding_path`]. A member's founding is kept while the
    /// parent's anchor has not sequenced its bind, so this answers whether such a founding still
    /// waits. A kept file that does not decode is passed over.
    pub fn kept_founding_for(
        &self,
        root: &ganbaru_sync_contracts::ScopeRoot,
    ) -> Result<Option<SignedCharter>, String> {
        Ok(self.kept_foundings()?.into_iter().find(|charter| {
            matches!(&charter.charter.kind, ganbaru_sync_contracts::SpaceKind::Shared { root: kept, .. } if kept == root)
        }))
    }

    /// Every charter this device keeps for a founding of a shared space that has not finished,
    /// see [`Self::kept_founding_for`]. A kept file that does not decode is passed over.
    pub fn kept_foundings(&self) -> Result<Vec<SignedCharter>, String> {
        let mut kept = Vec::new();
        for space in self.stored_spaces()? {
            if let KeptFounding::Charter(charter) = self.space(&space).read_founding()? {
                kept.push(*charter);
            }
        }
        Ok(kept)
    }

    /// Directory of the vault's device-local sync files.
    pub fn vault_directory(&self) -> PathBuf {
        self.directory.join(&self.vault_id)
    }

    /// Marks a vault that syncs through a server without a LAN link: a desktop that added a server
    /// alone, or that joined or recovered the vault through one.
    pub fn server_sync_path(&self) -> PathBuf {
        self.vault_directory().join("server-sync")
    }

    /// Writes the marker at [`Self::server_sync_path`], creating the vault's sync directory
    /// owner-only when it is missing.
    pub fn mark_server_sync(&self) -> Result<(), String> {
        let marker = self.server_sync_path();
        ganbaru_atomic_files::create_private_directories(&self.vault_directory())
            .map_err(|error| format!("create the sync directory: {error}"))?;
        ganbaru_atomic_files::write_file_atomically(
            &marker,
            b"",
            ganbaru_atomic_files::FileAccess::OwnerOnly,
        )
        .map_err(|error| format!("record server sync: {error}"))
    }

    /// The devices this installation quarantined.
    pub fn quarantine_path(&self) -> PathBuf {
        self.vault_directory().join("quarantine.json")
    }

    /// The builds the vault's enrolled devices and relay last reported.
    pub fn builds_path(&self) -> PathBuf {
        self.vault_directory().join("builds.json")
    }

    /// Where the other members of the vault last listened.
    pub fn peers_path(&self) -> PathBuf {
        self.vault_directory().join("peers.json")
    }

    /// Every space this installation keeps files for, in space id order. Entries whose name is
    /// not a space id are not this installation's and are skipped.
    pub fn stored_spaces(&self) -> Result<Vec<SpaceId>, String> {
        let entries = match std::fs::read_dir(self.vault_directory().join("spaces")) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(format!("list sync spaces: {error}")),
        };
        let mut spaces = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|error| format!("list sync spaces: {error}"))?;
            if let Some(space) = entry.file_name().to_str().and_then(SpaceId::from_hex) {
                spaces.push(space);
            }
        }
        spaces.sort();
        Ok(spaces)
    }
}

/// Device-local sync files of one space of a vault, in a directory named by the space id
/// under the vault's sync directory.
#[derive(Clone, Debug)]
pub struct SpaceFiles {
    vault: SyncFiles,
    space: SpaceId,
}

impl SpaceFiles {
    /// The vault-wide files beside the space's own.
    pub fn vault(&self) -> &SyncFiles {
        &self.vault
    }

    /// The vault the space is kept in.
    pub fn vault_id(&self) -> &str {
        &self.vault.vault_id
    }

    /// The space these files belong to.
    pub fn space_id(&self) -> &SpaceId {
        &self.space
    }

    /// Directory of the space's files.
    pub fn space_directory(&self) -> PathBuf {
        self.vault
            .vault_directory()
            .join("spaces")
            .join(self.space.to_hex())
    }

    /// The record of the writer this installation seals the space with.
    pub fn record_path(&self) -> PathBuf {
        self.space_directory().join("writer.json")
    }

    /// Local operations carried forward into a replacement database.
    pub fn carry_path(&self) -> PathBuf {
        self.space_directory().join("carry")
    }

    /// The proposal outbox of this installation.
    pub fn outbox_path(&self) -> PathBuf {
        self.space_directory().join("outbox.json")
    }

    /// Which device anchors the space and the certificate its enrollment recorded.
    pub fn anchor_path(&self) -> PathBuf {
        self.space_directory().join("anchor.json")
    }

    /// The desktop an ownership transfer offered the space to, with where this device dials
    /// it.
    pub fn transfer_hint_path(&self) -> PathBuf {
        self.space_directory().join("transfer.json")
    }

    /// Where the anchors of the member-founded child spaces this space binds listen, as the
    /// space's anchor last reported them.
    pub fn child_anchors_path(&self) -> PathBuf {
        self.space_directory().join("child-anchors.json")
    }

    /// The discovery keys the log names and when this device first saw the current one.
    pub fn discovery_keys_path(&self) -> PathBuf {
        self.space_directory().join("discovery.json")
    }

    /// The signed charter of a space this device is founding, kept from before the bind is
    /// proposed until the founding finished, so a founding a failure or crash cut short
    /// resumes with the charter the bind names.
    pub fn founding_path(&self) -> PathBuf {
        self.space_directory().join("founding.charter")
    }

    /// Keeps `charter` at [`Self::founding_path`], creating the space's directory.
    pub fn write_founding(&self, charter: &SignedCharter) -> Result<(), String> {
        self.create_directory()?;
        ganbaru_atomic_files::write_file_atomically(
            &self.founding_path(),
            &charter.encode(),
            ganbaru_atomic_files::FileAccess::OwnerOnly,
        )
        .map_err(|error| format!("keep the charter of a founding: {error}"))
    }

    /// The charter kept at [`Self::founding_path`]. A symbolic link, a file that is not
    /// regular, a file past the charter bound, and bytes that do not decode as one charter are
    /// [`KeptFounding::Unusable`]; any other read failure is an error, since it may pass.
    pub fn read_founding(&self) -> Result<KeptFounding, String> {
        let bytes = match ganbaru_atomic_files::read_regular_file_capped(
            &self.founding_path(),
            ganbaru_sync_contracts::bounds::MAX_CHARTER_BYTES as u64,
            ganbaru_atomic_files::FinalSymlink::Refuse,
        ) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(KeptFounding::None);
            }
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::FileTooLarge | std::io::ErrorKind::InvalidInput
                ) =>
            {
                return Ok(KeptFounding::Unusable(format!(
                    "the kept charter of a founding is refused: {error}"
                )));
            }
            Err(error) => return Err(format!("read the charter of a founding: {error}")),
        };
        Ok(match SignedCharter::decode(&bytes) {
            Ok(charter) => KeptFounding::Charter(Box::new(charter)),
            Err(error) => KeptFounding::Unusable(format!(
                "the kept charter of a founding does not decode: {error}"
            )),
        })
    }

    /// Removes the charter at [`Self::founding_path`]; a missing one is already removed.
    pub fn remove_founding(&self) -> Result<(), String> {
        match std::fs::remove_file(self.founding_path()) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(format!("remove the charter of a founding: {error}")),
        }
    }

    /// The admin a person stepping down as the owner of a Chat channel space named to take its
    /// anchor, kept from the leave until this device's person left the channel.
    pub fn step_down_path(&self) -> PathBuf {
        self.space_directory().join("step-down.key")
    }

    /// Keeps `successor` at [`Self::step_down_path`], creating the space's directory.
    pub fn write_step_down(&self, successor: &PersonPublicKey) -> Result<(), String> {
        self.create_directory()?;
        ganbaru_atomic_files::write_file_atomically(
            &self.step_down_path(),
            successor.as_bytes(),
            ganbaru_atomic_files::FileAccess::OwnerOnly,
        )
        .map_err(|error| format!("keep the admin named to take the channel: {error}"))
    }

    /// The admin kept at [`Self::step_down_path`], `None` when none is kept. A symbolic link, a
    /// file that is not regular, and bytes that are no person key are refused.
    pub fn read_step_down(&self) -> Result<Option<PersonPublicKey>, String> {
        let bytes = match ganbaru_atomic_files::read_regular_file_capped(
            &self.step_down_path(),
            64,
            ganbaru_atomic_files::FinalSymlink::Refuse,
        ) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(format!("read the admin named to take the channel: {error}")),
        };
        PersonPublicKey::from_slice(&bytes)
            .map(Some)
            .map_err(|_| "the admin named to take the channel is malformed".to_string())
    }

    /// Removes the admin at [`Self::step_down_path`]; a missing one is already removed.
    pub fn remove_step_down(&self) -> Result<(), String> {
        match std::fs::remove_file(self.step_down_path()) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(format!(
                "remove the admin named to take the channel: {error}"
            )),
        }
    }

    /// Creates the space's directory owner-only when it is missing.
    pub fn create_directory(&self) -> Result<(), String> {
        ganbaru_atomic_files::create_private_directories(&self.space_directory())
            .map_err(|error| format!("create the space sync directory: {error}"))
    }
}

/// What [`SpaceFiles::read_founding`] found at the founding path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeptFounding {
    /// No charter is kept.
    None,
    /// A charter that decodes, not yet checked against the founder or the parent's log.
    Charter(Box<SignedCharter>),
    /// A file no founding can finish from, with why.
    Unusable(String),
}

/// Largest writer record read. A record holds one certificate and a few counters, far below
/// this.
const MAX_WRITER_RECORD_BYTES: u64 = 1024 * 1024;

/// Reads the writer record at `path`, `None` when the file does not exist. Refuses a symbolic
/// link, a file over [`MAX_WRITER_RECORD_BYTES`], and a record that does not parse, has another
/// schema version, or names a malformed writer id.
pub fn read_record(path: &Path) -> Result<Option<WriterRecord>, String> {
    let bytes = match ganbaru_atomic_files::read_regular_file_capped(
        path,
        MAX_WRITER_RECORD_BYTES,
        ganbaru_atomic_files::FinalSymlink::Refuse,
    ) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("read sync writer record: {error}")),
    };
    let record: WriterRecord = serde_json::from_slice(&bytes)
        .map_err(|error| format!("parse sync writer record: {error}"))?;
    if record.schema_version != RECORD_SCHEMA_VERSION {
        return Err("sync writer record has an unsupported schema version".to_string());
    }
    if !names_writer(&record.writer_id) {
        return Err("sync writer record names an invalid writer id".to_string());
    }
    Ok(Some(record))
}

/// Whether `id` is the canonical lowercase hex form of a writer id, the only form this
/// installation writes.
fn names_writer(id: &str) -> bool {
    WriterId::from_hex(id).is_some_and(|writer| writer.to_hex() == id)
}

/// Writes the writer record at `path`, creating its directory owner-only when it is missing.
pub(crate) fn write_record(path: &Path, record: &WriterRecord) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(record)
        .map_err(|error| format!("encode sync writer record: {error}"))?;
    if let Some(parent) = path.parent() {
        ganbaru_atomic_files::create_private_directories(parent)
            .map_err(|error| format!("create the space sync directory: {error}"))?;
    }
    ganbaru_sync_network::pairing::write_private_file_atomically(path, &bytes)
}

/// Whether the database still holds the chain the record describes. A copied or restored
/// database lacks committed sequences or carries a chain past the reservation.
pub fn record_matches(record: &WriterRecord, head: LocalWriterHead) -> bool {
    match head {
        LocalWriterHead::Absent => record.last_committed_seq == 0,
        LocalWriterHead::Genuine {
            stored,
            state: WriterState::Active,
        } => record.last_committed_seq <= stored && stored <= record.reserved_through,
        LocalWriterHead::Genuine { .. } | LocalWriterHead::Mismatch => false,
    }
}

/// The writer this installation seals with, with its durable record.
pub struct ActiveWriter {
    key: WriterKeyPair,
    certificate: SignedCertificate,
    reservation: RecordReservation,
    keys: Option<Arc<SpaceKeys>>,
}

impl ActiveWriter {
    pub fn id(&self) -> WriterId {
        self.certificate.certificate.writer_id()
    }

    /// The device whose device key certified this writer.
    pub fn device_id(&self) -> &str {
        &self.certificate.certificate.device_id
    }

    pub fn record(&self) -> &WriterRecord {
        &self.reservation.record
    }

    /// The engine view of this writer with its durable reservation.
    pub fn local(&mut self) -> LocalWriter<'_> {
        LocalWriter {
            key: &self.key,
            certificate: &self.certificate,
            reservation: &mut self.reservation,
            keys: self.keys.as_deref().map(|keys| keys as &dyn SpaceKeyHolder),
        }
    }

    /// Gives the writer the installation's space keys, which an anchor seals key epochs and
    /// key envelopes with.
    pub fn attach_keys(&mut self, keys: Arc<SpaceKeys>) {
        self.keys = Some(keys);
    }

    /// The installation's space keys, once attached.
    pub fn space_keys(&self) -> Option<&Arc<SpaceKeys>> {
        self.keys.as_ref()
    }

    /// Records the highest committed sequence after a seal commits.
    pub fn committed(&mut self, seq: u64) -> Result<(), String> {
        if seq <= self.reservation.record.last_committed_seq {
            return Ok(());
        }
        let mut next = self.reservation.record.clone();
        next.last_committed_seq = seq;
        next.reserved_through = next.reserved_through.max(seq);
        self.reservation.replace(next)
    }

    /// Clears the recorded high-water when the space starts from another charter, because it
    /// then describes a log a Reset cleared. A space without a charter keeps it: the database
    /// was restored from before the space was founded, and founding refuses to start a new log
    /// over it until Reset sync state removes the record.
    pub fn settle_sequenced(&mut self, charter: Option<Digest32>) -> Result<(), String> {
        let (Some(sequenced), Some(charter)) =
            (self.reservation.record.sequenced.as_ref(), charter)
        else {
            return Ok(());
        };
        if sequenced.charter() == Some(charter) {
            return Ok(());
        }
        let mut next = self.reservation.record.clone();
        next.sequenced = None;
        self.reservation.replace(next)
    }

    /// Records whether exchanges are paused on this device.
    pub fn set_paused(&mut self, paused: bool) -> Result<(), String> {
        if self.reservation.record.paused == paused {
            return Ok(());
        }
        let mut next = self.reservation.record.clone();
        next.paused = paused;
        self.reservation.replace(next)
    }

    /// The writers this installation seals the space with: the active one.
    pub fn own_writers(&self) -> std::collections::BTreeSet<WriterId> {
        std::iter::once(self.id()).collect()
    }
}

/// The durable reservation of an active writer record.
pub struct RecordReservation {
    path: PathBuf,
    record: WriterRecord,
}

impl RecordReservation {
    fn replace(&mut self, next: WriterRecord) -> Result<(), String> {
        write_record(&self.path, &next)?;
        self.record = next;
        Ok(())
    }
}

impl SequenceReservation for RecordReservation {
    fn ensure_reserved(&mut self, seq: u64) -> std::io::Result<()> {
        if seq <= self.record.reserved_through {
            return Ok(());
        }
        let mut next = self.record.clone();
        next.reserved_through = seq
            .checked_add(RESERVATION_BLOCK - 1)
            .ok_or_else(|| std::io::Error::other("writer sequence space is exhausted"))?;
        self.replace(next).map_err(std::io::Error::other)
    }

    fn reserve_entry(
        &mut self,
        charter: Digest32,
        epoch: u32,
        revision: u64,
        entry_hash: Digest32,
    ) -> std::io::Result<()> {
        let entry = SequencedEntry {
            charter: URL_SAFE_NO_PAD.encode(charter),
            epoch,
            revision,
            entry_hash: URL_SAFE_NO_PAD.encode(entry_hash),
            restored_at_ms: None,
        };
        // A high-water of another charter belongs to a log a Reset cleared, so it never holds
        // back the current one. An entry of another epoch replaces the record even at a lower
        // revision: the selected epoch never falls below one this installation sealed unless
        // the database was restored, and then the service seals only the self-handover, which
        // continues from the older head.
        let current = self
            .record
            .sequenced
            .as_ref()
            .filter(|current| current.charter == entry.charter && current.epoch == epoch);
        if current.is_some_and(|current| current.revision > revision || *current == entry) {
            return Ok(());
        }
        let mut next = self.record.clone();
        next.sequenced = Some(entry);
        self.replace(next).map_err(std::io::Error::other)
    }
}

/// The recorded writer of a space with the key its record names, read before the database
/// check.
pub struct StoredWriter {
    record: WriterRecord,
    key: Option<WriterKeyPair>,
}

/// Reads the writer record of a space and derives its key, which is missing when the vault has
/// no root secret. Key stores may block, so callers run this off the async runtime.
pub fn read_stored_writer(
    files: &SpaceFiles,
    keys: &dyn SyncKeyStore,
) -> Result<Option<StoredWriter>, String> {
    let Some(record) = read_record(&files.record_path())? else {
        return Ok(None);
    };
    let key = keys.writer_key(files.vault_id(), files.space_id(), record.key_index)?;
    Ok(Some(StoredWriter { record, key }))
}

/// What a successor writer inherits.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SuccessorPlan {
    predecessor: Option<WriterId>,
    paused: bool,
    sequenced: Option<SequencedEntry>,
}

impl SuccessorPlan {
    /// The plan that retires `record`.
    fn retiring(record: &WriterRecord) -> Self {
        Self {
            predecessor: WriterId::from_hex(&record.writer_id),
            paused: record.paused,
            sequenced: record.sequenced.clone(),
        }
    }

    /// The plan after `record` turned out to be another device's: a first writer, which keeps
    /// only what the person chose. A predecessor or a high-water would claim the other device's
    /// chain.
    fn of_another_device(record: &WriterRecord) -> Self {
        Self {
            paused: record.paused,
            ..Self::default()
        }
    }

    /// The plan that retires `record` because the database lost part of its chain or of the
    /// log it sequenced: the successor keeps the high-water marked as restored, so the anchor
    /// treats a head one revision behind it as a restore too. The first restore found at
    /// `now_ms` starts the catch-up window; a later successor keeps that start.
    fn restored(record: &WriterRecord, now_ms: u64) -> Self {
        let mut plan = Self::retiring(record);
        if let Some(sequenced) = plan.sequenced.as_mut() {
            sequenced.restored_at_ms.get_or_insert(now_ms);
        }
        plan
    }

    /// The last authorization entry the retired record reserved, which the successor keeps.
    pub fn sequenced(&self) -> Option<&SequencedEntry> {
        self.sequenced.as_ref()
    }

    /// The plan that replaces a writer the database no longer accepts.
    pub fn after(writer: &ActiveWriter) -> Self {
        Self::retiring(writer.record())
    }

    /// The plan that replaces the writer of an anchor whose database was restored behind the
    /// log it sequenced, found at `now_ms`.
    pub fn after_restore(writer: &ActiveWriter, now_ms: u64) -> Self {
        Self::restored(writer.record(), now_ms)
    }
}

/// Outcome of the writer check.
pub enum WriterCheck {
    Ready(Box<ActiveWriter>),
    /// The database does not hold the recorded chain, or there is no record.
    Successor(SuccessorPlan),
}

/// Keeps the recorded writer when the database still holds its chain. A copied or restored
/// database, a lost root secret, a record of another space, a writer certified by another
/// device key, or a writer the space no longer accepts needs a successor. A writer certified for
/// another device id is that device's, so nothing of it is kept but the pause.
pub async fn check_writer(
    engine: &Engine,
    conn: &mut SqliteConnection,
    ctx: &SpaceContext,
    files: &SpaceFiles,
    (device_id, device_key): (&str, &DevicePublicKey),
    stored: Option<StoredWriter>,
) -> Result<WriterCheck, String> {
    if *files.space_id() != ctx.space {
        return Err("sync writer files belong to another space".to_string());
    }
    let Some(StoredWriter { record, key }) = stored else {
        return Ok(WriterCheck::Successor(SuccessorPlan::default()));
    };
    let certificate = URL_SAFE_NO_PAD
        .decode(&record.certificate)
        .ok()
        .and_then(|bytes| SignedCertificate::decode(&bytes).ok());
    if certificate
        .as_ref()
        .is_some_and(|signed| signed.certificate.device_id != device_id)
    {
        return Ok(WriterCheck::Successor(SuccessorPlan::of_another_device(
            &record,
        )));
    }
    let (Some(key), Some(certificate)) = (key, certificate) else {
        return Ok(WriterCheck::Successor(SuccessorPlan::retiring(&record)));
    };
    let certificate_matches = certificate.certificate.writer_key == key.public_key()
        && certificate.certificate.device_key == *device_key
        && certificate.certificate.writer_id().to_hex() == record.writer_id;
    if !certificate_matches {
        return Ok(WriterCheck::Successor(SuccessorPlan::retiring(&record)));
    }
    let head = engine
        .local_writer_head(conn, ctx.space, &key.public_key())
        .await
        .map_err(|error| format!("check sync writer: {error}"))?;
    if !record_matches(&record, head) {
        return Ok(WriterCheck::Successor(SuccessorPlan::restored(
            &record,
            crate::now_ms()?,
        )));
    }
    // A database behind the anchor's authorization high-water lost entries members may hold
    // at this writer's later sequences, so the writer must not seal again even when its own
    // committed head survived, for instance when its commit was never recorded. A record whose
    // high-water is already marked restored belongs to the restore's successor, which reserved
    // no entry since (reserving clears the mark) and whose own chain the database holds, so a
    // restart keeps it through the catch-up instead of retiring it again.
    if !record
        .sequenced
        .as_ref()
        .is_some_and(SequencedEntry::restored)
        && let Some(view) = engine
            .authorization(conn, ctx)
            .await
            .map_err(|error| format!("read sync authorization: {error}"))?
        && matches!(
            sequenced_check(
                record.sequenced.as_ref(),
                SelectedHead {
                    charter: view.charter,
                    epoch: view.epoch,
                    revision: view.revision,
                },
            ),
            SequencedCheck::Restored { .. }
        )
    {
        return Ok(WriterCheck::Successor(SuccessorPlan::restored(
            &record,
            crate::now_ms()?,
        )));
    }
    // A forked writer, or one of a device the selected chain removed, seals no more: the
    // device key certifies a successor that names it as predecessor.
    if engine
        .writer_retirement(conn, ctx, certificate.certificate.writer_id())
        .await
        .map_err(|error| format!("check sync writer retirement: {error}"))?
        .is_some()
    {
        return Ok(WriterCheck::Successor(SuccessorPlan::retiring(&record)));
    }
    Ok(WriterCheck::Ready(Box::new(ActiveWriter {
        key,
        certificate,
        reservation: RecordReservation {
            path: files.record_path(),
            record,
        },
        keys: None,
    })))
}

/// Creates a writer of the space certified by the device key and makes its record durable. Its
/// key derives from the vault's root secret, created here when it is missing, at a fresh random
/// index, so a successor never reuses the key of a writer it retires. Key stores may block, so
/// callers run this off the async runtime.
pub fn create_writer(
    files: &SpaceFiles,
    keys: &dyn SyncKeyStore,
    plan: SuccessorPlan,
    device: &DeviceKeyPair,
    device_id: &str,
    now_ms: u64,
) -> Result<ActiveWriter, String> {
    let key_index =
        generate_writer_index().map_err(|error| format!("create writer key index: {error}"))?;
    let key = keys.ensure_writer_key(files.vault_id(), files.space_id(), key_index)?;
    let created_at_ms = i64::try_from(now_ms).map_err(|_| "clock is out of range".to_string())?;
    let certificate = sign_certificate(
        &WriterCertificate {
            writer_key: key.public_key(),
            device_id: device_id.to_string(),
            device_key: device.public_key(),
            created_at_ms,
            predecessor: plan.predecessor,
        },
        device,
    )
    .map_err(|error| format!("certify writer: {error}"))?;
    let record = WriterRecord {
        schema_version: RECORD_SCHEMA_VERSION,
        writer_id: certificate.certificate.writer_id().to_hex(),
        key_index,
        certificate: URL_SAFE_NO_PAD.encode(certificate.encode()),
        reserved_through: 0,
        last_committed_seq: 0,
        paused: plan.paused,
        sequenced: plan.sequenced,
    };
    let path = files.record_path();
    write_record(&path, &record)?;
    Ok(ActiveWriter {
        key,
        certificate,
        reservation: RecordReservation { path, record },
        keys: None,
    })
}
