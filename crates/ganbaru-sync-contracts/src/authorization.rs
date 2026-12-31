//! Authorization log entries, admin-signed proposals, and anchor rejection reasons.
//!
//! The authorization log of a space starts at the charter (revision 0, epoch 0). Each later
//! revision is one authorization operation sealed by the anchor's writer; its body is an authorization
//! record:
//!
//! epoch (4) | revision (8) | previous entry hash (32) | anchor device id length (1) and device
//! id | signed proposal | sequencing length (4) and sequencing.
//!
//! The previous entry hash of revision 1 is the charter hash, and of every later revision the
//! entry hash of the revision before it. The entry hash is the authorization entry digest of the
//! record encoding, so records chain independently of the writer that sealed them, which lets the
//! chain continue across an anchor handover.
//!
//! A signed proposal is: version (1) | space id (16) | charter hash (32) | author public key (32)
//! | created at milliseconds (8) | entry kind (1) | entry length (4) and entry | signature (64)
//! over the proposal domain and everything before it. Its hash, the proposal hash digest of the
//! unsigned encoding, makes resubmission idempotent. Decoding verifies the signature against the
//! embedded author key; whether that key may author the entry at the record's revision is the
//! log's question. Most entries are signed by an admin key under the proposal domain. Device key
//! and key epoch entries are signed by a device key under the device proposal domain: a device
//! key entry by the device it names, a key epoch entry by the anchor device. Person and space
//! entries are signed by the proposing device; whether that device belongs to a person who held
//! the needed capability is the log's question too.
//!
//! Entries are extensible: an entry kind this build does not know decodes as
//! [`Entry::Unknown`] with its bytes kept, so it can be stored, forwarded, and chained. Known
//! entries, big endian:
//!
//! - Enroll (0): device id length (1) and id | device public key (32) | TLS fingerprint (32) |
//!   label length (1) and label | device kind (1) | role (1) and, for an admin, admin public key
//!   (32).
//! - Remove (1): device id length (1) and id.
//! - Set role (2): target (1), then `0` device id length (1) and id | role (1) and, for an admin,
//!   admin public key (32); or `1` replacement recovery admin public key (32).
//! - Resolve late (3): removal revision (8) | row count (2) and per row table id (2) | row key
//!   length (1) and key | resolution (1).
//! - Handover (4): new anchor device id length (1) and id | new epoch (4) | continues from
//!   revision (8) | continues from entry hash (32).
//! - Yield (5): hash of the handover the author gives way to (32).
//! - Device key (6): device id length (1) and id | device encryption public key (32) | admin key
//!   flag (1), `1` followed by the admin public key the device offers for a take (32).
//! - Key epoch (7): key epoch (4) | chain link flag (1), `1` followed by the link sealing the
//!   previous epoch's key (72) and present exactly when the key epoch is above 1 | envelope count
//!   (2) and envelopes (96 each), strictly ascending by recipient key id | relay access public key
//!   (32).
//! - Recovery key (8): recovery encryption public key (32).
//! - Server config (9): empty to remove the configuration, or mode (1) | endpoint count (1) and
//!   per endpoint length (1) and `host:port` | certificate fingerprint (32).
//! - Child space (10): child charter hash (32) | child space id (16) | scope kind (1) | root key
//!   length (1) and key | membership (1).
//! - Scope bind (11): space id (16) | scope kind (1) | root key length (1) and key.
//! - Person admit (12) and person access (13): person public key (32) | capabilities (4) | end
//!   flag (1) and, when `1`, end time in Unix milliseconds (8), above zero. Capability bits this
//!   build does not know are kept and grant nothing.
//! - Person remove (14): person public key (32).
//! - Person device (15): a device certificate, see [`crate::device_certificate`] | TLS certificate
//!   length (4) and DER certificate | TLS proof signature length (1) and signature, see
//!   [`crate::tls_proof`].
//! - Person device remove (16): person public key (32) | device id length (1) and id.
//! - Space parent (17): parent space id (16) | membership (1).
//! - Space close (18): empty.
//! - Member child space (19): as a child space.
//! - Child anchor (20): child space id (16) | device id length (1) and id | child epoch (4) |
//!   entry hash of the child handover that opened that epoch (32).
//! - Child anchor claim (21): child anchor proposal length (4) and proposal | child charter
//!   length (4) and charter | record count (2) and per record length (4) and record. A claim
//!   carries a child anchor proposal to the anchor and is never sequenced itself, see
//!   [`ChildAnchorClaim`].
//! - Space membership (22): membership (1).
//!
//! Sequencing is what only the anchor knows when it orders a proposal, outside the signature:
//! for a removal, the stored sequence cutoff of each writer of the removed device and a fresh
//! discovery key; for a child space or a scope bind, the stored sequence of every writer of the
//! log's space, count (2) and per writer id (16) | sequence (8), ascending and nonzero; for a
//! handover, sealed by the new anchor as the first entry of its epoch, the
//! old anchor's stored vector when known; for a device key, flag (1) and, when `1`, the envelope
//! of the current epoch's key sealed to the new device key (96); for a person admit, access,
//! remove, or device remove, flags (1), bit 0 when the anchor mirrored the entry from the parent
//! space and bit 1 when the entry ends a membership, followed for bit 1 by the cutoffs of every
//! writer of the devices it removes and a fresh discovery key (32). Other kinds have empty
//! sequencing, and an unknown kind keeps its sequencing bytes.

use crate::bounds::{
    DISCOVERY_KEY_BYTES, MAX_DEVICE_LABEL_BYTES, MAX_KEY_RECIPIENTS, MAX_LATE_RESOLUTIONS,
    MAX_LOG_POSITION, MAX_OPERATION_BYTES, MAX_REMOVAL_CUTOFFS, MAX_ROW_KEY_BYTES,
    MAX_SERVER_ENDPOINT_BYTES, MAX_SERVER_ENDPOINTS, MAX_TLS_CERTIFICATE_BYTES,
    MAX_TLS_PROOF_SIGNATURE_BYTES, MAX_WRITERS_PER_SPACE, TLS_FINGERPRINT_BYTES,
};
use crate::capabilities::Capabilities;
use crate::certificate::{CertificateError, read_device_id, validate_device_id};
use crate::charter::SignedCharter;
use crate::codec::{CodecError, Reader, Writer};
use crate::crypto::{
    CHAIN_LINK_BYTES, ChainLink, ENCRYPTION_PUBLIC_KEY_BYTES, EncryptionPublicKey,
    KEY_ENVELOPE_BYTES, KeyEnvelope,
};
use crate::device_certificate::{DeviceCertificateError, SignedDeviceCertificate};
use crate::ids::{RowKey, Seq, SpaceId, TableId, WriterId};
use crate::keys::{
    AdminKeyPair, AdminPublicKey, DeviceKeyPair, DevicePublicKey, PUBLIC_KEY_BYTES,
    RelayAccessPublicKey, SIGNATURE_BYTES,
};
use crate::signing::{
    AUTHORIZATION_ENTRY_DOMAIN, DEVICE_PROPOSAL_DOMAIN, DIGEST_BYTES, Digest32, PROPOSAL_DOMAIN,
    PROPOSAL_HASH_DOMAIN, domain_digest,
};
use crate::space::{ScopeRoot, SpaceMembership};
use crate::tls_proof::{TlsProofError, sign_tls_proof, verify_tls_proof};
use crate::vector::VersionVector;
use ganbaru_contacts::{PersonPublicKey, is_small_order_public_key, validate_display_text};
use std::fmt;

/// Encoding version of a signed proposal.
pub(crate) const PROPOSAL_VERSION: u8 = 1;

const ENTRY_ENROLL: u8 = 0;
const ENTRY_REMOVE: u8 = 1;
const ENTRY_SET_ROLE: u8 = 2;
const ENTRY_RESOLVE_LATE: u8 = 3;
const ENTRY_HANDOVER: u8 = 4;
const ENTRY_YIELD: u8 = 5;
const ENTRY_DEVICE_KEY: u8 = 6;
const ENTRY_KEY_EPOCH: u8 = 7;
const ENTRY_RECOVERY_KEY: u8 = 8;
const ENTRY_SERVER_CONFIG: u8 = 9;
const ENTRY_CHILD_SPACE: u8 = 10;
const ENTRY_SCOPE_BIND: u8 = 11;
const ENTRY_PERSON_ADMIT: u8 = 12;
const ENTRY_PERSON_ACCESS: u8 = 13;
const ENTRY_PERSON_REMOVE: u8 = 14;
const ENTRY_PERSON_DEVICE: u8 = 15;
const ENTRY_PERSON_DEVICE_REMOVE: u8 = 16;
const ENTRY_SPACE_PARENT: u8 = 17;
const ENTRY_SPACE_CLOSE: u8 = 18;
const ENTRY_MEMBER_CHILD: u8 = 19;
const ENTRY_CHILD_ANCHOR: u8 = 20;
const ENTRY_CHILD_ANCHOR_CLAIM: u8 = 21;
const ENTRY_SPACE_MEMBERSHIP: u8 = 22;
/// The highest entry kind this build knows.
const ENTRY_LAST_KNOWN: u8 = ENTRY_SPACE_MEMBERSHIP;
/// Most records a child anchor claim carries.
pub const MAX_CLAIM_RECORDS: usize = 4096;

const ROLE_MEMBER: u8 = 0;
const ROLE_ADMIN: u8 = 1;
const SET_ROLE_DEVICE: u8 = 0;
const SET_ROLE_RECOVERY: u8 = 1;
const VECTOR_ABSENT: u8 = 0;
const VECTOR_PRESENT: u8 = 1;
const LINK_ABSENT: u8 = 0;
const LINK_PRESENT: u8 = 1;
const ADMIN_KEY_ABSENT: u8 = 0;
const ADMIN_KEY_PRESENT: u8 = 1;
const ENVELOPE_ABSENT: u8 = 0;
const ENVELOPE_PRESENT: u8 = 1;
const END_ABSENT: u8 = 0;
const END_PRESENT: u8 = 1;
const PERSON_INHERITED: u8 = 1 << 0;
const PERSON_REMOVAL: u8 = 1 << 1;
const PERSON_NARROWING: u8 = 1 << 2;
const SERVER_RELAY: u8 = 0;
const SERVER_ANCHOR: u8 = 1;
const COMPANION_ABSENT: u8 = 0;
const COMPANION_PRESENT: u8 = 1;

/// An authorization record or proposal that cannot be signed, decoded, or validated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthorizationError {
    /// The encoding is malformed or exceeds a bound.
    Codec(CodecError),
    /// The proposal version is unknown.
    Version,
    /// A device id is not a valid identifier.
    DeviceId,
    /// A device label is not valid display text.
    Label,
    /// The signing key is not the proposal author.
    WrongAuthor,
    /// The signature does not verify.
    Signature,
    /// The entry kind is signed by the other kind of key: a device key for the entries that
    /// [`Entry::device_signed`] names, an admin key for every other entry.
    Signer,
    /// A person entry names a key that cannot verify a signature.
    PersonKey,
    /// A person entry's end date is not a positive time.
    EndDate,
    /// A person device entry carries a device certificate that does not decode or verify.
    DeviceCertificate(DeviceCertificateError),
    /// A person device entry's TLS proof does not show that the device holds the certified TLS
    /// identity.
    TlsProof(TlsProofError),
}

impl fmt::Display for AuthorizationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Codec(error) => write!(formatter, "authorization entry: {error}"),
            Self::Version => formatter.write_str("authorization proposal version is unsupported"),
            Self::DeviceId => formatter.write_str("authorization entry device id is invalid"),
            Self::Label => formatter.write_str("authorization entry device label is invalid"),
            Self::WrongAuthor => formatter.write_str("authorization proposal author mismatch"),
            Self::Signature => {
                formatter.write_str("authorization proposal signature does not verify")
            }
            Self::Signer => {
                formatter.write_str("authorization entry kind is signed by another key kind")
            }
            Self::PersonKey => formatter.write_str("authorization entry person key is invalid"),
            Self::EndDate => formatter.write_str("authorization entry end date is invalid"),
            Self::DeviceCertificate(error) => write!(formatter, "authorization entry: {error}"),
            Self::TlsProof(error) => write!(formatter, "authorization entry: {error}"),
        }
    }
}

impl std::error::Error for AuthorizationError {}

impl From<CodecError> for AuthorizationError {
    fn from(error: CodecError) -> Self {
        Self::Codec(error)
    }
}

impl From<CertificateError> for AuthorizationError {
    fn from(error: CertificateError) -> Self {
        match error {
            CertificateError::Codec(error) => Self::Codec(error),
            _ => Self::DeviceId,
        }
    }
}

/// The form factor an enrollment records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DeviceKind {
    /// A desktop installation.
    Desktop,
    /// A mobile installation.
    Mobile,
    /// A self-hosted always-on server that holds a full replica.
    Server,
}

impl DeviceKind {
    /// Wire value.
    pub const fn as_u8(self) -> u8 {
        match self {
            Self::Desktop => 0,
            Self::Mobile => 1,
            Self::Server => 2,
        }
    }

    /// Kind for a wire value.
    pub const fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Desktop),
            1 => Some(Self::Mobile),
            2 => Some(Self::Server),
            _ => None,
        }
    }

    /// Whether a device of this kind may hold an admin key and anchor the space.
    pub const fn may_be_admin(self) -> bool {
        matches!(self, Self::Desktop | Self::Server)
    }
}

/// A device's role in a space.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DeviceRole {
    /// Writes data; cannot propose authorization changes.
    Member,
    /// Writes data and proposes authorization changes with the admin key it holds.
    Admin(AdminPublicKey),
}

impl DeviceRole {
    fn encode_into(&self, writer: &mut Writer) {
        match self {
            Self::Member => writer.u8(ROLE_MEMBER),
            Self::Admin(key) => {
                writer.u8(ROLE_ADMIN);
                writer.raw(key.as_bytes());
            }
        }
    }

    fn decode_from(reader: &mut Reader<'_>) -> Result<Self, CodecError> {
        match reader.u8()? {
            ROLE_MEMBER => Ok(Self::Member),
            ROLE_ADMIN => Ok(Self::Admin(AdminPublicKey::from_bytes(
                reader.array::<PUBLIC_KEY_BYTES>()?,
            ))),
            _ => Err(CodecError::Malformed("device role")),
        }
    }
}

/// Admits a device to the space.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Enroll {
    /// Device id.
    pub device_id: String,
    /// Device key that signs the device's writer certificates.
    pub device_key: DevicePublicKey,
    /// TLS certificate fingerprint the device presents.
    pub tls_fingerprint: [u8; TLS_FINGERPRINT_BYTES],
    /// Label shown to other devices.
    pub label: String,
    /// Form factor.
    pub device_kind: DeviceKind,
    /// Role in the space.
    pub role: DeviceRole,
}

/// Removes a device from the space.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remove {
    /// Device id of the removed device.
    pub device_id: String,
}

/// Changes a device role or replaces the recovery admin key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetRole {
    /// Gives an enrolled device a new role.
    Device {
        /// Device id.
        device_id: String,
        /// New role.
        role: DeviceRole,
    },
    /// Replaces the recovery admin key, for example after a new recovery kit.
    Recovery {
        /// The replacement recovery admin key.
        recovery_admin_key: AdminPublicKey,
    },
}

/// What happens to a row a removed device changed after its cutoff.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LateResolution {
    /// The late change is applied.
    Restore,
    /// The late change is dropped.
    Discard,
}

impl LateResolution {
    /// Wire value.
    pub const fn as_u8(self) -> u8 {
        match self {
            Self::Restore => 0,
            Self::Discard => 1,
        }
    }

    /// Resolution for a wire value.
    pub const fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Restore),
            1 => Some(Self::Discard),
            _ => None,
        }
    }
}

/// The decision for one row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LateRow {
    /// Replicated table.
    pub table: TableId,
    /// Row primary key.
    pub row: RowKey,
    /// Decision.
    pub resolution: LateResolution,
}

/// Decides the late changes of a removal, per row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolveLate {
    /// Revision of the removal whose late changes are decided.
    pub removal_revision: u64,
    /// Decisions, ascending by table and row, one per row.
    pub rows: Vec<LateRow>,
}

/// Moves the anchor role to another admin desktop and starts a new epoch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Handover {
    /// Device id of the new anchor.
    pub new_anchor_device_id: String,
    /// The new epoch: the previous epoch plus one.
    pub epoch: u32,
    /// Last revision of the previous epoch the new anchor continues from.
    pub continues_from_revision: u64,
    /// Entry hash of that revision.
    pub continues_from_hash: Digest32,
}

/// Withdraws the author's other handovers out of one epoch instance, and the anchor's objections
/// to the named handover, in favor of the named handover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Yield {
    /// Entry hash of the handover the author gives way to.
    pub handover_hash: Digest32,
}

/// Publishes the device encryption key of an enrolled device, signed by that device's key. A
/// later device key entry for the same device replaces the earlier one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceKey {
    /// Device id of the device the key belongs to.
    pub device_id: String,
    /// The device's static X25519 encryption key for this vault.
    pub encryption_key: EncryptionPublicKey,
    /// The admin key this desktop would take the space with, or `None`. Only a desktop whose
    /// person may take the space's anchor without an offer uses it, see the take rules of a
    /// Chat channel space.
    pub admin_key: Option<AdminPublicKey>,
}

/// Opens a key epoch, signed by the anchor device: the new epoch's key sealed to every live
/// device key and the recovery key, and the previous epoch's key sealed under the new one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyEpoch {
    /// The new key epoch, from 1.
    pub key_epoch: u32,
    /// The previous epoch's key sealed under the new key, present exactly when the key epoch is
    /// above 1.
    pub wrapped_previous: Option<ChainLink>,
    /// One envelope per recipient, strictly ascending by recipient key id.
    pub envelopes: Vec<KeyEnvelope>,
    /// Public half of the relay access key derived from the new epoch's key.
    pub relay_access_key: RelayAccessPublicKey,
}

impl KeyEpoch {
    /// The envelope addressed to `recipient`, if any.
    pub fn envelope_for(&self, recipient: &EncryptionPublicKey) -> Option<&KeyEnvelope> {
        let id = recipient.key_id();
        self.envelopes
            .binary_search_by(|envelope| envelope.recipient.cmp(&id))
            .ok()
            .map(|index| &self.envelopes[index])
    }
}

/// Sets the recovery encryption key, the recipient of every epoch key that a recovery kit opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryKey {
    /// Recovery X25519 public key.
    pub encryption_key: EncryptionPublicKey,
}

/// What a configured server does for the space.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ServerMode {
    /// Stores and forwards sealed records.
    Relay,
    /// Runs as the space's anchor.
    Anchor,
}

impl ServerMode {
    /// Wire value.
    pub const fn as_u8(self) -> u8 {
        match self {
            Self::Relay => SERVER_RELAY,
            Self::Anchor => SERVER_ANCHOR,
        }
    }

    /// Mode for a wire value.
    pub const fn from_u8(value: u8) -> Option<Self> {
        match value {
            SERVER_RELAY => Some(Self::Relay),
            SERVER_ANCHOR => Some(Self::Anchor),
            _ => None,
        }
    }
}

/// A self-hosted server the space uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Server {
    /// What the server does.
    pub mode: ServerMode,
    /// Addresses as `host:port`, from 1 to [`MAX_SERVER_ENDPOINTS`].
    pub endpoints: Vec<String>,
    /// SHA-256 of the server's DER certificate.
    pub certificate_fingerprint: [u8; TLS_FINGERPRINT_BYTES],
    /// The relay an anchor runs beside itself for spaces shared with other people. A relay has
    /// none.
    pub companion: Option<Companion>,
}

impl Server {
    /// Whether `other` is the same server at the same addresses, whichever companion each names.
    pub fn same_server(&self, other: &Self) -> bool {
        self.mode == other.mode
            && self.endpoints == other.endpoints
            && self.certificate_fingerprint == other.certificate_fingerprint
    }
}

/// The relay that an anchor runs beside itself, with its own addresses and certificate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Companion {
    /// Addresses as `host:port` where other people reach it, from 1 to
    /// [`MAX_SERVER_ENDPOINTS`].
    pub endpoints: Vec<String>,
    /// SHA-256 of the companion's DER certificate.
    pub certificate_fingerprint: [u8; TLS_FINGERPRINT_BYTES],
    /// The port it listens on, never 0. The vault's own devices also reach it at the hosts of
    /// the anchor on this port.
    pub port: u16,
}

/// Sets or removes the space's server configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerConfig {
    /// The configuration, or `None` to remove it.
    pub server: Option<Server>,
}

/// Whether `endpoint` is `host:port` with a nonempty host of printable ASCII without spaces or
/// slashes (an IPv6 host in brackets) and a decimal port from 1 to 65535 without leading zeros.
pub fn validate_server_endpoint(endpoint: &str) -> bool {
    if endpoint.is_empty() || endpoint.len() > MAX_SERVER_ENDPOINT_BYTES {
        return false;
    }
    let Some((host, port)) = endpoint.rsplit_once(':') else {
        return false;
    };
    let port_valid = !port.is_empty()
        && !port.starts_with('0')
        && port.bytes().all(|byte| byte.is_ascii_digit())
        && port.parse::<u16>().is_ok();
    let host = match host.strip_prefix('[') {
        Some(inner) => match inner.strip_suffix(']') {
            Some(address) => {
                if address.parse::<std::net::Ipv6Addr>().is_err() {
                    return false;
                }
                address
            }
            None => return false,
        },
        None => {
            if host.contains(':') {
                return false;
            }
            host
        }
    };
    let host_valid = !host.is_empty()
        && host
            .bytes()
            .all(|byte| byte.is_ascii_graphic() && !matches!(byte, b'/' | b'[' | b']' | b'@'));
    port_valid && host_valid
}

/// Declares a child space of the log's space and binds its scope root at the entry's revision.
/// It serves both a new, empty root and a root that already holds content: rows under the root
/// move into the child space once the log's space has applied its operations through the
/// cutoffs the anchor sequenced with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChildSpace {
    /// Hash of the child space's charter.
    pub charter_digest: Digest32,
    /// The child space, which the charter's fields derive.
    pub space: SpaceId,
    /// The row the child space hangs from, which lives in the log's space.
    pub root: ScopeRoot,
    /// Whether the child's members follow the log's space.
    pub membership: SpaceMembership,
}

/// Binds a scope root of the log's space to a space the log did not declare as its child, at the
/// entry's revision, with the same cutoffs and re-homing as a child space.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopeBind {
    /// The space the root moves into.
    pub space: SpaceId,
    /// The row that becomes the space's root.
    pub root: ScopeRoot,
}

/// Points a member child space of the log's space at the device that anchors it now, after the
/// child's own log handed its anchor over. The new anchor's device key signs it, and the log's
/// anchor sequences it only out of a [`ChildAnchorClaim`] that proves the handover. It names
/// a device and an epoch of the child and nothing else of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChildAnchor {
    /// The member child space.
    pub space: SpaceId,
    /// Device id of the child's anchor, the device that signs the entry.
    pub device_id: String,
    /// The child's epoch that the handover to the device opened.
    pub epoch: u32,
    /// Entry hash of that handover in the child's log.
    pub handover_hash: Digest32,
}

/// A [`ChildAnchor`] proposal with its proof: the child's charter and its log from revision 1
/// through the handover the pointer names. A claim travels to the log's anchor like any
/// proposal, and the anchor verifies the proof and sequences the pointer alone, so the proof,
/// which names the child's people, never enters the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChildAnchorClaim {
    /// The signed child anchor proposal.
    pub anchor: Box<SignedProposal>,
    /// The child's charter.
    pub charter: SignedCharter,
    /// The child's records in revision order, the last one the handover.
    pub records: Vec<AuthorizationRecord>,
}

/// Admits a person to the space with a set of capabilities.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonAdmit {
    /// The admitted person.
    pub person_key: PersonPublicKey,
    /// What the person may do.
    pub capabilities: Capabilities,
    /// When the access ends, in Unix milliseconds; `None` keeps it until changed.
    pub expires_at_ms: Option<i64>,
}

/// Changes the capabilities or end date of an admitted person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonAccess {
    /// The person whose access changes.
    pub person_key: PersonPublicKey,
    /// What the person may do from this revision on.
    pub capabilities: Capabilities,
    /// When the access ends, in Unix milliseconds; `None` keeps it until changed.
    pub expires_at_ms: Option<i64>,
}

/// Removes a person and every device of theirs from the space.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonRemove {
    /// The removed person.
    pub person_key: PersonPublicKey,
}

/// Enrolls a device of an admitted person by the certificate that person's key signed, with
/// proof that the device holds the TLS identity the certificate names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonDevice {
    /// The device certificate.
    pub certificate: SignedDeviceCertificate,
    /// The DER TLS certificate whose SHA-256 is the certified TLS fingerprint.
    pub tls_certificate: Vec<u8>,
    /// Signature by the TLS certificate's key over the TLS proof domain and the signed device
    /// certificate.
    pub tls_signature: Vec<u8>,
}

impl PersonDevice {
    /// Builds the entry for `certificate`, signing its TLS proof with the device's PKCS #8 TLS
    /// private key.
    pub fn prove(
        certificate: SignedDeviceCertificate,
        tls_certificate: Vec<u8>,
        tls_private_key_pkcs8: &[u8],
    ) -> Result<Self, AuthorizationError> {
        let tls_signature = sign_tls_proof(&certificate, &tls_certificate, tls_private_key_pkcs8)
            .map_err(AuthorizationError::TlsProof)?;
        Ok(Self {
            certificate,
            tls_certificate,
            tls_signature,
        })
    }

    /// Verifies the device certificate and its TLS proof.
    pub fn verify(&self) -> Result<(), AuthorizationError> {
        SignedDeviceCertificate::decode(&self.certificate.encode())
            .map_err(AuthorizationError::DeviceCertificate)?;
        verify_tls_proof(
            &self.certificate,
            &self.tls_certificate,
            &self.tls_signature,
        )
        .map_err(AuthorizationError::TlsProof)
    }
}

/// Removes one device of a person from the space.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonDeviceRemove {
    /// The person the device belongs to.
    pub person_key: PersonPublicKey,
    /// Device id of the removed device.
    pub device_id: String,
}

/// Makes the space a child of another space.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpaceParent {
    /// The new parent space.
    pub parent: SpaceId,
    /// Whether the space's people follow the parent's.
    pub membership: SpaceMembership,
}

fn validate_server_endpoints(endpoints: &[String]) -> Result<(), CodecError> {
    if endpoints.is_empty() || endpoints.len() > MAX_SERVER_ENDPOINTS {
        return Err(CodecError::Bounds("server endpoints"));
    }
    if !endpoints
        .iter()
        .all(|endpoint| validate_server_endpoint(endpoint))
    {
        return Err(CodecError::Malformed("server endpoint"));
    }
    Ok(())
}

fn write_server_endpoints(writer: &mut Writer, endpoints: &[String]) {
    writer.u8(endpoints.len() as u8);
    for endpoint in endpoints {
        writer.bytes_u8(endpoint.as_bytes());
    }
}

fn read_server_endpoints(reader: &mut Reader<'_>) -> Result<Vec<String>, CodecError> {
    let count = usize::from(reader.u8()?);
    if count > MAX_SERVER_ENDPOINTS {
        return Err(CodecError::Bounds("server endpoints"));
    }
    let mut endpoints = Vec::with_capacity(count);
    for _ in 0..count {
        let endpoint = reader.bytes_u8(MAX_SERVER_ENDPOINT_BYTES, "server endpoint")?;
        endpoints.push(
            std::str::from_utf8(endpoint)
                .map_err(|_| CodecError::Malformed("server endpoint"))?
                .to_string(),
        );
    }
    Ok(endpoints)
}

fn write_end(writer: &mut Writer, expires_at_ms: Option<i64>) {
    match expires_at_ms {
        Some(expires_at_ms) => {
            writer.u8(END_PRESENT);
            writer.i64(expires_at_ms);
        }
        None => writer.u8(END_ABSENT),
    }
}

fn read_end(reader: &mut Reader<'_>) -> Result<Option<i64>, CodecError> {
    match reader.u8()? {
        END_ABSENT => Ok(None),
        END_PRESENT => Ok(Some(reader.i64()?)),
        _ => Err(CodecError::Malformed("end date")),
    }
}

fn read_person_key(reader: &mut Reader<'_>) -> Result<PersonPublicKey, CodecError> {
    Ok(PersonPublicKey::from_bytes(
        reader.array::<PUBLIC_KEY_BYTES>()?,
    ))
}

/// Refuses a person key that can never verify a signature.
fn validate_person_key(person_key: &PersonPublicKey) -> Result<(), AuthorizationError> {
    if is_small_order_public_key(person_key.as_bytes()) {
        return Err(AuthorizationError::PersonKey);
    }
    Ok(())
}

/// Refuses an end date at or before the Unix epoch.
fn validate_end(expires_at_ms: Option<i64>) -> Result<(), AuthorizationError> {
    if expires_at_ms.is_some_and(|expires_at_ms| expires_at_ms <= 0) {
        return Err(AuthorizationError::EndDate);
    }
    Ok(())
}

fn read_encryption_key(reader: &mut Reader<'_>) -> Result<EncryptionPublicKey, CodecError> {
    EncryptionPublicKey::from_bytes(reader.array::<ENCRYPTION_PUBLIC_KEY_BYTES>()?)
        .map_err(|_| CodecError::Malformed("encryption key"))
}

/// One authorization change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    /// Admits a device.
    Enroll(Enroll),
    /// Removes a device.
    Remove(Remove),
    /// Changes a role.
    SetRole(SetRole),
    /// Decides late changes of a removal.
    ResolveLate(ResolveLate),
    /// Moves the anchor role.
    Handover(Handover),
    /// Gives way to a handover that contests the author's own handover or objection.
    Yield(Yield),
    /// Publishes a device encryption key.
    DeviceKey(DeviceKey),
    /// Opens a key epoch.
    KeyEpoch(KeyEpoch),
    /// Sets the recovery encryption key.
    RecoveryKey(RecoveryKey),
    /// Sets or removes the server configuration.
    ServerConfig(ServerConfig),
    /// Declares a child space and binds its root.
    ChildSpace(ChildSpace),
    /// Declares a restricted child space that the proposing member's device founds and
    /// anchors, and binds its root. A device of a live member signs it, never an admin key.
    MemberChild(ChildSpace),
    /// Binds a root to another space.
    ScopeBind(ScopeBind),
    /// Admits a person.
    PersonAdmit(PersonAdmit),
    /// Changes a person's access.
    PersonAccess(PersonAccess),
    /// Removes a person.
    PersonRemove(PersonRemove),
    /// Enrolls a device of a person by certificate.
    PersonDevice(PersonDevice),
    /// Removes one device of a person.
    PersonDeviceRemove(PersonDeviceRemove),
    /// Makes the space a child of another space.
    SpaceParent(SpaceParent),
    /// Closes the space to sync.
    SpaceClose,
    /// Points a member child space at its current anchor.
    ChildAnchor(ChildAnchor),
    /// Carries a child anchor proposal with its proof; never sequenced.
    ChildAnchorClaim(ChildAnchorClaim),
    /// Says from now on whether a child space's people follow the parent's, in the child's own
    /// log.
    SpaceMembership(SpaceMembership),
    /// An entry kind this build does not know, kept byte for byte.
    Unknown {
        /// Wire kind.
        kind: u8,
        /// Entry encoding.
        bytes: Vec<u8>,
    },
}

impl Entry {
    /// Wire kind.
    pub fn kind(&self) -> u8 {
        match self {
            Self::Enroll(_) => ENTRY_ENROLL,
            Self::Remove(_) => ENTRY_REMOVE,
            Self::SetRole(_) => ENTRY_SET_ROLE,
            Self::ResolveLate(_) => ENTRY_RESOLVE_LATE,
            Self::Handover(_) => ENTRY_HANDOVER,
            Self::Yield(_) => ENTRY_YIELD,
            Self::DeviceKey(_) => ENTRY_DEVICE_KEY,
            Self::KeyEpoch(_) => ENTRY_KEY_EPOCH,
            Self::RecoveryKey(_) => ENTRY_RECOVERY_KEY,
            Self::ServerConfig(_) => ENTRY_SERVER_CONFIG,
            Self::ChildSpace(_) => ENTRY_CHILD_SPACE,
            Self::MemberChild(_) => ENTRY_MEMBER_CHILD,
            Self::ScopeBind(_) => ENTRY_SCOPE_BIND,
            Self::PersonAdmit(_) => ENTRY_PERSON_ADMIT,
            Self::PersonAccess(_) => ENTRY_PERSON_ACCESS,
            Self::PersonRemove(_) => ENTRY_PERSON_REMOVE,
            Self::PersonDevice(_) => ENTRY_PERSON_DEVICE,
            Self::PersonDeviceRemove(_) => ENTRY_PERSON_DEVICE_REMOVE,
            Self::SpaceParent(_) => ENTRY_SPACE_PARENT,
            Self::SpaceClose => ENTRY_SPACE_CLOSE,
            Self::ChildAnchor(_) => ENTRY_CHILD_ANCHOR,
            Self::ChildAnchorClaim(_) => ENTRY_CHILD_ANCHOR_CLAIM,
            Self::SpaceMembership(_) => ENTRY_SPACE_MEMBERSHIP,
            Self::Unknown { kind, .. } => *kind,
        }
    }

    /// The space and scope root a child space or scope bind entry binds; `None` for every other
    /// entry.
    pub fn binding(&self) -> Option<(SpaceId, &ScopeRoot)> {
        match self {
            Self::ChildSpace(child) | Self::MemberChild(child) => Some((child.space, &child.root)),
            Self::ScopeBind(bind) => Some((bind.space, &bind.root)),
            _ => None,
        }
    }

    /// The person a person entry names: the admitted, changed, or removed person, the person a
    /// device certificate names, or the person whose device is removed; `None` for every other
    /// entry.
    pub fn person(&self) -> Option<&PersonPublicKey> {
        match self {
            Self::PersonAdmit(admit) => Some(&admit.person_key),
            Self::PersonAccess(access) => Some(&access.person_key),
            Self::PersonRemove(remove) => Some(&remove.person_key),
            Self::PersonDevice(device) => Some(&device.certificate.certificate.person_key),
            Self::PersonDeviceRemove(remove) => Some(&remove.person_key),
            _ => None,
        }
    }

    /// Whether a device key, rather than an admin key, signs this entry: a device key, a key
    /// epoch, a member child space, a child anchor and its claim, and every person and space
    /// entry, which the proposing device signs. An unknown kind is admin-signed.
    pub fn device_signed(&self) -> bool {
        matches!(
            self,
            Self::DeviceKey(_)
                | Self::KeyEpoch(_)
                | Self::PersonAdmit(_)
                | Self::PersonAccess(_)
                | Self::PersonRemove(_)
                | Self::PersonDevice(_)
                | Self::PersonDeviceRemove(_)
                | Self::SpaceParent(_)
                | Self::SpaceClose
                | Self::MemberChild(_)
                | Self::ChildAnchor(_)
                | Self::ChildAnchorClaim(_)
                | Self::SpaceMembership(_)
        )
    }

    /// The child anchor proposal a claim carries; `None` for every other entry.
    pub fn claimed(&self) -> Option<&SignedProposal> {
        match self {
            Self::ChildAnchorClaim(claim) => Some(&claim.anchor),
            _ => None,
        }
    }

    fn validate(&self) -> Result<(), AuthorizationError> {
        match self {
            Self::Enroll(enroll) => {
                validate_device_id(&enroll.device_id)?;
                validate_display_text(&enroll.label, MAX_DEVICE_LABEL_BYTES)
                    .map_err(|_| AuthorizationError::Label)?;
            }
            Self::Remove(remove) => validate_device_id(&remove.device_id)?,
            Self::SetRole(SetRole::Device { device_id, .. }) => validate_device_id(device_id)?,
            Self::SetRole(SetRole::Recovery { .. }) => {}
            Self::ResolveLate(resolve) => {
                if resolve.removal_revision == 0
                    || resolve.rows.is_empty()
                    || resolve.rows.len() > MAX_LATE_RESOLUTIONS
                {
                    return Err(CodecError::Bounds("late resolutions").into());
                }
                let ascending = resolve.rows.windows(2).all(|pair| {
                    (pair[0].table, pair[0].row.as_str()) < (pair[1].table, pair[1].row.as_str())
                });
                if !ascending {
                    return Err(CodecError::Malformed("late resolution order").into());
                }
            }
            Self::Handover(handover) => {
                validate_device_id(&handover.new_anchor_device_id)?;
                if handover.epoch == 0 || handover.continues_from_revision == 0 {
                    return Err(CodecError::Malformed("handover").into());
                }
            }
            Self::Yield(_)
            | Self::RecoveryKey(_)
            | Self::ChildSpace(_)
            | Self::MemberChild(_)
            | Self::ScopeBind(_) => {}
            Self::DeviceKey(device_key) => validate_device_id(&device_key.device_id)?,
            Self::KeyEpoch(key_epoch) => {
                if key_epoch.key_epoch == 0
                    || key_epoch.wrapped_previous.is_some() != (key_epoch.key_epoch > 1)
                {
                    return Err(CodecError::Malformed("key epoch").into());
                }
                if key_epoch.envelopes.is_empty() || key_epoch.envelopes.len() > MAX_KEY_RECIPIENTS
                {
                    return Err(CodecError::Bounds("key envelopes").into());
                }
                let ascending = key_epoch
                    .envelopes
                    .windows(2)
                    .all(|pair| pair[0].recipient < pair[1].recipient);
                if !ascending {
                    return Err(CodecError::Malformed("key envelope order").into());
                }
            }
            Self::ServerConfig(config) => {
                if let Some(server) = &config.server {
                    validate_server_endpoints(&server.endpoints)?;
                    if let Some(companion) = &server.companion {
                        if server.mode != ServerMode::Anchor {
                            return Err(CodecError::Malformed("server companion").into());
                        }
                        validate_server_endpoints(&companion.endpoints)?;
                        if companion.port == 0 {
                            return Err(CodecError::Malformed("server companion").into());
                        }
                    }
                }
            }
            Self::PersonAdmit(PersonAdmit {
                person_key,
                expires_at_ms,
                ..
            })
            | Self::PersonAccess(PersonAccess {
                person_key,
                expires_at_ms,
                ..
            }) => {
                validate_person_key(person_key)?;
                validate_end(*expires_at_ms)?;
            }
            Self::PersonRemove(remove) => validate_person_key(&remove.person_key)?,
            Self::PersonDevice(device) => {
                validate_person_key(&device.certificate.certificate.person_key)?;
                device.verify()?;
            }
            Self::PersonDeviceRemove(remove) => {
                validate_person_key(&remove.person_key)?;
                validate_device_id(&remove.device_id)?;
            }
            Self::SpaceParent(_) | Self::SpaceClose | Self::SpaceMembership(_) => {}
            Self::ChildAnchor(anchor) => {
                validate_device_id(&anchor.device_id)?;
                if anchor.epoch == 0 {
                    return Err(CodecError::Malformed("child anchor epoch").into());
                }
            }
            Self::ChildAnchorClaim(claim) => {
                if !matches!(claim.anchor.proposal.entry, Self::ChildAnchor(_)) {
                    return Err(CodecError::Malformed("child anchor claim").into());
                }
                if claim.records.is_empty() || claim.records.len() > MAX_CLAIM_RECORDS {
                    return Err(CodecError::Bounds("child anchor claim records").into());
                }
            }
            Self::Unknown { kind, .. } => {
                if *kind <= ENTRY_LAST_KNOWN {
                    return Err(CodecError::Malformed("entry kind").into());
                }
            }
        }
        Ok(())
    }

    fn encode(&self) -> Vec<u8> {
        let mut writer = Writer::default();
        match self {
            Self::Enroll(enroll) => {
                writer.bytes_u8(enroll.device_id.as_bytes());
                writer.raw(enroll.device_key.as_bytes());
                writer.raw(&enroll.tls_fingerprint);
                writer.bytes_u8(enroll.label.as_bytes());
                writer.u8(enroll.device_kind.as_u8());
                enroll.role.encode_into(&mut writer);
            }
            Self::Remove(remove) => writer.bytes_u8(remove.device_id.as_bytes()),
            Self::SetRole(SetRole::Device { device_id, role }) => {
                writer.u8(SET_ROLE_DEVICE);
                writer.bytes_u8(device_id.as_bytes());
                role.encode_into(&mut writer);
            }
            Self::SetRole(SetRole::Recovery { recovery_admin_key }) => {
                writer.u8(SET_ROLE_RECOVERY);
                writer.raw(recovery_admin_key.as_bytes());
            }
            Self::ResolveLate(resolve) => {
                writer.u64(resolve.removal_revision);
                writer.u16(resolve.rows.len() as u16);
                for row in &resolve.rows {
                    writer.u16(row.table.0);
                    writer.bytes_u8(row.row.as_str().as_bytes());
                    writer.u8(row.resolution.as_u8());
                }
            }
            Self::Handover(handover) => {
                writer.bytes_u8(handover.new_anchor_device_id.as_bytes());
                writer.u32(handover.epoch);
                writer.u64(handover.continues_from_revision);
                writer.raw(&handover.continues_from_hash);
            }
            Self::Yield(give_way) => writer.raw(&give_way.handover_hash),
            Self::DeviceKey(device_key) => {
                writer.bytes_u8(device_key.device_id.as_bytes());
                writer.raw(device_key.encryption_key.as_bytes());
                match &device_key.admin_key {
                    Some(key) => {
                        writer.u8(ADMIN_KEY_PRESENT);
                        writer.raw(key.as_bytes());
                    }
                    None => writer.u8(ADMIN_KEY_ABSENT),
                }
            }
            Self::KeyEpoch(key_epoch) => {
                writer.u32(key_epoch.key_epoch);
                match &key_epoch.wrapped_previous {
                    Some(link) => {
                        writer.u8(LINK_PRESENT);
                        writer.raw(&link.to_bytes());
                    }
                    None => writer.u8(LINK_ABSENT),
                }
                writer.u16(key_epoch.envelopes.len() as u16);
                for envelope in &key_epoch.envelopes {
                    writer.raw(&envelope.to_bytes());
                }
                writer.raw(key_epoch.relay_access_key.as_bytes());
            }
            Self::RecoveryKey(recovery) => writer.raw(recovery.encryption_key.as_bytes()),
            Self::ServerConfig(config) => {
                if let Some(server) = &config.server {
                    writer.u8(server.mode.as_u8());
                    write_server_endpoints(&mut writer, &server.endpoints);
                    writer.raw(&server.certificate_fingerprint);
                    match &server.companion {
                        Some(companion) => {
                            writer.u8(COMPANION_PRESENT);
                            write_server_endpoints(&mut writer, &companion.endpoints);
                            writer.raw(&companion.certificate_fingerprint);
                            writer.u16(companion.port);
                        }
                        None => writer.u8(COMPANION_ABSENT),
                    }
                }
            }
            Self::ChildSpace(child) | Self::MemberChild(child) => {
                writer.raw(&child.charter_digest);
                writer.raw(child.space.as_bytes());
                child.root.encode_into(&mut writer);
                writer.u8(child.membership.as_u8());
            }
            Self::ScopeBind(bind) => {
                writer.raw(bind.space.as_bytes());
                bind.root.encode_into(&mut writer);
            }
            Self::PersonAdmit(PersonAdmit {
                person_key,
                capabilities,
                expires_at_ms,
            })
            | Self::PersonAccess(PersonAccess {
                person_key,
                capabilities,
                expires_at_ms,
            }) => {
                writer.raw(person_key.as_bytes());
                writer.u32(capabilities.bits());
                write_end(&mut writer, *expires_at_ms);
            }
            Self::PersonRemove(remove) => writer.raw(remove.person_key.as_bytes()),
            Self::PersonDevice(device) => {
                device.certificate.encode_into(&mut writer);
                writer.bytes_u32(&device.tls_certificate);
                writer.bytes_u8(&device.tls_signature);
            }
            Self::PersonDeviceRemove(remove) => {
                writer.raw(remove.person_key.as_bytes());
                writer.bytes_u8(remove.device_id.as_bytes());
            }
            Self::SpaceParent(parent) => {
                writer.raw(parent.parent.as_bytes());
                writer.u8(parent.membership.as_u8());
            }
            Self::SpaceClose => {}
            Self::SpaceMembership(membership) => writer.u8(membership.as_u8()),
            Self::ChildAnchor(anchor) => {
                writer.raw(anchor.space.as_bytes());
                writer.bytes_u8(anchor.device_id.as_bytes());
                writer.u32(anchor.epoch);
                writer.raw(&anchor.handover_hash);
            }
            Self::ChildAnchorClaim(claim) => {
                writer.bytes_u32(&claim.anchor.encode());
                writer.bytes_u32(&claim.charter.encode());
                writer.u16(claim.records.len() as u16);
                for record in &claim.records {
                    writer.bytes_u32(&record.encode());
                }
            }
            Self::Unknown { bytes, .. } => writer.raw(bytes),
        }
        writer.into_bytes()
    }

    /// Decodes an entry of `kind`. A child anchor claim decodes only with `claims`, and what it
    /// carries never holds another, so decoding nests one level at most.
    fn decode(kind: u8, bytes: &[u8], claims: bool) -> Result<Self, AuthorizationError> {
        let mut reader = Reader::new(bytes);
        let entry = match kind {
            ENTRY_ENROLL => {
                let device_id = read_device_id(&mut reader)?;
                let device_key = DevicePublicKey::from_bytes(reader.array::<PUBLIC_KEY_BYTES>()?);
                let tls_fingerprint = reader.array()?;
                let label = reader.bytes_u8(MAX_DEVICE_LABEL_BYTES, "device label")?;
                let label = std::str::from_utf8(label)
                    .map_err(|_| AuthorizationError::Label)?
                    .to_string();
                let device_kind = DeviceKind::from_u8(reader.u8()?)
                    .ok_or(CodecError::Malformed("device kind"))?;
                let role = DeviceRole::decode_from(&mut reader)?;
                Self::Enroll(Enroll {
                    device_id,
                    device_key,
                    tls_fingerprint,
                    label,
                    device_kind,
                    role,
                })
            }
            ENTRY_REMOVE => Self::Remove(Remove {
                device_id: read_device_id(&mut reader)?,
            }),
            ENTRY_SET_ROLE => match reader.u8()? {
                SET_ROLE_DEVICE => {
                    let device_id = read_device_id(&mut reader)?;
                    let role = DeviceRole::decode_from(&mut reader)?;
                    Self::SetRole(SetRole::Device { device_id, role })
                }
                SET_ROLE_RECOVERY => Self::SetRole(SetRole::Recovery {
                    recovery_admin_key: AdminPublicKey::from_bytes(
                        reader.array::<PUBLIC_KEY_BYTES>()?,
                    ),
                }),
                _ => return Err(CodecError::Malformed("set role target").into()),
            },
            ENTRY_RESOLVE_LATE => {
                let removal_revision = reader.u64()?;
                let count = usize::from(reader.u16()?);
                if count > MAX_LATE_RESOLUTIONS {
                    return Err(CodecError::Bounds("late resolutions").into());
                }
                let mut rows = Vec::with_capacity(count);
                for _ in 0..count {
                    let table = TableId(reader.u16()?);
                    let key = reader.bytes_u8(MAX_ROW_KEY_BYTES, "row key")?;
                    let key =
                        std::str::from_utf8(key).map_err(|_| CodecError::Malformed("row key"))?;
                    let row = RowKey::new(key).map_err(|_| CodecError::Malformed("row key"))?;
                    let resolution = LateResolution::from_u8(reader.u8()?)
                        .ok_or(CodecError::Malformed("late resolution"))?;
                    rows.push(LateRow {
                        table,
                        row,
                        resolution,
                    });
                }
                Self::ResolveLate(ResolveLate {
                    removal_revision,
                    rows,
                })
            }
            ENTRY_HANDOVER => Self::Handover(Handover {
                new_anchor_device_id: read_device_id(&mut reader)?,
                epoch: reader.u32()?,
                continues_from_revision: reader.u64()?,
                continues_from_hash: reader.array::<DIGEST_BYTES>()?,
            }),
            ENTRY_YIELD => Self::Yield(Yield {
                handover_hash: reader.array::<DIGEST_BYTES>()?,
            }),
            ENTRY_DEVICE_KEY => Self::DeviceKey(DeviceKey {
                device_id: read_device_id(&mut reader)?,
                encryption_key: read_encryption_key(&mut reader)?,
                admin_key: match reader.u8()? {
                    ADMIN_KEY_ABSENT => None,
                    ADMIN_KEY_PRESENT => Some(AdminPublicKey::from_bytes(
                        reader.array::<PUBLIC_KEY_BYTES>()?,
                    )),
                    _ => return Err(CodecError::Malformed("device key admin key").into()),
                },
            }),
            ENTRY_KEY_EPOCH => {
                let key_epoch = reader.u32()?;
                let wrapped_previous = match reader.u8()? {
                    LINK_ABSENT => None,
                    LINK_PRESENT => Some(
                        ChainLink::from_slice(reader.take(CHAIN_LINK_BYTES)?)
                            .ok_or(CodecError::Malformed("key chain link"))?,
                    ),
                    _ => return Err(CodecError::Malformed("key chain link").into()),
                };
                let count = usize::from(reader.u16()?);
                if count > MAX_KEY_RECIPIENTS {
                    return Err(CodecError::Bounds("key envelopes").into());
                }
                let mut envelopes = Vec::with_capacity(count);
                for _ in 0..count {
                    envelopes.push(
                        KeyEnvelope::from_slice(reader.take(KEY_ENVELOPE_BYTES)?)
                            .ok_or(CodecError::Malformed("key envelope"))?,
                    );
                }
                let relay_access_key =
                    RelayAccessPublicKey::from_slice(&reader.array::<PUBLIC_KEY_BYTES>()?)
                        .map_err(|_| CodecError::Malformed("relay access key"))?;
                Self::KeyEpoch(KeyEpoch {
                    key_epoch,
                    wrapped_previous,
                    envelopes,
                    relay_access_key,
                })
            }
            ENTRY_RECOVERY_KEY => Self::RecoveryKey(RecoveryKey {
                encryption_key: read_encryption_key(&mut reader)?,
            }),
            ENTRY_SERVER_CONFIG => {
                let server = if reader.remaining() == 0 {
                    None
                } else {
                    let mode = ServerMode::from_u8(reader.u8()?)
                        .ok_or(CodecError::Malformed("server mode"))?;
                    Some(Server {
                        mode,
                        endpoints: read_server_endpoints(&mut reader)?,
                        certificate_fingerprint: reader.array()?,
                        companion: match reader.u8()? {
                            COMPANION_ABSENT => None,
                            COMPANION_PRESENT => Some(Companion {
                                endpoints: read_server_endpoints(&mut reader)?,
                                certificate_fingerprint: reader.array()?,
                                port: reader.u16()?,
                            }),
                            _ => return Err(CodecError::Malformed("server companion").into()),
                        },
                    })
                };
                Self::ServerConfig(ServerConfig { server })
            }
            ENTRY_CHILD_SPACE => Self::ChildSpace(ChildSpace {
                charter_digest: reader.array::<DIGEST_BYTES>()?,
                space: SpaceId::from_bytes(reader.array()?),
                root: ScopeRoot::decode_from(&mut reader)?,
                membership: SpaceMembership::from_u8(reader.u8()?)
                    .ok_or(CodecError::Malformed("space membership"))?,
            }),
            ENTRY_MEMBER_CHILD => Self::MemberChild(ChildSpace {
                charter_digest: reader.array::<DIGEST_BYTES>()?,
                space: SpaceId::from_bytes(reader.array()?),
                root: ScopeRoot::decode_from(&mut reader)?,
                membership: SpaceMembership::from_u8(reader.u8()?)
                    .ok_or(CodecError::Malformed("space membership"))?,
            }),
            ENTRY_SCOPE_BIND => Self::ScopeBind(ScopeBind {
                space: SpaceId::from_bytes(reader.array()?),
                root: ScopeRoot::decode_from(&mut reader)?,
            }),
            ENTRY_PERSON_ADMIT => Self::PersonAdmit(PersonAdmit {
                person_key: read_person_key(&mut reader)?,
                capabilities: Capabilities::from_bits(reader.u32()?),
                expires_at_ms: read_end(&mut reader)?,
            }),
            ENTRY_PERSON_ACCESS => Self::PersonAccess(PersonAccess {
                person_key: read_person_key(&mut reader)?,
                capabilities: Capabilities::from_bits(reader.u32()?),
                expires_at_ms: read_end(&mut reader)?,
            }),
            ENTRY_PERSON_REMOVE => Self::PersonRemove(PersonRemove {
                person_key: read_person_key(&mut reader)?,
            }),
            ENTRY_PERSON_DEVICE => Self::PersonDevice(PersonDevice {
                certificate: SignedDeviceCertificate::decode_from(&mut reader)
                    .map_err(AuthorizationError::DeviceCertificate)?,
                tls_certificate: reader
                    .bytes_u32(MAX_TLS_CERTIFICATE_BYTES, "TLS certificate")?
                    .to_vec(),
                tls_signature: reader
                    .bytes_u8(MAX_TLS_PROOF_SIGNATURE_BYTES, "TLS proof signature")?
                    .to_vec(),
            }),
            ENTRY_PERSON_DEVICE_REMOVE => Self::PersonDeviceRemove(PersonDeviceRemove {
                person_key: read_person_key(&mut reader)?,
                device_id: read_device_id(&mut reader)?,
            }),
            ENTRY_SPACE_PARENT => Self::SpaceParent(SpaceParent {
                parent: SpaceId::from_bytes(reader.array()?),
                membership: SpaceMembership::from_u8(reader.u8()?)
                    .ok_or(CodecError::Malformed("space membership"))?,
            }),
            ENTRY_SPACE_CLOSE => Self::SpaceClose,
            ENTRY_SPACE_MEMBERSHIP => Self::SpaceMembership(
                SpaceMembership::from_u8(reader.u8()?)
                    .ok_or(CodecError::Malformed("space membership"))?,
            ),
            ENTRY_CHILD_ANCHOR => Self::ChildAnchor(ChildAnchor {
                space: SpaceId::from_bytes(reader.array()?),
                device_id: read_device_id(&mut reader)?,
                epoch: reader.u32()?,
                handover_hash: reader.array::<DIGEST_BYTES>()?,
            }),
            ENTRY_CHILD_ANCHOR_CLAIM if claims => {
                let anchor = SignedProposal::decode_unclaimed(
                    reader.bytes_u32(MAX_OPERATION_BYTES, "child anchor proposal")?,
                )?;
                let charter =
                    SignedCharter::decode(reader.bytes_u32(MAX_OPERATION_BYTES, "child charter")?)
                        .map_err(|_| CodecError::Malformed("child charter"))?;
                let count = usize::from(reader.u16()?);
                if count > MAX_CLAIM_RECORDS {
                    return Err(CodecError::Bounds("child anchor claim records").into());
                }
                let mut records = Vec::with_capacity(count);
                for _ in 0..count {
                    records.push(AuthorizationRecord::decode(
                        reader.bytes_u32(MAX_OPERATION_BYTES, "child record")?,
                    )?);
                }
                Self::ChildAnchorClaim(ChildAnchorClaim {
                    anchor: Box::new(anchor),
                    charter,
                    records,
                })
            }
            ENTRY_CHILD_ANCHOR_CLAIM => {
                return Err(CodecError::Malformed("nested child anchor claim").into());
            }
            _ => {
                let bytes = reader.take(reader.remaining())?.to_vec();
                Self::Unknown { kind, bytes }
            }
        };
        reader.finish()?;
        entry.validate()?;
        Ok(entry)
    }
}

/// An authorization change an admin asks the anchor to order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposal {
    /// Space the change applies to.
    pub space: SpaceId,
    /// Hash of the charter the author's chain starts from. An anchor refuses a proposal made
    /// for another charter, so a proposal signed before Reset sync state cannot be replayed into
    /// the space founded after it.
    pub charter: Digest32,
    /// Key of the author: an admin key, or for an entry that [`Entry::device_signed`] the raw
    /// bytes of a device key, which [`Proposal::device_author`] reads.
    pub author: AdminPublicKey,
    /// Creation time in Unix milliseconds; distinguishes deliberate re-proposals.
    pub created_at_ms: i64,
    /// The change.
    pub entry: Entry,
}

impl Proposal {
    /// The device key that signs a device-signed entry; `None` for an admin-signed one.
    pub fn device_author(&self) -> Option<DevicePublicKey> {
        self.entry
            .device_signed()
            .then(|| DevicePublicKey::from_bytes(*self.author.as_bytes()))
    }

    /// The admin key that signs an admin-signed entry; `None` for a device-signed one.
    pub fn admin_author(&self) -> Option<AdminPublicKey> {
        (!self.entry.device_signed()).then_some(self.author)
    }

    fn verify(&self, unsigned: &[u8], signature: &[u8]) -> bool {
        match self.device_author() {
            Some(device) => device.verify(DEVICE_PROPOSAL_DOMAIN, unsigned, signature),
            None => self.author.verify(PROPOSAL_DOMAIN, unsigned, signature),
        }
    }
}

/// A proposal with its signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedProposal {
    /// Proposal contents.
    pub proposal: Proposal,
    /// Admin signature over the proposal domain and the unsigned encoding.
    pub signature: [u8; SIGNATURE_BYTES],
}

fn encode_unsigned_proposal(proposal: &Proposal, writer: &mut Writer) {
    writer.u8(PROPOSAL_VERSION);
    writer.raw(proposal.space.as_bytes());
    writer.raw(&proposal.charter);
    writer.raw(proposal.author.as_bytes());
    writer.i64(proposal.created_at_ms);
    writer.u8(proposal.entry.kind());
    writer.bytes_u32(&proposal.entry.encode());
}

/// Signs an admin-signed proposal with the author's admin key.
pub fn sign_proposal(
    proposal: &Proposal,
    admin: &AdminKeyPair,
) -> Result<SignedProposal, AuthorizationError> {
    proposal.entry.validate()?;
    if proposal.entry.device_signed() {
        return Err(AuthorizationError::Signer);
    }
    if admin.public_key() != proposal.author {
        return Err(AuthorizationError::WrongAuthor);
    }
    let mut writer = Writer::default();
    encode_unsigned_proposal(proposal, &mut writer);
    let signature = admin.sign(PROPOSAL_DOMAIN, writer.as_bytes());
    Ok(SignedProposal {
        proposal: proposal.clone(),
        signature,
    })
}

/// Signs a device-signed proposal, a device key or key epoch entry, with the author's device key.
pub fn sign_device_proposal(
    proposal: &Proposal,
    device: &DeviceKeyPair,
) -> Result<SignedProposal, AuthorizationError> {
    proposal.entry.validate()?;
    if !proposal.entry.device_signed() {
        return Err(AuthorizationError::Signer);
    }
    if Some(device.public_key()) != proposal.device_author() {
        return Err(AuthorizationError::WrongAuthor);
    }
    let mut writer = Writer::default();
    encode_unsigned_proposal(proposal, &mut writer);
    let signature = device.sign(DEVICE_PROPOSAL_DOMAIN, writer.as_bytes());
    Ok(SignedProposal {
        proposal: proposal.clone(),
        signature,
    })
}

impl SignedProposal {
    /// Appends the canonical encoding.
    pub fn encode_into(&self, writer: &mut Writer) {
        encode_unsigned_proposal(&self.proposal, writer);
        writer.raw(&self.signature);
    }

    /// Canonical encoding.
    pub fn encode(&self) -> Vec<u8> {
        let mut writer = Writer::default();
        self.encode_into(&mut writer);
        writer.into_bytes()
    }

    /// Reads one proposal and verifies its signature against the embedded author key, under the
    /// domain its entry kind is signed with.
    pub fn decode_from(reader: &mut Reader<'_>) -> Result<Self, AuthorizationError> {
        Self::read(reader, true)
    }

    /// Decodes a complete proposal that is no child anchor claim, as a claim and a record carry.
    fn decode_unclaimed(bytes: &[u8]) -> Result<Self, AuthorizationError> {
        let mut reader = Reader::new(bytes);
        let proposal = Self::read(&mut reader, false)?;
        reader.finish()?;
        Ok(proposal)
    }

    /// Reads one proposal, a child anchor claim only with `claims`, and verifies its signature.
    fn read(reader: &mut Reader<'_>, claims: bool) -> Result<Self, AuthorizationError> {
        if reader.u8()? != PROPOSAL_VERSION {
            return Err(AuthorizationError::Version);
        }
        let space = SpaceId::from_bytes(reader.array()?);
        let charter = reader.array::<DIGEST_BYTES>()?;
        let author = AdminPublicKey::from_bytes(reader.array::<PUBLIC_KEY_BYTES>()?);
        let created_at_ms = reader.i64()?;
        let kind = reader.u8()?;
        let entry = Entry::decode(
            kind,
            reader.bytes_u32(MAX_OPERATION_BYTES, "entry")?,
            claims,
        )?;
        let signature = reader.array::<SIGNATURE_BYTES>()?;
        let proposal = Proposal {
            space,
            charter,
            author,
            created_at_ms,
            entry,
        };
        let mut unsigned = Writer::default();
        encode_unsigned_proposal(&proposal, &mut unsigned);
        if !proposal.verify(unsigned.as_bytes(), &signature) {
            return Err(AuthorizationError::Signature);
        }
        Ok(Self {
            proposal,
            signature,
        })
    }

    /// Whether `bytes` start with a proposal encoding version newer than this build reads, which
    /// an anchor answers with [`ProposalRejection::NewerEntry`] instead of refusing it as
    /// malformed.
    pub fn encoding_is_newer(bytes: &[u8]) -> bool {
        bytes
            .first()
            .is_some_and(|version| *version > PROPOSAL_VERSION)
    }

    /// Decodes a complete proposal encoding and verifies its signature.
    pub fn decode(bytes: &[u8]) -> Result<Self, AuthorizationError> {
        let mut reader = Reader::new(bytes);
        let proposal = Self::decode_from(&mut reader)?;
        reader.finish()?;
        Ok(proposal)
    }

    /// Proposal hash: the idempotence key under which the anchor orders a proposal once.
    pub fn hash(&self) -> Digest32 {
        let mut writer = Writer::default();
        encode_unsigned_proposal(&self.proposal, &mut writer);
        domain_digest(PROPOSAL_HASH_DOMAIN, &[writer.as_bytes()])
    }

    /// The proposal the anchor sequences for this one: the child anchor proposal a claim
    /// carries, or the proposal itself.
    pub fn sequenced(&self) -> &SignedProposal {
        self.proposal.entry.claimed().unwrap_or(self)
    }
}

/// What the anchor adds to a proposal when it orders it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sequencing {
    /// Nothing: enrollments, role changes, late resolutions, yields, key epochs, recovery keys,
    /// server configurations, and person and space entries.
    Empty,
    /// The removal's per-writer cutoffs and the rotated discovery key.
    Removal {
        /// Stored sequence of each writer of the removed device, ascending by writer, nonzero.
        /// A writer the anchor has never stored is absent and keeps nothing.
        cutoffs: Vec<(WriterId, Seq)>,
        /// Discovery key that replaces the current one.
        discovery_key: [u8; DISCOVERY_KEY_BYTES],
    },
    /// The cutoffs of a child space or scope bind.
    Bind {
        /// Stored sequence of each writer of the log's space when the anchor ordered the bind,
        /// ascending by writer, nonzero. Operations of a writer past its cutoff, or of a writer
        /// absent here, do not change the rows the bind moves.
        cutoffs: Vec<(WriterId, Seq)>,
    },
    /// The old anchor's stored vector, when the new anchor knows it.
    Handover {
        /// Stored vector of the old anchor.
        old_anchor_vector: Option<VersionVector>,
    },
    /// The current epoch's key sealed to the new device key, absent while the space has no key
    /// epoch.
    DeviceKey {
        /// Envelope of the current epoch's key, sealed by the anchor.
        envelope: Option<KeyEnvelope>,
    },
    /// A person admit, access, remove, or device remove.
    Person {
        /// The anchor mirrored the entry from the parent space into this inherit child, so it
        /// changes the person's inherited grant, not the direct one.
        inherited: bool,
        /// Present when the entry ends a membership: the person's last grant, or one device.
        removal: Option<PersonRemoval>,
        /// Present when the entry takes a capability away from a person who stays: the stored
        /// sequence of each writer of the person's live devices the anchor had not cut yet,
        /// ascending by writer, nonzero. Every listed writer ends there, and the person's
        /// devices continue with writers whose operations claim this revision or a later one.
        narrowing: Option<Vec<(WriterId, Seq)>>,
    },
    /// Sequencing of an unknown entry kind, kept byte for byte.
    Opaque(Vec<u8>),
}

/// What a person entry that ends a membership removes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonRemoval {
    /// Stored sequence of each writer of every device the entry removes, ascending by writer,
    /// nonzero. A writer the anchor has never stored is absent and keeps nothing.
    pub cutoffs: Vec<(WriterId, Seq)>,
    /// Discovery key that replaces the current one.
    pub discovery_key: [u8; DISCOVERY_KEY_BYTES],
}

/// Most cutoffs the sequencing of `entry` lists when it ends a membership: every writer of the
/// space for a person, the writers of one device for a device.
fn person_cutoff_bound(entry: &Entry) -> usize {
    match entry {
        Entry::PersonDeviceRemove(_) => MAX_REMOVAL_CUTOFFS,
        _ => MAX_WRITERS_PER_SPACE,
    }
}

/// The per-writer cutoffs and rotated discovery key of an entry that removes devices.
type RemovalParts<'a> = (&'a [(WriterId, Seq)], &'a [u8; DISCOVERY_KEY_BYTES]);

impl Sequencing {
    /// The cutoffs and rotated discovery key of an entry that removes devices: a device removal,
    /// or a person entry that ends a membership.
    pub fn removal(&self) -> Option<RemovalParts<'_>> {
        match self {
            Self::Removal {
                cutoffs,
                discovery_key,
            } => Some((cutoffs, discovery_key)),
            Self::Person {
                removal: Some(removal),
                ..
            } => Some((&removal.cutoffs, &removal.discovery_key)),
            _ => None,
        }
    }

    /// The cutoffs of a person entry that narrows a person who stays.
    pub fn narrowing(&self) -> Option<&[(WriterId, Seq)]> {
        match self {
            Self::Person {
                narrowing: Some(cutoffs),
                ..
            } => Some(cutoffs),
            _ => None,
        }
    }

    /// Whether the anchor mirrored the person entry from the parent space.
    pub fn inherited(&self) -> bool {
        matches!(
            self,
            Self::Person {
                inherited: true,
                ..
            }
        )
    }

    fn encode(&self) -> Vec<u8> {
        let mut writer = Writer::default();
        match self {
            Self::Empty => {}
            Self::Removal {
                cutoffs,
                discovery_key,
            } => {
                encode_cutoffs(&mut writer, cutoffs);
                writer.raw(discovery_key);
            }
            Self::Bind { cutoffs } => encode_cutoffs(&mut writer, cutoffs),
            Self::Handover { old_anchor_vector } => match old_anchor_vector {
                Some(vector) => {
                    writer.u8(VECTOR_PRESENT);
                    writer.raw(&vector.encode());
                }
                None => writer.u8(VECTOR_ABSENT),
            },
            Self::DeviceKey { envelope } => match envelope {
                Some(envelope) => {
                    writer.u8(ENVELOPE_PRESENT);
                    writer.raw(&envelope.to_bytes());
                }
                None => writer.u8(ENVELOPE_ABSENT),
            },
            Self::Person {
                inherited,
                removal,
                narrowing,
            } => {
                let mut flags = 0;
                if *inherited {
                    flags |= PERSON_INHERITED;
                }
                if removal.is_some() {
                    flags |= PERSON_REMOVAL;
                }
                if narrowing.is_some() {
                    flags |= PERSON_NARROWING;
                }
                writer.u8(flags);
                if let Some(removal) = removal {
                    encode_cutoffs(&mut writer, &removal.cutoffs);
                    writer.raw(&removal.discovery_key);
                }
                if let Some(cutoffs) = narrowing {
                    encode_cutoffs(&mut writer, cutoffs);
                }
            }
            Self::Opaque(bytes) => writer.raw(bytes),
        }
        writer.into_bytes()
    }

    fn decode(entry: &Entry, bytes: &[u8]) -> Result<Self, CodecError> {
        let mut reader = Reader::new(bytes);
        let sequencing = match entry {
            Entry::Enroll(_)
            | Entry::SetRole(_)
            | Entry::ResolveLate(_)
            | Entry::Yield(_)
            | Entry::KeyEpoch(_)
            | Entry::RecoveryKey(_)
            | Entry::ServerConfig(_)
            | Entry::PersonDevice(_)
            | Entry::SpaceParent(_)
            | Entry::ChildAnchor(_)
            | Entry::SpaceClose
            | Entry::SpaceMembership(_) => Self::Empty,
            Entry::ChildAnchorClaim(_) => return Err(CodecError::Malformed("sequencing")),
            Entry::PersonAdmit(_)
            | Entry::PersonAccess(_)
            | Entry::PersonRemove(_)
            | Entry::PersonDeviceRemove(_) => {
                let flags = reader.u8()?;
                if flags & !(PERSON_INHERITED | PERSON_REMOVAL | PERSON_NARROWING) != 0
                    || flags & (PERSON_REMOVAL | PERSON_NARROWING)
                        == PERSON_REMOVAL | PERSON_NARROWING
                {
                    return Err(CodecError::Malformed("person sequencing flags"));
                }
                let removal = if flags & PERSON_REMOVAL != 0 {
                    Some(PersonRemoval {
                        cutoffs: decode_cutoffs(
                            &mut reader,
                            person_cutoff_bound(entry),
                            "person removal cutoffs",
                        )?,
                        discovery_key: reader.array()?,
                    })
                } else {
                    None
                };
                let narrowing = if flags & PERSON_NARROWING != 0 {
                    Some(decode_cutoffs(
                        &mut reader,
                        MAX_WRITERS_PER_SPACE,
                        "narrowing cutoffs",
                    )?)
                } else {
                    None
                };
                Self::Person {
                    inherited: flags & PERSON_INHERITED != 0,
                    removal,
                    narrowing,
                }
            }
            Entry::DeviceKey(_) => match reader.u8()? {
                ENVELOPE_ABSENT => Self::DeviceKey { envelope: None },
                ENVELOPE_PRESENT => Self::DeviceKey {
                    envelope: Some(
                        KeyEnvelope::from_slice(reader.take(KEY_ENVELOPE_BYTES)?)
                            .ok_or(CodecError::Malformed("key envelope"))?,
                    ),
                },
                _ => return Err(CodecError::Malformed("device key envelope")),
            },
            Entry::Remove(_) => Self::Removal {
                cutoffs: decode_cutoffs(&mut reader, MAX_REMOVAL_CUTOFFS, "removal cutoffs")?,
                discovery_key: reader.array()?,
            },
            Entry::ChildSpace(_) | Entry::MemberChild(_) | Entry::ScopeBind(_) => Self::Bind {
                cutoffs: decode_cutoffs(&mut reader, MAX_WRITERS_PER_SPACE, "bind cutoffs")?,
            },
            Entry::Handover(_) => match reader.u8()? {
                VECTOR_ABSENT => Self::Handover {
                    old_anchor_vector: None,
                },
                VECTOR_PRESENT => Self::Handover {
                    old_anchor_vector: Some(VersionVector::decode(
                        reader.take(reader.remaining())?,
                    )?),
                },
                _ => return Err(CodecError::Malformed("handover vector")),
            },
            Entry::Unknown { .. } => Self::Opaque(reader.take(reader.remaining())?.to_vec()),
        };
        reader.finish()?;
        Ok(sequencing)
    }

    fn validate(&self, entry: &Entry) -> Result<(), CodecError> {
        match (entry, self) {
            (
                Entry::Enroll(_)
                | Entry::SetRole(_)
                | Entry::ResolveLate(_)
                | Entry::Yield(_)
                | Entry::KeyEpoch(_)
                | Entry::RecoveryKey(_)
                | Entry::ServerConfig(_)
                | Entry::PersonDevice(_)
                | Entry::SpaceParent(_)
                | Entry::ChildAnchor(_)
                | Entry::SpaceClose
                | Entry::SpaceMembership(_),
                Self::Empty,
            )
            | (Entry::Unknown { .. }, Self::Opaque(_)) => Ok(()),
            // A removal and a narrowing exclude each other: a removal already ends every writer.
            (
                _,
                Self::Person {
                    removal: Some(_),
                    narrowing: Some(_),
                    ..
                },
            ) => Err(CodecError::Malformed("person removal and narrowing")),
            (
                Entry::PersonAdmit(_) | Entry::PersonAccess(_),
                Self::Person {
                    removal: None,
                    narrowing,
                    ..
                },
            ) => validate_narrowing(narrowing.as_deref()),
            // A device removal always removes its device; a person removal leaves the person in
            // while another grant of theirs, direct or inherited, stands.
            (
                Entry::PersonDeviceRemove(_),
                Self::Person {
                    removal: None,
                    narrowing: None,
                    ..
                },
            ) => Err(CodecError::Malformed("device removal without cutoffs")),
            (
                Entry::PersonDeviceRemove(_),
                Self::Person {
                    narrowing: Some(_), ..
                },
            ) => Err(CodecError::Malformed("device removal with a narrowing")),
            (
                Entry::PersonRemove(_) | Entry::PersonDeviceRemove(_),
                Self::Person {
                    removal, narrowing, ..
                },
            ) => match removal {
                Some(removal) => validate_cutoffs(
                    &removal.cutoffs,
                    person_cutoff_bound(entry),
                    "person removal cutoffs",
                ),
                None => validate_narrowing(narrowing.as_deref()),
            },
            (Entry::DeviceKey(device_key), Self::DeviceKey { envelope }) => match envelope {
                Some(envelope) if envelope.recipient != device_key.encryption_key.key_id() => {
                    Err(CodecError::Malformed("device key envelope"))
                }
                _ => Ok(()),
            },
            (Entry::Remove(_), Self::Removal { cutoffs, .. }) => {
                validate_cutoffs(cutoffs, MAX_REMOVAL_CUTOFFS, "removal cutoffs")
            }
            (
                Entry::ChildSpace(_) | Entry::MemberChild(_) | Entry::ScopeBind(_),
                Self::Bind { cutoffs },
            ) => validate_cutoffs(cutoffs, MAX_WRITERS_PER_SPACE, "bind cutoffs"),
            (Entry::Handover(_), Self::Handover { old_anchor_vector }) => {
                if old_anchor_vector
                    .as_ref()
                    .is_some_and(|vector| vector.len() > MAX_WRITERS_PER_SPACE)
                {
                    return Err(CodecError::Bounds("handover vector"));
                }
                Ok(())
            }
            _ => Err(CodecError::Malformed("sequencing")),
        }
    }
}

/// Appends per-writer cutoffs: count (2), then writer id (16) and sequence (8) each.
fn encode_cutoffs(writer: &mut Writer, cutoffs: &[(WriterId, Seq)]) {
    writer.u16(cutoffs.len() as u16);
    for (writer_id, seq) in cutoffs {
        writer.raw(writer_id.as_bytes());
        writer.u64(*seq);
    }
}

/// Reads per-writer cutoffs, refusing a count above `bound` before reading any.
fn decode_cutoffs(
    reader: &mut Reader<'_>,
    bound: usize,
    what: &'static str,
) -> Result<Vec<(WriterId, Seq)>, CodecError> {
    let count = usize::from(reader.u16()?);
    if count > bound {
        return Err(CodecError::Bounds(what));
    }
    let mut cutoffs = Vec::with_capacity(count);
    for _ in 0..count {
        cutoffs.push((WriterId::from_bytes(reader.array()?), reader.u64()?));
    }
    Ok(cutoffs)
}

/// Refuses narrowing cutoffs that [`validate_cutoffs`] refuses.
fn validate_narrowing(narrowing: Option<&[(WriterId, Seq)]>) -> Result<(), CodecError> {
    narrowing.map_or(Ok(()), |cutoffs| {
        validate_cutoffs(cutoffs, MAX_WRITERS_PER_SPACE, "narrowing cutoffs")
    })
}

/// Refuses cutoffs above `bound`, not strictly ascending by writer, or with a zero sequence.
fn validate_cutoffs(
    cutoffs: &[(WriterId, Seq)],
    bound: usize,
    what: &'static str,
) -> Result<(), CodecError> {
    if cutoffs.len() > bound {
        return Err(CodecError::Bounds(what));
    }
    let ascending = cutoffs.windows(2).all(|pair| pair[0].0 < pair[1].0);
    if !ascending || cutoffs.iter().any(|(_, seq)| *seq == 0) {
        return Err(CodecError::Malformed(what));
    }
    Ok(())
}

/// One revision of the authorization log, as an authorization operation body carries it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorizationRecord {
    /// Anchor epoch; a handover opens the next one.
    pub epoch: u32,
    /// Revision this record creates, from 1.
    pub revision: u64,
    /// Entry hash of the previous revision, or the charter hash for revision 1.
    pub previous_entry_hash: Digest32,
    /// Device id of the anchor that ordered the record.
    pub anchor_device_id: String,
    /// The admin-signed change.
    pub proposal: SignedProposal,
    /// What the anchor added when ordering it.
    pub sequencing: Sequencing,
}

impl AuthorizationRecord {
    /// Checks the record's internal rules: the revision, the anchor device id, the sequencing
    /// shape, and for a handover its continuity with the record.
    pub fn validate(&self) -> Result<(), AuthorizationError> {
        if self.revision == 0 || self.revision > MAX_LOG_POSITION {
            return Err(CodecError::Malformed("authorization revision").into());
        }
        validate_device_id(&self.anchor_device_id)?;
        let entry = &self.proposal.proposal.entry;
        entry.validate()?;
        self.sequencing.validate(entry)?;
        if let Entry::Handover(handover) = entry {
            let continuous = handover.epoch == self.epoch
                && handover.new_anchor_device_id == self.anchor_device_id
                && handover.continues_from_revision.checked_add(1) == Some(self.revision)
                && handover.continues_from_hash == self.previous_entry_hash;
            if !continuous {
                return Err(CodecError::Malformed("handover continuity").into());
            }
        }
        Ok(())
    }

    /// Canonical encoding, the authorization operation body.
    pub fn encode(&self) -> Vec<u8> {
        let mut writer = Writer::default();
        writer.u32(self.epoch);
        writer.u64(self.revision);
        writer.raw(&self.previous_entry_hash);
        writer.bytes_u8(self.anchor_device_id.as_bytes());
        self.proposal.encode_into(&mut writer);
        writer.bytes_u32(&self.sequencing.encode());
        writer.into_bytes()
    }

    /// Decodes and validates a record, verifying the proposal signature.
    pub fn decode(bytes: &[u8]) -> Result<Self, AuthorizationError> {
        let mut reader = Reader::new(bytes);
        let epoch = reader.u32()?;
        let revision = reader.u64()?;
        let previous_entry_hash = reader.array::<DIGEST_BYTES>()?;
        let anchor_device_id = read_device_id(&mut reader)?;
        let proposal = SignedProposal::read(&mut reader, false)?;
        let sequencing = Sequencing::decode(
            &proposal.proposal.entry,
            reader.bytes_u32(MAX_OPERATION_BYTES, "sequencing")?,
        )?;
        reader.finish()?;
        let record = Self {
            epoch,
            revision,
            previous_entry_hash,
            anchor_device_id,
            proposal,
            sequencing,
        };
        record.validate()?;
        Ok(record)
    }

    /// Entry hash: the previous entry hash of the next revision.
    pub fn hash(&self) -> Digest32 {
        entry_hash(&self.encode())
    }
}

/// Entry hash of an encoded authorization record.
pub fn entry_hash(record_bytes: &[u8]) -> Digest32 {
    domain_digest(AUTHORIZATION_ENTRY_DOMAIN, &[record_bytes])
}

/// Why the anchor refused to order a proposal. The set is closed: a reason this build does not
/// know is a protocol error, not a new outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProposalRejection {
    /// The receiver is not the anchor of the current epoch.
    NotAnchor,
    /// The proposal names another space, or a charter other than the one the space starts from.
    WrongSpace,
    /// The author key is not an admin key at the current revision.
    NotAdmin,
    /// The proposal or its entry does not decode or verify.
    Malformed,
    /// The entry kind is not one the anchor takes in this position, such as a handover where the
    /// log orders an ordinary entry. Final.
    UnsupportedEntry,
    /// The enrolled device id is already enrolled.
    AlreadyEnrolled,
    /// The named device is not enrolled.
    UnknownDevice,
    /// The named device was removed.
    DeviceRemoved,
    /// The entry would remove or demote the anchor itself.
    NamesAnchor,
    /// The entry would give the admin role to a mobile device.
    AdminNotDesktop,
    /// The entry would leave the space without an admin key besides the recovery key.
    LastAdmin,
    /// The late resolution names no removal, or a row with no late change.
    UnknownRemoval,
    /// The handover does not continue the current log, or another handover won.
    HandoverConflict,
    /// A writer of the anchor forked in the current epoch, or the epoch's handovers are
    /// contested, so only a yield or a recovery kit handover continues the log.
    EpochFrozen,
    /// The anchor a handover installed does not yet know a writer the old anchor had stored, so
    /// it cannot set a removal's cutoffs yet, or the anchor's replica of a shared space's parent
    /// does not yet name the owner's device a person device entry certifies.
    CatchingUp,
    /// The device key entry names a device this anchor holds in quarantine.
    DeviceQuarantined,
    /// The entry opens a key epoch, but the anchor cannot open the current epoch's key or holds
    /// no device encryption key of its own.
    KeyUnavailable,
    /// The entry kind is only sealed by the anchor itself.
    AnchorOnly,
    /// A removal or recovery change waits for the key epoch that the anchor seals right after it,
    /// so no other entry may follow it yet.
    RotationPending,
    /// The bind names the log's own space, a root another bind already took, or a space that
    /// already has a root.
    ScopeTaken,
    /// The proposing device belongs to no admitted person, or the entry names a person or a
    /// device of a person who is not admitted.
    UnknownPerson,
    /// The admitted person already holds the grant the entry would add.
    PersonAdmitted,
    /// The proposing device's person lacks the capability the entry needs.
    NotPermitted,
    /// The entry grants a capability the proposing device's person does not hold, or grants
    /// managing the space without managing members.
    AboveOwnAccess,
    /// The entry would change or remove the owner.
    NamesOwner,
    /// The space's log closed it, so no entry follows.
    SpaceClosed,
    /// The entry closes the space while a person other than the owner still holds a grant.
    PeopleRemain,
    /// A child enrollment comes from a device whose person is not a member of the parent space.
    NotParentMember,
    /// A child enrollment certifies a device other than the requesting one, or keys the parent
    /// space does not hold for it.
    NotOwnDevice,
    /// A child enrollment is signed by a key other than the certified device key.
    AuthorNotDevice,
    /// A child enrollment names a space or charter the parent space's selected log does not
    /// bind.
    ChildNotBound,
    /// A child enrollment comes from a person a child with its own member list does not admit.
    NotListed,
    /// The entry kind or the proposal encoding is newer than the anchor understands. The proposal
    /// waits for the anchor's Ganbaru to update and is never final.
    NewerEntry,
}

impl ProposalRejection {
    /// Every reason, in wire order.
    pub const ALL: [Self; 33] = [
        Self::NotAnchor,
        Self::WrongSpace,
        Self::NotAdmin,
        Self::Malformed,
        Self::UnsupportedEntry,
        Self::AlreadyEnrolled,
        Self::UnknownDevice,
        Self::DeviceRemoved,
        Self::NamesAnchor,
        Self::AdminNotDesktop,
        Self::LastAdmin,
        Self::UnknownRemoval,
        Self::HandoverConflict,
        Self::EpochFrozen,
        Self::CatchingUp,
        Self::DeviceQuarantined,
        Self::KeyUnavailable,
        Self::AnchorOnly,
        Self::RotationPending,
        Self::ScopeTaken,
        Self::UnknownPerson,
        Self::PersonAdmitted,
        Self::NotPermitted,
        Self::AboveOwnAccess,
        Self::NamesOwner,
        Self::SpaceClosed,
        Self::PeopleRemain,
        Self::NotParentMember,
        Self::NotOwnDevice,
        Self::AuthorNotDevice,
        Self::ChildNotBound,
        Self::NotListed,
        Self::NewerEntry,
    ];

    /// Wire value.
    pub const fn as_u8(self) -> u8 {
        match self {
            Self::NotAnchor => 0,
            Self::WrongSpace => 1,
            Self::NotAdmin => 2,
            Self::Malformed => 3,
            Self::UnsupportedEntry => 4,
            Self::AlreadyEnrolled => 5,
            Self::UnknownDevice => 6,
            Self::DeviceRemoved => 7,
            Self::NamesAnchor => 8,
            Self::AdminNotDesktop => 9,
            Self::LastAdmin => 10,
            Self::UnknownRemoval => 11,
            Self::HandoverConflict => 12,
            Self::EpochFrozen => 13,
            Self::CatchingUp => 14,
            Self::DeviceQuarantined => 15,
            Self::KeyUnavailable => 16,
            Self::AnchorOnly => 17,
            Self::RotationPending => 18,
            Self::ScopeTaken => 19,
            Self::UnknownPerson => 20,
            Self::PersonAdmitted => 21,
            Self::NotPermitted => 22,
            Self::AboveOwnAccess => 23,
            Self::NamesOwner => 24,
            Self::SpaceClosed => 25,
            Self::PeopleRemain => 26,
            Self::NotParentMember => 27,
            Self::NotOwnDevice => 28,
            Self::AuthorNotDevice => 29,
            Self::ChildNotBound => 30,
            Self::NotListed => 31,
            Self::NewerEntry => 32,
        }
    }

    /// Reason for a wire value.
    pub fn from_u8(value: u8) -> Option<Self> {
        Self::ALL.get(usize::from(value)).copied()
    }

    /// Stable name for logs and diagnostics.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NotAnchor => "not_anchor",
            Self::WrongSpace => "wrong_space",
            Self::NotAdmin => "not_admin",
            Self::Malformed => "malformed",
            Self::UnsupportedEntry => "unsupported_entry",
            Self::AlreadyEnrolled => "already_enrolled",
            Self::UnknownDevice => "unknown_device",
            Self::DeviceRemoved => "device_removed",
            Self::NamesAnchor => "names_anchor",
            Self::AdminNotDesktop => "admin_not_desktop",
            Self::LastAdmin => "last_admin",
            Self::UnknownRemoval => "unknown_removal",
            Self::HandoverConflict => "handover_conflict",
            Self::EpochFrozen => "epoch_frozen",
            Self::CatchingUp => "catching_up",
            Self::DeviceQuarantined => "device_quarantined",
            Self::KeyUnavailable => "key_unavailable",
            Self::AnchorOnly => "anchor_only",
            Self::RotationPending => "rotation_pending",
            Self::ScopeTaken => "scope_taken",
            Self::UnknownPerson => "unknown_person",
            Self::PersonAdmitted => "person_admitted",
            Self::NotPermitted => "not_permitted",
            Self::AboveOwnAccess => "above_own_access",
            Self::NamesOwner => "names_owner",
            Self::SpaceClosed => "space_closed",
            Self::PeopleRemain => "people_remain",
            Self::NotParentMember => "not_parent_member",
            Self::NotOwnDevice => "not_own_device",
            Self::AuthorNotDevice => "author_not_device",
            Self::ChildNotBound => "child_not_bound",
            Self::NotListed => "not_listed",
            Self::NewerEntry => "newer_entry",
        }
    }
}

impl fmt::Display for ProposalRejection {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}
