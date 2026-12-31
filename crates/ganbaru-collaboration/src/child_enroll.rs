//! Child enrollment over the relay: a parent member's request that the parent's anchor enroll
//! its device in a child space, and the anchor's answer: a grant naming where the device
//! fetches the child's checkpoint, or a refusal saying that the child does not list the person.
//!
//! Request, big endian: version (1) | parent space id (16) | proposal length (4) | proposal.
//! The proposal is the device-signed `PersonDevice` proposal for the child that the LAN path
//! sends in `SyncChildEnroll`, in the same canonical encoding, and it decodes through the same
//! decoder, which verifies the device signature and the person signature of the certificate.
//! The reader requires the mailbox sender to be the certified person.
//!
//! Grant, big endian, fixed length: version (1) | parent space id (16) | child space id (16) |
//! enrolled device key (32) | relay locator (32) | fetch secret (32) | checkpoint SHA-256 (32) |
//! checkpoint size (8).
//!
//! Refusal, big endian, fixed length: version (1) | parent space id (16) | child space id (16) |
//! refused device key (32).
//!
//! All travel only inside sealed mailbox messages. None carries authority: the anchor runs the
//! request through the gate every LAN child enrollment passes, and the member requires the
//! sender of a grant or refusal to be the person of the anchor it asked. It fetches a grant only
//! from the relay the parent's log names, and verifies the checkpoint against the charter digest
//! the parent's bind names. A grant never names its own relay. A refusal makes the member drop
//! only rows the parent's log can bring back.

use crate::checkpoint_grant::CHECKPOINT_GRANT_FIELD_BYTES;
use crate::contact_mail::check_message;
use crate::error::CollaborationError;
use ganbaru_contacts::{PUBLIC_KEY_BYTES, PersonPublicKey};
use ganbaru_sync_contracts::codec::{Reader, Writer};
use ganbaru_sync_contracts::ids::ID_BYTES;
use ganbaru_sync_contracts::mailbox::{MAX_MAILBOX_BODY_BYTES, MailboxMessage, MailboxMessageKind};
use ganbaru_sync_contracts::{CodecError, DevicePublicKey, Entry, SignedProposal, SpaceId};

pub(crate) const CHILD_ENROLL_REQUEST_VERSION: u8 = 1;
pub(crate) const CHILD_CHECKPOINT_GRANT_VERSION: u8 = 1;
pub(crate) const CHILD_ENROLL_REFUSAL_VERSION: u8 = 1;
/// Largest encoded child enrollment request: what one mailbox body holds.
pub const MAX_CHILD_ENROLL_REQUEST_BYTES: usize = MAX_MAILBOX_BODY_BYTES;
/// Exact length of an encoded child checkpoint grant.
pub const CHILD_CHECKPOINT_GRANT_BYTES: usize =
    1 + 2 * ID_BYTES + PUBLIC_KEY_BYTES + 3 * CHECKPOINT_GRANT_FIELD_BYTES + 8;
/// Exact length of an encoded child enrollment refusal.
pub const CHILD_ENROLL_REFUSAL_BYTES: usize = 1 + 2 * ID_BYTES + PUBLIC_KEY_BYTES;

/// A parent member's request to enroll its device in a child space of `parent`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChildEnrollRequest {
    /// The parent space whose log vouches for the device.
    pub parent: SpaceId,
    /// The device-signed `PersonDevice` proposal for the child.
    pub proposal: SignedProposal,
}

impl ChildEnrollRequest {
    /// The canonical encoding.
    pub fn encode(&self) -> Vec<u8> {
        let mut writer = Writer::default();
        writer.u8(CHILD_ENROLL_REQUEST_VERSION);
        writer.raw(self.parent.as_bytes());
        writer.bytes_u32(&self.proposal.encode());
        writer.into_bytes()
    }

    /// Decodes a request under [`MAX_CHILD_ENROLL_REQUEST_BYTES`], verifying the proposal's
    /// signatures and refusing an unknown version, a proposal of another entry kind, a proposal
    /// naming the parent itself, or trailing bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, CollaborationError> {
        if bytes.len() > MAX_CHILD_ENROLL_REQUEST_BYTES {
            return Err(CodecError::Bounds("child enrollment request").into());
        }
        let mut reader = Reader::new(bytes);
        if reader.u8()? != CHILD_ENROLL_REQUEST_VERSION {
            return Err(CollaborationError::Version);
        }
        let parent = SpaceId::from_bytes(reader.array()?);
        let proposal = SignedProposal::decode(
            reader.bytes_u32(MAX_CHILD_ENROLL_REQUEST_BYTES, "child enrollment proposal")?,
        )?;
        reader.finish()?;
        let request = Self { parent, proposal };
        request.person()?;
        if request.proposal.proposal.space == parent {
            return Err(CollaborationError::WrongSpace);
        }
        Ok(request)
    }

    /// The person the proposal's certificate names.
    fn person(&self) -> Result<PersonPublicKey, CollaborationError> {
        match &self.proposal.proposal.entry {
            Entry::PersonDevice(device) => Ok(device.certificate.certificate.person_key),
            _ => Err(CollaborationError::WrongEntry),
        }
    }
}

/// The mailbox message that carries `request` from the person its certificate names, created
/// at `now_ms`.
pub fn child_enroll_request_message(
    request: &ChildEnrollRequest,
    now_ms: i64,
) -> Result<MailboxMessage, CollaborationError> {
    let sender = request.person()?;
    if request.proposal.proposal.space == request.parent {
        return Err(CollaborationError::WrongSpace);
    }
    Ok(MailboxMessage::new(
        MailboxMessageKind::ChildEnrollRequest,
        sender,
        now_ms,
        request.encode(),
    )?)
}

/// The request an opened mailbox `message` carries, checked to be current at `now_ms` and sent
/// by the person the proposal's certificate names.
pub fn read_child_enroll_request(
    message: &MailboxMessage,
    now_ms: i64,
) -> Result<ChildEnrollRequest, CollaborationError> {
    check_message(message, MailboxMessageKind::ChildEnrollRequest, now_ms)?;
    let request = ChildEnrollRequest::decode(&message.body)?;
    if request.person()? != message.sender {
        return Err(CollaborationError::WrongSender);
    }
    Ok(request)
}

/// Where one device enrolled in the child space `child` of `parent` fetches the child's
/// checkpoint, and what it must receive.
#[derive(Clone, PartialEq, Eq)]
pub struct ChildCheckpointGrant {
    /// The parent space whose anchor answered.
    pub parent: SpaceId,
    /// The child space.
    pub child: SpaceId,
    /// Device key of the enrolled device, from its certificate.
    pub device_key: DevicePublicKey,
    /// The relay locator of the stored checkpoint.
    pub locator: [u8; CHECKPOINT_GRANT_FIELD_BYTES],
    /// The single-use fetch secret.
    pub secret: [u8; CHECKPOINT_GRANT_FIELD_BYTES],
    /// SHA-256 of the sealed checkpoint bytes.
    pub digest: [u8; CHECKPOINT_GRANT_FIELD_BYTES],
    /// Length of the sealed checkpoint bytes.
    pub size: u64,
}

impl std::fmt::Debug for ChildCheckpointGrant {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ChildCheckpointGrant")
            .field("parent", &self.parent)
            .field("child", &self.child)
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

impl ChildCheckpointGrant {
    /// The fixed-length encoding.
    pub fn encode(&self) -> Vec<u8> {
        let mut writer = Writer::default();
        writer.u8(CHILD_CHECKPOINT_GRANT_VERSION);
        writer.raw(self.parent.as_bytes());
        writer.raw(self.child.as_bytes());
        writer.raw(self.device_key.as_bytes());
        writer.raw(&self.locator);
        writer.raw(&self.secret);
        writer.raw(&self.digest);
        writer.u64(self.size);
        writer.into_bytes()
    }

    /// Decodes a grant, refusing any other length, version, a grant naming the parent as its
    /// own child, or trailing bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, CollaborationError> {
        if bytes.len() != CHILD_CHECKPOINT_GRANT_BYTES {
            return Err(CodecError::Bounds("child checkpoint grant").into());
        }
        let mut reader = Reader::new(bytes);
        if reader.u8()? != CHILD_CHECKPOINT_GRANT_VERSION {
            return Err(CollaborationError::Version);
        }
        let grant = Self {
            parent: SpaceId::from_bytes(reader.array()?),
            child: SpaceId::from_bytes(reader.array()?),
            device_key: DevicePublicKey::from_bytes(reader.array()?),
            locator: reader.array()?,
            secret: reader.array()?,
            digest: reader.array()?,
            size: reader.u64()?,
        };
        reader.finish()?;
        if grant.parent == grant.child {
            return Err(CollaborationError::WrongSpace);
        }
        Ok(grant)
    }
}

/// The mailbox message that carries `grant` from `sender`, the person of the parent's anchor,
/// created at `now_ms`.
pub fn child_checkpoint_grant_message(
    grant: &ChildCheckpointGrant,
    sender: PersonPublicKey,
    now_ms: i64,
) -> Result<MailboxMessage, CollaborationError> {
    if grant.parent == grant.child {
        return Err(CollaborationError::WrongSpace);
    }
    Ok(MailboxMessage::new(
        MailboxMessageKind::ChildCheckpointGrant,
        sender,
        now_ms,
        grant.encode(),
    )?)
}

/// The grant an opened mailbox `message` carries for the device `device_key`, checked to be
/// current at `now_ms`. The caller still requires the sender to be the person of the parent's
/// anchor and the child to be one the parent's log binds, which only the log can tell.
pub fn read_child_checkpoint_grant(
    message: &MailboxMessage,
    device_key: &DevicePublicKey,
    now_ms: i64,
) -> Result<ChildCheckpointGrant, CollaborationError> {
    check_message(message, MailboxMessageKind::ChildCheckpointGrant, now_ms)?;
    let grant = ChildCheckpointGrant::decode(&message.body)?;
    if &grant.device_key != device_key {
        return Err(CollaborationError::WrongEntry);
    }
    Ok(grant)
}

/// The anchor's answer to one device that the child space `child` of `parent` does not list its
/// person. It says nothing about who the child lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChildEnrollRefusal {
    /// The parent space the request named.
    pub parent: SpaceId,
    /// The child space.
    pub child: SpaceId,
    /// Device key of the refused device, from its certificate.
    pub device_key: DevicePublicKey,
}

impl ChildEnrollRefusal {
    /// The fixed-length encoding.
    pub fn encode(&self) -> Vec<u8> {
        let mut writer = Writer::default();
        writer.u8(CHILD_ENROLL_REFUSAL_VERSION);
        writer.raw(self.parent.as_bytes());
        writer.raw(self.child.as_bytes());
        writer.raw(self.device_key.as_bytes());
        writer.into_bytes()
    }

    /// Decodes a refusal, refusing any other length, version, a refusal naming the parent as its
    /// own child, or trailing bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, CollaborationError> {
        if bytes.len() != CHILD_ENROLL_REFUSAL_BYTES {
            return Err(CodecError::Bounds("child enrollment refusal").into());
        }
        let mut reader = Reader::new(bytes);
        if reader.u8()? != CHILD_ENROLL_REFUSAL_VERSION {
            return Err(CollaborationError::Version);
        }
        let refusal = Self {
            parent: SpaceId::from_bytes(reader.array()?),
            child: SpaceId::from_bytes(reader.array()?),
            device_key: DevicePublicKey::from_bytes(reader.array()?),
        };
        reader.finish()?;
        if refusal.parent == refusal.child {
            return Err(CollaborationError::WrongSpace);
        }
        Ok(refusal)
    }
}

/// The mailbox message that carries `refusal` from `sender`, the person of the anchor that was
/// asked, created at `now_ms`.
pub fn child_enroll_refusal_message(
    refusal: &ChildEnrollRefusal,
    sender: PersonPublicKey,
    now_ms: i64,
) -> Result<MailboxMessage, CollaborationError> {
    if refusal.parent == refusal.child {
        return Err(CollaborationError::WrongSpace);
    }
    Ok(MailboxMessage::new(
        MailboxMessageKind::ChildEnrollRefusal,
        sender,
        now_ms,
        refusal.encode(),
    )?)
}

/// The refusal an opened mailbox `message` carries for the device `device_key`, checked to be
/// current at `now_ms`. The caller still requires the sender to be the person of the anchor it
/// asked and the child to be one the parent's log binds, which only the log can tell.
pub fn read_child_enroll_refusal(
    message: &MailboxMessage,
    device_key: &DevicePublicKey,
    now_ms: i64,
) -> Result<ChildEnrollRefusal, CollaborationError> {
    check_message(message, MailboxMessageKind::ChildEnrollRefusal, now_ms)?;
    let refusal = ChildEnrollRefusal::decode(&message.body)?;
    if &refusal.device_key != device_key {
        return Err(CollaborationError::WrongEntry);
    }
    Ok(refusal)
}
