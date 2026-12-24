//! Log heads over a relay: the request a joining device leaves for the anchor of its space, and
//! the signed head the anchor answers with.
//!
//! Every member shares the relay's space credential, so neither the place a record came from nor
//! the key it is sealed under proves who wrote it. The joining device signs its request and the
//! anchor signs the head, each with the device key the authorization log names. A head answers
//! one request: it carries the joining device, the nonce that device drew, and the space,
//! charter, epochs, and chain position the anchor stood at, so an old head, one of another space,
//! and one meant for another device prove nothing.

use super::{
    RELAY_NONCE_BYTES, RelayError, byte_window, check_epoch, open_payload, random_nonce,
    read_version, seal_payload,
};
use crate::bounds::MAX_DEVICE_ID_BYTES;
use crate::certificate::{read_device_id, validate_device_id};
use crate::codec::{CodecError, Reader, Writer};
use crate::crypto::{CryptoError, SpaceKey, Subkey, TAG_BYTES};
use crate::ids::{SpaceId, hex};
use crate::keys::{DeviceKeyPair, DevicePublicKey, SIGNATURE_BYTES};
use crate::signing::{Digest32, RELAY_HEAD_DOMAIN, RELAY_HEAD_REQUEST_DOMAIN};
use ring::hmac;
use ring::rand::{SecureRandom, SystemRandom};
use std::fmt;

/// Format version of a head request and of a log head.
const HEAD_VERSION: u8 = 1;
/// Magic bytes that open every relay head record.
pub const RELAY_HEAD_MAGIC: &[u8; 4] = b"GBSH";
/// Relay head record format version.
pub const RELAY_HEAD_VERSION: u8 = 1;
/// AAD domain of relay head records, followed by a zero byte and the clear header.
pub const RELAY_HEAD_RECORD_DOMAIN: &[u8] = b"ganbaru-sync/relay-head-record/v1";
/// Length of a relay head record id.
pub const RELAY_HEAD_ID_BYTES: usize = 32;
/// Length of the nonce a joining device draws.
pub const HEAD_NONCE_BYTES: usize = 32;
/// Clear relay head record header: magic, version, space, id, and epoch.
pub const RELAY_HEAD_HEADER_BYTES: usize = 4 + 1 + 16 + RELAY_HEAD_ID_BYTES + 4;
/// Largest encoded log head: version, space, charter, both epochs, two device ids, nonce,
/// revision, entry hash, and signature.
pub const MAX_RELAY_HEAD_PLAINTEXT_BYTES: usize = 1
    + 16
    + 32
    + 4
    + 4
    + 2 * (1 + MAX_DEVICE_ID_BYTES)
    + HEAD_NONCE_BYTES
    + 8
    + 32
    + SIGNATURE_BYTES;
/// Largest relay head record encoding.
pub const MAX_RELAY_HEAD_BYTES: usize =
    RELAY_HEAD_HEADER_BYTES + RELAY_NONCE_BYTES + MAX_RELAY_HEAD_PLAINTEXT_BYTES + TAG_BYTES;

/// The freshness value of one head request, drawn by the joining device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeadNonce([u8; HEAD_NONCE_BYTES]);

impl HeadNonce {
    /// Draws a nonce.
    pub fn generate() -> Result<Self, RelayError> {
        let mut nonce = [0u8; HEAD_NONCE_BYTES];
        SystemRandom::new()
            .fill(&mut nonce)
            .map_err(|_| RelayError::Crypto(CryptoError::Random))?;
        Ok(Self(nonce))
    }

    /// Wraps nonce bytes.
    pub const fn from_bytes(bytes: [u8; HEAD_NONCE_BYTES]) -> Self {
        Self(bytes)
    }

    /// The nonce bytes.
    pub const fn as_bytes(&self) -> &[u8; HEAD_NONCE_BYTES] {
        &self.0
    }
}

/// What a joining device asks the anchor of `space` to attest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeadRequest {
    /// The space.
    pub space: SpaceId,
    /// Digest of the charter the joining device holds.
    pub charter: Digest32,
    /// The joining device.
    pub device_id: String,
    /// The nonce the answer must carry.
    pub nonce: HeadNonce,
}

impl HeadRequest {
    fn unsigned(&self) -> Vec<u8> {
        let mut writer = Writer::default();
        writer.u8(HEAD_VERSION);
        writer.raw(self.space.as_bytes());
        writer.raw(&self.charter);
        writer.bytes_u8(self.device_id.as_bytes());
        writer.raw(self.nonce.as_bytes());
        writer.into_bytes()
    }

    /// Signs the request with the joining device's key.
    pub fn sign(self, device: &DeviceKeyPair) -> Result<SignedHeadRequest, RelayError> {
        check_device_id(&self.device_id)?;
        let signature = device.sign(RELAY_HEAD_REQUEST_DOMAIN, &self.unsigned());
        Ok(SignedHeadRequest {
            request: self,
            signature,
        })
    }
}

/// A signed head request. Its signature is checked by whoever knows the device's key, see
/// [`SignedHeadRequest::is_signed_by`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedHeadRequest {
    /// The request.
    pub request: HeadRequest,
    signature: [u8; SIGNATURE_BYTES],
}

impl SignedHeadRequest {
    /// Whether `key` signed the request.
    pub fn is_signed_by(&self, key: &DevicePublicKey) -> bool {
        key.verify(
            RELAY_HEAD_REQUEST_DOMAIN,
            &self.request.unsigned(),
            &self.signature,
        )
    }

    pub(super) fn encode(&self) -> Vec<u8> {
        let mut bytes = self.request.unsigned();
        bytes.extend_from_slice(&self.signature);
        bytes
    }

    pub(super) fn decode(bytes: &[u8]) -> Result<Self, RelayError> {
        let mut reader = Reader::new(bytes);
        read_version(&mut reader, "relay log head", byte_window(HEAD_VERSION))?;
        let request = HeadRequest {
            space: SpaceId::from_bytes(reader.array()?),
            charter: reader.array()?,
            device_id: read_device(&mut reader)?,
            nonce: HeadNonce(reader.array()?),
        };
        let signature = reader.array()?;
        reader.finish()?;
        Ok(Self { request, signature })
    }
}

/// The head of the log the anchor of `space` selects, as an answer to one request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogHead {
    /// The space.
    pub space: SpaceId,
    /// Digest of the space's charter.
    pub charter: Digest32,
    /// Authorization epoch of the head.
    pub epoch: u32,
    /// Key epoch the log stood at.
    pub key_epoch: u32,
    /// The device that anchors the space and signs the head.
    pub anchor: String,
    /// The joining device the head answers.
    pub device_id: String,
    /// The nonce of the request it answers.
    pub nonce: HeadNonce,
    /// Revision of the head.
    pub revision: u64,
    /// Entry hash of the head.
    pub entry_hash: Digest32,
}

impl LogHead {
    fn unsigned(&self) -> Vec<u8> {
        let mut writer = Writer::default();
        writer.u8(HEAD_VERSION);
        writer.raw(self.space.as_bytes());
        writer.raw(&self.charter);
        writer.u32(self.epoch);
        writer.u32(self.key_epoch);
        writer.bytes_u8(self.anchor.as_bytes());
        writer.bytes_u8(self.device_id.as_bytes());
        writer.raw(self.nonce.as_bytes());
        writer.u64(self.revision);
        writer.raw(&self.entry_hash);
        writer.into_bytes()
    }

    /// Signs the head with the anchor's device key.
    pub fn sign(self, anchor: &DeviceKeyPair) -> Result<SignedLogHead, RelayError> {
        check_device_id(&self.anchor)?;
        check_device_id(&self.device_id)?;
        let signature = anchor.sign(RELAY_HEAD_DOMAIN, &self.unsigned());
        Ok(SignedLogHead {
            head: self,
            signature,
        })
    }
}

/// A signed log head. Its signature is checked by whoever knows the anchor's key, see
/// [`SignedLogHead::is_signed_by`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedLogHead {
    /// The head.
    pub head: LogHead,
    signature: [u8; SIGNATURE_BYTES],
}

impl SignedLogHead {
    /// Whether `key` signed the head.
    pub fn is_signed_by(&self, key: &DevicePublicKey) -> bool {
        key.verify(RELAY_HEAD_DOMAIN, &self.head.unsigned(), &self.signature)
    }

    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut bytes = self.head.unsigned();
        bytes.extend_from_slice(&self.signature);
        bytes
    }

    fn decode(bytes: &[u8]) -> Result<Self, RelayError> {
        let mut reader = Reader::new(bytes);
        read_version(&mut reader, "relay log head", byte_window(HEAD_VERSION))?;
        let head = LogHead {
            space: SpaceId::from_bytes(reader.array()?),
            charter: reader.array()?,
            epoch: reader.u32()?,
            key_epoch: reader.u32()?,
            anchor: read_device(&mut reader)?,
            device_id: read_device(&mut reader)?,
            nonce: HeadNonce(reader.array()?),
            revision: reader.u64()?,
            entry_hash: reader.array()?,
        };
        let signature = reader.array()?;
        reader.finish()?;
        Ok(Self { head, signature })
    }
}

fn check_device_id(device_id: &str) -> Result<(), RelayError> {
    validate_device_id(device_id).map_err(RelayError::Certificate)
}

fn read_device(reader: &mut Reader<'_>) -> Result<String, RelayError> {
    read_device_id(reader).map_err(RelayError::Certificate)
}

/// The id of a head on a relay: an HMAC over the nonce and the joining device, so the relay
/// learns neither and only the device that asked and the anchor find the answer.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RelayHeadId([u8; RELAY_HEAD_ID_BYTES]);

fn id_key(space: &SpaceId, first: &SpaceKey) -> Result<hmac::Key, RelayError> {
    // Ids come from epoch 1 only, so they stay stable across rotations.
    if first.epoch() != 1 {
        return Err(RelayError::Crypto(CryptoError::Epoch));
    }
    let subkey = first.subkey(Subkey::RelayHeadId, space);
    Ok(hmac::Key::new(hmac::HMAC_SHA256, subkey.as_ref()))
}

fn id_message(device_id: &str, nonce: &HeadNonce) -> Vec<u8> {
    let mut message = nonce.as_bytes().to_vec();
    message.extend_from_slice(device_id.as_bytes());
    message
}

impl RelayHeadId {
    /// Derives the id of the head that answers `device_id`'s request with `nonce`, from the epoch
    /// 1 key `first`.
    pub fn derive(
        space: &SpaceId,
        first: &SpaceKey,
        device_id: &str,
        nonce: &HeadNonce,
    ) -> Result<Self, RelayError> {
        let tag = hmac::sign(&id_key(space, first)?, &id_message(device_id, nonce));
        let mut id = [0u8; RELAY_HEAD_ID_BYTES];
        id.copy_from_slice(tag.as_ref());
        Ok(Self(id))
    }

    /// Wraps id bytes.
    pub const fn from_bytes(bytes: [u8; RELAY_HEAD_ID_BYTES]) -> Self {
        Self(bytes)
    }

    /// The id bytes.
    pub const fn as_bytes(&self) -> &[u8; RELAY_HEAD_ID_BYTES] {
        &self.0
    }
}

impl fmt::Debug for RelayHeadId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "RelayHeadId({})", hex(&self.0))
    }
}

/// The clear header of a relay head record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RelayHeadHeader {
    /// Space id.
    pub space: SpaceId,
    /// Blind id of the request the sealed head answers.
    pub id: RelayHeadId,
    /// Key epoch the record is sealed under.
    pub epoch: u32,
}

impl RelayHeadHeader {
    fn encode(&self) -> Vec<u8> {
        let mut writer = Writer::with_capacity(RELAY_HEAD_HEADER_BYTES);
        writer.raw(RELAY_HEAD_MAGIC);
        writer.u8(RELAY_HEAD_VERSION);
        writer.raw(self.space.as_bytes());
        writer.raw(self.id.as_bytes());
        writer.u32(self.epoch);
        writer.into_bytes()
    }

    fn decode_from(reader: &mut Reader<'_>) -> Result<Self, RelayError> {
        if reader.take(RELAY_HEAD_MAGIC.len())? != RELAY_HEAD_MAGIC {
            return Err(CodecError::Malformed("relay head magic").into());
        }
        read_version(reader, "relay head record", byte_window(RELAY_HEAD_VERSION))?;
        let space = SpaceId::from_bytes(reader.array()?);
        let id = RelayHeadId(reader.array()?);
        let epoch = reader.u32()?;
        if epoch == 0 {
            return Err(CodecError::Malformed("relay head epoch").into());
        }
        Ok(Self { space, id, epoch })
    }
}

/// The AAD of a relay head record: the domain, a zero byte, and the clear header.
pub fn relay_head_aad(header: &RelayHeadHeader) -> Vec<u8> {
    let mut aad = RELAY_HEAD_RECORD_DOMAIN.to_vec();
    aad.push(0);
    aad.extend_from_slice(&header.encode());
    aad
}

/// One sealed log head as a relay stores it.
#[derive(Clone, PartialEq, Eq)]
pub struct RelayHeadRecord {
    header: RelayHeadHeader,
    nonce: [u8; RELAY_NONCE_BYTES],
    ciphertext: Vec<u8>,
}

impl RelayHeadRecord {
    /// Seals `head` under `key` with a fresh nonce. `first` is the space's epoch 1 key, which
    /// names the record.
    pub fn seal(
        key: &SpaceKey,
        first: &SpaceKey,
        head: &SignedLogHead,
    ) -> Result<Self, RelayError> {
        Self::seal_with_nonce(key, first, head, random_nonce()?)
    }

    pub(crate) fn seal_with_nonce(
        key: &SpaceKey,
        first: &SpaceKey,
        head: &SignedLogHead,
        nonce: [u8; RELAY_NONCE_BYTES],
    ) -> Result<Self, RelayError> {
        let space = head.head.space;
        let header = RelayHeadHeader {
            space,
            id: RelayHeadId::derive(&space, first, &head.head.device_id, &head.head.nonce)?,
            epoch: key.epoch(),
        };
        Self::seal_plaintext(key, header, &head.encode(), nonce)
    }

    /// Seals `plaintext` under `header` without checking it against the header, so tests can
    /// build records whose contents disagree with it.
    pub(crate) fn seal_plaintext(
        key: &SpaceKey,
        header: RelayHeadHeader,
        plaintext: &[u8],
        nonce: [u8; RELAY_NONCE_BYTES],
    ) -> Result<Self, RelayError> {
        check_epoch(header.epoch, key)?;
        if plaintext.len() > MAX_RELAY_HEAD_PLAINTEXT_BYTES {
            return Err(CodecError::Bounds("relay head record").into());
        }
        let ciphertext = seal_payload(
            key,
            Subkey::RelayHead,
            &header.space,
            &relay_head_aad(&header),
            plaintext,
            nonce,
        )?;
        Ok(Self {
            header,
            nonce,
            ciphertext,
        })
    }

    /// The clear header.
    pub fn header(&self) -> &RelayHeadHeader {
        &self.header
    }

    /// The encoding: header, nonce, then ciphertext and tag.
    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = self.header.encode();
        bytes.extend_from_slice(&self.nonce);
        bytes.extend_from_slice(&self.ciphertext);
        bytes
    }

    /// Parses an encoding without a key, so a relay can store it under its id.
    pub fn decode(bytes: &[u8]) -> Result<Self, RelayError> {
        if bytes.len() > MAX_RELAY_HEAD_BYTES {
            return Err(CodecError::Bounds("relay head record").into());
        }
        let mut reader = Reader::new(bytes);
        let header = RelayHeadHeader::decode_from(&mut reader)?;
        let nonce = reader.array()?;
        // An empty head is never sealed.
        if reader.remaining() <= TAG_BYTES {
            return Err(CodecError::Truncated.into());
        }
        let ciphertext = reader.take(reader.remaining())?.to_vec();
        reader.finish()?;
        Ok(Self {
            header,
            nonce,
            ciphertext,
        })
    }

    /// Opens the record with the key of its stated epoch and returns the head, after checking
    /// that it is a head of the header's space and key epoch and the one the id names. Whether
    /// its signer anchors the space is for the joining device's log to say.
    pub fn open(&self, key: &SpaceKey, first: &SpaceKey) -> Result<SignedLogHead, RelayError> {
        check_epoch(self.header.epoch, key)?;
        let bytes = open_payload(
            key,
            Subkey::RelayHead,
            &self.header.space,
            &relay_head_aad(&self.header),
            &self.nonce,
            &self.ciphertext,
        )?;
        if bytes.len() > MAX_RELAY_HEAD_PLAINTEXT_BYTES {
            return Err(CodecError::Bounds("relay head record").into());
        }
        let head = SignedLogHead::decode(&bytes)?;
        if head.head.space != self.header.space {
            return Err(RelayError::Mismatch("space"));
        }
        if head.head.key_epoch != self.header.epoch {
            return Err(RelayError::Mismatch("key epoch"));
        }
        hmac::verify(
            &id_key(&self.header.space, first)?,
            &id_message(&head.head.device_id, &head.head.nonce),
            self.header.id.as_bytes(),
        )
        .map_err(|_| RelayError::Mismatch("head record id"))?;
        Ok(head)
    }
}

impl fmt::Debug for RelayHeadRecord {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RelayHeadRecord")
            .field("header", &self.header)
            .field("ciphertext_bytes", &self.ciphertext.len())
            .finish_non_exhaustive()
    }
}
