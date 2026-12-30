//! Relay mailbox messages: the sealed envelope a relay stores for a person, and the signed
//! message inside it.
//!
//! A mailbox lives on a relay under a random [`MailboxId`]. Anyone who knows the id may deposit
//! into it; only its owner, who holds the [`MailboxOwnerKeyPair`] derived from the person secret
//! and the mailbox id, may read or remove what it holds. The relay is untrusted, so every message
//! is sealed to the person's encryption key with RFC 9180 HPKE in base mode (DHKEM X25519 with
//! HKDF-SHA256, HKDF-SHA256, ChaCha20-Poly1305), info [`MAILBOX_MESSAGE_INFO`], a zero byte, the
//! mailbox id, and the recipient key id, and AAD the clear header. The clear header holds only
//! the magic and version, so a relay learns nothing of the sender, the kind, or the recipient
//! key, and cannot link mailboxes of one person by it; the recipient opens with its own key.
//!
//! Inside the seal, the sender signs the message with its person key under
//! [`MAILBOX_SIGNATURE_DOMAIN`], binding the recipient's encryption key and the mailbox id, so a
//! recipient cannot reseal a message it received to a third party under the sender's name. A
//! message carries its own id and a bounded lifetime: the relay can serve a message again after
//! its owner acknowledged it, so the recipient drops expired messages and message ids it already
//! handled. A decoded message is hostile input; its body is parsed only by the typed body
//! decoders, which bound every field and refuse trailing bytes.

use crate::codec::{CodecError, Reader, Writer};
use crate::compatibility::{OlderSide, VersionWindow};
use crate::crypto::{
    CryptoError, ENCAPSULATED_KEY_BYTES, ENCRYPTION_PUBLIC_KEY_BYTES, EncryptionKeyPair,
    EncryptionPublicKey, KEY_ID_BYTES, KeyId, TAG_BYTES,
};
use crate::ids::{hex, parse_hex};
use crate::keys::{KeyError, MailboxOwnerKeyPair, SEED_BYTES};
use crate::signing::domain_message;
use ganbaru_contacts::{
    CARD_NONCE_BYTES, CLOCK_TOLERANCE_DAYS, MAX_CARD_BYTES, PersonKeyPair, PersonPublicKey,
    REQUEST_TTL_DAYS, SIGNATURE_BYTES,
};
use hpke::aead::ChaCha20Poly1305;
use hpke::kdf::HkdfSha256;
use hpke::kem::X25519HkdfSha256;
use hpke::{Deserializable, Kem, OpModeR, OpModeS, Serializable};
use ring::hkdf::{HKDF_SHA256, KeyType, Salt};
use ring::rand::{SecureRandom, SystemRandom};
use std::fmt;
use zeroize::Zeroizing;

/// Magic bytes that open every sealed mailbox message.
pub const MAILBOX_MESSAGE_MAGIC: &[u8; 4] = b"GBMX";
/// Version of the sealing in the clear header: the HPKE suite, info, and AAD. It is frozen; a
/// different sealing would need a new magic, since a recipient that cannot open a message cannot
/// tell an authentic newer one from noise.
pub const MAILBOX_SEAL_VERSION: u8 = 1;
/// Version of the signed plaintext inside the seal. Every version keeps the fixed prefix
/// (version, kind code, message id, creation and expiry times, sender key) and ends with the
/// sender's signature over everything before it, so an older build authenticates a newer message
/// and keeps it for an update instead of dropping it. A plaintext is never shorter than
/// [`MAILBOX_PLAINTEXT_OVERHEAD`], which relays check.
pub const MAILBOX_MESSAGE_VERSION: u8 = 1;
/// The plaintext versions this build opens in full; a newer one is kept for an update.
pub const MAILBOX_MESSAGE: VersionWindow = VersionWindow::exact(MAILBOX_MESSAGE_VERSION as u16);
/// Length of the fixed plaintext prefix every message version shares.
const MAILBOX_PLAINTEXT_PREFIX_BYTES: usize = 1 + 1 + MAILBOX_MESSAGE_ID_BYTES + 8 + 8 + 32;
/// HPKE info prefix of a sealed mailbox message.
pub const MAILBOX_MESSAGE_INFO: &[u8] = b"ganbaru-sync/mailbox-message/v1";
/// Domain of the sender's person signature over a mailbox message.
pub const MAILBOX_SIGNATURE_DOMAIN: &[u8] = b"ganbaru-sync/mailbox-signature/v1";
/// HKDF info prefix of the mailbox owner key derived from the person secret.
pub const MAILBOX_OWNER_INFO: &[u8] = b"ganbaru-sync/mailbox-owner/v1";
/// Length of a mailbox id.
pub const MAILBOX_ID_BYTES: usize = 16;
/// Length of a mailbox message id.
pub const MAILBOX_MESSAGE_ID_BYTES: usize = 16;
/// Upper bound of an encoded sealed mailbox message. A deposit travels before any
/// authentication, so the bound keeps it well inside an unauthenticated relay frame.
pub const MAX_MAILBOX_MESSAGE_BYTES: usize = 8 * 1024;
/// Clear header of a sealed mailbox message: magic and version.
pub const MAILBOX_HEADER_BYTES: usize = 4 + 1;
/// Fixed bytes of the signed plaintext: version, kind, message id, creation and expiry times,
/// sender key, body length, and signature.
pub const MAILBOX_PLAINTEXT_OVERHEAD: usize =
    1 + 1 + MAILBOX_MESSAGE_ID_BYTES + 8 + 8 + 32 + 4 + SIGNATURE_BYTES;
/// Upper bound of a message body, so the sealed message stays within
/// [`MAX_MAILBOX_MESSAGE_BYTES`].
pub const MAX_MAILBOX_BODY_BYTES: usize = MAX_MAILBOX_MESSAGE_BYTES
    - MAILBOX_HEADER_BYTES
    - ENCAPSULATED_KEY_BYTES
    - TAG_BYTES
    - MAILBOX_PLAINTEXT_OVERHEAD;
/// Longest lifetime a message may claim: a contact request's lifetime plus the clock tolerance
/// between two honest devices.
pub const MAX_MAILBOX_MESSAGE_LIFETIME_MS: i64 =
    (REQUEST_TTL_DAYS + CLOCK_TOLERANCE_DAYS) * 24 * 60 * 60 * 1000;
/// How far in the future a message's creation time may sit.
pub const MAILBOX_CLOCK_TOLERANCE_MS: i64 = CLOCK_TOLERANCE_DAYS * 24 * 60 * 60 * 1000;
/// Upper bound of a contact request id, matching the LAN contact request identifier bound.
pub const MAX_MAILBOX_REQUEST_ID_BYTES: usize = 160;

const _: () = assert!(MAX_MAILBOX_BODY_BYTES > MAX_CARD_BYTES + 512);

/// A mailbox message that cannot be sealed, opened, or decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MailboxError {
    /// The bytes do not decode.
    Codec(CodecError),
    /// The seal failed, or the message names another recipient or was altered.
    Crypto(CryptoError),
    /// A signing key could not be derived.
    Key(KeyError),
    /// The sender's signature does not verify.
    Signature,
    /// The message's lifetime is malformed, has not begun, or has ended.
    Expired,
    /// The message kind is reserved for a format this build cannot read.
    UnsupportedKind(MailboxMessageKind),
    /// The message is authentic but of a version or kind newer than this build reads.
    Newer,
    /// The body is larger than a message can carry.
    BodyTooLarge,
    /// The random source failed.
    Random,
}

impl fmt::Display for MailboxError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Codec(error) => write!(formatter, "mailbox message: {error}"),
            Self::Crypto(error) => write!(formatter, "mailbox message: {error}"),
            Self::Key(error) => write!(formatter, "mailbox owner key: {error}"),
            Self::Signature => formatter.write_str("mailbox message signature does not verify"),
            Self::Expired => formatter.write_str("mailbox message is outside its lifetime"),
            Self::UnsupportedKind(kind) => {
                write!(formatter, "mailbox message kind {kind:?} is not readable")
            }
            Self::Newer => formatter.write_str("mailbox message needs a newer version of Ganbaru"),
            Self::BodyTooLarge => formatter.write_str("mailbox message body is too large"),
            Self::Random => formatter.write_str("secure random source failed"),
        }
    }
}

impl std::error::Error for MailboxError {}

impl From<CodecError> for MailboxError {
    fn from(error: CodecError) -> Self {
        Self::Codec(error)
    }
}

impl From<CryptoError> for MailboxError {
    fn from(error: CryptoError) -> Self {
        Self::Crypto(error)
    }
}

/// The random id of one mailbox on a relay.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MailboxId([u8; MAILBOX_ID_BYTES]);

impl MailboxId {
    /// Draws a fresh random mailbox id.
    pub fn generate() -> Result<Self, MailboxError> {
        random_array().map(Self)
    }

    /// Wraps raw id bytes.
    pub const fn from_bytes(bytes: [u8; MAILBOX_ID_BYTES]) -> Self {
        Self(bytes)
    }

    /// Parses the hexadecimal form.
    pub fn from_hex(text: &str) -> Option<Self> {
        parse_hex(text).map(Self)
    }

    /// Raw id bytes.
    pub const fn as_bytes(&self) -> &[u8; MAILBOX_ID_BYTES] {
        &self.0
    }

    /// Lowercase hexadecimal form.
    pub fn to_hex(&self) -> String {
        hex(&self.0)
    }
}

impl fmt::Debug for MailboxId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("MailboxId")
            .field(&self.to_hex())
            .finish()
    }
}

struct SeedLength;

impl KeyType for SeedLength {
    fn len(&self) -> usize {
        SEED_BYTES
    }
}

/// The owner key of `mailbox`, derived from the person secret through HKDF-SHA256 with info
/// [`MAILBOX_OWNER_INFO`], a zero byte, and the mailbox id. Every device of the person derives
/// the same key, and a new mailbox id gives an unrelated key, so moving to a new mailbox leaves
/// nothing that links it to the old one.
pub fn mailbox_owner_key(
    person_secret: &[u8; SEED_BYTES],
    mailbox: &MailboxId,
) -> Result<MailboxOwnerKeyPair, MailboxError> {
    let mut seed = Zeroizing::new([0u8; SEED_BYTES]);
    let info: [&[u8]; 3] = [MAILBOX_OWNER_INFO, &[0u8], mailbox.as_bytes()];
    // HKDF-SHA256 can expand up to 8,160 bytes, so a 32-byte output never fails.
    Salt::new(HKDF_SHA256, &[])
        .extract(person_secret)
        .expand(&info, SeedLength)
        .and_then(|okm| okm.fill(seed.as_mut()))
        .unwrap_or_else(|_| unreachable!("HKDF-SHA256 expands 32 bytes"));
    MailboxOwnerKeyPair::from_seed(&seed).map_err(MailboxError::Key)
}

/// The HPKE info of a message sealed into `mailbox` for the key `recipient`.
pub fn mailbox_message_info(mailbox: &MailboxId, recipient: &KeyId) -> Vec<u8> {
    let mut info =
        Vec::with_capacity(MAILBOX_MESSAGE_INFO.len() + 1 + MAILBOX_ID_BYTES + KEY_ID_BYTES);
    info.extend_from_slice(MAILBOX_MESSAGE_INFO);
    info.push(0);
    info.extend_from_slice(mailbox.as_bytes());
    info.extend_from_slice(recipient.as_bytes());
    info
}

/// The kind of a mailbox message. Kind numbers are part of the format and never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MailboxMessageKind {
    /// A contact request, carrying the fields of a LAN contact request.
    ContactRequest,
    /// The answer to a contact request.
    ContactResponse,
    /// An invitation to a shared space. Its body format belongs to the collaboration crate.
    Invitation,
    /// The acceptance of an invitation. Its body format belongs to the collaboration crate.
    Acceptance,
    /// A device enrollment request. Its body format belongs to the collaboration crate.
    EnrollmentRequest,
    /// An approval notice. Its body format belongs to the collaboration crate.
    ApprovalNotice,
    /// The redemption of an invitation code. Its body format belongs to the collaboration crate.
    CodeRedemption,
    /// Where the joiner of a shared space fetches its checkpoint from a relay, sent in answer
    /// to an acceptance. Its body format belongs to the collaboration crate.
    CheckpointGrant,
    /// The owner of a shared space offering ownership to a member. Its body format belongs to
    /// the collaboration crate.
    TransferOffer,
    /// The candidate's answer to an ownership offer. Its body format belongs to the
    /// collaboration crate.
    TransferAnswer,
    /// A parent member's request that the parent's anchor enroll its device in a child space,
    /// sent when the anchor is out of LAN reach. Its body format belongs to the collaboration
    /// crate.
    ChildEnrollRequest,
    /// Where an enrolled child member fetches the child's checkpoint from a relay, sent in
    /// answer to a child enrollment request. Its body format belongs to the collaboration crate.
    ChildCheckpointGrant,
    /// The inviter's answer to a redemption of a code it revoked. Its body format belongs to
    /// the collaboration crate.
    CodeRefusal,
    /// The anchor's answer to a child enrollment request of a person the child does not list.
    /// Its body format belongs to the collaboration crate.
    ChildEnrollRefusal,
}

/// Wire numbers of mailbox kinds that were removed. A retired number is never assigned again,
/// and a message that carries one is dropped instead of kept for an update, since no later build
/// reads it.
pub const RETIRED_MAILBOX_KINDS: &[u8] = &[];

impl MailboxMessageKind {
    /// The wire number of the kind.
    pub const fn code(self) -> u8 {
        match self {
            Self::ContactRequest => 1,
            Self::ContactResponse => 2,
            Self::Invitation => 3,
            Self::Acceptance => 4,
            Self::EnrollmentRequest => 5,
            Self::ApprovalNotice => 6,
            Self::CodeRedemption => 7,
            Self::CheckpointGrant => 8,
            Self::TransferOffer => 9,
            Self::TransferAnswer => 10,
            Self::ChildEnrollRequest => 11,
            Self::ChildCheckpointGrant => 12,
            Self::CodeRefusal => 13,
            Self::ChildEnrollRefusal => 14,
        }
    }

    /// The kind with wire number `code`.
    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            1 => Some(Self::ContactRequest),
            2 => Some(Self::ContactResponse),
            3 => Some(Self::Invitation),
            4 => Some(Self::Acceptance),
            5 => Some(Self::EnrollmentRequest),
            6 => Some(Self::ApprovalNotice),
            7 => Some(Self::CodeRedemption),
            8 => Some(Self::CheckpointGrant),
            9 => Some(Self::TransferOffer),
            10 => Some(Self::TransferAnswer),
            11 => Some(Self::ChildEnrollRequest),
            12 => Some(Self::ChildCheckpointGrant),
            13 => Some(Self::CodeRefusal),
            14 => Some(Self::ChildEnrollRefusal),
            _ => None,
        }
    }

    /// Whether this build reads bodies of the kind. The others are refused until their formats
    /// exist.
    pub const fn is_readable(self) -> bool {
        matches!(
            self,
            Self::ContactRequest
                | Self::ContactResponse
                | Self::Invitation
                | Self::Acceptance
                | Self::CodeRedemption
                | Self::CheckpointGrant
                | Self::TransferOffer
                | Self::TransferAnswer
                | Self::ChildEnrollRequest
                | Self::ChildCheckpointGrant
                | Self::CodeRefusal
                | Self::ChildEnrollRefusal
        )
    }
}

/// A message before sealing: who sends it, what it carries, and when it lapses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailboxMessage {
    /// The message kind.
    pub kind: MailboxMessageKind,
    /// A random id the recipient uses to drop a message served again.
    pub message_id: [u8; MAILBOX_MESSAGE_ID_BYTES],
    /// Creation time in Unix milliseconds.
    pub created_at_ms: i64,
    /// Expiry time in Unix milliseconds.
    pub expires_at_ms: i64,
    /// The sender's person key.
    pub sender: PersonPublicKey,
    /// The kind's body encoding.
    pub body: Vec<u8>,
}

impl MailboxMessage {
    /// A message of `kind` from `sender` with a fresh id, created at `now_ms` and lapsing after
    /// [`MAX_MAILBOX_MESSAGE_LIFETIME_MS`] less the clock tolerance.
    pub fn new(
        kind: MailboxMessageKind,
        sender: PersonPublicKey,
        now_ms: i64,
        body: Vec<u8>,
    ) -> Result<Self, MailboxError> {
        if body.len() > MAX_MAILBOX_BODY_BYTES {
            return Err(MailboxError::BodyTooLarge);
        }
        Ok(Self {
            kind,
            message_id: random_array()?,
            created_at_ms: now_ms,
            expires_at_ms: now_ms
                .saturating_add(MAX_MAILBOX_MESSAGE_LIFETIME_MS - MAILBOX_CLOCK_TOLERANCE_MS),
            sender,
            body,
        })
    }

    fn signed_bytes(&self) -> Result<Vec<u8>, MailboxError> {
        if self.body.len() > MAX_MAILBOX_BODY_BYTES {
            return Err(MailboxError::BodyTooLarge);
        }
        let mut writer = Writer::with_capacity(MAILBOX_PLAINTEXT_OVERHEAD + self.body.len());
        writer.u8(MAILBOX_MESSAGE_VERSION);
        writer.u8(self.kind.code());
        writer.raw(&self.message_id);
        writer.i64(self.created_at_ms);
        writer.i64(self.expires_at_ms);
        writer.raw(self.sender.as_bytes());
        writer.bytes_u32(&self.body);
        Ok(writer.into_bytes())
    }

    /// Whether the message is inside its lifetime at `now_ms`: created no later than the clock
    /// tolerance ahead, not yet expired, and claiming no longer than the longest lifetime.
    pub fn is_current(&self, now_ms: i64) -> bool {
        lifetime_current(self.created_at_ms, self.expires_at_ms, now_ms)
    }

    /// Signs the message with `sender_key` and seals it into `mailbox` for `recipient`.
    pub fn seal(
        &self,
        sender_key: &PersonKeyPair,
        mailbox: &MailboxId,
        recipient: &EncryptionPublicKey,
    ) -> Result<SealedMailboxMessage, MailboxError> {
        if sender_key.public_key() != self.sender {
            return Err(MailboxError::Signature);
        }
        let mut plaintext = Zeroizing::new(self.signed_bytes()?);
        let signature = sender_key.sign(&signature_payload(mailbox, recipient, &plaintext));
        plaintext.extend_from_slice(&signature);
        let key_id = recipient.key_id();
        let header = header_bytes();
        let (encapsulated, ciphertext) =
            hpke::single_shot_seal::<ChaCha20Poly1305, HkdfSha256, X25519HkdfSha256>(
                &OpModeS::Base,
                &recipient.hpke_key()?,
                &mailbox_message_info(mailbox, &key_id),
                &plaintext,
                &header,
            )
            .map_err(|_| CryptoError::Seal)?;
        let mut bytes =
            Vec::with_capacity(header.len() + ENCAPSULATED_KEY_BYTES + ciphertext.len());
        bytes.extend_from_slice(&header);
        bytes.extend_from_slice(&encapsulated.to_bytes());
        bytes.extend_from_slice(&ciphertext);
        SealedMailboxMessage::decode(&bytes)
    }
}

/// Whether a lifetime from `created_at_ms` to `expires_at_ms` holds at `now_ms`, see
/// [`MailboxMessage::is_current`].
fn lifetime_current(created_at_ms: i64, expires_at_ms: i64, now_ms: i64) -> bool {
    created_at_ms <= now_ms.saturating_add(MAILBOX_CLOCK_TOLERANCE_MS)
        && expires_at_ms > now_ms
        && expires_at_ms
            .checked_sub(created_at_ms)
            .is_some_and(|lifetime| lifetime > 0 && lifetime <= MAX_MAILBOX_MESSAGE_LIFETIME_MS)
}

/// What opening a sealed mailbox message found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenedMailboxMessage {
    /// A message of the current version and a kind this build reads.
    Readable(MailboxMessage),
    /// An authentic message of a newer version or a kind this build does not read yet.
    Newer(NewerMailboxMessage),
}

/// The authenticated fixed prefix of a message newer than this build reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewerMailboxMessage {
    /// The message id.
    pub message_id: [u8; MAILBOX_MESSAGE_ID_BYTES],
    /// Creation time in Unix milliseconds.
    pub created_at_ms: i64,
    /// Expiry time in Unix milliseconds.
    pub expires_at_ms: i64,
    /// The sender's person key.
    pub sender: PersonPublicKey,
}

impl NewerMailboxMessage {
    /// Whether the message is inside its lifetime at `now_ms`, see
    /// [`MailboxMessage::is_current`].
    pub fn is_current(&self, now_ms: i64) -> bool {
        lifetime_current(self.created_at_ms, self.expires_at_ms, now_ms)
    }
}

/// A sealed mailbox message: what a relay stores and serves.
#[derive(Clone, PartialEq, Eq)]
pub struct SealedMailboxMessage {
    encapsulated: [u8; ENCAPSULATED_KEY_BYTES],
    ciphertext: Vec<u8>,
}

impl SealedMailboxMessage {
    /// The encoded form.
    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(
            MAILBOX_HEADER_BYTES + ENCAPSULATED_KEY_BYTES + self.ciphertext.len(),
        );
        bytes.extend_from_slice(&header_bytes());
        bytes.extend_from_slice(&self.encapsulated);
        bytes.extend_from_slice(&self.ciphertext);
        bytes
    }

    /// Decodes a sealed message, checking its framing only. A relay calls this to refuse
    /// malformed deposits; it cannot check anything inside the seal.
    pub fn decode(bytes: &[u8]) -> Result<Self, MailboxError> {
        if bytes.len() > MAX_MAILBOX_MESSAGE_BYTES {
            return Err(CodecError::Bounds("mailbox message").into());
        }
        let mut reader = Reader::new(bytes);
        if reader.take(4)? != MAILBOX_MESSAGE_MAGIC {
            return Err(CodecError::Malformed("mailbox message magic").into());
        }
        if reader.u8()? != MAILBOX_SEAL_VERSION {
            return Err(CodecError::Malformed("mailbox message version").into());
        }
        let encapsulated = reader.array()?;
        let minimum = MAILBOX_PLAINTEXT_OVERHEAD + TAG_BYTES;
        if reader.remaining() < minimum {
            return Err(CodecError::Truncated.into());
        }
        let ciphertext = reader.take(reader.remaining())?.to_vec();
        reader.finish()?;
        Ok(Self {
            encapsulated,
            ciphertext,
        })
    }

    /// Opens a readable message, see [`SealedMailboxMessage::open_any`]. An authentic message
    /// this build cannot read yet is refused with [`MailboxError::Newer`].
    pub fn open(
        &self,
        mailbox: &MailboxId,
        pair: &EncryptionKeyPair,
        now_ms: i64,
    ) -> Result<MailboxMessage, MailboxError> {
        match self.open_any(mailbox, pair, now_ms)? {
            OpenedMailboxMessage::Readable(message) => Ok(message),
            OpenedMailboxMessage::Newer(_) => Err(MailboxError::Newer),
        }
    }

    /// Opens a message sealed into `mailbox` for `pair`, verifies the sender's signature, and
    /// checks the lifetime at `now_ms`. The body stays undecoded. A message of a newer version,
    /// a reserved kind, or a kind code this build does not know is authenticated and returned as
    /// [`OpenedMailboxMessage::Newer`], so the recipient can keep it for an update.
    pub fn open_any(
        &self,
        mailbox: &MailboxId,
        pair: &EncryptionKeyPair,
        now_ms: i64,
    ) -> Result<OpenedMailboxMessage, MailboxError> {
        let recipient = pair.public_key();
        let key_id = recipient.key_id();
        let encapsulated = <X25519HkdfSha256 as Kem>::EncappedKey::from_bytes(&self.encapsulated)
            .map_err(|_| CryptoError::Open)?;
        let plaintext = Zeroizing::new(
            hpke::single_shot_open::<ChaCha20Poly1305, HkdfSha256, X25519HkdfSha256>(
                &OpModeR::Base,
                &pair.hpke_key()?,
                &encapsulated,
                &mailbox_message_info(mailbox, &key_id),
                &self.ciphertext,
                &header_bytes(),
            )
            .map_err(|_| CryptoError::Open)?,
        );
        let opened = decode_plaintext(&plaintext, mailbox, &recipient)?;
        let current = match &opened {
            OpenedMailboxMessage::Readable(message) => message.is_current(now_ms),
            OpenedMailboxMessage::Newer(newer) => newer.is_current(now_ms),
        };
        if !current {
            return Err(MailboxError::Expired);
        }
        Ok(opened)
    }
}

impl fmt::Debug for SealedMailboxMessage {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SealedMailboxMessage")
            .field("ciphertext_bytes", &self.ciphertext.len())
            .finish()
    }
}

fn header_bytes() -> [u8; MAILBOX_HEADER_BYTES] {
    let mut header = [0u8; MAILBOX_HEADER_BYTES];
    header[..4].copy_from_slice(MAILBOX_MESSAGE_MAGIC);
    header[4] = MAILBOX_SEAL_VERSION;
    header
}

fn signature_payload(
    mailbox: &MailboxId,
    recipient: &EncryptionPublicKey,
    signed: &[u8],
) -> Vec<u8> {
    let mut payload =
        Vec::with_capacity(ENCRYPTION_PUBLIC_KEY_BYTES + MAILBOX_ID_BYTES + signed.len());
    payload.extend_from_slice(recipient.as_bytes());
    payload.extend_from_slice(mailbox.as_bytes());
    payload.extend_from_slice(signed);
    domain_message(MAILBOX_SIGNATURE_DOMAIN, &payload)
}

/// Decodes and authenticates a plaintext. The fixed prefix and the trailing signature are read
/// for every version, so a message of a newer version or an unknown kind code is authenticated
/// before it is reported as [`OpenedMailboxMessage::Newer`]; only the current version's body is
/// decoded.
fn decode_plaintext(
    plaintext: &[u8],
    mailbox: &MailboxId,
    recipient: &EncryptionPublicKey,
) -> Result<OpenedMailboxMessage, MailboxError> {
    decode_plaintext_retiring(plaintext, mailbox, recipient, RETIRED_MAILBOX_KINDS)
}

/// [`decode_plaintext`] with the kind numbers in `retired` dropped.
pub(crate) fn decode_plaintext_retiring(
    plaintext: &[u8],
    mailbox: &MailboxId,
    recipient: &EncryptionPublicKey,
    retired: &[u8],
) -> Result<OpenedMailboxMessage, MailboxError> {
    let mut reader = Reader::new(plaintext);
    let version = reader.u8()?;
    let newer = match MAILBOX_MESSAGE.check("mailbox message", u16::from(version)) {
        Ok(()) => false,
        Err(gap) if gap.older() == OlderSide::Local => true,
        Err(_) => return Err(CodecError::Malformed("mailbox plaintext version").into()),
    };
    let kind_code = reader.u8()?;
    let message_id = reader.array()?;
    let created_at_ms = reader.i64()?;
    let expires_at_ms = reader.i64()?;
    let sender = PersonPublicKey::from_slice(reader.take(32)?)
        .map_err(|_| CodecError::Malformed("mailbox sender key"))?;
    debug_assert_eq!(reader.position(), MAILBOX_PLAINTEXT_PREFIX_BYTES);
    let newer_message = NewerMailboxMessage {
        message_id,
        created_at_ms,
        expires_at_ms,
        sender,
    };
    if newer {
        let signed_length = plaintext
            .len()
            .checked_sub(SIGNATURE_BYTES)
            .filter(|length| *length >= MAILBOX_PLAINTEXT_PREFIX_BYTES)
            .ok_or(CodecError::Truncated)?;
        verify_sender(&sender, mailbox, recipient, plaintext, signed_length)?;
        return Ok(OpenedMailboxMessage::Newer(newer_message));
    }
    let body = reader
        .bytes_u32(MAX_MAILBOX_BODY_BYTES, "mailbox message body")?
        .to_vec();
    let signed_length = reader.position();
    reader.take(SIGNATURE_BYTES)?;
    reader.finish()?;
    verify_sender(&sender, mailbox, recipient, plaintext, signed_length)?;
    if retired.contains(&kind_code) {
        return Err(CodecError::Malformed("retired mailbox message kind").into());
    }
    match MailboxMessageKind::from_code(kind_code) {
        Some(kind) if kind.is_readable() => Ok(OpenedMailboxMessage::Readable(MailboxMessage {
            kind,
            message_id,
            created_at_ms,
            expires_at_ms,
            sender,
            body,
        })),
        // A reserved kind or a code this build does not know belongs to a newer format.
        Some(_) | None => Ok(OpenedMailboxMessage::Newer(newer_message)),
    }
}

/// Verifies the sender's signature, which closes `plaintext` after its first `signed_length`
/// bytes.
fn verify_sender(
    sender: &PersonPublicKey,
    mailbox: &MailboxId,
    recipient: &EncryptionPublicKey,
    plaintext: &[u8],
    signed_length: usize,
) -> Result<(), MailboxError> {
    ganbaru_contacts::verify(
        sender,
        &signature_payload(mailbox, recipient, &plaintext[..signed_length]),
        &plaintext[signed_length..],
    )
    .map_err(|_| MailboxError::Signature)
}

fn random_array<const N: usize>() -> Result<[u8; N], MailboxError> {
    let mut bytes = [0u8; N];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| MailboxError::Random)?;
    Ok(bytes)
}

/// The body of a contact request: exactly the fields of a LAN contact request, so the recipient
/// admits it through the same checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContactRequestBody {
    /// The recipient card nonce the requester echoes.
    pub recipient_card_nonce: [u8; CARD_NONCE_BYTES],
    /// The requester's request id.
    pub request_id: String,
    /// The requester's signed card bytes.
    pub requester_card: Vec<u8>,
    /// The requester's signature over the contact request payload.
    pub signature: [u8; SIGNATURE_BYTES],
}

impl ContactRequestBody {
    /// The encoded body.
    pub fn encode(&self) -> Result<Vec<u8>, MailboxError> {
        check_request_id(&self.request_id)?;
        if self.requester_card.len() > MAX_CARD_BYTES {
            return Err(CodecError::Bounds("requester card").into());
        }
        let mut writer = Writer::with_capacity(
            CARD_NONCE_BYTES + 1 + self.request_id.len() + 4 + MAX_CARD_BYTES + SIGNATURE_BYTES,
        );
        writer.raw(&self.recipient_card_nonce);
        writer.bytes_u8(self.request_id.as_bytes());
        writer.bytes_u32(&self.requester_card);
        writer.raw(&self.signature);
        Ok(writer.into_bytes())
    }

    /// Decodes a body, bounding every field and refusing trailing bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, MailboxError> {
        let mut reader = Reader::new(bytes);
        let recipient_card_nonce = reader.array()?;
        let request_id = read_request_id(&mut reader)?;
        let requester_card = reader.bytes_u32(MAX_CARD_BYTES, "requester card")?.to_vec();
        let signature = reader.array()?;
        reader.finish()?;
        Ok(Self {
            recipient_card_nonce,
            request_id,
            requester_card,
            signature,
        })
    }
}

/// How a recipient answered a contact request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContactResponseOutcome {
    /// The recipient accepted and returns its signed card bytes.
    Accepted {
        /// The recipient's signed card bytes.
        recipient_card: Vec<u8>,
    },
    /// The recipient declined.
    Declined,
}

/// The body of a contact response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContactResponseBody {
    /// The request id being answered.
    pub request_id: String,
    /// The answer.
    pub outcome: ContactResponseOutcome,
}

const OUTCOME_ACCEPTED: u8 = 1;
const OUTCOME_DECLINED: u8 = 2;

impl ContactResponseBody {
    /// The encoded body.
    pub fn encode(&self) -> Result<Vec<u8>, MailboxError> {
        check_request_id(&self.request_id)?;
        let mut writer = Writer::with_capacity(1 + self.request_id.len() + 1 + 4 + MAX_CARD_BYTES);
        writer.bytes_u8(self.request_id.as_bytes());
        match &self.outcome {
            ContactResponseOutcome::Accepted { recipient_card } => {
                if recipient_card.is_empty() || recipient_card.len() > MAX_CARD_BYTES {
                    return Err(CodecError::Bounds("recipient card").into());
                }
                writer.u8(OUTCOME_ACCEPTED);
                writer.bytes_u32(recipient_card);
            }
            ContactResponseOutcome::Declined => writer.u8(OUTCOME_DECLINED),
        }
        Ok(writer.into_bytes())
    }

    /// Decodes a body, bounding every field and refusing trailing bytes. An acceptance must
    /// carry a card and a refusal must not.
    pub fn decode(bytes: &[u8]) -> Result<Self, MailboxError> {
        let mut reader = Reader::new(bytes);
        let request_id = read_request_id(&mut reader)?;
        let outcome = match reader.u8()? {
            OUTCOME_ACCEPTED => {
                let recipient_card = reader.bytes_u32(MAX_CARD_BYTES, "recipient card")?.to_vec();
                if recipient_card.is_empty() {
                    return Err(CodecError::Malformed("recipient card").into());
                }
                ContactResponseOutcome::Accepted { recipient_card }
            }
            OUTCOME_DECLINED => ContactResponseOutcome::Declined,
            _ => return Err(CodecError::Malformed("contact response outcome").into()),
        };
        reader.finish()?;
        Ok(Self {
            request_id,
            outcome,
        })
    }
}

/// Request ids follow the LAN contact identifier rule: ASCII letters, digits, `-`, `_`, `.`.
fn check_request_id(request_id: &str) -> Result<(), MailboxError> {
    if request_id.is_empty()
        || request_id.len() > MAX_MAILBOX_REQUEST_ID_BYTES
        || !request_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
    {
        return Err(CodecError::Malformed("contact request id").into());
    }
    Ok(())
}

fn read_request_id(reader: &mut Reader<'_>) -> Result<String, MailboxError> {
    let bytes = reader.bytes_u8(MAX_MAILBOX_REQUEST_ID_BYTES, "contact request id")?;
    let request_id = std::str::from_utf8(bytes)
        .map_err(|_| CodecError::Malformed("contact request id"))?
        .to_string();
    check_request_id(&request_id)?;
    Ok(request_id)
}
