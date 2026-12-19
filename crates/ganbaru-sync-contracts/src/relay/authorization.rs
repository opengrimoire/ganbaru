//! Relay authorization records: one envelope of the authorization record store, sealed for the
//! relay's record lane.
//!
//! An authorization record names no writer slot. A relay stores it under a blind id that only
//! members can compute and serves it in arrival order, which carries no authority: receivers admit
//! what they open through the record store, whose chain verification selects the log.

use super::{
    RELAY_NONCE_BYTES, RelayError, byte_window, check_epoch, open_payload, random_nonce,
    read_version, seal_payload,
};
use crate::bounds::MAX_OPERATION_BYTES;
use crate::codec::{CodecError, Reader, Writer};
use crate::crypto::{CryptoError, SpaceKey, Subkey, TAG_BYTES};
use crate::ids::{SpaceId, hex};
use crate::op::Envelope;
use ring::digest::{SHA256, digest};
use ring::hmac;
use std::fmt;

/// Magic bytes that open every relay authorization record.
pub const RELAY_AUTHORIZATION_MAGIC: &[u8; 4] = b"GBSL";
/// Relay authorization record format version.
pub const RELAY_AUTHORIZATION_VERSION: u8 = 1;
/// AAD domain of relay authorization records, followed by a zero byte and the clear header.
pub const RELAY_AUTHORIZATION_DOMAIN: &[u8] = b"ganbaru-sync/relay-authorization/v1";
/// Length of a relay authorization record id.
pub const RELAY_AUTHORIZATION_ID_BYTES: usize = 32;
/// Clear relay authorization record header: magic, version, space, id, and epoch.
pub const RELAY_AUTHORIZATION_HEADER_BYTES: usize = 4 + 1 + 16 + RELAY_AUTHORIZATION_ID_BYTES + 4;
/// Largest relay authorization record encoding.
pub const MAX_RELAY_AUTHORIZATION_BYTES: usize =
    RELAY_AUTHORIZATION_HEADER_BYTES + RELAY_NONCE_BYTES + MAX_OPERATION_BYTES + TAG_BYTES;

/// The id of an authorization record on a relay: an HMAC over the SHA-256 of the whole envelope,
/// so the relay cannot match a known envelope and two envelopes of one record get unrelated ids.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RelayAuthorizationId([u8; RELAY_AUTHORIZATION_ID_BYTES]);

fn id_key(space: &SpaceId, first: &SpaceKey) -> Result<hmac::Key, RelayError> {
    // Ids come from epoch 1 only, so they stay stable across rotations.
    if first.epoch() != 1 {
        return Err(RelayError::Crypto(CryptoError::Epoch));
    }
    let subkey = first.subkey(Subkey::RelayAuthorizationId, space);
    Ok(hmac::Key::new(hmac::HMAC_SHA256, subkey.as_ref()))
}

impl RelayAuthorizationId {
    /// Derives the id of `envelope`, from the epoch 1 key `first`.
    pub fn derive(space: &SpaceId, first: &SpaceKey, envelope: &[u8]) -> Result<Self, RelayError> {
        let tag = hmac::sign(&id_key(space, first)?, digest(&SHA256, envelope).as_ref());
        let mut id = [0u8; RELAY_AUTHORIZATION_ID_BYTES];
        id.copy_from_slice(tag.as_ref());
        Ok(Self(id))
    }

    /// Wraps id bytes.
    pub const fn from_bytes(bytes: [u8; RELAY_AUTHORIZATION_ID_BYTES]) -> Self {
        Self(bytes)
    }

    /// The id bytes.
    pub const fn as_bytes(&self) -> &[u8; RELAY_AUTHORIZATION_ID_BYTES] {
        &self.0
    }
}

impl fmt::Debug for RelayAuthorizationId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "RelayAuthorizationId({})", hex(&self.0))
    }
}

/// The clear header of a relay authorization record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RelayAuthorizationHeader {
    /// Space id.
    pub space: SpaceId,
    /// Blind id of the sealed envelope.
    pub id: RelayAuthorizationId,
    /// Key epoch the record is sealed under.
    pub epoch: u32,
}

impl RelayAuthorizationHeader {
    fn encode(&self) -> Vec<u8> {
        let mut writer = Writer::with_capacity(RELAY_AUTHORIZATION_HEADER_BYTES);
        writer.raw(RELAY_AUTHORIZATION_MAGIC);
        writer.u8(RELAY_AUTHORIZATION_VERSION);
        writer.raw(self.space.as_bytes());
        writer.raw(self.id.as_bytes());
        writer.u32(self.epoch);
        writer.into_bytes()
    }

    fn decode_from(reader: &mut Reader<'_>) -> Result<Self, RelayError> {
        if reader.take(RELAY_AUTHORIZATION_MAGIC.len())? != RELAY_AUTHORIZATION_MAGIC {
            return Err(CodecError::Malformed("relay authorization magic").into());
        }
        read_version(
            reader,
            "relay authorization record",
            byte_window(RELAY_AUTHORIZATION_VERSION),
        )?;
        let space = SpaceId::from_bytes(reader.array()?);
        let id = RelayAuthorizationId(reader.array()?);
        let epoch = reader.u32()?;
        if epoch == 0 {
            return Err(CodecError::Malformed("relay authorization epoch").into());
        }
        Ok(Self { space, id, epoch })
    }
}

/// The AAD of a relay authorization record: the domain, a zero byte, and the clear header.
pub fn relay_authorization_aad(header: &RelayAuthorizationHeader) -> Vec<u8> {
    let mut aad = RELAY_AUTHORIZATION_DOMAIN.to_vec();
    aad.push(0);
    aad.extend_from_slice(&header.encode());
    aad
}

/// One sealed envelope of the authorization record store as a relay stores it.
#[derive(Clone, PartialEq, Eq)]
pub struct RelayAuthorizationRecord {
    header: RelayAuthorizationHeader,
    nonce: [u8; RELAY_NONCE_BYTES],
    ciphertext: Vec<u8>,
}

impl RelayAuthorizationRecord {
    /// Seals `envelope` under `key` with a fresh nonce. `first` is the space's epoch 1 key, which
    /// names the record.
    pub fn seal(key: &SpaceKey, first: &SpaceKey, envelope: &[u8]) -> Result<Self, RelayError> {
        Self::seal_with_nonce(key, first, envelope, random_nonce()?)
    }

    pub(crate) fn seal_with_nonce(
        key: &SpaceKey,
        first: &SpaceKey,
        envelope: &[u8],
        nonce: [u8; RELAY_NONCE_BYTES],
    ) -> Result<Self, RelayError> {
        let space = Envelope::decode(envelope)?.space;
        let header = RelayAuthorizationHeader {
            space,
            id: RelayAuthorizationId::derive(&space, first, envelope)?,
            epoch: key.epoch(),
        };
        Self::seal_plaintext(key, header, envelope, nonce)
    }

    /// Seals `plaintext` under `header` without checking it against the header, so tests can
    /// build records whose contents disagree with it.
    pub(crate) fn seal_plaintext(
        key: &SpaceKey,
        header: RelayAuthorizationHeader,
        plaintext: &[u8],
        nonce: [u8; RELAY_NONCE_BYTES],
    ) -> Result<Self, RelayError> {
        check_epoch(header.epoch, key)?;
        if plaintext.len() > MAX_OPERATION_BYTES {
            return Err(CodecError::Bounds("relay authorization record").into());
        }
        let ciphertext = seal_payload(
            key,
            Subkey::RelayAuthorization,
            &header.space,
            &relay_authorization_aad(&header),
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
    pub fn header(&self) -> &RelayAuthorizationHeader {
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
        if bytes.len() > MAX_RELAY_AUTHORIZATION_BYTES {
            return Err(CodecError::Bounds("relay authorization record").into());
        }
        let mut reader = Reader::new(bytes);
        let header = RelayAuthorizationHeader::decode_from(&mut reader)?;
        let nonce = reader.array()?;
        // An empty envelope is never sealed.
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

    /// Opens the record with the key of its stated epoch and returns the envelope, after checking
    /// that it is an envelope of the header's space and the one the id names. Who signed it, and
    /// whether it belongs to the log, is for the record store to judge.
    pub fn open(&self, key: &SpaceKey, first: &SpaceKey) -> Result<Vec<u8>, RelayError> {
        check_epoch(self.header.epoch, key)?;
        let envelope = open_payload(
            key,
            Subkey::RelayAuthorization,
            &self.header.space,
            &relay_authorization_aad(&self.header),
            &self.nonce,
            &self.ciphertext,
        )?;
        if Envelope::decode(&envelope)?.space != self.header.space {
            return Err(RelayError::Mismatch("space"));
        }
        hmac::verify(
            &id_key(&self.header.space, first)?,
            digest(&SHA256, &envelope).as_ref(),
            self.header.id.as_bytes(),
        )
        .map_err(|_| RelayError::Mismatch("authorization record id"))?;
        Ok(envelope)
    }
}

impl fmt::Debug for RelayAuthorizationRecord {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RelayAuthorizationRecord")
            .field("header", &self.header)
            .field("ciphertext_bytes", &self.ciphertext.len())
            .finish_non_exhaustive()
    }
}
