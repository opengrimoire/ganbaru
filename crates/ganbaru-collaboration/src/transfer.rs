//! The ownership transfer exchange: the owner's offer of a shared space to one member, and the
//! member's answer.
//!
//! Offer, big endian and fixed length: version (1) | offer id (16) | space id (16) | candidate
//! person key (32) | offered at ms (8) | expires at ms (8).
//!
//! Answer: version (1) | offer id (16) | space id (16) | decision (1), then for an acceptance
//! the candidate's desktop id (u8 length, 1 to the device id bound) and the admin public key
//! that desktop takes the space with (32), and its endpoints (u8 count up to the anchor endpoint
//! bound, each a u8 length and a `host:port` address).
//!
//! Both travel only inside sealed mailbox messages, whose signature proves the sender. The
//! offer's reader requires it to name the reading person and to be current; that its sender
//! owns the space is checked against the space log by the caller, since only the log knows. The
//! answer's reader requires the sender to be the offer's candidate and the body to name the
//! offer. Neither gives authority by itself: the transfer happens only when the anchor
//! sequences the owner's admin grant to the candidate's desktop and that desktop's take.

use crate::contact_mail::check_message;
use crate::error::CollaborationError;
use crate::invitation::{ENDPOINT_LIST_BYTES, read_endpoints, write_endpoints};
use crate::limits::{CLOCK_TOLERANCE_MS, MAX_ANCHOR_ENDPOINTS, MAX_TRANSFER_OFFER_LIFETIME_MS};
use crate::wire::random_array;
use ganbaru_contacts::{PUBLIC_KEY_BYTES, PersonPublicKey};
use ganbaru_sync_contracts::authorization::validate_server_endpoint;
use ganbaru_sync_contracts::bounds::MAX_DEVICE_ID_BYTES;
use ganbaru_sync_contracts::codec::{Reader, Writer};
use ganbaru_sync_contracts::ids::ID_BYTES;
use ganbaru_sync_contracts::mailbox::{MailboxMessage, MailboxMessageKind};
use ganbaru_sync_contracts::{AdminPublicKey, CodecError, SpaceId};

pub(crate) const TRANSFER_VERSION: u8 = 1;
/// Bytes of a transfer offer id.
pub const TRANSFER_OFFER_ID_BYTES: usize = 16;
/// Exact length of an encoded transfer offer.
pub const TRANSFER_OFFER_BYTES: usize =
    1 + TRANSFER_OFFER_ID_BYTES + ID_BYTES + PUBLIC_KEY_BYTES + 8 + 8;
/// Length of an encoded declining answer.
pub const TRANSFER_DECLINE_BYTES: usize = 1 + TRANSFER_OFFER_ID_BYTES + ID_BYTES + 1;
/// Longest encoded transfer answer.
pub const MAX_TRANSFER_ANSWER_BYTES: usize =
    TRANSFER_DECLINE_BYTES + 1 + MAX_DEVICE_ID_BYTES + 32 + ENDPOINT_LIST_BYTES;

const DECLINE: u8 = 0;
const ACCEPT: u8 = 1;

/// The random id of one transfer offer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TransferOfferId([u8; TRANSFER_OFFER_ID_BYTES]);

impl TransferOfferId {
    /// A fresh random id.
    pub fn generate() -> Result<Self, CollaborationError> {
        Ok(Self(random_array()?))
    }

    /// The id with these bytes.
    pub const fn from_bytes(bytes: [u8; TRANSFER_OFFER_ID_BYTES]) -> Self {
        Self(bytes)
    }

    /// The id's bytes.
    pub const fn as_bytes(&self) -> &[u8; TRANSFER_OFFER_ID_BYTES] {
        &self.0
    }
}

/// The owner's offer of a shared space to one member.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferOffer {
    /// The offer's id, which the answer names.
    pub id: TransferOfferId,
    /// The shared space offered.
    pub space: SpaceId,
    /// The member offered ownership.
    pub candidate: PersonPublicKey,
    /// When the owner made the offer.
    pub offered_at_ms: i64,
    /// When the offer lapses unanswered.
    pub expires_at_ms: i64,
}

impl TransferOffer {
    /// A fresh offer of `space` to `candidate` at `now_ms`, open for `lifetime_ms`.
    pub fn new(
        space: SpaceId,
        candidate: PersonPublicKey,
        lifetime_ms: i64,
        now_ms: i64,
    ) -> Result<Self, CollaborationError> {
        if lifetime_ms <= 0 || lifetime_ms > MAX_TRANSFER_OFFER_LIFETIME_MS {
            return Err(CollaborationError::Lifetime);
        }
        let expires_at_ms = now_ms
            .checked_add(lifetime_ms)
            .ok_or(CollaborationError::Lifetime)?;
        Ok(Self {
            id: TransferOfferId::generate()?,
            space,
            candidate,
            offered_at_ms: now_ms,
            expires_at_ms,
        })
    }

    /// Refuses an offer that lapsed by `now_ms`, claims a time beyond the clock tolerance, or
    /// stays open longer than an offer may.
    pub fn check_current(&self, now_ms: i64) -> Result<(), CollaborationError> {
        let lifetime = self.expires_at_ms.checked_sub(self.offered_at_ms);
        if !lifetime
            .is_some_and(|lifetime| lifetime > 0 && lifetime <= MAX_TRANSFER_OFFER_LIFETIME_MS)
        {
            return Err(CollaborationError::Lifetime);
        }
        if self.offered_at_ms > now_ms.saturating_add(CLOCK_TOLERANCE_MS) {
            return Err(CollaborationError::NotYetValid);
        }
        if now_ms >= self.expires_at_ms {
            return Err(CollaborationError::Expired);
        }
        Ok(())
    }

    /// The fixed-length encoding.
    pub fn encode(&self) -> Vec<u8> {
        let mut writer = Writer::default();
        writer.u8(TRANSFER_VERSION);
        writer.raw(self.id.as_bytes());
        writer.raw(self.space.as_bytes());
        writer.raw(self.candidate.as_bytes());
        writer.i64(self.offered_at_ms);
        writer.i64(self.expires_at_ms);
        writer.into_bytes()
    }

    /// Decodes an offer, refusing any other length, version, key, or trailing bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, CollaborationError> {
        if bytes.len() != TRANSFER_OFFER_BYTES {
            return Err(CodecError::Bounds("transfer offer").into());
        }
        let mut reader = Reader::new(bytes);
        if reader.u8()? != TRANSFER_VERSION {
            return Err(CollaborationError::Version);
        }
        let offer = Self {
            id: TransferOfferId::from_bytes(reader.array()?),
            space: SpaceId::from_bytes(reader.array()?),
            candidate: PersonPublicKey::from_slice(&reader.array::<PUBLIC_KEY_BYTES>()?)
                .map_err(|_| CodecError::Malformed("transfer candidate"))?,
            offered_at_ms: reader.i64()?,
            expires_at_ms: reader.i64()?,
        };
        reader.finish()?;
        Ok(offer)
    }
}

/// The desktop a candidate takes a space with, and the admin key it signs the take with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TakingDevice {
    /// The candidate's desktop, enrolled in the space.
    pub device_id: String,
    /// The admin key that desktop holds for the space.
    pub admin_key: AdminPublicKey,
    /// LAN addresses of the desktop as `host:port`, at most [`MAX_ANCHOR_ENDPOINTS`], where the
    /// owner's device dials it while it holds the offer and once it anchors the space.
    pub endpoints: Vec<String>,
}

/// The candidate's answer to one offer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferAnswer {
    /// The answered offer.
    pub offer: TransferOfferId,
    /// The offer's space.
    pub space: SpaceId,
    /// The desktop that takes the space, or `None` for a declined offer.
    pub accept: Option<TakingDevice>,
}

impl TransferAnswer {
    /// The encoding, bounded by [`MAX_TRANSFER_ANSWER_BYTES`].
    pub fn encode(&self) -> Result<Vec<u8>, CollaborationError> {
        let mut writer = Writer::default();
        writer.u8(TRANSFER_VERSION);
        writer.raw(self.offer.as_bytes());
        writer.raw(self.space.as_bytes());
        match &self.accept {
            None => writer.u8(DECLINE),
            Some(taking) => {
                check_device_id(&taking.device_id)?;
                check_endpoints(&taking.endpoints)?;
                writer.u8(ACCEPT);
                writer.bytes_u8(taking.device_id.as_bytes());
                writer.raw(taking.admin_key.as_bytes());
                write_endpoints(&mut writer, &taking.endpoints);
            }
        }
        Ok(writer.into_bytes())
    }

    /// Decodes an answer, refusing an unknown version or decision, a device id that is empty,
    /// too long, or not UTF-8, too many or malformed endpoints, and trailing bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, CollaborationError> {
        if bytes.len() > MAX_TRANSFER_ANSWER_BYTES {
            return Err(CodecError::Bounds("transfer answer").into());
        }
        let mut reader = Reader::new(bytes);
        if reader.u8()? != TRANSFER_VERSION {
            return Err(CollaborationError::Version);
        }
        let offer = TransferOfferId::from_bytes(reader.array()?);
        let space = SpaceId::from_bytes(reader.array()?);
        let accept = match reader.u8()? {
            DECLINE => None,
            ACCEPT => {
                let device_id = std::str::from_utf8(
                    reader.bytes_u8(MAX_DEVICE_ID_BYTES, "transfer device id")?,
                )
                .map_err(|_| CodecError::Malformed("transfer device id"))?
                .to_string();
                check_device_id(&device_id)?;
                let admin_key = AdminPublicKey::from_bytes(reader.array()?);
                let endpoints = read_endpoints(&mut reader, MAX_ANCHOR_ENDPOINTS)?;
                check_endpoints(&endpoints)?;
                Some(TakingDevice {
                    device_id,
                    admin_key,
                    endpoints,
                })
            }
            _ => return Err(CodecError::Malformed("transfer decision").into()),
        };
        reader.finish()?;
        Ok(Self {
            offer,
            space,
            accept,
        })
    }
}

fn check_endpoints(endpoints: &[String]) -> Result<(), CollaborationError> {
    if endpoints.len() > MAX_ANCHOR_ENDPOINTS
        || !endpoints
            .iter()
            .all(|endpoint| validate_server_endpoint(endpoint))
    {
        return Err(CollaborationError::Endpoint);
    }
    Ok(())
}

fn check_device_id(device_id: &str) -> Result<(), CollaborationError> {
    if device_id.is_empty() || device_id.len() > MAX_DEVICE_ID_BYTES {
        return Err(CodecError::Bounds("transfer device id").into());
    }
    Ok(())
}

/// The mailbox message that carries `offer` from the space's owner `owner`, created at
/// `now_ms`.
pub fn transfer_offer_message(
    offer: &TransferOffer,
    owner: PersonPublicKey,
    now_ms: i64,
) -> Result<MailboxMessage, CollaborationError> {
    Ok(MailboxMessage::new(
        MailboxMessageKind::TransferOffer,
        owner,
        now_ms,
        offer.encode(),
    )?)
}

/// The offer an opened mailbox `message` carries for the person `own`, checked to be current
/// at `now_ms`. The caller still checks that the sender owns the space in its log.
pub fn read_transfer_offer(
    message: &MailboxMessage,
    own: &PersonPublicKey,
    now_ms: i64,
) -> Result<TransferOffer, CollaborationError> {
    check_message(message, MailboxMessageKind::TransferOffer, now_ms)?;
    let offer = TransferOffer::decode(&message.body)?;
    if offer.candidate != *own {
        return Err(CollaborationError::WrongInvitee);
    }
    if offer.candidate == message.sender {
        return Err(CollaborationError::NamesOwner);
    }
    offer.check_current(now_ms)?;
    Ok(offer)
}

/// The mailbox message that carries `answer` to `offer` from its candidate, created at `now_ms`.
pub fn transfer_answer_message(
    answer: &TransferAnswer,
    offer: &TransferOffer,
    now_ms: i64,
) -> Result<MailboxMessage, CollaborationError> {
    if answer.offer != offer.id || answer.space != offer.space {
        return Err(CollaborationError::WrongSpace);
    }
    Ok(MailboxMessage::new(
        MailboxMessageKind::TransferAnswer,
        offer.candidate,
        now_ms,
        answer.encode()?,
    )?)
}

/// The answer an opened mailbox `message` carries to `offer`, checked to come from its
/// candidate while the offer is open at `now_ms`.
pub fn read_transfer_answer(
    message: &MailboxMessage,
    offer: &TransferOffer,
    now_ms: i64,
) -> Result<TransferAnswer, CollaborationError> {
    check_message(message, MailboxMessageKind::TransferAnswer, now_ms)?;
    if message.sender != offer.candidate {
        return Err(CollaborationError::WrongSender);
    }
    let answer = TransferAnswer::decode(&message.body)?;
    if answer.offer != offer.id || answer.space != offer.space {
        return Err(CollaborationError::WrongSpace);
    }
    offer.check_current(now_ms)?;
    Ok(answer)
}

/// The offer id a transfer answer names, read without the offer, so the receiver can find the
/// offer it answers. Nothing else in the body is trusted until [`read_transfer_answer`].
pub fn transfer_answer_offer(
    message: &MailboxMessage,
) -> Result<TransferOfferId, CollaborationError> {
    if message.kind != MailboxMessageKind::TransferAnswer {
        return Err(
            ganbaru_sync_contracts::mailbox::MailboxError::UnsupportedKind(message.kind).into(),
        );
    }
    Ok(TransferAnswer::decode(&message.body)?.offer)
}
