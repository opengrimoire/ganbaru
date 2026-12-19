//! Relay proposal records: one signed proposal or log head request, sealed for the relay's
//! proposal lane.
//!
//! A proposal waits on the relay under a blind id until the anchor of the space reads it. The
//! record carries no authority: the anchor sequences what it opens only after the checks a
//! proposal on a direct link passes, and the proposer learns the result from the log. A head
//! request waits the same way and changes nothing.

use super::head::SignedHeadRequest;
use super::{
    RELAY_NONCE_BYTES, RelayError, byte_window, check_epoch, open_payload, random_nonce,
    read_version, seal_payload,
};
use crate::authorization::SignedProposal;
use crate::codec::{CodecError, Reader, Writer};
use crate::crypto::{CryptoError, SpaceKey, Subkey, TAG_BYTES};
use crate::ids::{SpaceId, hex};
use ring::digest::{SHA256, digest};
use ring::hmac;
use std::fmt;

/// Magic bytes that open every relay proposal record.
pub const RELAY_PROPOSAL_MAGIC: &[u8; 4] = b"GBSP";
/// Relay proposal record format version.
pub const RELAY_PROPOSAL_VERSION: u8 = 1;
/// AAD domain of relay proposal records, followed by a zero byte and the clear header.
pub const RELAY_PROPOSAL_DOMAIN: &[u8] = b"ganbaru-sync/relay-proposal/v1";
/// Length of a relay proposal record id.
pub const RELAY_PROPOSAL_ID_BYTES: usize = 32;
/// Clear relay proposal record header: magic, version, space, id, and epoch.
pub const RELAY_PROPOSAL_HEADER_BYTES: usize = 4 + 1 + 16 + RELAY_PROPOSAL_ID_BYTES + 4;
/// Largest contents of one record, its kind byte and an encoded proposal, below what a direct
/// link takes, so one proposal cannot fill a proposer's share of the lane.
pub const MAX_RELAY_PROPOSAL_PLAINTEXT_BYTES: usize = 64 * 1024;
/// Largest relay proposal record encoding.
pub const MAX_RELAY_PROPOSAL_BYTES: usize = RELAY_PROPOSAL_HEADER_BYTES
    + RELAY_NONCE_BYTES
    + MAX_RELAY_PROPOSAL_PLAINTEXT_BYTES
    + TAG_BYTES;

/// The id of a proposal on a relay: an HMAC over the SHA-256 of the whole sealed contents, so the
/// relay cannot match a known proposal.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RelayProposalId([u8; RELAY_PROPOSAL_ID_BYTES]);

fn id_key(space: &SpaceId, first: &SpaceKey) -> Result<hmac::Key, RelayError> {
    // Ids come from epoch 1 only, so they stay stable across rotations.
    if first.epoch() != 1 {
        return Err(RelayError::Crypto(CryptoError::Epoch));
    }
    let subkey = first.subkey(Subkey::RelayProposalId, space);
    Ok(hmac::Key::new(hmac::HMAC_SHA256, subkey.as_ref()))
}

impl RelayProposalId {
    /// Derives the id of the sealed contents `body`, from the epoch 1 key `first`.
    pub fn derive(space: &SpaceId, first: &SpaceKey, body: &[u8]) -> Result<Self, RelayError> {
        let tag = hmac::sign(&id_key(space, first)?, digest(&SHA256, body).as_ref());
        let mut id = [0u8; RELAY_PROPOSAL_ID_BYTES];
        id.copy_from_slice(tag.as_ref());
        Ok(Self(id))
    }

    /// Wraps id bytes.
    pub const fn from_bytes(bytes: [u8; RELAY_PROPOSAL_ID_BYTES]) -> Self {
        Self(bytes)
    }

    /// The id bytes.
    pub const fn as_bytes(&self) -> &[u8; RELAY_PROPOSAL_ID_BYTES] {
        &self.0
    }
}

impl fmt::Debug for RelayProposalId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "RelayProposalId({})", hex(&self.0))
    }
}

/// The clear header of a relay proposal record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RelayProposalHeader {
    /// Space id.
    pub space: SpaceId,
    /// Blind id of the sealed proposal.
    pub id: RelayProposalId,
    /// Key epoch the record is sealed under.
    pub epoch: u32,
}

impl RelayProposalHeader {
    fn encode(&self) -> Vec<u8> {
        let mut writer = Writer::with_capacity(RELAY_PROPOSAL_HEADER_BYTES);
        writer.raw(RELAY_PROPOSAL_MAGIC);
        writer.u8(RELAY_PROPOSAL_VERSION);
        writer.raw(self.space.as_bytes());
        writer.raw(self.id.as_bytes());
        writer.u32(self.epoch);
        writer.into_bytes()
    }

    fn decode_from(reader: &mut Reader<'_>) -> Result<Self, RelayError> {
        if reader.take(RELAY_PROPOSAL_MAGIC.len())? != RELAY_PROPOSAL_MAGIC {
            return Err(CodecError::Malformed("relay proposal magic").into());
        }
        read_version(
            reader,
            "relay proposal",
            byte_window(RELAY_PROPOSAL_VERSION),
        )?;
        let space = SpaceId::from_bytes(reader.array()?);
        let id = RelayProposalId(reader.array()?);
        let epoch = reader.u32()?;
        if epoch == 0 {
            return Err(CodecError::Malformed("relay proposal epoch").into());
        }
        Ok(Self { space, id, epoch })
    }
}

/// The AAD of a relay proposal record: the domain, a zero byte, and the clear header.
pub fn relay_proposal_aad(header: &RelayProposalHeader) -> Vec<u8> {
    let mut aad = RELAY_PROPOSAL_DOMAIN.to_vec();
    aad.push(0);
    aad.extend_from_slice(&header.encode());
    aad
}

/// What a relay proposal record seals for the anchor of its space.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RelayProposalBody {
    /// A signed proposal.
    Proposal(Box<SignedProposal>),
    /// A joining device's request for the log head.
    HeadRequest(SignedHeadRequest),
}

impl RelayProposalBody {
    const PROPOSAL: u8 = 0;
    const HEAD_REQUEST: u8 = 1;

    /// The space the contents belong to.
    pub fn space(&self) -> SpaceId {
        match self {
            Self::Proposal(proposal) => proposal.proposal.space,
            Self::HeadRequest(request) => request.request.space,
        }
    }

    /// The plaintext of the record: one kind byte, then the encoding of the kind.
    pub(crate) fn encode(&self) -> Vec<u8> {
        let (kind, contents) = match self {
            Self::Proposal(proposal) => (Self::PROPOSAL, proposal.encode()),
            Self::HeadRequest(request) => (Self::HEAD_REQUEST, request.encode()),
        };
        let mut bytes = Vec::with_capacity(1 + contents.len());
        bytes.push(kind);
        bytes.extend_from_slice(&contents);
        bytes
    }

    fn decode(bytes: &[u8]) -> Result<Self, RelayError> {
        match bytes.split_first() {
            Some((&Self::PROPOSAL, contents)) => SignedProposal::decode(contents)
                .map(|proposal| Self::Proposal(Box::new(proposal)))
                .map_err(|_| RelayError::Mismatch("proposal")),
            Some((&Self::HEAD_REQUEST, contents)) => {
                SignedHeadRequest::decode(contents).map(Self::HeadRequest)
            }
            _ => Err(CodecError::Malformed("relay proposal kind").into()),
        }
    }
}

/// One sealed proposal or head request as a relay stores it.
#[derive(Clone, PartialEq, Eq)]
pub struct RelayProposalRecord {
    header: RelayProposalHeader,
    nonce: [u8; RELAY_NONCE_BYTES],
    ciphertext: Vec<u8>,
}

impl RelayProposalRecord {
    /// Seals `body` under `key` with a fresh nonce. `first` is the space's epoch 1 key, which
    /// names the record.
    pub fn seal(
        key: &SpaceKey,
        first: &SpaceKey,
        body: &RelayProposalBody,
    ) -> Result<Self, RelayError> {
        Self::seal_with_nonce(key, first, body, random_nonce()?)
    }

    pub(crate) fn seal_with_nonce(
        key: &SpaceKey,
        first: &SpaceKey,
        body: &RelayProposalBody,
        nonce: [u8; RELAY_NONCE_BYTES],
    ) -> Result<Self, RelayError> {
        let bytes = body.encode();
        let space = body.space();
        let header = RelayProposalHeader {
            space,
            id: RelayProposalId::derive(&space, first, &bytes)?,
            epoch: key.epoch(),
        };
        Self::seal_plaintext(key, header, &bytes, nonce)
    }

    /// Seals `plaintext` under `header` without checking it against the header, so tests can
    /// build records whose contents disagree with it.
    pub(crate) fn seal_plaintext(
        key: &SpaceKey,
        header: RelayProposalHeader,
        plaintext: &[u8],
        nonce: [u8; RELAY_NONCE_BYTES],
    ) -> Result<Self, RelayError> {
        check_epoch(header.epoch, key)?;
        if plaintext.len() > MAX_RELAY_PROPOSAL_PLAINTEXT_BYTES {
            return Err(CodecError::Bounds("relay proposal record").into());
        }
        let ciphertext = seal_payload(
            key,
            Subkey::RelayProposal,
            &header.space,
            &relay_proposal_aad(&header),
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
    pub fn header(&self) -> &RelayProposalHeader {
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
        if bytes.len() > MAX_RELAY_PROPOSAL_BYTES {
            return Err(CodecError::Bounds("relay proposal record").into());
        }
        let mut reader = Reader::new(bytes);
        let header = RelayProposalHeader::decode_from(&mut reader)?;
        let nonce = reader.array()?;
        // An empty proposal is never sealed.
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

    /// Opens the record with the key of its stated epoch and returns its contents, after checking
    /// that they belong to the header's space, that they are the ones the id names, and that the
    /// signature of a proposal verifies. Whether its author may propose it is for the sequencer
    /// to judge, as is who signed a head request.
    pub fn open(&self, key: &SpaceKey, first: &SpaceKey) -> Result<RelayProposalBody, RelayError> {
        check_epoch(self.header.epoch, key)?;
        let bytes = open_payload(
            key,
            Subkey::RelayProposal,
            &self.header.space,
            &relay_proposal_aad(&self.header),
            &self.nonce,
            &self.ciphertext,
        )?;
        if bytes.len() > MAX_RELAY_PROPOSAL_PLAINTEXT_BYTES {
            return Err(CodecError::Bounds("relay proposal record").into());
        }
        hmac::verify(
            &id_key(&self.header.space, first)?,
            digest(&SHA256, &bytes).as_ref(),
            self.header.id.as_bytes(),
        )
        .map_err(|_| RelayError::Mismatch("proposal record id"))?;
        let body = RelayProposalBody::decode(&bytes)?;
        if body.space() != self.header.space {
            return Err(RelayError::Mismatch("space"));
        }
        Ok(body)
    }
}

impl fmt::Debug for RelayProposalRecord {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RelayProposalRecord")
            .field("header", &self.header)
            .field("ciphertext_bytes", &self.ciphertext.len())
            .finish_non_exhaustive()
    }
}
