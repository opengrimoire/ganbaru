//! Platform-private pairing identity and membership.
//!
//! Membership and transfer operations share one mutex and one durable schema.
//! Child modules organize implementation without introducing separate state owners.

mod role;
mod storage;
#[cfg(all(test, desktop))]
mod tests;
mod transfers;

use role::{EnrollmentEvent, EnrollmentRole, transition};

pub use storage::write_private_file_atomically;
use storage::{
    persist_initialized_state, persist_state, persist_state_locked, quarantine_invalid_labels,
    read_state, recover_private_state, validate_state,
};

#[cfg(desktop)]
use super::protocol::SyncCompatibility;
use super::protocol::{
    BundleMetadata, DeviceKind, PairingInvitation, decode_sync_charter,
    validate_coordinator_endpoints, validate_device_label, validate_identifier,
};
#[cfg(desktop)]
use super::protocol::{PROTOCOL_VERSION, decode_sync_admin_key, decode_sync_device_key};
use base64::Engine;
use rcgen::{CertificateParams, DnType, KeyPair};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

const PAIRING_STATE_FILE: &str = "sync-pairing.json";
const PAIRING_STATE_SCHEMA_VERSION: u32 = 1;
const STAGING_DIRECTORY: &str = "sync-snapshot-staging";
#[cfg(desktop)]
const INVITATION_LIFETIME_MS: i64 = 3 * 60 * 1_000;
const MAX_CERTIFICATE_BYTES: usize = 16 * 1024;
/// Common name of every device certificate. Any LAN host that connects to a listener receives
/// its certificate, so the certificate names no device, vault, or person.
const DEVICE_CERTIFICATE_NAME: &str = "Ganbaru device";
const MAX_ENROLLED_PEERS: usize = 32;
const MAX_REVOKED_PEERS: usize = 64;
/// Most device certificates the coordinator pins at once, enrolled and revoked together. Every
/// TLS server configuration and handshake check scales with this set.
const MAX_PINNED_DEVICE_CERTIFICATES: usize = 128;
const _: () = assert!(MAX_ENROLLED_PEERS + MAX_REVOKED_PEERS <= MAX_PINNED_DEVICE_CERTIFICATES);
const ENROLLMENT_CODE_DOMAIN: &[u8] = b"ganbaru-enrollment-code-v1";

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct StoredIdentity {
    device_id: String,
    certificate: String,
    /// The PKCS#8 key while it stays in this private file; `None` once it lives in the
    /// [`IdentityKeyStore`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    private_key: Option<String>,
}

impl std::fmt::Debug for StoredIdentity {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("StoredIdentity")
            .field("device_id", &self.device_id)
            .field("certificate", &self.certificate)
            .field(
                "private_key",
                &self.private_key.as_ref().map(|_| "[REDACTED]"),
            )
            .finish()
    }
}

/// Device-local secret storage for the TLS private key, such as the operating-system keyring.
/// Calls may block on platform services.
pub trait IdentityKeyStore: Send + Sync {
    /// The stored PKCS#8 key, or `None` when this device has no entry.
    fn read(&self, device_id: &str) -> Result<Option<Vec<u8>>, String>;
    fn write(&self, device_id: &str, pkcs8: &[u8]) -> Result<(), String>;
    fn remove(&self, device_id: &str) -> Result<(), String>;
}

/// Prefix of the error returned while the key store holding the TLS key cannot be read.
pub const DEVICE_KEY_UNAVAILABLE_ERROR: &str =
    "this device's sync network key could not be read from the system keyring";
/// Error returned when this device's TLS key is gone from its key store and its identity is
/// still in use. Leaving sync removes the pins of enrolled peers, and resetting sync drops what spaces
/// hold under the id, so the next start creates a fresh identity.
pub const DEVICE_KEY_MISSING_ERROR: &str = "this device's sync network key is missing from the system keyring; remove this device from sync if it is enrolled, reset sync, restart Ganbaru, then enroll again";

/// Decides whether the identity of the given device id, whose TLS key is gone, may be replaced
/// by a fresh one under a new id. An error names what the replacement would lose, or why that
/// cannot be told, and keeps the identity.
pub type IdentityReplacementGuard = Arc<dyn Fn(&str) -> Result<(), String> + Send + Sync>;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnrolledPeer {
    pub device_id: String,
    pub device_label: String,
    pub device_kind: DeviceKind,
    pub vault_id: String,
    pub certificate: String,
    pub certificate_fingerprint: String,
    /// Public half of the device key the device enrolls in the vault's sync space, base64url.
    pub sync_device_key: String,
    /// Public half of the admin key an enrolled computer sent, base64url, which an admin promotes
    /// it with. Phones never hold one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync_admin_key: Option<String>,
    /// Enrollment time; at the stored limit, the oldest memberships of other vaults are revoked first.
    pub enrolled_at_ms: i64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CoordinatorPin {
    pub device_id: String,
    pub device_label: Option<String>,
    /// The invitation endpoint, kept as the last dial candidate.
    pub endpoint: String,
    pub vault_id: String,
    pub certificate_fingerprint: String,
    /// The endpoint of the last authenticated connection to the coordinator.
    pub last_endpoint: Option<String>,
    /// The listener endpoints the coordinator reported in its latest sync state.
    pub reported_endpoints: Vec<String>,
    /// The vault's space charter and the person key that signed it, as the coordinator presented
    /// them when this device enrolled.
    pub charter: Option<PinnedCharter>,
}

/// A space charter a coordinator presented at enrollment, verified against the person key it
/// carried and the vault.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PinnedCharter {
    /// Base64url charter encoding.
    pub charter: String,
    /// Base64url person public key.
    pub person_key: String,
}

impl PinnedCharter {
    /// Decodes the charter and verifies it against its person key and the vault's personal
    /// space. The charter names the founding anchor, which need not be the coordinator that
    /// presents it: the log the charter starts says which device anchors the space now.
    pub fn verify(&self, vault_id: &str) -> Result<ganbaru_sync_contracts::SignedCharter, String> {
        let (charter, _) = decode_sync_charter(&self.charter, &self.person_key)?;
        if charter.charter.space != ganbaru_sync_contracts::SpaceId::personal(vault_id) {
            return Err("the coordinator presented a charter for another vault".to_string());
        }
        Ok(charter)
    }
}

impl CoordinatorPin {
    /// The endpoint that most likely reaches the coordinator now: the last authenticated one,
    /// else the invitation endpoint.
    pub fn current_endpoint(&self) -> &str {
        self.last_endpoint.as_deref().unwrap_or(&self.endpoint)
    }
}

/// Coordinator addresses learned from one authenticated exchange. `None` leaves a field as
/// stored.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CoordinatorContact {
    /// The endpoint an authenticated connection just reached.
    pub last_endpoint: Option<String>,
    /// The listener endpoints the coordinator reports now.
    pub reported_endpoints: Option<Vec<String>>,
}

impl CoordinatorContact {
    fn validate(&self) -> Result<(), String> {
        if let Some(endpoint) = self.last_endpoint.as_deref() {
            validate_pinned_endpoint("last coordinator endpoint", endpoint)?;
        }
        if let Some(endpoints) = self.reported_endpoints.as_deref() {
            validate_coordinator_endpoints(endpoints)?;
        }
        Ok(())
    }

    /// Applies the update and returns whether the pin changed.
    fn apply_to(self, pin: &mut CoordinatorPin) -> bool {
        let mut changed = false;
        if let Some(endpoint) = self.last_endpoint
            && pin.last_endpoint.as_deref() != Some(endpoint.as_str())
        {
            pin.last_endpoint = Some(endpoint);
            changed = true;
        }
        if let Some(endpoints) = self.reported_endpoints
            && pin.reported_endpoints != endpoints
        {
            pin.reported_endpoints = endpoints;
            changed = true;
        }
        changed
    }
}

/// Checks a stored or learned coordinator endpoint: a socket address of a dialable class.
fn validate_pinned_endpoint(label: &str, endpoint: &str) -> Result<(), String> {
    let address = endpoint
        .parse::<std::net::SocketAddr>()
        .map_err(|_| format!("{label} is invalid"))?;
    super::dial::validate_dial_endpoint(address)
        .map(|_| ())
        .map_err(|error| format!("{label} is refused: {error}"))
}

/// Why this device left sync without the person asking.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RemovalReason {
    /// Its protected private keys can no longer be opened, so it must enroll again with new keys.
    KeyProtectionLost,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct RevokedPeer {
    device_id: String,
    vault_id: String,
    certificate: String,
    certificate_fingerprint: String,
    revoked_at_ms: i64,
}

#[derive(Clone, Debug)]
struct PairingState {
    schema_version: u32,
    identity: StoredIdentity,
    enrolled_peers: BTreeMap<String, EnrolledPeer>,
    revoked_peers: BTreeMap<String, RevokedPeer>,
    role: EnrollmentRole,
}

impl PairingState {
    /// Moves the enrollment role through [`transition`], leaving it unchanged when the move is
    /// refused.
    fn apply(&mut self, event: EnrollmentEvent) -> Result<(), String> {
        self.role = transition(&self.role, event)?;
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingAcknowledgement {
    pub vault_id: String,
    pub device_id: String,
    pub transfer_id: String,
}

/// A received copy this member is activating: the folders the activation moves between and who
/// served it, so an activation that a crash or an error interrupted is judged from disk.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingActivation {
    pub acknowledgement: PendingAcknowledgement,
    /// The vault folder the copy replaces or moves into.
    pub target: PathBuf,
    /// The staged copy, which the activation renames into `target`.
    pub staging: PathBuf,
    /// Whether the coordinator served the copy. Only its acknowledgement is retried.
    pub from_coordinator: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredOutgoingTransfer {
    pub metadata: BundleMetadata,
    /// When the coordinator stops offering the copy and removes it, in Unix milliseconds.
    pub expires_at_ms: i64,
}

/// How long a coordinator offers one prepared vault copy before it releases it, the same window
/// a member desktop keeps its prepared snapshot.
pub const OUTGOING_TRANSFER_LIFETIME_MS: i64 = 30 * 60 * 1000;

impl StoredOutgoingTransfer {
    /// Whether the copy is past its lifetime at `now_ms`. A clock that moved back before the copy
    /// was prepared also counts as expired, so a wrong clock cannot keep the coordinator busy.
    pub fn is_expired(&self, now_ms: i64) -> bool {
        now_ms >= self.expires_at_ms
            || now_ms
                < self
                    .expires_at_ms
                    .saturating_sub(OUTGOING_TRANSFER_LIFETIME_MS)
    }
}

pub struct TlsIdentity {
    pub certificate: CertificateDer<'static>,
    pub private_key: PrivateKeyDer<'static>,
}

impl Clone for TlsIdentity {
    fn clone(&self) -> Self {
        Self {
            certificate: self.certificate.clone(),
            private_key: self.private_key.clone_key(),
        }
    }
}

impl std::fmt::Debug for TlsIdentity {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("TlsIdentity")
            .field("certificate_bytes", &self.certificate.as_ref().len())
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug)]
#[cfg(desktop)]
struct PendingInvitation {
    invitation: PairingInvitation,
}

#[derive(Clone, Debug)]
#[cfg(desktop)]
pub struct RegisteredBundle {
    pub metadata: BundleMetadata,
    pub path: PathBuf,
}

#[cfg(desktop)]
pub struct Enrollment<'a> {
    pub invitation_id: &'a str,
    pub secret: &'a str,
    pub vault_id: &'a str,
    pub device_id: &'a str,
    pub device_label: &'a str,
    pub device_kind: DeviceKind,
    pub certificate_b64: &'a str,
    /// Public half of the device's sync device key, base64url.
    pub sync_device_key: &'a str,
    /// Public half of a computer's sync admin key, base64url.
    pub sync_admin_key: Option<&'a str>,
}

#[derive(Default)]
struct PairingManagerInner {
    state_path: Option<PathBuf>,
    staging_root: Option<PathBuf>,
    state: Option<PairingState>,
    /// Why startup disabled pairing; pairing operations report it instead of running.
    disabled_reason: Option<String>,
    /// Where the TLS key moves out of the state file; without one it stays in the file.
    key_store: Option<Arc<dyn IdentityKeyStore>>,
    /// The PKCS#8 key once loaded, so later handshakes do not reach the key store again.
    private_key: Option<Vec<u8>>,
    /// Who allows a lost identity to be replaced; without one it never is.
    replacement_guard: Option<IdentityReplacementGuard>,
    /// Whether the TLS key was found gone, so status reads never reach the key store.
    identity_lost: bool,
    #[cfg(desktop)]
    invitations: BTreeMap<String, PendingInvitation>,
    #[cfg(desktop)]
    outgoing_bundles: BTreeMap<String, RegisteredBundle>,
}

/// Durable membership and transfer progress with process-local invitations and bundles.
#[derive(Clone, Default)]
pub struct PairingManager {
    inner: std::sync::Arc<Mutex<PairingManagerInner>>,
}

impl PairingManager {
    /// Loads pairing state from `app_config_dir`, creating the TLS identity on first use, and
    /// returns this device's id. The id derives from the TLS certificate, so a removed device
    /// whose key is gone, and whose identity the replacement guard releases, starts with a new
    /// one here and keeps it until the next start: nothing that reads the id after startup can
    /// hold a replaced one.
    pub fn initialize(&self, app_config_dir: PathBuf) -> Result<String, String> {
        let state = load_or_create_state(&app_config_dir)?;
        let staging_root = app_config_dir.join(STAGING_DIRECTORY);
        // Staging holds whole-vault archives, so an existing directory with wider permissions
        // is tightened too. A file system that refuses the change still allows snapshot copies.
        ganbaru_atomic_files::create_private_directories(&staging_root)
            .map_err(|error| format!("create snapshot staging directory: {error}"))?;
        if let Err(error) = ganbaru_atomic_files::restrict_to_owner(&staging_root) {
            eprintln!("could not make the snapshot staging directory private: {error}");
        }

        let mut inner = self.lock()?;
        inner.state_path = Some(app_config_dir.join(PAIRING_STATE_FILE));
        inner.staging_root = Some(staging_root);
        inner.state = Some(state);
        inner.disabled_reason = None;
        inner.private_key = None;
        inner.identity_lost = false;
        #[cfg(desktop)]
        {
            inner.invitations.clear();
            inner.outgoing_bundles.clear();
        }
        drop(inner);
        let device_id = self.replace_lost_identity()?;
        self.restore_outgoing_transfer(super::protocol::unix_time_ms())?;
        Ok(device_id)
    }

    /// Turns pairing off for this run after startup could not load or reconcile pairing state.
    /// The state file is left untouched for diagnosis, and every pairing operation then fails
    /// with [`PAIRING_DISABLED_ERROR`], so the rest of the app still starts.
    pub fn disable(&self, reason: String) -> Result<(), String> {
        let mut inner = self.lock()?;
        inner.state = None;
        inner.state_path = None;
        inner.staging_root = None;
        inner.disabled_reason = Some(reason);
        inner.private_key = None;
        #[cfg(desktop)]
        {
            inner.invitations.clear();
            inner.outgoing_bundles.clear();
        }
        Ok(())
    }

    /// Whether [`Self::initialize`] loaded state or [`Self::disable`] turned pairing off. A
    /// loaded manager is the authority for its state file, so it is not loaded again.
    pub fn is_loaded(&self) -> Result<bool, String> {
        let inner = self.lock()?;
        Ok(inner.state.is_some() || inner.disabled_reason.is_some())
    }

    /// Selects where the TLS key is kept. The key moves there on its next load and stays in the
    /// private state file whenever the store refuses it.
    pub fn set_identity_key_store(&self, store: Arc<dyn IdentityKeyStore>) -> Result<(), String> {
        let mut inner = self.lock()?;
        inner.key_store = Some(store);
        inner.private_key = None;
        Ok(())
    }

    /// Selects who allows a lost identity to be replaced. Set it before [`Self::initialize`]:
    /// without a guard a lost identity is kept.
    pub fn set_identity_replacement_guard(
        &self,
        guard: IdentityReplacementGuard,
    ) -> Result<(), String> {
        self.lock()?.replacement_guard = Some(guard);
        Ok(())
    }

    /// Whether this run found the TLS key gone, read without reaching the key store.
    pub fn identity_lost(&self) -> Result<bool, String> {
        Ok(self.lock()?.identity_lost)
    }

    /// Records that the key of `device_id` is gone and returns the error that says so.
    fn note_identity_lost(&self, device_id: &str) -> String {
        match self.lock() {
            Ok(mut inner) => {
                if initialized_state(&inner)
                    .is_ok_and(|state| state.identity.device_id == device_id)
                {
                    inner.identity_lost = true;
                }
                DEVICE_KEY_MISSING_ERROR.to_string()
            }
            Err(error) => error,
        }
    }

    /// This device's pairing ID, read without loading the TLS key.
    pub fn device_id(&self) -> Result<String, String> {
        let inner = self.lock()?;
        Ok(initialized_state(&inner)?.identity.device_id.clone())
    }

    /// This device's TLS certificate, read without loading the private key.
    pub fn certificate(&self) -> Result<CertificateDer<'static>, String> {
        let inner = self.lock()?;
        decode_certificate(&initialized_state(&inner)?.identity.certificate)
    }

    /// The device ID and TLS identity. The first call may block on the key store, so async
    /// callers run it on a blocking thread.
    pub fn identity(&self) -> Result<(String, TlsIdentity), String> {
        let (device_id, certificate, stored_key, store) = {
            let inner = self.lock()?;
            let identity = &initialized_state(&inner)?.identity;
            let certificate = decode_certificate(&identity.certificate)?;
            if let Some(key) = inner.private_key.as_ref() {
                return Ok((
                    identity.device_id.clone(),
                    tls_identity(certificate, key.clone()),
                ));
            }
            (
                identity.device_id.clone(),
                certificate,
                identity.private_key.clone(),
                inner.key_store.clone(),
            )
        };
        let key = match (stored_key, store) {
            (Some(encoded), store) => {
                let key = decode_private_key(&encoded)?;
                if let Some(store) = store {
                    self.move_key_to_store(store.as_ref(), &device_id, &encoded, &key);
                }
                key
            }
            (None, Some(store)) => match store.read(&device_id) {
                Ok(Some(key)) => {
                    validate_private_key(&key)?;
                    key
                }
                Ok(None) => return Err(self.note_identity_lost(&device_id)),
                Err(error) if crate::key_wrap::is_key_protection_lost(&error) => {
                    return Err(self.note_identity_lost(&device_id));
                }
                Err(error) => return Err(format!("{DEVICE_KEY_UNAVAILABLE_ERROR}: {error}")),
            },
            (None, None) => {
                return Err(format!(
                    "{DEVICE_KEY_UNAVAILABLE_ERROR}: no key store is configured"
                ));
            }
        };
        let mut inner = self.lock()?;
        if initialized_state(&inner)?.identity.device_id == device_id {
            inner.private_key = Some(key.clone());
            inner.identity_lost = false;
        }
        Ok((device_id, tls_identity(certificate, key)))
    }

    /// Moves the TLS key from the state file into `store`. The file keeps the key unless the
    /// store returns the same bytes and the file is rewritten without it.
    fn move_key_to_store(
        &self,
        store: &dyn IdentityKeyStore,
        device_id: &str,
        encoded: &str,
        key: &[u8],
    ) {
        let stored = store
            .write(device_id, key)
            .and_then(|()| store.read(device_id))
            .and_then(|read| match read {
                Some(read) if read == key => Ok(()),
                _ => Err("the key store returned different bytes".to_string()),
            });
        if let Err(error) = stored {
            eprintln!("device sync network key stays in the private pairing file: {error}");
            return;
        }
        let persisted = (|| {
            let mut inner = self.lock()?;
            let state = initialized_state(&inner)?;
            if state.identity.device_id != device_id
                || state.identity.private_key.as_deref() != Some(encoded)
            {
                return Ok(());
            }
            let mut next = state.clone();
            next.identity.private_key = None;
            let path = inner
                .state_path
                .clone()
                .ok_or_else(|| "pairing state path is not initialized".to_string())?;
            persist_state(&path, &next)?;
            inner.state = Some(next);
            Ok::<(), String>(())
        })();
        if let Err(error) = persisted {
            eprintln!("device sync network key stays in the private pairing file: {error}");
            if let Err(error) = store.remove(device_id) {
                eprintln!("remove unused device sync network key: {error}");
            }
        }
    }

    /// Creates a fresh identity, and with it a new device id, when the stored key vanished or can
    /// never be opened again, and returns this device's id. A device whose certificate a peer or
    /// coordinator pins keeps its identity until it leaves sync, one whose key store cannot
    /// answer now keeps it too, and so does one the replacement guard does not release, which is
    /// every device without a guard. Runs only while the app starts, before anything reads the
    /// id.
    pub fn replace_lost_identity(&self) -> Result<String, String> {
        let (device_id, store, guard) = {
            let inner = self.lock()?;
            let state = initialized_state(&inner)?;
            let device_id = state.identity.device_id.clone();
            match inner.key_store.clone() {
                Some(store)
                    if inner.private_key.is_none()
                        && state.identity.private_key.is_none()
                        && !is_pinned(state) =>
                {
                    (device_id, store, inner.replacement_guard.clone())
                }
                _ => return Ok(device_id),
            }
        };
        match store.read(&device_id) {
            Ok(Some(key)) => {
                // An unusable key is reported by `identity`, which refuses it too.
                if validate_private_key(&key).is_ok() {
                    self.lock()?.private_key = Some(key);
                }
                return Ok(device_id);
            }
            Ok(None) => {}
            Err(error) if crate::key_wrap::is_key_protection_lost(&error) => {}
            Err(error) => {
                eprintln!("{DEVICE_KEY_UNAVAILABLE_ERROR}: {error}");
                return Ok(device_id);
            }
        }
        let released = match guard {
            Some(guard) => guard(&device_id),
            None => Err("nothing on this device releases its identity".to_string()),
        };
        if let Err(reason) = released {
            let error = self.note_identity_lost(&device_id);
            eprintln!("{error}; the identity is kept: {reason}");
            return Ok(device_id);
        }
        // The old file can never be opened, and removing it clears the key store's record of a
        // lost key, so a later failure on a re-enrolled device is not read as that loss.
        if let Err(error) = store.remove(&device_id) {
            eprintln!("remove the lost device sync network key: {error}");
        }
        let mut inner = self.lock()?;
        let mut next = initialized_state(&inner)?.clone();
        next.identity = create_identity()?;
        let device_id = next.identity.device_id.clone();
        let path = inner
            .state_path
            .clone()
            .ok_or_else(|| "pairing state path is not initialized".to_string())?;
        persist_state(&path, &next)?;
        inner.state = Some(next);
        inner.identity_lost = false;
        #[cfg(desktop)]
        inner.invitations.clear();
        Ok(device_id)
    }

    pub fn enrolled_peers(&self) -> Result<Vec<EnrolledPeer>, String> {
        let inner = self.lock()?;
        Ok(initialized_state(&inner)?
            .enrolled_peers
            .values()
            .cloned()
            .collect())
    }

    /// Devices enrolled in `vault_id`. Memberships recorded for other vaults stay stored but inactive.
    pub fn enrolled_peers_for(&self, vault_id: &str) -> Result<Vec<EnrolledPeer>, String> {
        let inner = self.lock()?;
        Ok(initialized_state(&inner)?
            .enrolled_peers
            .values()
            .filter(|peer| peer.vault_id == vault_id)
            .cloned()
            .collect())
    }

    pub fn enrolled_peer(&self, device_id: &str) -> Result<Option<EnrolledPeer>, String> {
        validate_identifier("peer device id", device_id)?;
        let inner = self.lock()?;
        Ok(initialized_state(&inner)?
            .enrolled_peers
            .get(device_id)
            .cloned())
    }

    pub fn coordinator_pin(&self) -> Result<Option<CoordinatorPin>, String> {
        let inner = self.lock()?;
        Ok(initialized_state(&inner)?.role.coordinator().cloned())
    }

    /// Whether this device shares `vault_id` with an enrolled peer or a pinned coordinator.
    pub fn is_enrolled_for(&self, vault_id: &str) -> Result<bool, String> {
        let inner = self.lock()?;
        let state = initialized_state(&inner)?;
        Ok(state
            .role
            .coordinator()
            .is_some_and(|coordinator| coordinator.vault_id == vault_id)
            || state
                .enrolled_peers
                .values()
                .any(|peer| peer.vault_id == vault_id))
    }

    pub fn revoked_by_coordinator(&self) -> Result<bool, String> {
        let inner = self.lock()?;
        Ok(matches!(
            initialized_state(&inner)?.role,
            EnrollmentRole::Revoked
        ))
    }

    /// Devices this coordinator removed from `vault_id`, whose sync writers it revokes.
    pub fn revoked_device_ids(
        &self,
        vault_id: &str,
    ) -> Result<std::collections::BTreeSet<String>, String> {
        let inner = self.lock()?;
        Ok(initialized_state(&inner)?
            .revoked_peers
            .values()
            .filter(|peer| peer.vault_id == vault_id)
            .map(|peer| peer.device_id.clone())
            .collect())
    }

    #[cfg(desktop)]
    pub fn client_auth_certificates(&self) -> Result<Vec<CertificateDer<'static>>, String> {
        let inner = self.lock()?;
        let state = initialized_state(&inner)?;
        state
            .enrolled_peers
            .values()
            .map(|peer| decode_certificate(&peer.certificate))
            .chain(
                state
                    .revoked_peers
                    .values()
                    .map(|peer| decode_certificate(&peer.certificate)),
            )
            .collect()
    }

    #[cfg(desktop)]
    pub fn is_revoked_certificate(
        &self,
        certificate: Option<&CertificateDer<'_>>,
    ) -> Result<bool, String> {
        let Some(certificate) = certificate else {
            return Ok(false);
        };
        let fingerprint = certificate_fingerprint(certificate.as_ref());
        let inner = self.lock()?;
        Ok(initialized_state(&inner)?
            .revoked_peers
            .values()
            .any(|peer| peer.certificate_fingerprint == fingerprint))
    }

    pub fn ensure_enrollment_target(&self, invitation: &PairingInvitation) -> Result<(), String> {
        let inner = self.lock()?;
        ensure_enrollment_target(initialized_state(&inner)?, invitation)
    }

    pub fn ensure_can_leave(&self) -> Result<(), String> {
        if self.has_pending_transfer()? {
            return Err(role::ACTIVE_TRANSFER_ERROR.to_string());
        }
        Ok(())
    }

    pub fn leave(&self) -> Result<(), String> {
        self.leave_with(None)
    }

    /// Removes every peer and the coordinator because of `reason`, which stays recorded until
    /// the next enrollment so the device can tell the person why it left sync. Like [`Self::leave`]
    /// it waits for an active snapshot transfer to finish.
    pub fn leave_for(&self, reason: RemovalReason) -> Result<(), String> {
        self.leave_with(Some(reason))
    }

    /// Why this device last left sync, until it enrolls again.
    pub fn removal_reason(&self) -> Result<Option<RemovalReason>, String> {
        let inner = self.lock()?;
        Ok(match initialized_state(&inner)?.role {
            EnrollmentRole::Unenrolled { reason } => reason,
            _ => None,
        })
    }

    /// Whether this device pins a coordinator or has enrolled peers.
    pub fn has_enrollments(&self) -> Result<bool, String> {
        let inner = self.lock()?;
        let state = initialized_state(&inner)?;
        Ok(state.role.coordinator().is_some() || !state.enrolled_peers.is_empty())
    }

    /// The coordinator of this device's current enrollment: the pinned coordinator, or this device
    /// when it coordinates enrolled peers. `None` when it is not enrolled now, whatever devices a
    /// sync log once enrolled, and when pairing state is not loaded.
    pub fn current_coordinator(&self) -> Result<Option<String>, String> {
        if !self.is_loaded()? {
            return Ok(None);
        }
        Ok(match self.coordinator_pin()? {
            Some(pin) => Some(pin.device_id),
            None if !self.enrolled_peers()?.is_empty() => Some(self.device_id()?),
            None => None,
        })
    }

    /// Whether this device is enrolled now: it pins a coordinator or coordinates enrolled peers.
    /// Pairing state that is not loaded counts as not enrolled.
    pub fn is_enrolled(&self) -> Result<bool, String> {
        Ok(self.current_coordinator()?.is_some())
    }

    /// Clears the cached TLS key, so the next [`Self::identity`] reads the key store again.
    pub fn forget_cached_identity_key(&self) -> Result<(), String> {
        self.lock()?.private_key = None;
        Ok(())
    }

    fn leave_with(&self, reason: Option<RemovalReason>) -> Result<(), String> {
        let mut inner = self.lock()?;
        transfers::release_expired_outgoing(&mut inner, super::protocol::unix_time_ms())?;
        update_state(&mut inner, |state| {
            state.apply(EnrollmentEvent::LeaveAll { reason })?;
            let removed_peers = std::mem::take(&mut state.enrolled_peers);
            for peer in removed_peers.into_values() {
                remember_revoked_peer(state, peer, super::protocol::unix_time_ms());
            }
            Ok(())
        })?;
        #[cfg(desktop)]
        {
            inner.invitations.clear();
            inner.outgoing_bundles.clear();
        }
        Ok(())
    }

    pub fn remove_device(&self, device_id: &str) -> Result<(), String> {
        validate_identifier("peer device id", device_id)?;
        let mut inner = self.lock()?;
        transfers::release_expired_outgoing(&mut inner, super::protocol::unix_time_ms())?;
        let removed_peer = update_state(&mut inner, |state| {
            if state.role.has_active_transfer() {
                return Err(role::ACTIVE_TRANSFER_ERROR.to_string());
            }
            let Some(peer) = state.enrolled_peers.remove(device_id) else {
                state.apply(EnrollmentEvent::CoordinatorRemoved {
                    device_id: device_id.to_string(),
                })?;
                return Ok(false);
            };
            remember_revoked_peer(state, peer, super::protocol::unix_time_ms());
            if state.enrolled_peers.is_empty() {
                state.apply(EnrollmentEvent::PeersEmptied)?;
            }
            Ok(true)
        })?;
        #[cfg(desktop)]
        if removed_peer {
            inner.invitations.clear();
        }
        #[cfg(not(desktop))]
        let _ = removed_peer;
        Ok(())
    }

    pub fn accept_coordinator_revocation(&self, expected: &CoordinatorPin) -> Result<(), String> {
        let mut inner = self.lock()?;
        update_state(&mut inner, |state| {
            let matches = state.role.coordinator().is_some_and(|coordinator| {
                coordinator.device_id == expected.device_id
                    && coordinator.vault_id == expected.vault_id
                    && coordinator.certificate_fingerprint == expected.certificate_fingerprint
            });
            if !matches {
                return Err("coordinator changed before revocation could be applied".to_string());
            }
            state.apply(EnrollmentEvent::CoordinatorRevoked)
        })
    }

    #[cfg(desktop)]
    pub fn create_invitation(
        &self,
        endpoint: std::net::SocketAddr,
        vault_id: String,
        compatibility: SyncCompatibility,
        now_ms: i64,
    ) -> Result<PairingInvitation, String> {
        validate_identifier("vault id", &vault_id)?;
        compatibility.validate()?;
        let mut inner = self.lock()?;
        let state = initialized_state(&inner)?;
        let invitation = PairingInvitation {
            protocol_version: PROTOCOL_VERSION,
            compatibility,
            invitation_id: random_token("invite")?,
            secret: random_secret()?.into(),
            endpoint: endpoint.to_string(),
            coordinator_fingerprint: certificate_fingerprint(
                decode_certificate(&state.identity.certificate)?.as_ref(),
            ),
            coordinator_device_id: state.identity.device_id.clone(),
            vault_id,
            expires_at_ms: now_ms.saturating_add(INVITATION_LIFETIME_MS),
        };
        inner.invitations.clear();
        inner.invitations.insert(
            invitation.invitation_id.clone(),
            PendingInvitation {
                invitation: invitation.clone(),
            },
        );
        Ok(invitation)
    }

    /// Checks an enrollment against the current invitation and memberships without persisting
    /// anything, and returns the code the enrolling device shows, so the coordinator only asks
    /// for approval of requests that would enroll.
    #[cfg(desktop)]
    pub fn verify_enrollment(
        &self,
        enrollment: &Enrollment<'_>,
        now_ms: i64,
    ) -> Result<String, String> {
        let inner = self.lock()?;
        let (peer, _) = admit_enrollment(&inner, enrollment, now_ms)?;
        let invitation = &inner
            .invitations
            .get(enrollment.invitation_id)
            .ok_or_else(|| "pairing invitation is unknown or already used".to_string())?
            .invitation;
        Ok(enrollment_code_for_fingerprint(
            invitation,
            &peer.certificate_fingerprint,
        ))
    }

    /// Discards an invitation, for example after the coordinator user rejected a device that
    /// presented it.
    #[cfg(desktop)]
    pub fn discard_invitation(&self, invitation_id: &str) -> Result<(), String> {
        self.lock()?.invitations.remove(invitation_id);
        Ok(())
    }

    /// Enrolls an approved device. Call [`Self::verify_enrollment`] and obtain approval first.
    #[cfg(desktop)]
    pub fn enroll_peer(
        &self,
        enrollment: Enrollment<'_>,
        now_ms: i64,
    ) -> Result<EnrolledPeer, String> {
        let mut inner = self.lock()?;
        let (peer, evicted_device_id) = admit_enrollment(&inner, &enrollment, now_ms)?;
        update_state(&mut inner, |state| {
            state.apply(EnrollmentEvent::PeerEnrolled)?;
            if let Some(evicted) = evicted_device_id.and_then(|id| state.enrolled_peers.remove(&id))
            {
                remember_revoked_peer(state, evicted, now_ms);
            }
            state
                .enrolled_peers
                .insert(peer.device_id.clone(), peer.clone());
            state.revoked_peers.remove(&peer.device_id);
            state.revoked_peers.retain(|_, revoked| {
                revoked.certificate_fingerprint != peer.certificate_fingerprint
            });
            Ok(())
        })?;
        inner.invitations.remove(enrollment.invitation_id);
        Ok(peer)
    }

    pub fn record_coordinator(
        &self,
        invitation: &PairingInvitation,
        coordinator_certificate: &[u8],
        coordinator_device_label: Option<String>,
    ) -> Result<(), String> {
        self.record_enrolled(
            invitation,
            coordinator_certificate,
            coordinator_device_label,
            None,
        )
    }

    /// Pins the coordinator that just enrolled this device, with the space charter it presented,
    /// which must belong to the invitation's vault. The invitation's device id must derive from
    /// the coordinator's certificate.
    pub fn record_enrolled(
        &self,
        invitation: &PairingInvitation,
        coordinator_certificate: &[u8],
        coordinator_device_label: Option<String>,
        charter: Option<PinnedCharter>,
    ) -> Result<(), String> {
        let fingerprint = certificate_fingerprint(coordinator_certificate);
        if fingerprint != invitation.coordinator_fingerprint {
            return Err("coordinator certificate does not match the QR invitation".to_string());
        }
        if device_id_of(coordinator_certificate)? != invitation.coordinator_device_id {
            return Err("coordinator device id does not match its certificate".to_string());
        }
        if let Some(label) = coordinator_device_label.as_deref() {
            validate_device_label("coordinator device label", label)?;
        }
        if let Some(charter) = charter.as_ref() {
            charter.verify(&invitation.vault_id)?;
        }
        let mut inner = self.lock()?;
        update_state(&mut inner, |state| {
            ensure_enrollment_target(state, invitation)?;
            state.apply(EnrollmentEvent::CoordinatorPinned {
                pin: CoordinatorPin {
                    device_id: invitation.coordinator_device_id.clone(),
                    device_label: coordinator_device_label,
                    endpoint: invitation.endpoint.clone(),
                    vault_id: invitation.vault_id.clone(),
                    certificate_fingerprint: fingerprint,
                    last_endpoint: Some(invitation.endpoint.clone()),
                    reported_endpoints: Vec::new(),
                    charter,
                },
            })
        })
    }

    /// Records coordinator addresses learned from an authenticated exchange with the coordinator
    /// that `certificate_fingerprint` identifies for `vault_id`.
    ///
    /// Writes only when a field changed, and only while the pin still names that vault and
    /// fingerprint, so a removal or re-enrollment racing the exchange never resurrects or alters
    /// another pin. Returns whether the pin changed.
    pub fn record_coordinator_contact(
        &self,
        vault_id: &str,
        certificate_fingerprint: &str,
        contact: CoordinatorContact,
    ) -> Result<bool, String> {
        contact.validate()?;
        let mut inner = self.lock()?;
        let previous = initialized_state(&inner)?.clone();
        let state = initialized_state_mut(&mut inner)?;
        let Some(pin) = state.role.coordinator_mut().filter(|pin| {
            pin.vault_id == vault_id && pin.certificate_fingerprint == certificate_fingerprint
        }) else {
            return Ok(false);
        };
        if !contact.apply_to(pin) {
            return Ok(false);
        }
        if let Err(error) = persist_initialized_state(&inner) {
            inner.state = Some(previous);
            return Err(error);
        }
        Ok(true)
    }

    #[cfg(desktop)]
    pub fn verify_authenticated_peer(
        &self,
        device_id: &str,
        certificate: Option<&CertificateDer<'_>>,
        vault_id: &str,
    ) -> Result<(), String> {
        let certificate = certificate
            .ok_or_else(|| "authenticated client certificate is required".to_string())?;
        let inner = self.lock()?;
        let peer = initialized_state(&inner)?
            .enrolled_peers
            .get(device_id)
            .ok_or_else(|| "this device is not enrolled".to_string())?;
        if peer.device_id != device_id
            || peer.vault_id != vault_id
            || peer.certificate_fingerprint != certificate_fingerprint(certificate.as_ref())
        {
            return Err("authenticated device identity does not match the request".to_string());
        }
        Ok(())
    }

    #[cfg(desktop)]
    pub fn authenticated_peer(
        &self,
        certificate: Option<&CertificateDer<'_>>,
    ) -> Result<EnrolledPeer, String> {
        let certificate = certificate
            .ok_or_else(|| "authenticated client certificate is required".to_string())?;
        let fingerprint = certificate_fingerprint(certificate.as_ref());
        let inner = self.lock()?;
        initialized_state(&inner)?
            .enrolled_peers
            .values()
            .find(|peer| peer.certificate_fingerprint == fingerprint)
            .cloned()
            .ok_or_else(|| "authenticated device is not enrolled".to_string())
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, PairingManagerInner>, String> {
        self.inner
            .lock()
            .map_err(|_| "pairing state lock is unavailable".to_string())
    }
}

/// Prefix of the error every pairing operation returns after [`PairingManager::disable`].
pub const PAIRING_DISABLED_ERROR: &str =
    "device pairing is disabled because its saved state could not be loaded";

fn uninitialized_error(inner: &PairingManagerInner) -> String {
    match inner.disabled_reason.as_deref() {
        Some(reason) => format!("{PAIRING_DISABLED_ERROR}: {reason}"),
        None => "pairing state is not initialized".to_string(),
    }
}

fn initialized_state(inner: &PairingManagerInner) -> Result<&PairingState, String> {
    inner
        .state
        .as_ref()
        .ok_or_else(|| uninitialized_error(inner))
}

fn initialized_state_mut(inner: &mut PairingManagerInner) -> Result<&mut PairingState, String> {
    if inner.state.is_none() {
        return Err(uninitialized_error(inner));
    }
    inner
        .state
        .as_mut()
        .ok_or_else(|| "pairing state is not initialized".to_string())
}

/// Applies `change` to the loaded state and persists it, restoring the previous state when the
/// change or the write fails, so memory never holds what the file does not.
fn update_state<T>(
    inner: &mut PairingManagerInner,
    change: impl FnOnce(&mut PairingState) -> Result<T, String>,
) -> Result<T, String> {
    let previous = initialized_state(inner)?.clone();
    let state = initialized_state_mut(inner)?;
    let outcome = match change(state) {
        Ok(outcome) => outcome,
        Err(error) => {
            inner.state = Some(previous);
            return Err(error);
        }
    };
    if let Err(error) = persist_initialized_state(inner) {
        inner.state = Some(previous);
        return Err(error);
    }
    Ok(outcome)
}

fn ensure_enrollment_target(
    state: &PairingState,
    invitation: &PairingInvitation,
) -> Result<(), String> {
    match state.role.coordinator() {
        Some(coordinator)
            if coordinator.device_id == invitation.coordinator_device_id
                && coordinator.vault_id == invitation.vault_id
                && coordinator.certificate_fingerprint == invitation.coordinator_fingerprint =>
        {
            Ok(())
        }
        Some(_) => Err(
            "this device is already enrolled with another coordinator; remove it from sync before enrolling with a different coordinator"
                .to_string(),
        ),
        None if !state.enrolled_peers.is_empty() => Err(
            "remove coordinated devices before enrolling this device with another coordinator"
                .to_string(),
        ),
        None => Ok(()),
    }
}

/// Serializes the first creation of a pairing state and every replacement of its file in this
/// process: a replacement briefly leaves the file absent, and a caller that looked then would
/// mint a second identity. A holder of a manager's `inner` may take it, never the reverse.
static STATE_FILE: Mutex<()> = Mutex::new(());

fn lock_state_file() -> Result<MutexGuard<'static, ()>, String> {
    STATE_FILE
        .lock()
        .map_err(|_| "pairing state file lock is unavailable".to_string())
}

/// This device's id in the app config directory `app_config_dir`, creating the TLS identity it
/// derives from when none exists. It needs no manager and works while pairing is disabled.
pub fn ensure_device_identity(app_config_dir: &Path) -> Result<String, String> {
    Ok(load_or_create_state(app_config_dir)?.identity.device_id)
}

/// The validated pairing state in `app_config_dir`, created with a fresh identity when absent.
fn load_or_create_state(app_config_dir: &Path) -> Result<PairingState, String> {
    let _file = lock_state_file()?;
    fs::create_dir_all(app_config_dir)
        .map_err(|error| format!("create app config directory: {error}"))?;
    let path = app_config_dir.join(PAIRING_STATE_FILE);
    recover_private_state(&path)?;
    let state = if path.exists() {
        let mut state = read_state(&path)?;
        if quarantine_invalid_labels(&mut state) {
            eprintln!("pairing state held invalid device labels; they were replaced");
            persist_state_locked(&path, &state)?;
        }
        state
    } else {
        let state = PairingState {
            schema_version: PAIRING_STATE_SCHEMA_VERSION,
            identity: create_identity()?,
            enrolled_peers: BTreeMap::new(),
            revoked_peers: BTreeMap::new(),
            role: EnrollmentRole::Unenrolled { reason: None },
        };
        persist_state_locked(&path, &state)?;
        state
    };
    validate_state(&state)?;
    Ok(state)
}

/// The device id a DER TLS certificate stands for.
fn device_id_of(certificate: &[u8]) -> Result<String, String> {
    let fingerprint = ganbaru_sync_contracts::tls_fingerprint(certificate);
    ganbaru_sync_contracts::device_id_for_fingerprint(&fingerprint)
        .map_err(|error| format!("derive device id: {error}"))
}

/// Whether an enrolled device or a coordinator pins this device's certificate.
fn is_pinned(state: &PairingState) -> bool {
    !state.enrolled_peers.is_empty() || state.role.coordinator().is_some()
}

fn create_identity() -> Result<StoredIdentity, String> {
    let signing_key =
        KeyPair::generate().map_err(|error| format!("generate device key: {error}"))?;
    let mut params = CertificateParams::new(vec!["ganbaru-device.local".to_string()])
        .map_err(|error| format!("configure device certificate: {error}"))?;
    params
        .distinguished_name
        .push(DnType::CommonName, DEVICE_CERTIFICATE_NAME);
    let certificate = params
        .self_signed(&signing_key)
        .map_err(|error| format!("generate device certificate: {error}"))?;
    Ok(StoredIdentity {
        device_id: device_id_of(certificate.der().as_ref())?,
        certificate: base64::engine::general_purpose::STANDARD.encode(certificate.der().as_ref()),
        private_key: Some(
            base64::engine::general_purpose::STANDARD.encode(signing_key.serialize_der()),
        ),
    })
}

fn decode_private_key(encoded: &str) -> Result<Vec<u8>, String> {
    let private_key = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|error| format!("decode device private key: {error}"))?;
    validate_private_key(&private_key)?;
    Ok(private_key)
}

fn validate_private_key(private_key: &[u8]) -> Result<(), String> {
    if private_key.is_empty() || private_key.len() > MAX_CERTIFICATE_BYTES {
        return Err("device private key has an invalid size".to_string());
    }
    Ok(())
}

fn tls_identity(certificate: CertificateDer<'static>, private_key: Vec<u8>) -> TlsIdentity {
    TlsIdentity {
        certificate,
        private_key: PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(private_key)),
    }
}

pub fn decode_certificate(encoded: &str) -> Result<CertificateDer<'static>, String> {
    let certificate = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|error| format!("decode device certificate: {error}"))?;
    if certificate.is_empty() || certificate.len() > MAX_CERTIFICATE_BYTES {
        return Err("device certificate has an invalid size".to_string());
    }
    Ok(CertificateDer::from(certificate))
}

pub fn encode_certificate(certificate: &CertificateDer<'_>) -> String {
    base64::engine::general_purpose::STANDARD.encode(certificate.as_ref())
}

pub fn certificate_fingerprint(certificate: &[u8]) -> String {
    let digest = Sha256::digest(certificate);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Code an enrolling device and its coordinator both show before the coordinator user approves
/// the enrollment. It covers the invitation and both certificates, so a device that presents a leaked
/// invitation with its own certificate shows a different code than the device in hand.
pub fn enrollment_code(invitation: &PairingInvitation, device_certificate: &[u8]) -> String {
    enrollment_code_for_fingerprint(invitation, &certificate_fingerprint(device_certificate))
}

fn enrollment_code_for_fingerprint(
    invitation: &PairingInvitation,
    device_fingerprint: &str,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(ENROLLMENT_CODE_DOMAIN);
    for part in [
        invitation.invitation_id.as_str(),
        invitation.coordinator_fingerprint.as_str(),
        device_fingerprint,
    ] {
        hasher.update((part.len() as u64).to_be_bytes());
        hasher.update(part.as_bytes());
    }
    ganbaru_contacts::verification_code(&hasher.finalize().into())
}

/// The peer an enrollment would add and the membership it would evict, after checking the
/// invitation credentials and every membership conflict.
#[cfg(desktop)]
fn admit_enrollment(
    inner: &PairingManagerInner,
    enrollment: &Enrollment<'_>,
    now_ms: i64,
) -> Result<(EnrolledPeer, Option<String>), String> {
    validate_identifier("device id", enrollment.device_id)?;
    validate_device_label("device label", enrollment.device_label)?;
    let certificate = decode_certificate(enrollment.certificate_b64)?;
    if device_id_of(certificate.as_ref())? != enrollment.device_id {
        return Err("the device id does not match its certificate".to_string());
    }
    decode_sync_device_key(enrollment.sync_device_key)?;
    if let Some(key) = enrollment.sync_admin_key {
        decode_sync_admin_key(key)?;
    }
    let pending = inner
        .invitations
        .get(enrollment.invitation_id)
        .ok_or_else(|| "pairing invitation is unknown or already used".to_string())?;
    pending.invitation.validate(now_ms)?;
    if pending.invitation.vault_id != enrollment.vault_id
        || !constant_time_equal(
            pending.invitation.secret.as_bytes(),
            enrollment.secret.as_bytes(),
        )
    {
        return Err("pairing invitation credentials are invalid".to_string());
    }
    let peer = EnrolledPeer {
        device_id: enrollment.device_id.to_string(),
        device_label: enrollment.device_label.to_string(),
        device_kind: enrollment.device_kind,
        vault_id: enrollment.vault_id.to_string(),
        certificate: enrollment.certificate_b64.to_string(),
        certificate_fingerprint: certificate_fingerprint(certificate.as_ref()),
        sync_device_key: enrollment.sync_device_key.to_string(),
        // Only a computer can become an admin, so a phone's key is not kept.
        sync_admin_key: enrollment
            .sync_admin_key
            .filter(|_| enrollment.device_kind == DeviceKind::Computer)
            .map(str::to_string),
        enrolled_at_ms: now_ms,
    };
    let state = initialized_state(inner)?;
    if state.role.coordinator().is_some() {
        return Err(
            "a device enrolled with a coordinator cannot enroll devices of its own".to_string(),
        );
    }
    if peer.device_id == state.identity.device_id {
        return Err("a device cannot enroll its coordinator identity".to_string());
    }
    // A device follows one coordinator vault at a time, so enrolling it under another vault
    // replaces its earlier membership.
    let evicted_device_id = if let Some(existing) = state.enrolled_peers.get(&peer.device_id) {
        if existing.certificate_fingerprint != peer.certificate_fingerprint {
            return Err(
                "this device identity conflicts with an existing enrolled device".to_string(),
            );
        }
        None
    } else {
        if state
            .enrolled_peers
            .values()
            .any(|existing| existing.certificate_fingerprint == peer.certificate_fingerprint)
        {
            return Err("this certificate already belongs to another enrolled device".to_string());
        }
        if state.enrolled_peers.len() >= MAX_ENROLLED_PEERS {
            Some(
                oldest_membership_outside(state, &peer.vault_id).ok_or_else(|| {
                    format!("at most {MAX_ENROLLED_PEERS} devices can be enrolled in one vault")
                })?,
            )
        } else {
            None
        }
    };
    if state.revoked_peers.values().any(|revoked| {
        revoked.device_id != peer.device_id
            && revoked.certificate_fingerprint == peer.certificate_fingerprint
    }) {
        return Err("this certificate belonged to another revoked device".to_string());
    }
    Ok((peer, evicted_device_id))
}

#[cfg(desktop)]
fn random_secret() -> Result<String, String> {
    let mut random = [0_u8; 32];
    rustls::crypto::ring::default_provider()
        .secure_random
        .fill(&mut random)
        .map_err(|_| "secure random generator is unavailable".to_string())?;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(random))
}

pub fn random_token(prefix: &str) -> Result<String, String> {
    let mut random = [0_u8; 16];
    rustls::crypto::ring::default_provider()
        .secure_random
        .fill(&mut random)
        .map_err(|_| "secure random generator is unavailable".to_string())?;
    Ok(format!(
        "{prefix}-{}",
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(random)
    ))
}

#[cfg(desktop)]
fn constant_time_equal(left: &[u8], right: &[u8]) -> bool {
    let mut difference = left.len() ^ right.len();
    let max_len = left.len().max(right.len());
    for index in 0..max_len {
        difference |= usize::from(
            left.get(index).copied().unwrap_or(0) ^ right.get(index).copied().unwrap_or(0),
        );
    }
    difference == 0
}

/// The least recently enrolled device of a vault other than `vault_id`.
#[cfg(desktop)]
fn oldest_membership_outside(state: &PairingState, vault_id: &str) -> Option<String> {
    state
        .enrolled_peers
        .values()
        .filter(|peer| peer.vault_id != vault_id)
        .min_by_key(|peer| (peer.enrolled_at_ms, peer.device_id.as_str()))
        .map(|peer| peer.device_id.clone())
}

fn remember_revoked_peer(state: &mut PairingState, peer: EnrolledPeer, revoked_at_ms: i64) {
    state.revoked_peers.insert(
        peer.device_id.clone(),
        RevokedPeer {
            device_id: peer.device_id,
            vault_id: peer.vault_id,
            certificate: peer.certificate,
            certificate_fingerprint: peer.certificate_fingerprint,
            revoked_at_ms,
        },
    );
    while state.revoked_peers.len() > MAX_REVOKED_PEERS {
        let Some(oldest_device_id) = state
            .revoked_peers
            .values()
            .min_by_key(|peer| (peer.revoked_at_ms, peer.device_id.as_str()))
            .map(|peer| peer.device_id.clone())
        else {
            break;
        };
        state.revoked_peers.remove(&oldest_device_id);
    }
}
