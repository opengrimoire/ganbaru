//! The checkpoint grant: the inviter's answer to an acceptance, naming where the accepting
//! device fetches its checkpoint from the space's relay.
//!
//! Big endian, fixed length: version (1) | invitation id (16) | space id (16) | joining device
//! key (32) | relay locator (32) | fetch secret (32) | checkpoint SHA-256 (32) | checkpoint size
//! (8).
//!
//! The body travels only inside a sealed mailbox message, whose signature proves the sender and
//! whose sealing keeps the fetch secret from the relay. The reader requires the sender to be the
//! invitation's inviter and the body to name the joining device and its invitation. The digest
//! and size bind the bytes the relay serves; the checkpoint itself is then verified against the
//! space log like any other, so the grant gives no authority over what the joiner imports.

use crate::contact_mail::check_message;
use crate::error::CollaborationError;
use crate::invitation::{INVITATION_ID_BYTES, Invitation, InvitationId};
use ganbaru_contacts::PUBLIC_KEY_BYTES;
use ganbaru_sync_contracts::codec::{Reader, Writer};
use ganbaru_sync_contracts::ids::ID_BYTES;
use ganbaru_sync_contracts::mailbox::{MailboxMessage, MailboxMessageKind};
use ganbaru_sync_contracts::{CodecError, DevicePublicKey, SpaceId};

pub(crate) const CHECKPOINT_GRANT_VERSION: u8 = 1;
/// Bytes of a relay locator, a fetch secret, and a checkpoint digest.
pub const CHECKPOINT_GRANT_FIELD_BYTES: usize = 32;
/// Exact length of an encoded checkpoint grant.
pub const CHECKPOINT_GRANT_BYTES: usize =
    1 + INVITATION_ID_BYTES + ID_BYTES + PUBLIC_KEY_BYTES + 3 * CHECKPOINT_GRANT_FIELD_BYTES + 8;

/// Where one joining device fetches its checkpoint, and what it must receive.
#[derive(Clone, PartialEq, Eq)]
pub struct CheckpointGrant {
    /// The accepted invitation.
    pub invitation: InvitationId,
    /// The shared space.
    pub space: SpaceId,
    /// Device key of the joining device, from its enrollment.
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

impl std::fmt::Debug for CheckpointGrant {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CheckpointGrant")
            .field("invitation", &self.invitation)
            .field("space", &self.space)
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

impl CheckpointGrant {
    /// The fixed-length encoding.
    pub fn encode(&self) -> Vec<u8> {
        let mut writer = Writer::default();
        writer.u8(CHECKPOINT_GRANT_VERSION);
        writer.raw(self.invitation.as_bytes());
        writer.raw(self.space.as_bytes());
        writer.raw(self.device_key.as_bytes());
        writer.raw(&self.locator);
        writer.raw(&self.secret);
        writer.raw(&self.digest);
        writer.u64(self.size);
        writer.into_bytes()
    }

    /// Decodes a grant, refusing any other length, version, or trailing bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, CollaborationError> {
        if bytes.len() != CHECKPOINT_GRANT_BYTES {
            return Err(CodecError::Bounds("checkpoint grant").into());
        }
        let mut reader = Reader::new(bytes);
        if reader.u8()? != CHECKPOINT_GRANT_VERSION {
            return Err(CollaborationError::Version);
        }
        let grant = Self {
            invitation: InvitationId::from_bytes(reader.array()?),
            space: SpaceId::from_bytes(reader.array()?),
            device_key: DevicePublicKey::from_bytes(reader.array()?),
            locator: reader.array()?,
            secret: reader.array()?,
            digest: reader.array()?,
            size: reader.u64()?,
        };
        reader.finish()?;
        Ok(grant)
    }
}

/// The mailbox message that carries `grant` from `invitation`'s inviter, created at `now_ms`.
pub fn checkpoint_grant_message(
    grant: &CheckpointGrant,
    invitation: &Invitation,
    now_ms: i64,
) -> Result<MailboxMessage, CollaborationError> {
    if grant.invitation != invitation.id || grant.space != invitation.space() {
        return Err(CollaborationError::WrongSpace);
    }
    Ok(MailboxMessage::new(
        MailboxMessageKind::CheckpointGrant,
        invitation.inviter(),
        now_ms,
        grant.encode(),
    )?)
}

/// The grant an opened mailbox `message` carries for the device `device_key` joining through
/// `invitation`, checked to be current at `now_ms` and sent by the invitation's inviter.
pub fn read_checkpoint_grant(
    message: &MailboxMessage,
    invitation: &Invitation,
    device_key: &DevicePublicKey,
    now_ms: i64,
) -> Result<CheckpointGrant, CollaborationError> {
    check_message(message, MailboxMessageKind::CheckpointGrant, now_ms)?;
    if message.sender != invitation.inviter() {
        return Err(CollaborationError::WrongSender);
    }
    let grant = CheckpointGrant::decode(&message.body)?;
    if grant.invitation != invitation.id || grant.space != invitation.space() {
        return Err(CollaborationError::WrongSpace);
    }
    if &grant.device_key != device_key {
        return Err(CollaborationError::WrongEntry);
    }
    Ok(grant)
}
