//! Wire contract between an enrolled device and a self-hosted relay server.
//!
//! The relay stores sealed relay records and asset chunks it cannot open. A device proves that it
//! holds a space epoch key by signing with that epoch's relay access key, bound to the TLS session
//! through an exporter, so the relay learns which epoch a connection holds and nothing about the
//! device. Every byte field travels as base64url and every list is bounded, so a frame is checked
//! completely before any of its fields is decoded.
//!
//! A relay may also hold person mailboxes. Anyone who knows a mailbox id may deposit one sealed
//! message into it before any authentication; the owner proves the mailbox owner key, bound to
//! the TLS session through the same exporter, to read, acknowledge, and remove what it holds.

use super::{Frame, SyncSeq, is_base64url};
use base64::Engine;
use ganbaru_sync_contracts::bounds::{
    MAX_OPERATION_BYTES, MAX_SERVER_ENDPOINTS, MAX_WRITERS_PER_SPACE, TLS_FINGERPRINT_BYTES,
};
use ganbaru_sync_contracts::keys::{PUBLIC_KEY_BYTES, SIGNATURE_BYTES};
use ganbaru_sync_contracts::mailbox::{MAILBOX_ID_BYTES, MAX_MAILBOX_MESSAGE_BYTES, MailboxId};
use ganbaru_sync_contracts::relay::{
    MAX_RELAY_ASSET_CHUNK_BYTES, MAX_RELAY_RECORD_BYTES, RELAY_ASSET_ID_BYTES,
};
use ganbaru_sync_contracts::{
    AdminPublicKey, MailboxOwnerPublicKey, OlderSide, RelayAccessPublicKey, SpaceId, VersionGap,
    VersionWindow, WriterId,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt;
use std::time::Duration;

mod authorization;
mod checkpoint;
mod head;
mod proposal;

pub use authorization::{
    MAX_RELAY_AUTHORIZATION_LANE_BYTES, MAX_RELAY_AUTHORIZATION_PAGE,
    MAX_RELAY_AUTHORIZATION_POSITION, MAX_RELAY_AUTHORIZATION_RECORDS,
    RELAY_AUTHORIZATION_PUSH_DOMAIN, RelayAuthorizationPage,
};
pub use checkpoint::{
    RELAY_CHECKPOINT_CHUNK_BYTES, RELAY_CHECKPOINT_DIGEST_BYTES, RELAY_CHECKPOINT_LOCATOR_BYTES,
    RELAY_CHECKPOINT_SECRET_BYTES, RelayCheckpointGrant, RelayCheckpointLocator,
    RelayCheckpointSecret,
};
pub use head::RELAY_HEAD_PUT_DOMAIN;
pub use proposal::{
    MAX_RELAY_PROPOSAL_PAGE, MAX_RELAY_PROPOSAL_POSITION, MAX_RELAY_PROPOSALS,
    RELAY_PROPOSAL_DEPOSIT_DOMAIN, RELAY_PROPOSAL_PULL_DOMAIN, RelayAdminProof, RelayProposalEntry,
    RelayProposalPage,
};

/// Version of the relay exchange this build speaks.
pub const RELAY_PROTOCOL_VERSION: u16 = 1;
/// Versions of the relay exchange this build reads; a relay refuses any other version and names
/// its own window in the refusal.
pub const RELAY_PROTOCOL: VersionWindow = VersionWindow::exact(RELAY_PROTOCOL_VERSION);
/// Name of the relay exchange in version refusals.
pub const RELAY_PROTOCOL_FAMILY: &str = "relay protocol";
/// Default TCP port of a relay server.
pub const RELAY_PORT: u16 = 43_823;
/// Signature domain of a relay access credential.
pub const RELAY_AUTH_DOMAIN: &[u8] = b"ganbaru-sync/relay-auth/v1";
/// Signature domain of an epoch registration, signed with the next epoch's access key.
pub const RELAY_EPOCH_DOMAIN: &[u8] = b"ganbaru-sync/relay-epoch/v1";
/// Signature domain of a relay admin command, signed with an admin key of the space.
pub const RELAY_ADMIN_DOMAIN: &[u8] = b"ganbaru-sync/relay-admin/v1";
/// Signature domain of the authorization for a further space, signed with an admin key of the
/// claimed space that answers for it.
pub const RELAY_CLAIM_DOMAIN: &[u8] = b"ganbaru-sync/relay-claim/v1";
/// Signature domain of the proof that an authorized claim comes from an admin of the new space,
/// signed with an admin key of the new space.
pub const RELAY_CLAIM_ADMIN_DOMAIN: &[u8] = b"ganbaru-sync/relay-claim-admin/v1";
/// TLS exporter label that binds relay signatures to one connection.
pub const RELAY_EXPORTER_LABEL: &[u8] = b"ganbaru relay auth";
/// Bytes taken from the TLS exporter.
pub const RELAY_EXPORTER_BYTES: usize = 32;
/// Raw record bytes in one push or pull page. Its base64url form plus JSON framing stays below
/// the control frame limit, and a record of the largest size always fits on its own.
pub const RELAY_PAGE_BYTES: usize = 600 * 1024;
/// Records in one page; a record is never smaller than its header, nonce, and tag.
pub const MAX_RELAY_PAGE_RECORDS: usize = 8_192;
/// Admin keys a space keeps on a relay.
pub const MAX_RELAY_ADMIN_KEYS: usize = 64;
/// Assets in one presence query.
pub const MAX_RELAY_ASSET_QUERY: usize = 1_024;
/// Largest key epoch authorization entry a relay keeps for an epoch.
pub const MAX_RELAY_EPOCH_ENTRY_BYTES: usize = MAX_OPERATION_BYTES;
/// Longest a relay holds a wait request open before answering that nothing arrived.
pub const RELAY_WAIT_TIMEOUT: Duration = Duration::from_secs(12);
/// Bytes of a one-time setup token.
pub const RELAY_SETUP_TOKEN_BYTES: usize = 32;
/// How long a setup token can claim a space.
pub const RELAY_SETUP_TOKEN_LIFETIME: Duration = Duration::from_secs(10 * 60);
/// Text prefix of a relay setup code.
pub const RELAY_SETUP_TEXT_PREFIX: &str = "ganbaru-relay:";
/// Longest refusal message on the wire.
pub const MAX_RELAY_REFUSAL_MESSAGE_BYTES: usize = 256;
/// Signature domain of a mailbox creation, signed with the new mailbox owner key.
pub const RELAY_MAILBOX_CREATE_DOMAIN: &[u8] = b"ganbaru-sync/relay-mailbox-create/v1";
/// Signature domain of a mailbox owner credential.
pub const RELAY_MAILBOX_AUTH_DOMAIN: &[u8] = b"ganbaru-sync/relay-mailbox-auth/v1";
/// Signature domain of the authorization for a mailbox without a setup token, signed with an
/// admin key of the claimed space that answers for it.
pub const RELAY_MAILBOX_CLAIM_DOMAIN: &[u8] = b"ganbaru-sync/relay-mailbox-claim/v1";
/// Messages in one mailbox poll page.
pub const MAX_RELAY_MAILBOX_PAGE_MESSAGES: usize = 64;

pub(super) const RELAY_SETUP_MAGIC: &[u8; 4] = b"GBRL";
const RELAY_SETUP_VERSION: u8 = 1;
const ADMIN_COMMAND_CLAIM: u8 = 1;
const ADMIN_COMMAND_ADD_KEY: u8 = 2;
const ADMIN_COMMAND_REMOVE_KEY: u8 = 3;
const ADMIN_COMMAND_WIPE: u8 = 4;
const ADMIN_COMMAND_REMOVE_SPACE: u8 = 5;
const ADMIN_COMMAND_EPOCH_REPAIR: u8 = 6;
const ADMIN_COMMAND_EPOCH_READ: u8 = 7;
const ADMIN_COMMAND_HOLD_EPOCHS: u8 = 8;
const SPACE_TEXT_LENGTH: usize = 32;
const WRITER_TEXT_LENGTH: usize = 32;
const ASSET_TEXT_LENGTH: usize = RELAY_ASSET_ID_BYTES * 2;

const fn base64_length(bytes: usize) -> usize {
    (bytes * 4).div_ceil(3)
}

const KEY_TEXT_LENGTH: usize = base64_length(PUBLIC_KEY_BYTES);
const SIGNATURE_TEXT_LENGTH: usize = base64_length(SIGNATURE_BYTES);
const MAX_RECORD_TEXT_BYTES: usize = base64_length(MAX_RELAY_RECORD_BYTES);
const MAX_CHUNK_TEXT_BYTES: usize = base64_length(MAX_RELAY_ASSET_CHUNK_BYTES);
const MAX_ENTRY_TEXT_BYTES: usize = base64_length(MAX_RELAY_EPOCH_ENTRY_BYTES);
/// Length of a SHA-256 digest in base64url text.
const DIGEST_TEXT_LENGTH: usize = base64_length(32);
const MAILBOX_TEXT_LENGTH: usize = MAILBOX_ID_BYTES * 2;
const MAX_MAILBOX_MESSAGE_TEXT_BYTES: usize = base64_length(MAX_MAILBOX_MESSAGE_BYTES);
const CHECKPOINT_TEXT_LENGTH: usize = base64_length(RELAY_CHECKPOINT_LOCATOR_BYTES);
const CHECKPOINT_CHUNK_TEXT_BYTES: usize = base64_length(RELAY_CHECKPOINT_CHUNK_BYTES);
/// Room for the message kind and the fixed fields around a deposit.
const DEPOSIT_OVERHEAD: usize = 256;
/// Room for the message kind and the fixed fields of an authorized claim around its admin list:
/// the claimant, two signers, two signatures, the access key, the epoch, and the counter.
const CLAIM_OVERHEAD: usize = 1024;
/// JSON object around one message of a poll page: its sequence and the field names.
const MAILBOX_ENTRY_OVERHEAD: usize = 64;
/// JSON quotes and separator around one base64url string in a list.
const LIST_ITEM_OVERHEAD: usize = 3;
/// Room for the message kind, flags, and the fixed fields around a page or chunk.
const FRAME_OVERHEAD: usize = 64 * 1024;

const _: () = assert!(
    base64_length(RELAY_PAGE_BYTES) + MAX_RELAY_PAGE_RECORDS * LIST_ITEM_OVERHEAD + FRAME_OVERHEAD
        <= super::MAX_CONTROL_BYTES
);
const _: () = assert!(MAX_RELAY_RECORD_BYTES <= RELAY_PAGE_BYTES);
const _: () = assert!(MAX_CHUNK_TEXT_BYTES + FRAME_OVERHEAD <= super::MAX_CONTROL_BYTES);
const _: () = assert!(MAX_ENTRY_TEXT_BYTES + FRAME_OVERHEAD <= super::MAX_CONTROL_BYTES);
const _: () = assert!(CHECKPOINT_CHUNK_TEXT_BYTES + FRAME_OVERHEAD <= super::MAX_CONTROL_BYTES);
const _: () = assert!(
    RELAY_CHECKPOINT_LOCATOR_BYTES == RELAY_CHECKPOINT_SECRET_BYTES
        && RELAY_CHECKPOINT_LOCATOR_BYTES == RELAY_CHECKPOINT_DIGEST_BYTES
);
const _: () = assert!(
    4 * CHECKPOINT_TEXT_LENGTH + DEPOSIT_OVERHEAD <= super::MAX_UNAUTHENTICATED_CONTROL_BYTES
);
const _: () = assert!(
    MAX_MAILBOX_MESSAGE_TEXT_BYTES + DEPOSIT_OVERHEAD <= super::MAX_UNAUTHENTICATED_CONTROL_BYTES
);
const _: () = assert!(
    MAX_RELAY_ADMIN_KEYS * (KEY_TEXT_LENGTH + LIST_ITEM_OVERHEAD) + CLAIM_OVERHEAD
        <= super::MAX_UNAUTHENTICATED_CONTROL_BYTES
);
const _: () = assert!(
    MAX_RELAY_MAILBOX_PAGE_MESSAGES * (MAX_MAILBOX_MESSAGE_TEXT_BYTES + MAILBOX_ENTRY_OVERHEAD)
        + FRAME_OVERHEAD
        <= super::MAX_CONTROL_BYTES
);

/// Encodes bytes as unpadded base64url for a relay frame.
pub fn encode_relay_bytes(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// Decodes a base64url field of at most `max_bytes` decoded bytes, checking the text length
/// before decoding.
pub fn decode_relay_bytes(label: &str, text: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
    if text.is_empty() || text.len() > base64_length(max_bytes) || !is_base64url(text) {
        return Err(format!("{label} is invalid"));
    }
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(text)
        .map_err(|_| format!("{label} is invalid"))?;
    if bytes.len() > max_bytes {
        return Err(format!("{label} is invalid"));
    }
    Ok(bytes)
}

/// Decodes a base64url field of exactly `N` bytes.
pub fn decode_relay_fixed<const N: usize>(label: &str, text: &str) -> Result<[u8; N], String> {
    if text.len() != base64_length(N) {
        return Err(format!("{label} is invalid"));
    }
    let bytes = decode_relay_bytes(label, text, N)?;
    <[u8; N]>::try_from(bytes.as_slice()).map_err(|_| format!("{label} is invalid"))
}

/// Parses a relay access key field.
pub fn decode_relay_access_key(text: &str) -> Result<RelayAccessPublicKey, String> {
    let bytes = decode_relay_fixed::<PUBLIC_KEY_BYTES>("relay access key", text)?;
    Ok(RelayAccessPublicKey::from_bytes(bytes))
}

/// Parses an admin key field.
pub fn decode_relay_admin_key(text: &str) -> Result<AdminPublicKey, String> {
    let bytes = decode_relay_fixed::<PUBLIC_KEY_BYTES>("relay admin key", text)?;
    Ok(AdminPublicKey::from_bytes(bytes))
}

/// Parses a signature field.
pub fn decode_relay_signature(text: &str) -> Result<[u8; SIGNATURE_BYTES], String> {
    decode_relay_fixed::<SIGNATURE_BYTES>("relay signature", text)
}

/// Parses a space id field.
pub fn decode_relay_space(text: &str) -> Result<SpaceId, String> {
    if text.len() != SPACE_TEXT_LENGTH {
        return Err("relay space is invalid".to_string());
    }
    SpaceId::from_hex(text).ok_or_else(|| "relay space is invalid".to_string())
}

/// Parses a mailbox id field.
pub fn decode_relay_mailbox(text: &str) -> Result<MailboxId, String> {
    if !is_lower_hex(text, MAILBOX_TEXT_LENGTH) {
        return Err("relay mailbox is invalid".to_string());
    }
    MailboxId::from_hex(text).ok_or_else(|| "relay mailbox is invalid".to_string())
}

/// Parses a mailbox owner key field.
pub fn decode_relay_mailbox_owner_key(text: &str) -> Result<MailboxOwnerPublicKey, String> {
    let bytes = decode_relay_fixed::<PUBLIC_KEY_BYTES>("relay mailbox owner key", text)?;
    MailboxOwnerPublicKey::from_slice(&bytes)
        .map_err(|_| "relay mailbox owner key is invalid".to_string())
}

/// Parses a writer id field.
pub fn decode_relay_writer(text: &str) -> Result<WriterId, String> {
    if text.len() != WRITER_TEXT_LENGTH {
        return Err("relay writer is invalid".to_string());
    }
    WriterId::from_hex(text).ok_or_else(|| "relay writer is invalid".to_string())
}

/// Parses an asset id field.
pub fn decode_relay_asset(text: &str) -> Result<[u8; RELAY_ASSET_ID_BYTES], String> {
    if text.len() != ASSET_TEXT_LENGTH {
        return Err("relay asset is invalid".to_string());
    }
    ganbaru_sync_contracts::ids::parse_hex(text).ok_or_else(|| "relay asset is invalid".to_string())
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        text.push(char::from(DIGITS[usize::from(byte >> 4)]));
        text.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    text
}

/// Hexadecimal form of an asset id on the wire.
pub fn encode_relay_asset(asset: &[u8; RELAY_ASSET_ID_BYTES]) -> String {
    hex(asset)
}

fn is_lower_hex(text: &str, length: usize) -> bool {
    text.len() == length
        && text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn check_hex(label: &str, text: &str, length: usize) -> Result<(), String> {
    if is_lower_hex(text, length) {
        Ok(())
    } else {
        Err(format!("{label} is invalid"))
    }
}

fn check_fixed_text(label: &str, text: &str, length: usize) -> Result<(), String> {
    if text.len() == length && is_base64url(text) {
        Ok(())
    } else {
        Err(format!("{label} is invalid"))
    }
}

fn check_bounded_text(label: &str, text: &str, max_length: usize) -> Result<(), String> {
    if !text.is_empty() && text.len() <= max_length && is_base64url(text) {
        Ok(())
    } else {
        Err(format!("{label} is invalid"))
    }
}

/// Checks the fields every claim carries about the space it creates.
fn check_claim(
    access_key: &str,
    admins: &[String],
    signer: &str,
    signature: &str,
) -> Result<(), String> {
    check_fixed_text("relay access key", access_key, KEY_TEXT_LENGTH)?;
    if admins.is_empty() || admins.len() > MAX_RELAY_ADMIN_KEYS {
        return Err("relay admin set is invalid".to_string());
    }
    for admin in admins {
        check_fixed_text("relay admin key", admin, KEY_TEXT_LENGTH)?;
    }
    check_fixed_text("relay admin key", signer, KEY_TEXT_LENGTH)?;
    check_fixed_text("relay signature", signature, SIGNATURE_TEXT_LENGTH)
}

fn check_vector(have: &[SyncSeq]) -> Result<(), String> {
    if have.len() > MAX_WRITERS_PER_SPACE {
        return Err("relay vector has too many writers".to_string());
    }
    for entry in have {
        check_hex("relay vector writer", &entry.writer, WRITER_TEXT_LENGTH)?;
    }
    Ok(())
}

/// The context every relay signature is bound to: the connection's TLS exporter and the space.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RelayBinding {
    /// Exporter bytes of the TLS session, see [`RELAY_EXPORTER_LABEL`].
    pub exporter: [u8; RELAY_EXPORTER_BYTES],
    /// Space the connection works on.
    pub space: SpaceId,
}

impl fmt::Debug for RelayBinding {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RelayBinding")
            .field("space", &self.space)
            .finish_non_exhaustive()
    }
}

impl RelayBinding {
    fn payload(&self, extra: usize) -> Vec<u8> {
        let mut payload = Vec::with_capacity(RELAY_EXPORTER_BYTES + 16 + extra);
        payload.extend_from_slice(&self.exporter);
        payload.extend_from_slice(self.space.as_bytes());
        payload
    }

    /// Payload a device signs with an epoch's relay access key to authenticate.
    pub fn auth_payload(&self, epoch: u32) -> Vec<u8> {
        let mut payload = self.payload(4);
        payload.extend_from_slice(&epoch.to_be_bytes());
        payload
    }

    /// Payload a device signs with the next epoch's relay access key to register that epoch.
    pub fn epoch_payload(&self, next_epoch: u32) -> Vec<u8> {
        self.auth_payload(next_epoch)
    }

    /// Payload an admin signs to run `command` with `counter`.
    pub fn admin_payload(&self, counter: u64, command: &RelayAdminCommand<'_>) -> Vec<u8> {
        let mut payload = self.payload(8 + 1 + 4 + PUBLIC_KEY_BYTES * (MAX_RELAY_ADMIN_KEYS + 1));
        payload.extend_from_slice(&counter.to_be_bytes());
        match command {
            RelayAdminCommand::Claim {
                epoch,
                access_key,
                admins,
            } => {
                payload.push(ADMIN_COMMAND_CLAIM);
                payload.extend_from_slice(&epoch.to_be_bytes());
                payload.extend_from_slice(access_key.as_bytes());
                // The admin count is bounded by MAX_RELAY_ADMIN_KEYS, far below u8::MAX.
                payload.push(u8::try_from(admins.len()).unwrap_or(u8::MAX));
                for admin in *admins {
                    payload.extend_from_slice(admin.as_bytes());
                }
            }
            RelayAdminCommand::AddKey(key) => {
                payload.push(ADMIN_COMMAND_ADD_KEY);
                payload.extend_from_slice(key.as_bytes());
            }
            RelayAdminCommand::RemoveKey(key) => {
                payload.push(ADMIN_COMMAND_REMOVE_KEY);
                payload.extend_from_slice(key.as_bytes());
            }
            RelayAdminCommand::Wipe => payload.push(ADMIN_COMMAND_WIPE),
            RelayAdminCommand::RemoveSpace => payload.push(ADMIN_COMMAND_REMOVE_SPACE),
            RelayAdminCommand::RelayEpochRepair {
                epoch,
                access_key,
                direction,
                entry,
                revoked_through,
            } => {
                payload.push(ADMIN_COMMAND_EPOCH_REPAIR);
                payload.push(direction.code());
                payload.extend_from_slice(&epoch.to_be_bytes());
                payload.extend_from_slice(access_key.as_bytes());
                payload.extend_from_slice(&revoked_through.to_be_bytes());
                match entry {
                    Some(entry) => {
                        payload.push(1);
                        payload.extend_from_slice(&Sha256::digest(entry));
                    }
                    None => payload.push(0),
                }
            }
            RelayAdminCommand::EpochRead { epoch } => {
                payload.push(ADMIN_COMMAND_EPOCH_READ);
                payload.extend_from_slice(&epoch.to_be_bytes());
            }
            RelayAdminCommand::HoldEpochs { term } => {
                payload.push(ADMIN_COMMAND_HOLD_EPOCHS);
                payload.extend_from_slice(&term.to_be_bytes());
            }
        }
        payload
    }

    /// Payload both signatures of an authorized claim cover. The binding's space is the new one.
    pub fn authorized_claim_payload(&self, claim: &RelayAuthorizedClaim<'_>) -> Vec<u8> {
        let mut payload =
            self.payload(16 + 8 + 4 + 1 + PUBLIC_KEY_BYTES * (MAX_RELAY_ADMIN_KEYS + 1));
        payload.extend_from_slice(claim.claimant.as_bytes());
        payload.extend_from_slice(&claim.counter.to_be_bytes());
        payload.extend_from_slice(&claim.epoch.to_be_bytes());
        payload.extend_from_slice(claim.access_key.as_bytes());
        // The admin count is bounded by MAX_RELAY_ADMIN_KEYS, far below u8::MAX.
        payload.push(u8::try_from(claim.admins.len()).unwrap_or(u8::MAX));
        for admin in claim.admins {
            payload.extend_from_slice(admin.as_bytes());
        }
        payload
    }
}

/// A claim of a further space in the form its two signatures cover.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RelayAuthorizedClaim<'a> {
    /// Claimed space whose admin authorizes the claim.
    pub claimant: &'a SpaceId,
    /// First epoch of the new space.
    pub epoch: u32,
    /// Access key of that epoch.
    pub access_key: &'a RelayAccessPublicKey,
    /// Admin set of the new space.
    pub admins: &'a [AdminPublicKey],
    /// First admin counter of the new space.
    pub counter: u64,
}

/// The context every mailbox owner signature is bound to: the connection's TLS exporter and
/// the mailbox. It is its own type, apart from [`RelayBinding`], so a mailbox id never stands in
/// for a space id.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct MailboxBinding {
    /// Exporter bytes of the TLS session, see [`RELAY_EXPORTER_LABEL`].
    pub exporter: [u8; RELAY_EXPORTER_BYTES],
    /// Mailbox the connection works on.
    pub mailbox: MailboxId,
}

impl fmt::Debug for MailboxBinding {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("MailboxBinding")
            .field("mailbox", &self.mailbox)
            .finish_non_exhaustive()
    }
}

impl MailboxBinding {
    /// Payload the owner signs with the mailbox owner key, under
    /// [`RELAY_MAILBOX_AUTH_DOMAIN`] to authenticate or [`RELAY_MAILBOX_CREATE_DOMAIN`] to
    /// create the mailbox.
    pub fn payload(&self) -> Vec<u8> {
        let mut payload = Vec::with_capacity(RELAY_EXPORTER_BYTES + MAILBOX_ID_BYTES);
        payload.extend_from_slice(&self.exporter);
        payload.extend_from_slice(self.mailbox.as_bytes());
        payload
    }

    /// Payload an admin of `claimant` signs under [`RELAY_MAILBOX_CLAIM_DOMAIN`] to create the
    /// mailbox for `owner` without a setup token.
    pub fn claim_payload(&self, claimant: &SpaceId, owner: &MailboxOwnerPublicKey) -> Vec<u8> {
        let mut payload = self.payload();
        payload.reserve(16 + PUBLIC_KEY_BYTES);
        payload.extend_from_slice(claimant.as_bytes());
        payload.extend_from_slice(owner.as_bytes());
        payload
    }
}

/// An admin command in the form its signature covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelayAdminCommand<'a> {
    /// Creates a space with its first epoch access key and admin set.
    Claim {
        epoch: u32,
        access_key: &'a RelayAccessPublicKey,
        admins: &'a [AdminPublicKey],
    },
    /// Adds an admin key to the space's admin set.
    AddKey(&'a AdminPublicKey),
    /// Removes an admin key; the last key cannot be removed.
    RemoveKey(&'a AdminPublicKey),
    /// Deletes every stored record and asset of the space and keeps its epochs and admins.
    Wipe,
    /// Deletes the space and everything stored for it.
    RemoveSpace,
    /// Sets the space's current epoch and its access key, also below the current epoch, and
    /// deletes every epoch, record, and asset chunk stored above it. The relay cannot check that a
    /// registered epoch key is the real one, so this is how an admin undoes a wrong registration;
    /// the admin counter, not the epoch, keeps it from being replayed. Every proposal, log head,
    /// and checkpoint grant goes too, and every session of the space ends.
    RelayEpochRepair {
        epoch: u32,
        access_key: &'a RelayAccessPublicKey,
        /// Where `epoch` is from the relay's current epoch. The relay refuses a repair that its
        /// current epoch contradicts, so a repair signed for one state never applies to another.
        direction: RelayRepairDirection,
        /// Key epoch entry the epoch serves from now on. Without one, an epoch whose key stays
        /// keeps its entry and any other has none. A large one fits only a frame of an
        /// authenticated connection.
        entry: Option<&'a [u8]>,
        /// Newest epoch whose credentials the relay refuses from now on; zero refuses none
        /// early. It must be below `epoch`.
        revoked_through: u32,
    },
    /// Reads the current epoch, the entry of `epoch`, the admin set, and who holds the epochs,
    /// whatever the standing of any access key. It spends a counter and changes nothing else.
    EpochRead { epoch: u32 },
    /// Makes the signer the one admin whose epoch repairs the relay takes, at `term`, the
    /// authorization epoch in which the log names it the anchor. Another admin takes over with a
    /// higher term, or once the holder left the admin set.
    HoldEpochs { term: u32 },
}

/// Where the epoch of a repair is from the relay's current epoch.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RelayRepairDirection {
    /// Below it.
    Lower,
    /// The current epoch itself.
    Keep,
    /// The one after it.
    Raise,
}

impl RelayRepairDirection {
    /// The direction from `current` to `epoch`; `None` past the epoch after `current`.
    pub fn between(current: u32, epoch: u32) -> Option<Self> {
        match epoch.cmp(&current) {
            std::cmp::Ordering::Less => Some(Self::Lower),
            std::cmp::Ordering::Equal => Some(Self::Keep),
            std::cmp::Ordering::Greater => {
                (current.checked_add(1) == Some(epoch)).then_some(Self::Raise)
            }
        }
    }

    fn code(self) -> u8 {
        match self {
            Self::Lower => 1,
            Self::Keep => 2,
            Self::Raise => 3,
        }
    }
}

/// The admin whose epoch repairs a relay takes.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct RelayEpochHolder {
    /// Admin public key.
    pub key: String,
    /// Authorization epoch it named.
    pub term: u32,
}

/// An admin action on the wire.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "action")]
pub enum RelayAdminAction {
    /// See [`RelayAdminCommand::AddKey`].
    AddKey { key: String },
    /// See [`RelayAdminCommand::RemoveKey`].
    RemoveKey { key: String },
    /// See [`RelayAdminCommand::Wipe`].
    Wipe,
    /// See [`RelayAdminCommand::RemoveSpace`].
    RemoveSpace,
    /// See [`RelayAdminCommand::RelayEpochRepair`].
    RelayEpochRepair {
        epoch: u32,
        access_key: String,
        direction: RelayRepairDirection,
        entry: Option<String>,
        revoked_through: u32,
    },
    /// See [`RelayAdminCommand::EpochRead`].
    EpochRead { epoch: u32 },
    /// See [`RelayAdminCommand::HoldEpochs`].
    HoldEpochs { term: u32 },
}

/// A request a device sends to a relay.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum RelayRequest {
    /// Opens the exchange for one space.
    Hello {
        protocol_version: u16,
        space: String,
    },
    /// Authenticates with the relay access key of `epoch`.
    Auth { epoch: u32, signature: String },
    /// Creates the space with a one-time setup token.
    Claim {
        token: RelaySetupToken,
        epoch: u32,
        access_key: String,
        admins: Vec<String>,
        counter: u64,
        signer: String,
        signature: String,
    },
    /// Creates the space without a setup token, on the authority of an admin of `claimant`, a
    /// space claimed with one. Both signatures cover [`RelayBinding::authorized_claim_payload`]:
    /// the claimant's under [`RELAY_CLAIM_DOMAIN`] and the new space's admin under
    /// [`RELAY_CLAIM_ADMIN_DOMAIN`].
    ClaimAuthorized {
        claimant: String,
        claimant_signer: String,
        claimant_signature: String,
        epoch: u32,
        access_key: String,
        admins: Vec<String>,
        counter: u64,
        signer: String,
        signature: String,
    },
    /// Runs an admin command signed by an admin key of the space.
    Admin {
        #[serde(flatten)]
        action: RelayAdminAction,
        counter: u64,
        signer: String,
        signature: String,
    },
    /// Asks for the space's writer ranges, epoch, usage, and admin set.
    State,
    /// Stores records sealed under the current epoch.
    Push { records: Vec<String> },
    /// Fetches records after a version vector.
    Pull { have: Vec<SyncSeq> },
    /// Waits until the relay holds records after a version vector, authorization records after
    /// the arrival position `authorization_after`, or proposals after `proposals_after` when it
    /// is set, which only a device that sequences them sets.
    Wait {
        have: Vec<SyncSeq>,
        authorization_after: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        proposals_after: Option<u64>,
    },
    /// Deposits proposals sealed under the current epoch, in the share of the admin key that
    /// signed them or, without one, in the unattributed part, see
    /// [`RelayBinding::proposal_deposit_payload`].
    ProposalDeposit {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        proof: Option<RelayAdminProof>,
        records: Vec<String>,
    },
    /// Drops the proposals at the positions `handled`, then fetches proposals after `after`, see
    /// [`RelayBinding::proposal_pull_payload`].
    ProposalPull {
        proof: RelayAdminProof,
        after: u64,
        handled: Vec<u64>,
    },
    /// Stores a signed log head sealed under the current epoch, see
    /// [`RelayBinding::head_put_payload`].
    HeadPut {
        proof: RelayAdminProof,
        record: String,
    },
    /// Fetches the sealed log head under the blind id `id`.
    HeadGet { id: String },
    /// Stores sealed authorization records, signed with an admin key the space keeps on the
    /// relay, see [`RelayBinding::authorization_push_payload`].
    AuthorizationPush {
        signer: String,
        signature: String,
        records: Vec<String>,
    },
    /// Fetches sealed authorization records after an arrival position.
    AuthorizationPull { after: u64 },
    /// Fetches the key epoch entries registered after `after`.
    Epochs { after: u32 },
    /// Registers `epoch`, the current epoch plus one, with its access key and key epoch entry.
    RegisterEpoch {
        epoch: u32,
        access_key: String,
        entry: String,
        signature: String,
    },
    /// Asks which assets the relay holds completely.
    AssetQuery { assets: Vec<String> },
    /// Stores one sealed asset chunk.
    AssetPut { chunk: String },
    /// Fetches one sealed asset chunk.
    AssetGet { asset: String, index: u32 },
    /// Opens the exchange for one mailbox.
    MailboxHello {
        protocol_version: u16,
        mailbox: String,
    },
    /// Creates the mailbox with a one-time setup token and its owner key, signed with that key
    /// under [`RELAY_MAILBOX_CREATE_DOMAIN`].
    MailboxCreate {
        token: RelaySetupToken,
        owner_key: String,
        signature: String,
    },
    /// Creates the mailbox without a setup token, on the authority of an admin of `claimant`, a
    /// space claimed with one. The claimant's admin signs [`MailboxBinding::claim_payload`] under
    /// [`RELAY_MAILBOX_CLAIM_DOMAIN`]; the owner signs as for [`Self::MailboxCreate`].
    MailboxCreateAuthorized {
        claimant: String,
        claimant_signer: String,
        claimant_signature: String,
        owner_key: String,
        signature: String,
    },
    /// Leaves one sealed message in the mailbox. Anyone who knows the mailbox id may deposit.
    MailboxDeposit { message: String },
    /// Authenticates as the mailbox owner, signed under [`RELAY_MAILBOX_AUTH_DOMAIN`].
    MailboxAuth { signature: String },
    /// Fetches the messages after sequence `after`.
    MailboxPoll { after: u64 },
    /// Drops the messages up to sequence `through`.
    MailboxAck { through: u64 },
    /// Removes the mailbox and everything it holds.
    MailboxRemove,
    /// Announces a checkpoint of the authenticated space under a fresh `locator`: its `size`,
    /// the SHA-256 `digest` of its bytes, and the digest of the fetch secret that reads it.
    CheckpointOffer {
        locator: String,
        secret_digest: String,
        size: u64,
        digest: String,
    },
    /// Stores the checkpoint bytes at `offset`, which is where the stored bytes end.
    CheckpointPut {
        locator: String,
        offset: u64,
        data: String,
    },
    /// Opens a connection that reads the checkpoint stored under `locator`, proven by its
    /// fetch secret.
    CheckpointHello {
        protocol_version: u16,
        locator: String,
        secret: String,
    },
    /// Reads the chunk of the opened checkpoint that starts at `offset`.
    CheckpointGet { offset: u64 },
}

impl RelayRequest {
    /// Whether the relay accepts this request before the connection authenticates.
    pub fn allowed_before_auth(&self) -> bool {
        matches!(
            self,
            Self::Hello { .. }
                | Self::Auth { .. }
                | Self::Claim { .. }
                | Self::ClaimAuthorized { .. }
                | Self::Admin { .. }
                | Self::MailboxHello { .. }
                | Self::MailboxCreate { .. }
                | Self::MailboxCreateAuthorized { .. }
                | Self::MailboxDeposit { .. }
                | Self::MailboxAuth { .. }
                | Self::CheckpointHello { .. }
        )
    }
}

impl Frame for RelayRequest {
    const LABEL: &'static str = "relay request";

    fn validate(&self) -> Result<(), String> {
        match self {
            Self::Hello { space, .. } => check_hex("relay space", space, SPACE_TEXT_LENGTH),
            Self::Auth { signature, .. } => {
                check_fixed_text("relay signature", signature, SIGNATURE_TEXT_LENGTH)
            }
            Self::Claim {
                access_key,
                admins,
                signer,
                signature,
                ..
            } => check_claim(access_key, admins, signer, signature),
            Self::ClaimAuthorized {
                claimant,
                claimant_signer,
                claimant_signature,
                access_key,
                admins,
                signer,
                signature,
                ..
            } => {
                check_hex("relay space", claimant, SPACE_TEXT_LENGTH)?;
                check_fixed_text("relay admin key", claimant_signer, KEY_TEXT_LENGTH)?;
                check_fixed_text("relay signature", claimant_signature, SIGNATURE_TEXT_LENGTH)?;
                check_claim(access_key, admins, signer, signature)
            }
            Self::Admin {
                action,
                signer,
                signature,
                ..
            } => {
                if let RelayAdminAction::AddKey { key } | RelayAdminAction::RemoveKey { key } =
                    action
                {
                    check_fixed_text("relay admin key", key, KEY_TEXT_LENGTH)?;
                }
                if let RelayAdminAction::RelayEpochRepair {
                    epoch,
                    access_key,
                    entry,
                    revoked_through,
                    ..
                } = action
                {
                    check_fixed_text("relay access key", access_key, KEY_TEXT_LENGTH)?;
                    if let Some(entry) = entry {
                        check_bounded_text("relay epoch entry", entry, MAX_ENTRY_TEXT_BYTES)?;
                    }
                    if revoked_through >= epoch {
                        return Err("relay epoch repair revokes its own epoch".to_string());
                    }
                }
                check_fixed_text("relay admin key", signer, KEY_TEXT_LENGTH)?;
                check_fixed_text("relay signature", signature, SIGNATURE_TEXT_LENGTH)
            }
            Self::State | Self::Epochs { .. } => Ok(()),
            Self::Push { records } => {
                if records.is_empty() || records.len() > MAX_RELAY_PAGE_RECORDS {
                    return Err("relay page has an invalid record count".to_string());
                }
                let mut total = 0usize;
                for record in records {
                    check_bounded_text("relay record", record, MAX_RECORD_TEXT_BYTES)?;
                    total = total.saturating_add(record.len());
                }
                if total > base64_length(RELAY_PAGE_BYTES) {
                    return Err("relay page is too large".to_string());
                }
                Ok(())
            }
            Self::Pull { have } => check_vector(have),
            Self::Wait {
                have,
                authorization_after,
                proposals_after,
            } => {
                authorization::check_position(*authorization_after)?;
                if let Some(after) = proposals_after {
                    proposal::check_position(*after)?;
                }
                check_vector(have)
            }
            Self::ProposalDeposit { proof, records } => {
                if let Some(proof) = proof {
                    proof.validate()?;
                }
                proposal::check_deposit(records)
            }
            Self::ProposalPull {
                proof,
                after,
                handled,
            } => {
                proof.validate()?;
                proposal::check_position(*after)?;
                proposal::check_handled(handled)
            }
            Self::HeadPut { proof, record } => {
                proof.validate()?;
                head::check_record(record)
            }
            Self::HeadGet { id } => head::check_id(id),
            Self::AuthorizationPush {
                signer,
                signature,
                records,
            } => {
                check_fixed_text("relay admin key", signer, KEY_TEXT_LENGTH)?;
                check_fixed_text("relay signature", signature, SIGNATURE_TEXT_LENGTH)?;
                authorization::check_push(records)
            }
            Self::AuthorizationPull { after } => authorization::check_position(*after),
            Self::RegisterEpoch {
                access_key,
                entry,
                signature,
                ..
            } => {
                check_fixed_text("relay access key", access_key, KEY_TEXT_LENGTH)?;
                check_bounded_text("relay epoch entry", entry, MAX_ENTRY_TEXT_BYTES)?;
                check_fixed_text("relay signature", signature, SIGNATURE_TEXT_LENGTH)
            }
            Self::AssetQuery { assets } => {
                if assets.is_empty() || assets.len() > MAX_RELAY_ASSET_QUERY {
                    return Err("relay asset query has an invalid size".to_string());
                }
                for asset in assets {
                    check_hex("relay asset", asset, ASSET_TEXT_LENGTH)?;
                }
                Ok(())
            }
            Self::AssetPut { chunk } => {
                check_bounded_text("relay asset chunk", chunk, MAX_CHUNK_TEXT_BYTES)
            }
            Self::AssetGet { asset, .. } => check_hex("relay asset", asset, ASSET_TEXT_LENGTH),
            Self::MailboxHello { mailbox, .. } => {
                check_hex("relay mailbox", mailbox, MAILBOX_TEXT_LENGTH)
            }
            Self::MailboxCreate {
                owner_key,
                signature,
                ..
            } => {
                check_fixed_text("relay mailbox owner key", owner_key, KEY_TEXT_LENGTH)?;
                check_fixed_text("relay signature", signature, SIGNATURE_TEXT_LENGTH)
            }
            Self::MailboxCreateAuthorized {
                claimant,
                claimant_signer,
                claimant_signature,
                owner_key,
                signature,
            } => {
                check_hex("relay space", claimant, SPACE_TEXT_LENGTH)?;
                check_fixed_text("relay admin key", claimant_signer, KEY_TEXT_LENGTH)?;
                check_fixed_text("relay signature", claimant_signature, SIGNATURE_TEXT_LENGTH)?;
                check_fixed_text("relay mailbox owner key", owner_key, KEY_TEXT_LENGTH)?;
                check_fixed_text("relay signature", signature, SIGNATURE_TEXT_LENGTH)
            }
            Self::MailboxDeposit { message } => check_bounded_text(
                "relay mailbox message",
                message,
                MAX_MAILBOX_MESSAGE_TEXT_BYTES,
            ),
            Self::MailboxAuth { signature } => {
                check_fixed_text("relay signature", signature, SIGNATURE_TEXT_LENGTH)
            }
            Self::MailboxPoll { .. } | Self::MailboxAck { .. } | Self::MailboxRemove => Ok(()),
            Self::CheckpointOffer {
                locator,
                secret_digest,
                size,
                digest,
            } => {
                check_fixed_text("relay checkpoint locator", locator, CHECKPOINT_TEXT_LENGTH)?;
                check_fixed_text(
                    "relay checkpoint secret digest",
                    secret_digest,
                    CHECKPOINT_TEXT_LENGTH,
                )?;
                check_fixed_text("relay checkpoint digest", digest, CHECKPOINT_TEXT_LENGTH)?;
                if *size == 0 || *size > super::MAX_SYNC_CHECKPOINT_BYTES {
                    return Err("relay checkpoint size is out of bounds".to_string());
                }
                Ok(())
            }
            Self::CheckpointPut { locator, data, .. } => {
                check_fixed_text("relay checkpoint locator", locator, CHECKPOINT_TEXT_LENGTH)?;
                check_bounded_text("relay checkpoint chunk", data, CHECKPOINT_CHUNK_TEXT_BYTES)
            }
            Self::CheckpointHello {
                locator, secret, ..
            } => {
                check_fixed_text("relay checkpoint locator", locator, CHECKPOINT_TEXT_LENGTH)?;
                check_fixed_text("relay checkpoint secret", secret, CHECKPOINT_TEXT_LENGTH)
            }
            Self::CheckpointGet { .. } => Ok(()),
        }
    }
}

/// Why a relay refused a request.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RelayRefusalCode {
    /// The protocol version differs from [`RELAY_PROTOCOL_VERSION`].
    Version,
    /// The request is malformed or not allowed in the connection's state.
    BadRequest,
    /// The relay holds no space with this id.
    UnknownSpace,
    /// The space was already claimed.
    SpaceExists,
    /// The request needs an authenticated connection.
    Unauthenticated,
    /// The credential's epoch is older than the space's current epoch, or no longer known.
    StaleEpoch,
    /// The credential's epoch is newer than any registered epoch, or not the next one.
    UnknownEpoch,
    /// The access signature does not verify.
    Authentication,
    /// The setup token is unknown, expired, or already used.
    Token,
    /// The admin signature does not verify or the signer is not an admin.
    AdminSignature,
    /// The admin counter is not above the last accepted counter.
    AdminCounter,
    /// The admin set change is not allowed.
    AdminSet,
    /// A record or chunk does not parse or names another space or epoch.
    BadRecord,
    /// The space already holds the most writers it may.
    WriterLimit,
    /// The requested item is not stored.
    NotFound,
    /// An asset chunk disagrees with the stored chunks of the asset.
    AssetMismatch,
    /// The relay is at its connection budget.
    Busy,
    /// The relay holds no mailbox with this id, or holds no mailboxes at all.
    UnknownMailbox,
    /// A mailbox with this id already exists.
    MailboxExists,
    /// The mailbox, or this source's share of it, is at its quota.
    MailboxFull,
    /// The source sent requests faster than the relay allows.
    RateLimited,
    /// The relay holds no complete checkpoint under this locator for this secret, or holds
    /// no checkpoints at all.
    UnknownCheckpoint,
    /// The relay, or the space's share of it, holds as many checkpoints or bytes as it may.
    CheckpointFull,
    /// The claimant already claimed as many spaces and mailboxes as it may, or the relay takes
    /// no authorized claims.
    ClaimLimit,
    /// The space's authorization record lane holds as many records or bytes as it may.
    AuthorizationFull,
    /// The unattributed part of the space's proposal lane holds as much as it may.
    ProposalsFull,
}

/// What happened to one pushed record.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RelayPushOutcome {
    /// The record was stored.
    Stored,
    /// The same record was already stored.
    Duplicate,
    /// A different record already holds the writer's sequence.
    SlotTaken,
    /// Earlier records of the writer are missing.
    Gap,
    /// The sequence is below the writer's floor; retention already trimmed it.
    Trimmed,
}

/// What happened to one stored asset chunk.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RelayAssetOutcome {
    /// The chunk was stored.
    Stored,
    /// The same chunk was already stored.
    Duplicate,
    /// A different chunk already holds the index.
    SlotTaken,
}

/// What happened to one mailbox deposit.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RelayDepositOutcome {
    /// The message was stored.
    Stored,
    /// The same message is already stored or was recently acknowledged.
    Duplicate,
}

/// One message of a mailbox poll page.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct RelayMailboxEntry {
    /// The relay's sequence of the message in the mailbox.
    pub seq: u64,
    /// The sealed message as deposited.
    pub message: String,
    /// When the relay stored the message, by its own clock. The mailbox owner bounds it by its
    /// own clock before judging anything by it.
    pub stored_at_ms: u64,
}

/// The stored sequence range of one writer: records `floor` up to `next - 1`.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct RelayWriterRange {
    /// Writer id in hexadecimal.
    pub writer: String,
    /// Lowest stored sequence; earlier records were trimmed.
    pub floor: u64,
    /// Sequence the writer's next record takes.
    pub next: u64,
}

/// A registered key epoch entry.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct RelayEpochEntry {
    /// Epoch the entry introduced.
    pub epoch: u32,
    /// The key epoch authorization entry as the registering device sent it.
    pub entry: String,
}

/// A response a relay sends to a device.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum RelayResponse {
    /// Accepts the hello.
    Welcome { protocol_version: u16 },
    /// Accepts the credential. A stale connection, one below the current epoch, may pull, read
    /// key epochs, and wait, but may not write or read the space state.
    Authenticated {
        epoch: u32,
        current_epoch: u32,
        stale: bool,
        /// The release version the relay binary runs, absent from builds made outside a release.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        server_version: Option<String>,
    },
    /// The space was created.
    Claimed { epoch: u32 },
    /// The admin command ran.
    AdminApplied { counter: u64 },
    /// State of the space.
    State {
        current_epoch: u32,
        /// SHA-256 of the current epoch's key epoch entry, when the relay holds one.
        entry_digest: Option<String>,
        writers: Vec<RelayWriterRange>,
        stored_bytes: u64,
        quota_bytes: u64,
        admins: Vec<String>,
        admin_counter: u64,
        /// The admin whose epoch repairs the relay takes; `None` while every admin's are.
        epoch_holder: Option<Box<RelayEpochHolder>>,
    },
    /// What an admin's epoch read asked for.
    EpochState {
        current_epoch: u32,
        /// The entry of the epoch asked for, when the relay holds one.
        entry: Option<String>,
        admins: Vec<String>,
        admin_counter: u64,
        epoch_holder: Option<RelayEpochHolder>,
    },
    /// One outcome per pushed record, in order.
    Pushed { outcomes: Vec<RelayPushOutcome> },
    /// Records after the requested vector.
    Records {
        records: Vec<String>,
        /// Writers whose next wanted record was trimmed, with their current floor as `seq`.
        behind_floor: Vec<SyncSeq>,
        more: bool,
    },
    /// Whether records arrived before the wait timed out.
    Waited { ready: bool },
    /// Key epoch entries after the requested epoch.
    Epochs {
        current_epoch: u32,
        entries: Vec<RelayEpochEntry>,
        more: bool,
    },
    /// The epoch was registered and is now current.
    EpochRegistered { epoch: u32 },
    /// Assets the relay holds completely.
    AssetPresence { assets: Vec<String> },
    /// Outcome of an asset chunk put.
    AssetStored { outcome: RelayAssetOutcome },
    /// One sealed asset chunk.
    AssetChunk { chunk: String },
    /// The mailbox was created.
    MailboxCreated,
    /// Outcome of a mailbox deposit.
    MailboxDeposited { outcome: RelayDepositOutcome },
    /// Accepts the mailbox owner credential.
    MailboxAuthenticated,
    /// Messages after the polled sequence, oldest first.
    MailboxMessages {
        messages: Vec<RelayMailboxEntry>,
        more: bool,
    },
    /// Messages up to `through` were dropped.
    MailboxAcknowledged { through: u64 },
    /// The mailbox was removed.
    MailboxRemoved,
    /// The checkpoint offer was recorded and its bytes may be put.
    CheckpointOffered,
    /// The chunk was stored; `complete` once every byte of the checkpoint is.
    CheckpointStored { complete: bool },
    /// The fetch secret opened the checkpoint of this `size` and SHA-256 `digest`.
    CheckpointOpened { size: u64, digest: String },
    /// One chunk of the opened checkpoint. After the last one the relay no longer holds it.
    CheckpointChunk { data: String },
    /// Every pushed authorization record is stored.
    AuthorizationStored,
    /// A page of the authorization record lane.
    AuthorizationRecords { page: RelayAuthorizationPage },
    /// Every deposited proposal is stored.
    ProposalsStored,
    /// A page of the proposal lane.
    Proposals { page: RelayProposalPage },
    /// The log head is stored.
    HeadStored,
    /// The asked log head, sealed.
    Head { record: String },
    /// The request was refused.
    Refused {
        code: RelayRefusalCode,
        message: String,
        /// For [`RelayRefusalCode::AdminCounter`], the lowest counter the relay accepts next, so
        /// an admin that lost track can sign again. It is replay state, not a secret.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        next_counter: Option<u64>,
        /// For [`RelayRefusalCode::Version`], the versions the relay reads, so the device can tell
        /// which side needs an update. A version refusal without it is malformed.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        supported: Option<RelayVersions>,
    },
}

/// The window of relay protocol versions one side reads.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayVersions {
    pub minimum: u16,
    pub current: u16,
}

impl From<VersionWindow> for RelayVersions {
    fn from(window: VersionWindow) -> Self {
        Self {
            minimum: window.minimum,
            current: window.current,
        }
    }
}

/// Checks a relay protocol version against [`RELAY_PROTOCOL`].
pub fn check_relay_version(version: u16) -> Result<(), VersionGap> {
    RELAY_PROTOCOL.check(RELAY_PROTOCOL_FAMILY, version)
}

/// Which side needs an update when a relay that reads `relay` refused this build's version.
pub fn relay_refusal_side(relay: RelayVersions) -> OlderSide {
    if RELAY_PROTOCOL.current < relay.minimum {
        OlderSide::Local
    } else {
        OlderSide::Remote
    }
}

impl RelayResponse {
    /// A refusal with a message cut to its bound.
    pub fn refused(code: RelayRefusalCode, message: &str) -> Self {
        Self::Refused {
            code,
            message: bounded_refusal_message(message),
            next_counter: None,
            supported: None,
        }
    }

    /// The refusal of a version outside [`RELAY_PROTOCOL`], naming both versions and the
    /// relay's window.
    pub fn version_refused(gap: &VersionGap) -> Self {
        Self::Refused {
            code: RelayRefusalCode::Version,
            message: bounded_refusal_message(&gap.to_string()),
            next_counter: None,
            supported: Some(RELAY_PROTOCOL.into()),
        }
    }

    /// A refusal of an admin counter that is not above `last_counter`, naming the next counter
    /// the relay accepts.
    pub fn stale_admin_counter(last_counter: u64) -> Self {
        Self::Refused {
            code: RelayRefusalCode::AdminCounter,
            message: "admin counter was already used".to_string(),
            next_counter: Some(last_counter.saturating_add(1)),
            supported: None,
        }
    }
}

/// `message` cut to [`MAX_RELAY_REFUSAL_MESSAGE_BYTES`] on a character boundary.
fn bounded_refusal_message(message: &str) -> String {
    let mut end = message.len().min(MAX_RELAY_REFUSAL_MESSAGE_BYTES);
    while !message.is_char_boundary(end) {
        end -= 1;
    }
    message[..end].to_string()
}

fn check_admin_state(admins: &[String], holder: Option<&RelayEpochHolder>) -> Result<(), String> {
    if admins.len() > MAX_RELAY_ADMIN_KEYS {
        return Err("relay state has too many admins".to_string());
    }
    for admin in admins.iter().chain(holder.map(|holder| &holder.key)) {
        check_fixed_text("relay admin key", admin, KEY_TEXT_LENGTH)?;
    }
    Ok(())
}

impl Frame for RelayResponse {
    const LABEL: &'static str = "relay response";

    fn validate(&self) -> Result<(), String> {
        match self {
            Self::Authenticated { server_version, .. } => server_version
                .as_deref()
                .map_or(Ok(()), super::validate_app_version),
            Self::Welcome { .. }
            | Self::Claimed { .. }
            | Self::AdminApplied { .. }
            | Self::Waited { .. }
            | Self::EpochRegistered { .. }
            | Self::AssetStored { .. }
            | Self::MailboxCreated
            | Self::MailboxDeposited { .. }
            | Self::MailboxAuthenticated
            | Self::MailboxAcknowledged { .. }
            | Self::MailboxRemoved
            | Self::CheckpointOffered
            | Self::CheckpointStored { .. }
            | Self::AuthorizationStored
            | Self::ProposalsStored
            | Self::HeadStored => Ok(()),
            Self::Head { record } => head::check_record(record),
            Self::AuthorizationRecords { page } => page.validate(),
            Self::Proposals { page } => page.validate(),
            Self::CheckpointOpened { size, digest } => {
                check_fixed_text("relay checkpoint digest", digest, CHECKPOINT_TEXT_LENGTH)?;
                if *size == 0 || *size > super::MAX_SYNC_CHECKPOINT_BYTES {
                    return Err("relay checkpoint size is out of bounds".to_string());
                }
                Ok(())
            }
            Self::CheckpointChunk { data } => {
                check_bounded_text("relay checkpoint chunk", data, CHECKPOINT_CHUNK_TEXT_BYTES)
            }
            Self::MailboxMessages { messages, .. } => {
                if messages.len() > MAX_RELAY_MAILBOX_PAGE_MESSAGES {
                    return Err("relay mailbox page has too many messages".to_string());
                }
                for entry in messages {
                    check_bounded_text(
                        "relay mailbox message",
                        &entry.message,
                        MAX_MAILBOX_MESSAGE_TEXT_BYTES,
                    )?;
                }
                Ok(())
            }
            Self::State {
                entry_digest,
                writers,
                admins,
                epoch_holder,
                ..
            } => {
                check_admin_state(admins, epoch_holder.as_deref())?;
                if let Some(digest) = entry_digest {
                    check_fixed_text("relay epoch entry digest", digest, DIGEST_TEXT_LENGTH)?;
                }
                if writers.len() > MAX_WRITERS_PER_SPACE {
                    return Err("relay state has too many writers".to_string());
                }
                for range in writers {
                    check_hex("relay writer", &range.writer, WRITER_TEXT_LENGTH)?;
                }
                Ok(())
            }
            Self::EpochState {
                entry,
                admins,
                epoch_holder,
                ..
            } => {
                if let Some(entry) = entry {
                    check_bounded_text("relay epoch entry", entry, MAX_ENTRY_TEXT_BYTES)?;
                }
                check_admin_state(admins, epoch_holder.as_ref())
            }
            Self::Pushed { outcomes } => {
                if outcomes.len() > MAX_RELAY_PAGE_RECORDS {
                    return Err("relay push outcome has too many records".to_string());
                }
                Ok(())
            }
            Self::Records {
                records,
                behind_floor,
                ..
            } => {
                if records.len() > MAX_RELAY_PAGE_RECORDS {
                    return Err("relay page has too many records".to_string());
                }
                let mut total = 0usize;
                for record in records {
                    check_bounded_text("relay record", record, MAX_RECORD_TEXT_BYTES)?;
                    total = total.saturating_add(record.len());
                }
                if total > base64_length(RELAY_PAGE_BYTES) {
                    return Err("relay page is too large".to_string());
                }
                check_vector(behind_floor)
            }
            Self::Epochs { entries, .. } => {
                let mut total = 0usize;
                for entry in entries {
                    check_bounded_text("relay epoch entry", &entry.entry, MAX_ENTRY_TEXT_BYTES)?;
                    total = total.saturating_add(entry.entry.len());
                }
                if total > MAX_ENTRY_TEXT_BYTES.max(base64_length(RELAY_PAGE_BYTES)) {
                    return Err("relay epoch page is too large".to_string());
                }
                Ok(())
            }
            Self::AssetPresence { assets } => {
                if assets.len() > MAX_RELAY_ASSET_QUERY {
                    return Err("relay asset presence is too large".to_string());
                }
                for asset in assets {
                    check_hex("relay asset", asset, ASSET_TEXT_LENGTH)?;
                }
                Ok(())
            }
            Self::AssetChunk { chunk } => {
                check_bounded_text("relay asset chunk", chunk, MAX_CHUNK_TEXT_BYTES)
            }
            Self::Refused {
                code,
                message,
                supported,
                ..
            } => {
                if message.len() > MAX_RELAY_REFUSAL_MESSAGE_BYTES {
                    return Err("relay refusal message is too long".to_string());
                }
                if *code == RelayRefusalCode::Version && supported.is_none() {
                    return Err("relay version refusal names no version window".to_string());
                }
                Ok(())
            }
        }
    }
}

/// A one-time secret that lets an admin claim a space on a relay. Its `Debug` output is redacted.
#[derive(Clone, PartialEq, Eq)]
pub struct RelaySetupToken([u8; RELAY_SETUP_TOKEN_BYTES]);

impl RelaySetupToken {
    /// Draws a fresh token from the system random source.
    pub fn generate() -> Result<Self, String> {
        let mut bytes = [0u8; RELAY_SETUP_TOKEN_BYTES];
        ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut bytes)
            .map_err(|_| "generate relay setup token".to_string())?;
        Ok(Self(bytes))
    }

    /// Wraps raw token bytes.
    pub const fn from_bytes(bytes: [u8; RELAY_SETUP_TOKEN_BYTES]) -> Self {
        Self(bytes)
    }

    /// Parses the wire form.
    pub fn from_text(text: &str) -> Result<Self, String> {
        decode_relay_fixed::<RELAY_SETUP_TOKEN_BYTES>("relay setup token", text).map(Self)
    }

    /// Raw token bytes.
    pub const fn as_bytes(&self) -> &[u8; RELAY_SETUP_TOKEN_BYTES] {
        &self.0
    }

    /// Wire form for a claim request.
    pub fn to_text(&self) -> String {
        encode_relay_bytes(&self.0)
    }
}

impl fmt::Debug for RelaySetupToken {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("RelaySetupToken(<redacted>)")
    }
}

impl Serialize for RelaySetupToken {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_text())
    }
}

impl<'de> Deserialize<'de> for RelaySetupToken {
    /// Reads the wire text, refusing any length other than the token's before decoding.
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::from_text(&text).map_err(serde::de::Error::custom)
    }
}

/// What a relay operator hands to an admin device: where the relay listens, how to pin its TLS
/// certificate, and the one-time token that claims a space.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelaySetupCode {
    /// Addresses as `host:port`, from 1 to [`MAX_SERVER_ENDPOINTS`].
    pub endpoints: Vec<String>,
    /// SHA-256 of the relay's DER certificate.
    pub certificate_fingerprint: [u8; TLS_FINGERPRINT_BYTES],
    /// One-time claim token.
    pub token: RelaySetupToken,
}

impl RelaySetupCode {
    fn validate(&self) -> Result<(), String> {
        if self.endpoints.is_empty() || self.endpoints.len() > MAX_SERVER_ENDPOINTS {
            return Err("relay setup code has an invalid endpoint count".to_string());
        }
        for endpoint in &self.endpoints {
            if !ganbaru_sync_contracts::authorization::validate_server_endpoint(endpoint) {
                return Err("relay setup code has an invalid endpoint".to_string());
            }
        }
        Ok(())
    }

    /// Binary form carried by the QR code.
    pub fn to_bytes(&self) -> Result<Vec<u8>, String> {
        self.validate()?;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(RELAY_SETUP_MAGIC);
        bytes.push(RELAY_SETUP_VERSION);
        bytes.extend_from_slice(&self.certificate_fingerprint);
        bytes.extend_from_slice(self.token.as_bytes());
        bytes.push(u8::try_from(self.endpoints.len()).map_err(|_| "too many endpoints")?);
        for endpoint in &self.endpoints {
            bytes.push(u8::try_from(endpoint.len()).map_err(|_| "endpoint is too long")?);
            bytes.extend_from_slice(endpoint.as_bytes());
        }
        Ok(bytes)
    }

    /// Parses the binary form.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let invalid = || "relay setup code is invalid".to_string();
        let rest = bytes.strip_prefix(RELAY_SETUP_MAGIC).ok_or_else(invalid)?;
        let (&version, rest) = rest.split_first().ok_or_else(invalid)?;
        if version != RELAY_SETUP_VERSION {
            return Err("relay setup code uses an unsupported version".to_string());
        }
        let (fingerprint, rest) = rest
            .split_first_chunk::<TLS_FINGERPRINT_BYTES>()
            .ok_or_else(invalid)?;
        let (token, rest) = rest
            .split_first_chunk::<RELAY_SETUP_TOKEN_BYTES>()
            .ok_or_else(invalid)?;
        let (&count, mut rest) = rest.split_first().ok_or_else(invalid)?;
        if count == 0 || usize::from(count) > MAX_SERVER_ENDPOINTS {
            return Err(invalid());
        }
        let mut endpoints = Vec::with_capacity(usize::from(count));
        for _ in 0..count {
            let (&length, tail) = rest.split_first().ok_or_else(invalid)?;
            let length = usize::from(length);
            if tail.len() < length {
                return Err(invalid());
            }
            let (endpoint, tail) = tail.split_at(length);
            let endpoint = std::str::from_utf8(endpoint).map_err(|_| invalid())?;
            endpoints.push(endpoint.to_string());
            rest = tail;
        }
        if !rest.is_empty() {
            return Err(invalid());
        }
        let code = Self {
            endpoints,
            certificate_fingerprint: *fingerprint,
            token: RelaySetupToken(*token),
        };
        code.validate()?;
        Ok(code)
    }

    /// Text form an admin can paste.
    pub fn to_text(&self) -> Result<String, String> {
        Ok(format!(
            "{RELAY_SETUP_TEXT_PREFIX}{}",
            encode_relay_bytes(&self.to_bytes()?)
        ))
    }

    /// Parses the text form.
    pub fn from_text(text: &str) -> Result<Self, String> {
        let encoded = text
            .trim()
            .strip_prefix(RELAY_SETUP_TEXT_PREFIX)
            .ok_or_else(|| "relay setup code is invalid".to_string())?;
        let max_bytes = 4
            + 1
            + TLS_FINGERPRINT_BYTES
            + RELAY_SETUP_TOKEN_BYTES
            + 1
            + MAX_SERVER_ENDPOINTS * (1 + usize::from(u8::MAX));
        let bytes = decode_relay_bytes("relay setup code", encoded, max_bytes)?;
        Self::from_bytes(&bytes)
    }
}

/// Compares two byte strings in time that depends only on their lengths.
pub fn constant_time_equal(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let difference = left
        .iter()
        .zip(right)
        .fold(0u8, |difference, (left, right)| difference | (left ^ right));
    std::hint::black_box(difference) == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{read_frame, write_frame};
    use ganbaru_sync_contracts::{AdminKeyPair, SpaceKey};
    use tokio::io::AsyncWriteExt;

    fn binding() -> RelayBinding {
        RelayBinding {
            exporter: [7; RELAY_EXPORTER_BYTES],
            space: SpaceId::from_bytes([3; 16]),
        }
    }

    #[tokio::test]
    async fn relay_frames_round_trip_through_the_generic_codec() {
        let request = RelayRequest::Push {
            records: vec![encode_relay_bytes(&[1, 2, 3]), encode_relay_bytes(&[4; 90])],
        };
        let (mut client, mut server) = tokio::io::duplex(64 * 1024);
        write_frame(&mut client, &request).await.unwrap();
        let received: RelayRequest = read_frame(&mut server, super::super::MAX_CONTROL_BYTES)
            .await
            .unwrap();
        assert_eq!(received, request);
    }

    #[tokio::test]
    async fn oversized_and_empty_frames_are_refused_before_reading_the_body() {
        let (mut client, mut server) = tokio::io::duplex(1024);
        let limit = u32::try_from(super::super::MAX_UNAUTHENTICATED_CONTROL_BYTES).unwrap();
        client.write_u32(limit + 1).await.unwrap();
        let error = read_frame::<_, RelayRequest>(
            &mut server,
            super::super::MAX_UNAUTHENTICATED_CONTROL_BYTES,
        )
        .await
        .unwrap_err();
        assert!(error.contains("invalid size"), "{error}");

        let (mut client, mut server) = tokio::io::duplex(1024);
        client.write_u32(0).await.unwrap();
        let error = read_frame::<_, RelayRequest>(&mut server, 1024)
            .await
            .unwrap_err();
        assert!(error.contains("invalid size"), "{error}");
    }

    #[tokio::test]
    async fn invalid_fields_are_refused_on_write_and_read() {
        let bad = RelayRequest::Hello {
            protocol_version: RELAY_PROTOCOL_VERSION,
            space: "ZZ".to_string(),
        };
        let (mut client, mut server) = tokio::io::duplex(1024);
        assert!(write_frame(&mut client, &bad).await.is_err());

        let json = serde_json::to_vec(&bad).unwrap();
        client
            .write_u32(u32::try_from(json.len()).unwrap())
            .await
            .unwrap();
        client.write_all(&json).await.unwrap();
        let error = read_frame::<_, RelayRequest>(&mut server, 1024)
            .await
            .unwrap_err();
        assert!(error.contains("relay space is invalid"), "{error}");
    }

    #[test]
    fn push_pages_are_bounded_by_count_and_size() {
        let empty = RelayRequest::Push { records: vec![] };
        assert!(empty.validate().is_err());
        let too_many = RelayRequest::Push {
            records: vec!["AA".to_string(); MAX_RELAY_PAGE_RECORDS + 1],
        };
        assert!(too_many.validate().is_err());
        let large = "A".repeat(MAX_RECORD_TEXT_BYTES);
        let too_large = RelayRequest::Push {
            records: vec![large.clone(), large],
        };
        assert!(too_large.validate().is_err());
        let not_base64 = RelayRequest::Push {
            records: vec!["a+b".to_string()],
        };
        assert!(not_base64.validate().is_err());
    }

    #[test]
    fn signatures_bind_the_exporter_space_and_command() {
        let key = SpaceKey::generate(4).unwrap();
        let space = binding().space;
        let access = key.relay_access_key(&space).unwrap();
        let signature = access.sign(RELAY_AUTH_DOMAIN, &binding().auth_payload(4));
        let public = access.public_key();
        assert!(public.verify(RELAY_AUTH_DOMAIN, &binding().auth_payload(4), &signature));
        assert!(!public.verify(RELAY_AUTH_DOMAIN, &binding().auth_payload(5), &signature));
        let other = RelayBinding {
            exporter: [8; RELAY_EXPORTER_BYTES],
            ..binding()
        };
        assert!(!public.verify(RELAY_AUTH_DOMAIN, &other.auth_payload(4), &signature));
        assert!(!public.verify(RELAY_EPOCH_DOMAIN, &binding().auth_payload(4), &signature));

        let (_, admin) = AdminKeyPair::generate().unwrap();
        let added = admin.public_key();
        let add = binding().admin_payload(2, &RelayAdminCommand::AddKey(&added));
        let remove = binding().admin_payload(2, &RelayAdminCommand::RemoveKey(&added));
        let later = binding().admin_payload(3, &RelayAdminCommand::AddKey(&added));
        assert_ne!(add, remove);
        assert_ne!(add, later);

        let next = SpaceKey::generate(5)
            .unwrap()
            .relay_access_key(&space)
            .unwrap()
            .public_key();
        let repair = |counter: u64, epoch: u32, access_key| {
            binding().admin_payload(
                counter,
                &RelayAdminCommand::RelayEpochRepair {
                    epoch,
                    access_key,
                    direction: RelayRepairDirection::Keep,
                    entry: None,
                    revoked_through: 0,
                },
            )
        };
        let directed = |direction, entry, revoked_through| {
            binding().admin_payload(
                2,
                &RelayAdminCommand::RelayEpochRepair {
                    epoch: 5,
                    access_key: &next,
                    direction,
                    entry,
                    revoked_through,
                },
            )
        };
        let closing =
            |entry, revoked_through| directed(RelayRepairDirection::Keep, entry, revoked_through);
        for other in [RelayRepairDirection::Lower, RelayRepairDirection::Raise] {
            assert_ne!(closing(None, 0), directed(other, None, 0));
        }
        let reading = |epoch| binding().admin_payload(2, &RelayAdminCommand::EpochRead { epoch });
        let holding = |term| binding().admin_payload(2, &RelayAdminCommand::HoldEpochs { term });
        assert_ne!(reading(1), reading(2));
        assert_ne!(holding(1), holding(2));
        assert_ne!(reading(1), holding(1));
        let with_entry = closing(Some(&b"entry"[..]), 0);
        assert_ne!(with_entry, closing(None, 0));
        assert_ne!(with_entry, closing(Some(&b"other"[..]), 0));
        assert_ne!(with_entry, closing(Some(&b"entry"[..]), 4));
        assert_ne!(closing(None, 0), closing(None, 4));
        let repaired = repair(2, 5, &next);
        assert_ne!(repaired, repair(2, 4, &next));
        assert_ne!(repaired, repair(2, 5, &public));
        assert_ne!(repaired, repair(3, 5, &next));
        assert_ne!(
            repaired,
            binding().admin_payload(2, &RelayAdminCommand::Wipe)
        );
        assert_ne!(
            repaired,
            other.admin_payload(
                2,
                &RelayAdminCommand::RelayEpochRepair {
                    epoch: 5,
                    access_key: &next,
                    direction: RelayRepairDirection::Keep,
                    entry: None,
                    revoked_through: 0,
                }
            )
        );
    }

    #[test]
    fn authorized_claims_bind_every_field_of_the_new_space() {
        let access = |epoch| {
            SpaceKey::generate(epoch)
                .unwrap()
                .relay_access_key(&binding().space)
                .unwrap()
                .public_key()
        };
        let admin = || AdminKeyPair::generate().unwrap().1.public_key();
        let (first, second) = (access(1), access(1));
        let admins = [admin(), admin()];
        let claimant = SpaceId::from_bytes([9; 16]);
        let claim = RelayAuthorizedClaim {
            claimant: &claimant,
            epoch: 1,
            access_key: &first,
            admins: &admins,
            counter: 1,
        };
        let payload = binding().authorized_claim_payload(&claim);
        let changed = [
            RelayAuthorizedClaim {
                claimant: &binding().space,
                ..claim
            },
            RelayAuthorizedClaim { epoch: 2, ..claim },
            RelayAuthorizedClaim {
                access_key: &second,
                ..claim
            },
            RelayAuthorizedClaim {
                admins: &admins[..1],
                ..claim
            },
            RelayAuthorizedClaim {
                counter: 2,
                ..claim
            },
        ];
        for other in &changed {
            assert_ne!(payload, binding().authorized_claim_payload(other));
        }
        for other in [
            RelayBinding {
                exporter: [8; RELAY_EXPORTER_BYTES],
                ..binding()
            },
            RelayBinding {
                space: SpaceId::from_bytes([4; 16]),
                ..binding()
            },
        ] {
            assert_ne!(payload, other.authorized_claim_payload(&claim));
        }
        let (_, signer) = AdminKeyPair::generate().unwrap();
        let signature = signer.sign(RELAY_CLAIM_DOMAIN, &payload);
        assert!(
            signer
                .public_key()
                .verify(RELAY_CLAIM_DOMAIN, &payload, &signature)
        );
        for domain in [RELAY_CLAIM_ADMIN_DOMAIN, RELAY_ADMIN_DOMAIN] {
            assert!(!signer.public_key().verify(domain, &payload, &signature));
        }
    }

    #[test]
    fn authorized_claims_validate_every_field_and_fit_an_unauthenticated_frame() {
        let key = || encode_relay_bytes(&[1; PUBLIC_KEY_BYTES]);
        let signature = || encode_relay_bytes(&[2; SIGNATURE_BYTES]);
        let wire = |claim: RelayRequest| serde_json::to_value(claim).unwrap();
        let valid = wire(RelayRequest::ClaimAuthorized {
            claimant: binding().space.to_hex(),
            claimant_signer: key(),
            claimant_signature: signature(),
            epoch: u32::MAX,
            access_key: key(),
            admins: vec![key(); MAX_RELAY_ADMIN_KEYS],
            counter: u64::MAX,
            signer: key(),
            signature: signature(),
        });
        let check = |value: serde_json::Value| {
            serde_json::from_value::<RelayRequest>(value)
                .map_err(|error| error.to_string())
                .and_then(|request| request.validate())
        };
        assert!(check(valid.clone()).is_ok());
        assert!(
            serde_json::to_vec(&valid).unwrap().len()
                <= super::super::MAX_UNAUTHENTICATED_CONTROL_BYTES
        );
        let bad = [
            ("claimant", serde_json::json!("ZZ")),
            (
                "claimant",
                serde_json::json!(format!("{}00", binding().space.to_hex())),
            ),
            ("claimant_signer", serde_json::json!("AAAA")),
            (
                "claimant_signature",
                serde_json::json!(format!("{}A", signature())),
            ),
            ("access_key", serde_json::json!("!".repeat(KEY_TEXT_LENGTH))),
            ("admins", serde_json::json!([])),
            (
                "admins",
                serde_json::json!(vec![key(); MAX_RELAY_ADMIN_KEYS + 1]),
            ),
            ("admins", serde_json::json!(["AAAA"])),
            ("signer", serde_json::json!("")),
            ("signature", serde_json::json!("AAAA")),
            ("epoch", serde_json::json!(-1)),
        ];
        for (field, value) in bad {
            let mut damaged = valid.clone();
            damaged[field] = value;
            assert!(check(damaged).is_err(), "{field}");
        }
    }

    #[test]
    fn epoch_repairs_validate_their_access_key_and_stale_counters_name_the_next_one() {
        let full = |access_key: String, entry, revoked_through| RelayRequest::Admin {
            action: RelayAdminAction::RelayEpochRepair {
                epoch: 3,
                access_key,
                direction: RelayRepairDirection::Lower,
                entry,
                revoked_through,
            },
            counter: 7,
            signer: encode_relay_bytes(&[1; PUBLIC_KEY_BYTES]),
            signature: encode_relay_bytes(&[2; SIGNATURE_BYTES]),
        };
        let repair = |access_key: String| full(access_key, None, 0);
        let key = encode_relay_bytes(&[3; PUBLIC_KEY_BYTES]);
        for (entry, revoked_through, accepted) in [
            (Some("AAEC".to_string()), 2, true),
            (None, 2, true),
            (None, 3, false),
            (None, u32::MAX, false),
            (Some(String::new()), 0, false),
            (Some("!!!!".to_string()), 0, false),
            (Some("A".repeat(MAX_ENTRY_TEXT_BYTES)), 0, true),
            (Some("A".repeat(MAX_ENTRY_TEXT_BYTES + 1)), 0, false),
        ] {
            assert_eq!(
                full(key.clone(), entry, revoked_through).validate().is_ok(),
                accepted
            );
        }
        assert!(
            repair(encode_relay_bytes(&[3; PUBLIC_KEY_BYTES]))
                .validate()
                .is_ok()
        );
        assert!(repair(encode_relay_bytes(&[3; 31])).validate().is_err());
        assert!(repair("!".repeat(KEY_TEXT_LENGTH)).validate().is_err());

        let refusal = RelayResponse::stale_admin_counter(9);
        let RelayResponse::Refused {
            code, next_counter, ..
        } = &refusal
        else {
            panic!("expected a refusal");
        };
        assert_eq!(*code, RelayRefusalCode::AdminCounter);
        assert_eq!(*next_counter, Some(10));
        let json = serde_json::to_string(&refusal).unwrap();
        assert_eq!(
            serde_json::from_str::<RelayResponse>(&json).unwrap(),
            refusal
        );
        let plain =
            serde_json::to_string(&RelayResponse::refused(RelayRefusalCode::Busy, "busy")).unwrap();
        assert!(!plain.contains("counter"), "{plain}");
    }

    #[test]
    fn setup_codes_round_trip_and_reject_damage() {
        let code = RelaySetupCode {
            endpoints: vec![
                "relay.example.org:43823".to_string(),
                "192.0.2.4:443".to_string(),
            ],
            certificate_fingerprint: [9; TLS_FINGERPRINT_BYTES],
            token: RelaySetupToken::generate().unwrap(),
        };
        let text = code.to_text().unwrap();
        assert!(text.starts_with(RELAY_SETUP_TEXT_PREFIX));
        assert_eq!(RelaySetupCode::from_text(&text).unwrap(), code);
        let bytes = code.to_bytes().unwrap();
        assert!(RelaySetupCode::from_bytes(&bytes[..bytes.len() - 1]).is_err());
        let mut trailing = bytes.clone();
        trailing.push(0);
        assert!(RelaySetupCode::from_bytes(&trailing).is_err());
        let mut version = bytes;
        version[4] = 2;
        assert!(RelaySetupCode::from_bytes(&version).is_err());
        assert!(RelaySetupCode::from_text("ganbaru-relay:").is_err());
        assert!(!format!("{code:?}").contains(&code.token.to_text()));
        let claim = RelayRequest::Claim {
            token: code.token.clone(),
            epoch: 1,
            access_key: encode_relay_bytes(&[1; PUBLIC_KEY_BYTES]),
            admins: vec![encode_relay_bytes(&[2; PUBLIC_KEY_BYTES])],
            counter: 1,
            signer: encode_relay_bytes(&[2; PUBLIC_KEY_BYTES]),
            signature: encode_relay_bytes(&[3; SIGNATURE_BYTES]),
        };
        assert!(!format!("{claim:?}").contains(&code.token.to_text()));
        let wire = serde_json::to_vec(&claim).unwrap();
        assert_eq!(
            serde_json::from_slice::<RelayRequest>(&wire).unwrap(),
            claim
        );
        let short = String::from_utf8(wire)
            .unwrap()
            .replace(&code.token.to_text(), "AAAA");
        assert!(serde_json::from_str::<RelayRequest>(&short).is_err());
    }

    #[test]
    fn refusal_messages_are_cut_at_a_character_boundary() {
        let message = "é".repeat(MAX_RELAY_REFUSAL_MESSAGE_BYTES);
        let RelayResponse::Refused { message, .. } =
            RelayResponse::refused(RelayRefusalCode::BadRequest, &message)
        else {
            panic!("expected a refusal");
        };
        assert!(message.len() <= MAX_RELAY_REFUSAL_MESSAGE_BYTES);
    }

    fn mailbox_binding() -> MailboxBinding {
        MailboxBinding {
            exporter: [7; RELAY_EXPORTER_BYTES],
            mailbox: MailboxId::from_bytes([0xab; MAILBOX_ID_BYTES]),
        }
    }

    #[test]
    fn mailbox_requests_validate_their_fields() {
        let mailbox = mailbox_binding().mailbox.to_hex();
        let hello = RelayRequest::MailboxHello {
            protocol_version: RELAY_PROTOCOL_VERSION,
            mailbox: mailbox.clone(),
        };
        assert!(hello.validate().is_ok());
        for bad in [
            mailbox.to_uppercase(),
            mailbox[..30].to_string(),
            format!("{mailbox}00"),
            String::new(),
        ] {
            let hello = RelayRequest::MailboxHello {
                protocol_version: RELAY_PROTOCOL_VERSION,
                mailbox: bad,
            };
            assert!(hello.validate().is_err());
        }
        assert!(decode_relay_mailbox(&mailbox.to_uppercase()).is_err());
        assert_eq!(
            decode_relay_mailbox(&mailbox).unwrap(),
            mailbox_binding().mailbox
        );

        let (_, owner) = ganbaru_sync_contracts::MailboxOwnerKeyPair::generate().unwrap();
        let signature = owner.sign(RELAY_MAILBOX_CREATE_DOMAIN, &mailbox_binding().payload());
        let create = RelayRequest::MailboxCreate {
            token: RelaySetupToken::generate().unwrap(),
            owner_key: encode_relay_bytes(owner.public_key().as_bytes()),
            signature: encode_relay_bytes(&signature),
        };
        assert!(create.validate().is_ok());
        let short_key = RelayRequest::MailboxCreate {
            token: RelaySetupToken::generate().unwrap(),
            owner_key: encode_relay_bytes(&[1; 31]),
            signature: encode_relay_bytes(&signature),
        };
        assert!(short_key.validate().is_err());
        let short_signature = RelayRequest::MailboxAuth {
            signature: encode_relay_bytes(&signature[..63]),
        };
        assert!(short_signature.validate().is_err());
        // An all-zero key has small order and is refused when parsed.
        assert!(decode_relay_mailbox_owner_key(&encode_relay_bytes(&[0; 32])).is_err());
        assert_eq!(
            decode_relay_mailbox_owner_key(&encode_relay_bytes(owner.public_key().as_bytes()))
                .unwrap(),
            owner.public_key()
        );
    }

    #[test]
    fn mailbox_deposits_are_bounded_and_fit_an_unauthenticated_frame() {
        let largest = encode_relay_bytes(&vec![9; MAX_MAILBOX_MESSAGE_BYTES]);
        let deposit = RelayRequest::MailboxDeposit {
            message: largest.clone(),
        };
        assert!(deposit.validate().is_ok());
        let encoded = serde_json::to_vec(&deposit).unwrap();
        assert!(encoded.len() <= super::super::MAX_UNAUTHENTICATED_CONTROL_BYTES);
        let too_large = RelayRequest::MailboxDeposit {
            message: encode_relay_bytes(&vec![9; MAX_MAILBOX_MESSAGE_BYTES + 1]),
        };
        assert!(too_large.validate().is_err());
        for bad in [String::new(), "a+b".to_string(), "AA==".to_string()] {
            assert!(
                RelayRequest::MailboxDeposit { message: bad }
                    .validate()
                    .is_err()
            );
        }
        assert!(
            decode_relay_bytes(
                "message",
                &encode_relay_bytes(&vec![9; MAX_MAILBOX_MESSAGE_BYTES + 1]),
                MAX_MAILBOX_MESSAGE_BYTES
            )
            .is_err()
        );
    }

    #[test]
    fn mailbox_pages_are_bounded_and_fit_an_authenticated_frame() {
        let entry = RelayMailboxEntry {
            seq: u64::MAX,
            message: encode_relay_bytes(&vec![9; MAX_MAILBOX_MESSAGE_BYTES]),
            stored_at_ms: u64::MAX,
        };
        let full = RelayResponse::MailboxMessages {
            messages: vec![entry.clone(); MAX_RELAY_MAILBOX_PAGE_MESSAGES],
            more: true,
        };
        assert!(full.validate().is_ok());
        assert!(serde_json::to_vec(&full).unwrap().len() <= super::super::MAX_CONTROL_BYTES);
        let too_many = RelayResponse::MailboxMessages {
            messages: vec![entry; MAX_RELAY_MAILBOX_PAGE_MESSAGES + 1],
            more: true,
        };
        assert!(too_many.validate().is_err());
        let too_large = RelayResponse::MailboxMessages {
            messages: vec![RelayMailboxEntry {
                seq: 1,
                message: encode_relay_bytes(&vec![9; MAX_MAILBOX_MESSAGE_BYTES + 1]),
                stored_at_ms: 0,
            }],
            more: false,
        };
        assert!(too_large.validate().is_err());
    }

    #[test]
    fn only_mailbox_setup_requests_are_allowed_before_authentication() {
        let mailbox = mailbox_binding().mailbox.to_hex();
        assert!(
            RelayRequest::MailboxHello {
                protocol_version: RELAY_PROTOCOL_VERSION,
                mailbox,
            }
            .allowed_before_auth()
        );
        assert!(
            RelayRequest::MailboxDeposit {
                message: "AA".to_string()
            }
            .allowed_before_auth()
        );
        assert!(
            RelayRequest::MailboxAuth {
                signature: "AA".to_string()
            }
            .allowed_before_auth()
        );
        assert!(!RelayRequest::MailboxPoll { after: 0 }.allowed_before_auth());
        assert!(!RelayRequest::MailboxAck { through: 0 }.allowed_before_auth());
        assert!(!RelayRequest::MailboxRemove.allowed_before_auth());
    }

    fn checkpoint_text(byte: u8) -> String {
        encode_relay_bytes(&[byte; RELAY_CHECKPOINT_LOCATOR_BYTES])
    }

    #[test]
    fn checkpoint_requests_validate_their_fields_and_bounds() {
        let offer = |size: u64, locator: String| RelayRequest::CheckpointOffer {
            locator,
            secret_digest: checkpoint_text(2),
            size,
            digest: checkpoint_text(3),
        };
        assert!(offer(1, checkpoint_text(1)).validate().is_ok());
        assert!(
            offer(super::super::MAX_SYNC_CHECKPOINT_BYTES, checkpoint_text(1))
                .validate()
                .is_ok()
        );
        for size in [0, super::super::MAX_SYNC_CHECKPOINT_BYTES + 1, u64::MAX] {
            assert!(
                offer(size, checkpoint_text(1)).validate().is_err(),
                "{size}"
            );
        }
        for locator in [
            String::new(),
            encode_relay_bytes(&[1; 31]),
            encode_relay_bytes(&[1; 33]),
            "!".repeat(43),
        ] {
            assert!(offer(1, locator.clone()).validate().is_err());
            assert!(
                RelayRequest::CheckpointHello {
                    protocol_version: RELAY_PROTOCOL_VERSION,
                    locator: checkpoint_text(1),
                    secret: locator,
                }
                .validate()
                .is_err()
            );
        }
        let put = |data: String| RelayRequest::CheckpointPut {
            locator: checkpoint_text(1),
            offset: 0,
            data,
        };
        let largest = put(encode_relay_bytes(&vec![9; RELAY_CHECKPOINT_CHUNK_BYTES]));
        assert!(largest.validate().is_ok());
        assert!(serde_json::to_vec(&largest).unwrap().len() <= super::super::MAX_CONTROL_BYTES);
        assert!(
            put(encode_relay_bytes(&vec![
                9;
                RELAY_CHECKPOINT_CHUNK_BYTES + 1
            ]))
            .validate()
            .is_err()
        );
        assert!(put(String::new()).validate().is_err());
        let hello = RelayRequest::CheckpointHello {
            protocol_version: RELAY_PROTOCOL_VERSION,
            locator: checkpoint_text(1),
            secret: checkpoint_text(2),
        };
        assert!(hello.validate().is_ok());
        assert!(
            serde_json::to_vec(&hello).unwrap().len()
                <= super::super::MAX_UNAUTHENTICATED_CONTROL_BYTES
        );
        assert!(hello.allowed_before_auth());
        assert!(!RelayRequest::CheckpointGet { offset: 0 }.allowed_before_auth());
        assert!(!largest.allowed_before_auth());
        assert!(!offer(1, checkpoint_text(1)).allowed_before_auth());
    }

    #[test]
    fn checkpoint_responses_are_bounded() {
        let opened = |size: u64| RelayResponse::CheckpointOpened {
            size,
            digest: checkpoint_text(3),
        };
        assert!(opened(1).validate().is_ok());
        assert!(opened(0).validate().is_err());
        assert!(
            opened(super::super::MAX_SYNC_CHECKPOINT_BYTES + 1)
                .validate()
                .is_err()
        );
        assert!(
            RelayResponse::CheckpointOpened {
                size: 1,
                digest: "short".to_string()
            }
            .validate()
            .is_err()
        );
        let chunk = |len: usize| RelayResponse::CheckpointChunk {
            data: encode_relay_bytes(&vec![9; len]),
        };
        assert!(chunk(RELAY_CHECKPOINT_CHUNK_BYTES).validate().is_ok());
        assert!(chunk(RELAY_CHECKPOINT_CHUNK_BYTES + 1).validate().is_err());
        assert!(chunk(0).validate().is_err());
    }

    #[test]
    fn mailbox_signatures_bind_the_exporter_the_mailbox_and_the_purpose() {
        let (_, owner) = ganbaru_sync_contracts::MailboxOwnerKeyPair::generate().unwrap();
        let public = owner.public_key();
        let payload = mailbox_binding().payload();
        let signature = owner.sign(RELAY_MAILBOX_AUTH_DOMAIN, &payload);
        assert!(public.verify(RELAY_MAILBOX_AUTH_DOMAIN, &payload, &signature));
        // A creation signature is not an owner credential.
        assert!(!public.verify(RELAY_MAILBOX_CREATE_DOMAIN, &payload, &signature));
        let other_exporter = MailboxBinding {
            exporter: [8; RELAY_EXPORTER_BYTES],
            ..mailbox_binding()
        };
        assert!(!public.verify(
            RELAY_MAILBOX_AUTH_DOMAIN,
            &other_exporter.payload(),
            &signature
        ));
        let other_mailbox = MailboxBinding {
            mailbox: MailboxId::from_bytes([6; MAILBOX_ID_BYTES]),
            ..mailbox_binding()
        };
        assert!(!public.verify(
            RELAY_MAILBOX_AUTH_DOMAIN,
            &other_mailbox.payload(),
            &signature
        ));
        // A space credential over the same exporter does not verify as a mailbox credential.
        let space_payload = binding().auth_payload(1);
        let space_signature = owner.sign(RELAY_AUTH_DOMAIN, &space_payload);
        assert!(!public.verify(RELAY_MAILBOX_AUTH_DOMAIN, &payload, &space_signature));
        assert!(!format!("{:?}", mailbox_binding()).contains("exporter"));
    }

    #[test]
    fn mailbox_claims_bind_the_exporter_the_mailbox_the_claimant_and_the_owner() {
        let (_, owner) = ganbaru_sync_contracts::MailboxOwnerKeyPair::generate().unwrap();
        let (_, other_owner) = ganbaru_sync_contracts::MailboxOwnerKeyPair::generate().unwrap();
        let (claimant, other_claimant) =
            (SpaceId::from_bytes([9; 16]), SpaceId::from_bytes([4; 16]));
        let payload = mailbox_binding().claim_payload(&claimant, &owner.public_key());
        let changed = [
            mailbox_binding().claim_payload(&other_claimant, &owner.public_key()),
            mailbox_binding().claim_payload(&claimant, &other_owner.public_key()),
            MailboxBinding {
                exporter: [8; RELAY_EXPORTER_BYTES],
                ..mailbox_binding()
            }
            .claim_payload(&claimant, &owner.public_key()),
            MailboxBinding {
                mailbox: MailboxId::from_bytes([6; MAILBOX_ID_BYTES]),
                ..mailbox_binding()
            }
            .claim_payload(&claimant, &owner.public_key()),
            mailbox_binding().payload(),
        ];
        for other in &changed {
            assert_ne!(&payload, other);
        }
        let (_, signer) = AdminKeyPair::generate().unwrap();
        let signature = signer.sign(RELAY_MAILBOX_CLAIM_DOMAIN, &payload);
        assert!(
            signer
                .public_key()
                .verify(RELAY_MAILBOX_CLAIM_DOMAIN, &payload, &signature)
        );
        for domain in [
            RELAY_CLAIM_DOMAIN,
            RELAY_CLAIM_ADMIN_DOMAIN,
            RELAY_ADMIN_DOMAIN,
            RELAY_MAILBOX_CREATE_DOMAIN,
            RELAY_MAILBOX_AUTH_DOMAIN,
        ] {
            assert_ne!(domain, RELAY_MAILBOX_CLAIM_DOMAIN);
            assert!(!signer.public_key().verify(domain, &payload, &signature));
        }
    }

    #[test]
    fn authorized_mailbox_creations_validate_every_field_and_fit_an_unauthenticated_frame() {
        let key = || encode_relay_bytes(&[1; PUBLIC_KEY_BYTES]);
        let signature = || encode_relay_bytes(&[2; SIGNATURE_BYTES]);
        let valid = serde_json::to_value(RelayRequest::MailboxCreateAuthorized {
            claimant: binding().space.to_hex(),
            claimant_signer: key(),
            claimant_signature: signature(),
            owner_key: key(),
            signature: signature(),
        })
        .unwrap();
        let check = |value: serde_json::Value| {
            serde_json::from_value::<RelayRequest>(value)
                .map_err(|error| error.to_string())
                .and_then(|request| request.validate())
        };
        assert!(check(valid.clone()).is_ok());
        assert!(
            serde_json::from_value::<RelayRequest>(valid.clone())
                .unwrap()
                .allowed_before_auth()
        );
        assert!(
            serde_json::to_vec(&valid).unwrap().len()
                <= super::super::MAX_UNAUTHENTICATED_CONTROL_BYTES
        );
        let bad = [
            ("claimant", serde_json::json!("ZZ")),
            (
                "claimant",
                serde_json::json!(format!("{}00", binding().space.to_hex())),
            ),
            ("claimant_signer", serde_json::json!("AAAA")),
            (
                "claimant_signature",
                serde_json::json!(format!("{}A", signature())),
            ),
            ("owner_key", serde_json::json!("!".repeat(KEY_TEXT_LENGTH))),
            ("signature", serde_json::json!("")),
        ];
        for (field, value) in bad {
            let mut damaged = valid.clone();
            damaged[field] = value;
            assert!(check(damaged).is_err(), "{field}");
        }
    }

    #[test]
    fn constant_time_equal_compares_contents_and_lengths() {
        assert!(constant_time_equal(b"abc", b"abc"));
        assert!(!constant_time_equal(b"abc", b"abd"));
        assert!(!constant_time_equal(b"abc", b"ab"));
    }

    /// Relay setup code bytes with two endpoints.
    fn setup_code_bytes() -> Vec<u8> {
        RelaySetupCode {
            endpoints: vec![
                "relay.example.org:43823".to_string(),
                "192.0.2.4:443".to_string(),
            ],
            certificate_fingerprint: [9; TLS_FINGERPRINT_BYTES],
            token: RelaySetupToken::from_bytes([5; RELAY_SETUP_TOKEN_BYTES]),
        }
        .to_bytes()
        .unwrap()
    }

    #[test]
    fn setup_codes_refuse_every_truncation_oversized_counts_and_mutation() {
        let bytes = setup_code_bytes();
        for length in 0..bytes.len() {
            assert!(
                RelaySetupCode::from_bytes(&bytes[..length]).is_err(),
                "{length}"
            );
        }
        let count_at =
            RELAY_SETUP_MAGIC.len() + 1 + TLS_FINGERPRINT_BYTES + RELAY_SETUP_TOKEN_BYTES;
        for count in [0, MAX_SERVER_ENDPOINTS as u8 + 1, u8::MAX] {
            let mut oversized = bytes[..=count_at].to_vec();
            oversized[count_at] = count;
            assert!(RelaySetupCode::from_bytes(&oversized).is_err(), "{count}");
        }
        let mut long_endpoint = bytes.clone();
        long_endpoint[count_at + 1] = u8::MAX;
        assert!(RelaySetupCode::from_bytes(&long_endpoint).is_err());
        let mut state = 0x5e7u64;
        for _ in 0..3_000 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let mut mutated = bytes.clone();
            let index = (state % bytes.len() as u64) as usize;
            match (state >> 32) % 3 {
                0 => mutated[index] ^= 1 << ((state >> 40) % 8),
                1 => mutated.truncate(index),
                _ => mutated.insert(index, (state >> 48) as u8),
            }
            if let Ok(code) = RelaySetupCode::from_bytes(&mutated) {
                // Whatever parses is the canonical encoding of a valid code.
                assert_eq!(code.to_bytes().unwrap(), mutated);
            }
            let _ = super::super::anchor::AnchorSetupCode::from_bytes(&mutated);
        }
        let text = format!("{RELAY_SETUP_TEXT_PREFIX}{}", "A".repeat(4_096));
        assert!(RelaySetupCode::from_text(&text).is_err());
    }

    #[test]
    fn mailbox_text_fields_refuse_damaged_and_hostile_forms() {
        let mailbox = "0a".repeat(MAILBOX_ID_BYTES);
        assert!(decode_relay_mailbox(&mailbox).is_ok());
        let multibyte = format!("{}\u{e9}", &mailbox[..mailbox.len() - 2]);
        for text in [
            String::new(),
            mailbox[..mailbox.len() - 1].to_string(),
            format!("{mailbox}0"),
            mailbox.to_uppercase(),
            format!(" {}", &mailbox[1..]),
            multibyte,
            "g".repeat(MAILBOX_TEXT_LENGTH),
        ] {
            assert!(decode_relay_mailbox(&text).is_err(), "{text:?}");
        }
        let (_, owner) = ganbaru_sync_contracts::MailboxOwnerKeyPair::generate().unwrap();
        let key = encode_relay_bytes(owner.public_key().as_bytes());
        assert_eq!(decode_relay_mailbox_owner_key(&key), Ok(owner.public_key()));
        let mut small_order = [0u8; PUBLIC_KEY_BYTES];
        small_order[0] = 1;
        for text in [
            String::new(),
            key[..key.len() - 1].to_string(),
            format!("{key}A"),
            format!("{key}="),
            key.replace(|_: char| true, "+"),
            encode_relay_bytes(&[0; PUBLIC_KEY_BYTES]),
            encode_relay_bytes(&small_order),
            encode_relay_bytes(&[7; PUBLIC_KEY_BYTES + 1]),
            "\u{e9}".repeat(key.len() / 2),
        ] {
            assert!(decode_relay_mailbox_owner_key(&text).is_err(), "{text:?}");
        }
        // A final character with an unused bit set would be a second spelling of the same key.
        let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let mut bytes = key.into_bytes();
        let last = bytes.len() - 1;
        let value = alphabet
            .iter()
            .position(|byte| *byte == bytes[last])
            .unwrap();
        bytes[last] = alphabet[value ^ 1];
        let respelled = String::from_utf8(bytes).unwrap();
        assert!(decode_relay_mailbox_owner_key(&respelled).is_err());
    }
}
