//! The `GBCP` checkpoint protection format, version 2: a scoped checkpoint sealed to one
//! joining device and signed by the device that built it.
//!
//! A sealed checkpoint is a clear header followed by chunk frames. The header holds the magic,
//! the version, the space id, and an HPKE envelope of a fresh 32-byte file key to the joining
//! device's encryption key with info [`CHECKPOINT_INFO`], a zero byte, and the space id. The
//! frames follow the `GBBK` chunk layer of [`crate::backup`]: a u32 ciphertext length, a random
//! 24-byte nonce, and the XChaCha20-Poly1305 ciphertext of at most [`BACKUP_CHUNK_BYTES`]
//! plaintext, whose AAD binds the SHA-256 of the encoded header, the chunk index, and a last
//! flag. The checkpoint holds at most [`MAX_CHECKPOINT_CHUNKS`] chunks, far fewer than a backup.
//!
//! The plaintext is the builder's device id (u8 length), its device key signature, and the
//! payload. The signature covers [`CHECKPOINT_DOMAIN`], the header digest, and the SHA-256 of
//! the payload, so the payload is bound to the space and the recipient the header names. HPKE
//! base mode does not authenticate the sender, so the signature is what tells the joiner who
//! built the checkpoint; whether that device may build one is the authorization log's question.

use crate::backup::{
    BACKUP_CHUNK_BYTES, BACKUP_NONCE_BYTES, BackupError, CHUNK_FRAME_PREFIX_BYTES, ChunkOpener,
    ChunkSealer, FileKey,
};
use crate::certificate::validate_device_id;
use crate::crypto::{
    CryptoError, EncryptionKeyPair, EncryptionPublicKey, KEY_ENVELOPE_BYTES, KeyEnvelope, KeyId,
    TAG_BYTES,
};
use crate::ids::{ID_BYTES, SpaceId};
use crate::keys::{DeviceKeyPair, DevicePublicKey, SIGNATURE_BYTES};
use crate::signing::CHECKPOINT_DOMAIN;
use sha2::{Digest, Sha256};
use std::fmt;

/// Magic bytes that open every sealed checkpoint.
pub const CHECKPOINT_MAGIC: [u8; 4] = *b"GBCP";
/// The format version this build writes and reads.
pub const CHECKPOINT_VERSION: u8 = 2;
/// HPKE info prefix of the file key envelope.
pub const CHECKPOINT_INFO: &[u8] = b"ganbaru-sync/checkpoint-key/v1";
/// Largest plaintext a checkpoint holds: the signer fields and the payload, 256 MiB.
pub const MAX_CHECKPOINT_PLAINTEXT_BYTES: usize = 256 * 1024 * 1024;
/// Most chunks a checkpoint holds: the full chunks of the largest plaintext and a last chunk.
pub const MAX_CHECKPOINT_CHUNKS: u64 =
    (MAX_CHECKPOINT_PLAINTEXT_BYTES / BACKUP_CHUNK_BYTES) as u64 + 1;
/// Length of the clear header: magic, version, space, and the file key envelope.
pub const CHECKPOINT_HEADER_BYTES: usize =
    CHECKPOINT_MAGIC.len() + 1 + ID_BYTES + KEY_ENVELOPE_BYTES;
/// Largest sealed checkpoint: the header, then every chunk with its frame fields and tag.
pub const MAX_SEALED_CHECKPOINT_BYTES: usize = CHECKPOINT_HEADER_BYTES
    + MAX_CHECKPOINT_CHUNKS as usize * (CHUNK_FRAME_PREFIX_BYTES + TAG_BYTES)
    + MAX_CHECKPOINT_PLAINTEXT_BYTES;

/// A checkpoint that cannot be sealed or opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckpointError {
    /// The bytes do not start with [`CHECKPOINT_MAGIC`].
    NotCheckpoint,
    /// The checkpoint was written in a format version this build does not read.
    Version(u8),
    /// The bytes end inside the header, a frame, or before the last chunk.
    Truncated,
    /// A field holds a value the format forbids: a chunk length out of bounds, a short chunk
    /// before the last, or an invalid signer device id.
    Malformed,
    /// The checkpoint exceeds [`MAX_CHECKPOINT_CHUNKS`] or [`MAX_SEALED_CHECKPOINT_BYTES`].
    TooLarge,
    /// The checkpoint is sealed to another device, or its file key does not open.
    Key,
    /// A chunk fails authentication: it was changed, moved, or comes from another file.
    Authentication,
    /// The random source failed.
    Random,
    /// Sealing failed.
    Seal,
}

impl fmt::Display for CheckpointError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotCheckpoint => formatter.write_str("bytes are not a Ganbaru checkpoint"),
            Self::Version(version) => {
                write!(
                    formatter,
                    "checkpoint format version {version} is not supported"
                )
            }
            Self::Truncated => formatter.write_str("checkpoint is incomplete"),
            Self::Malformed => formatter.write_str("checkpoint is malformed"),
            Self::TooLarge => formatter.write_str("checkpoint is too large"),
            Self::Key => formatter.write_str("checkpoint is not sealed to this device"),
            Self::Authentication => formatter.write_str("checkpoint was changed or damaged"),
            Self::Random => formatter.write_str("secure random source failed"),
            Self::Seal => formatter.write_str("sealing the checkpoint failed"),
        }
    }
}

impl std::error::Error for CheckpointError {}

impl From<BackupError> for CheckpointError {
    fn from(error: BackupError) -> Self {
        match error {
            BackupError::Truncated => Self::Truncated,
            BackupError::TooLarge => Self::TooLarge,
            BackupError::Key | BackupError::Epoch => Self::Key,
            BackupError::Authentication => Self::Authentication,
            BackupError::Random => Self::Random,
            BackupError::Seal => Self::Seal,
            BackupError::NotBackup
            | BackupError::Version(_)
            | BackupError::Malformed
            | BackupError::Finished => Self::Malformed,
        }
    }
}

/// The HPKE info of the file key envelope of a checkpoint of `space`.
pub fn checkpoint_info(space: &SpaceId) -> Vec<u8> {
    let mut info = Vec::with_capacity(CHECKPOINT_INFO.len() + 1 + space.as_bytes().len());
    info.extend_from_slice(CHECKPOINT_INFO);
    info.push(0);
    info.extend_from_slice(space.as_bytes());
    info
}

/// The clear header of a sealed checkpoint.
#[derive(Clone, PartialEq, Eq)]
pub struct CheckpointHeader {
    /// Space the checkpoint holds the content of.
    pub space: SpaceId,
    /// The file key sealed to the joining device's encryption key.
    pub envelope: KeyEnvelope,
}

impl fmt::Debug for CheckpointHeader {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CheckpointHeader")
            .field("space", &self.space)
            .field("recipient", &self.envelope.recipient)
            .finish_non_exhaustive()
    }
}

impl CheckpointHeader {
    /// Decodes the fixed-length header at the start of `bytes`, returning it and the frames
    /// after it.
    pub fn decode_prefix(bytes: &[u8]) -> Result<(Self, &[u8]), CheckpointError> {
        let magic = bytes
            .get(..CHECKPOINT_MAGIC.len())
            .ok_or(CheckpointError::Truncated)?;
        if magic != CHECKPOINT_MAGIC {
            return Err(CheckpointError::NotCheckpoint);
        }
        let version = *bytes
            .get(CHECKPOINT_MAGIC.len())
            .ok_or(CheckpointError::Truncated)?;
        if version != CHECKPOINT_VERSION {
            return Err(CheckpointError::Version(version));
        }
        let header = bytes
            .get(..CHECKPOINT_HEADER_BYTES)
            .ok_or(CheckpointError::Truncated)?;
        let space_start = CHECKPOINT_MAGIC.len() + 1;
        let space: [u8; ID_BYTES] = header[space_start..space_start + ID_BYTES]
            .try_into()
            .map_err(|_| CheckpointError::Malformed)?;
        let envelope = KeyEnvelope::from_slice(&header[space_start + ID_BYTES..])
            .ok_or(CheckpointError::Malformed)?;
        Ok((
            Self {
                space: SpaceId::from_bytes(space),
                envelope,
            },
            &bytes[CHECKPOINT_HEADER_BYTES..],
        ))
    }

    /// The encoding: magic, version, space, and envelope.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(CHECKPOINT_HEADER_BYTES);
        bytes.extend_from_slice(&CHECKPOINT_MAGIC);
        bytes.push(CHECKPOINT_VERSION);
        bytes.extend_from_slice(self.space.as_bytes());
        bytes.extend_from_slice(&self.envelope.to_bytes());
        bytes
    }

    /// SHA-256 of the encoding, which every chunk's AAD and the builder signature bind.
    pub fn digest(&self) -> [u8; 32] {
        Sha256::digest(self.to_bytes()).into()
    }

    /// Id of the encryption key the checkpoint is sealed to.
    pub fn recipient(&self) -> KeyId {
        self.envelope.recipient
    }
}

/// The message the builder device key signs: the header digest and the payload digest.
fn signed_message(header_digest: &[u8; 32], payload: &[u8]) -> [u8; 64] {
    let mut message = [0u8; 64];
    message[..32].copy_from_slice(header_digest);
    message[32..].copy_from_slice(&Sha256::digest(payload));
    message
}

fn key_error(error: CryptoError) -> CheckpointError {
    match error {
        CryptoError::Random => CheckpointError::Random,
        _ => CheckpointError::Seal,
    }
}

/// Seals `payload`, the checkpoint of `space`, to `recipient`, signed by the builder device
/// `signer_device_id` with its device key `signer`.
pub fn seal_checkpoint(
    space: &SpaceId,
    recipient: &EncryptionPublicKey,
    signer_device_id: &str,
    signer: &DeviceKeyPair,
    payload: &[u8],
) -> Result<Vec<u8>, CheckpointError> {
    validate_device_id(signer_device_id).map_err(|_| CheckpointError::Malformed)?;
    let file_key = FileKey::generate()?;
    let envelope = KeyEnvelope::seal_secret(&checkpoint_info(space), file_key.bytes(), recipient)
        .map_err(key_error)?;
    let header = CheckpointHeader {
        space: *space,
        envelope,
    };
    let digest = header.digest();
    let signature = signer.sign(CHECKPOINT_DOMAIN, &signed_message(&digest, payload));
    let mut plaintext = Vec::with_capacity(1 + signer_device_id.len() + SIGNATURE_BYTES);
    let id_length = u8::try_from(signer_device_id.len()).map_err(|_| CheckpointError::Malformed)?;
    plaintext.push(id_length);
    plaintext.extend_from_slice(signer_device_id.as_bytes());
    plaintext.extend_from_slice(&signature);
    if plaintext.len() + payload.len() > MAX_CHECKPOINT_PLAINTEXT_BYTES {
        return Err(CheckpointError::TooLarge);
    }
    plaintext.extend_from_slice(payload);
    let mut sealer = ChunkSealer::for_digest(digest, file_key, MAX_CHECKPOINT_CHUNKS);
    let mut sealed = header.to_bytes();
    // The plaintext always holds the signer fields, so it is never empty.
    let mut chunks = plaintext.chunks(BACKUP_CHUNK_BYTES).peekable();
    while let Some(chunk) = chunks.next() {
        let last = chunks.peek().is_none();
        let mut buffer = chunk.to_vec();
        let nonce = sealer.seal_in_place(&mut buffer, last)?;
        let length = u32::try_from(buffer.len()).map_err(|_| CheckpointError::Malformed)?;
        sealed.extend_from_slice(&length.to_be_bytes());
        sealed.extend_from_slice(&nonce);
        sealed.extend_from_slice(&buffer);
    }
    Ok(sealed)
}

/// An opened checkpoint whose chunks all authenticated, before its builder is checked.
pub struct OpenedCheckpoint {
    /// The clear header.
    pub header: CheckpointHeader,
    /// Device id the builder names. Its key comes from the authorization log, never from here.
    pub signer_device_id: String,
    signature: [u8; SIGNATURE_BYTES],
    /// The checkpoint payload.
    pub payload: Vec<u8>,
}

impl fmt::Debug for OpenedCheckpoint {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("OpenedCheckpoint")
            .field("header", &self.header)
            .field("signer_device_id", &self.signer_device_id)
            .field("payload_bytes", &self.payload.len())
            .finish_non_exhaustive()
    }
}

impl OpenedCheckpoint {
    /// Whether `key`, the device key the log records for the named builder, signed the
    /// checkpoint.
    pub fn verify_signer(&self, key: &DevicePublicKey) -> bool {
        key.verify(
            CHECKPOINT_DOMAIN,
            &signed_message(&self.header.digest(), &self.payload),
            &self.signature,
        )
    }
}

/// Opens a sealed checkpoint with the joining device's encryption key pair. Every chunk is
/// authenticated, the frame that ends `bytes` must be the last chunk, and nothing follows it.
pub fn open_checkpoint(
    bytes: &[u8],
    recipient: &EncryptionKeyPair,
) -> Result<OpenedCheckpoint, CheckpointError> {
    if bytes.len() > MAX_SEALED_CHECKPOINT_BYTES {
        return Err(CheckpointError::TooLarge);
    }
    let (header, mut frames) = CheckpointHeader::decode_prefix(bytes)?;
    let secret = header
        .envelope
        .open_secret(&checkpoint_info(&header.space), recipient)
        .map_err(|_| CheckpointError::Key)?;
    let mut opener = ChunkOpener::for_digest(
        header.digest(),
        FileKey::from_secret(secret),
        MAX_CHECKPOINT_CHUNKS,
    );
    let mut plaintext = Vec::new();
    let mut buffer = Vec::new();
    while !opener.finished() {
        let prefix = frames
            .get(..CHUNK_FRAME_PREFIX_BYTES)
            .ok_or(CheckpointError::Truncated)?;
        let length = u32::from_be_bytes(
            prefix[..4]
                .try_into()
                .map_err(|_| CheckpointError::Malformed)?,
        );
        let nonce: [u8; BACKUP_NONCE_BYTES] = prefix[4..]
            .try_into()
            .map_err(|_| CheckpointError::Malformed)?;
        let length = opener.check_length(length)?;
        let end = CHUNK_FRAME_PREFIX_BYTES + length;
        let ciphertext = frames
            .get(CHUNK_FRAME_PREFIX_BYTES..end)
            .ok_or(CheckpointError::Truncated)?;
        let last = frames.len() == end;
        // The length check keeps every chunk at least a tag long.
        if plaintext.len() + (length - TAG_BYTES) > MAX_CHECKPOINT_PLAINTEXT_BYTES {
            return Err(CheckpointError::TooLarge);
        }
        buffer.clear();
        buffer.extend_from_slice(ciphertext);
        opener.open_in_place(&nonce, &mut buffer, last)?;
        plaintext.extend_from_slice(&buffer);
        frames = &frames[end..];
    }
    split_plaintext(header, plaintext)
}

fn split_plaintext(
    header: CheckpointHeader,
    mut plaintext: Vec<u8>,
) -> Result<OpenedCheckpoint, CheckpointError> {
    let id_length = usize::from(*plaintext.first().ok_or(CheckpointError::Malformed)?);
    let signature_end = 1 + id_length + SIGNATURE_BYTES;
    if plaintext.len() < signature_end {
        return Err(CheckpointError::Malformed);
    }
    let signer_device_id = std::str::from_utf8(&plaintext[1..1 + id_length])
        .map_err(|_| CheckpointError::Malformed)?
        .to_owned();
    validate_device_id(&signer_device_id).map_err(|_| CheckpointError::Malformed)?;
    let signature: [u8; SIGNATURE_BYTES] = plaintext[1 + id_length..signature_end]
        .try_into()
        .map_err(|_| CheckpointError::Malformed)?;
    plaintext.drain(..signature_end);
    let payload = plaintext;
    Ok(OpenedCheckpoint {
        header,
        signer_device_id,
        signature,
        payload,
    })
}
