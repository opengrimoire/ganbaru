//! Invitation codes: a single-use way for someone who is not yet a contact to ask for an
//! invitation.
//!
//! Code, big endian: version (1) | code id (16) | token (16) | issued and expires at
//! milliseconds (8 each) | inviter card length (2) and signed card | person signature (64) by the
//! card's key over the code domain and everything before it.
//!
//! Redemption: version (1) | code id (16) | token (16) | inviter person key (32) | created at
//! milliseconds (8) | redeemer card length (2) and signed card | person signature (64) by the
//! redeemer card's key over the redemption domain and everything before it.
//!
//! Refusal, fixed length: version (1) | code id (16) | reason (1, revoked).
//!
//! A code carries the inviter's card and a one-time token. Redeeming it sends the redeemer's
//! card and the token back; the inviter's code book matches the token in constant time, accepts
//! one redemption per code, and holds it for the inviter's approval. Approval yields only the
//! redeemer's verified card: the inviter then issues an ordinary invitation naming that key, so
//! a code never admits anyone by itself.

use crate::error::CollaborationError;
use crate::limits::{MAX_INVITATION_LIFETIME_MS, MAX_OPEN_CODES};
use crate::wire::{
    check_current, check_lifetime, decode_text, encode_text, random_array, read_person_key,
};
use ganbaru_contacts::{
    MAX_CARD_BYTES, PersonKeyPair, PersonPublicKey, SIGNATURE_BYTES, SignedCard, decode_card,
    nonces_match, verify,
};
use ganbaru_sync_contracts::CodecError;
use ganbaru_sync_contracts::codec::{Reader, Writer};
use ganbaru_sync_contracts::mailbox::MAX_MAILBOX_BODY_BYTES;
use ganbaru_sync_contracts::signing::domain_message;
use std::collections::BTreeMap;

/// Version of the code and redemption encodings.
pub const CODE_VERSION: u8 = 1;
/// Domain the inviter's person key signs a code under.
pub const CODE_SIGNATURE_DOMAIN: &[u8] = b"ganbaru-collaboration/invitation-code/v1";
/// Domain the redeemer's person key signs a redemption under.
pub const REDEMPTION_SIGNATURE_DOMAIN: &[u8] = b"ganbaru-collaboration/code-redemption/v1";
/// Prefix of the pasteable code text.
pub const CODE_TEXT_PREFIX: &str = "GANBC-";
/// Length of a code id.
pub const CODE_ID_BYTES: usize = 16;
/// Length of a code's one-time token.
pub const CODE_TOKEN_BYTES: usize = 16;

/// Largest code encoding.
pub const MAX_CODE_BYTES: usize =
    1 + CODE_ID_BYTES + CODE_TOKEN_BYTES + 8 + 8 + 2 + MAX_CARD_BYTES + SIGNATURE_BYTES;
/// Largest redemption encoding.
pub const MAX_REDEMPTION_BYTES: usize =
    1 + CODE_ID_BYTES + CODE_TOKEN_BYTES + 32 + 8 + 2 + MAX_CARD_BYTES + SIGNATURE_BYTES;
// A redemption travels in one mailbox message.
const _: () = assert!(MAX_REDEMPTION_BYTES <= MAX_MAILBOX_BODY_BYTES);
/// Exact length of an encoded code refusal.
pub const CODE_REFUSAL_BYTES: usize = 1 + CODE_ID_BYTES + 1;
/// The refusal reason for a revoked code.
const REFUSAL_REVOKED: u8 = 1;
/// The refusal reason for a code that expired before its redemption reached the inviter.
const REFUSAL_EXPIRED: u8 = 2;

/// The random id of one code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CodeId([u8; CODE_ID_BYTES]);

impl CodeId {
    /// Wraps raw id bytes.
    pub const fn from_bytes(bytes: [u8; CODE_ID_BYTES]) -> Self {
        Self(bytes)
    }

    /// Raw id bytes.
    pub const fn as_bytes(&self) -> &[u8; CODE_ID_BYTES] {
        &self.0
    }
}

/// An invitation code with the inviter's signature.
#[derive(Clone, PartialEq, Eq)]
pub struct InvitationCode {
    /// Random id of the code.
    pub id: CodeId,
    /// The one-time secret a redemption must present.
    pub token: [u8; CODE_TOKEN_BYTES],
    /// Issue time in Unix milliseconds.
    pub issued_at_ms: i64,
    /// Time after which the code can no longer be redeemed.
    pub expires_at_ms: i64,
    /// The inviter's verified contact card.
    pub inviter_card: SignedCard,
    /// The inviter's person signature over the code domain and the unsigned encoding.
    pub signature: [u8; SIGNATURE_BYTES],
}

impl std::fmt::Debug for InvitationCode {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("InvitationCode")
            .field("id", &self.id)
            .field("issued_at_ms", &self.issued_at_ms)
            .field("expires_at_ms", &self.expires_at_ms)
            .field("inviter", &self.inviter_card.card.public_key)
            .finish_non_exhaustive()
    }
}

impl InvitationCode {
    /// The inviter's person key.
    pub fn inviter(&self) -> PersonPublicKey {
        self.inviter_card.card.public_key
    }

    fn unsigned_bytes(&self) -> Vec<u8> {
        let mut writer = Writer::with_capacity(MAX_CODE_BYTES);
        writer.u8(CODE_VERSION);
        writer.raw(self.id.as_bytes());
        writer.raw(&self.token);
        writer.i64(self.issued_at_ms);
        writer.i64(self.expires_at_ms);
        write_card(&mut writer, &self.inviter_card);
        writer.into_bytes()
    }

    /// Canonical encoding.
    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = self.unsigned_bytes();
        bytes.extend_from_slice(&self.signature);
        bytes
    }

    /// Decodes a complete code, verifying the card and the code signature by the card's key.
    /// Whether the code is still current is [`Self::check_current`]'s question.
    pub fn decode(bytes: &[u8]) -> Result<Self, CollaborationError> {
        if bytes.len() > MAX_CODE_BYTES {
            return Err(CodecError::Bounds("invitation code").into());
        }
        let mut reader = Reader::new(bytes);
        if reader.u8()? != CODE_VERSION {
            return Err(CollaborationError::Version);
        }
        let id = CodeId(reader.array()?);
        let token = reader.array()?;
        let issued_at_ms = reader.i64()?;
        let expires_at_ms = reader.i64()?;
        let inviter_card = read_card(&mut reader)?;
        let signed_length = reader.position();
        let signature = reader.array::<SIGNATURE_BYTES>()?;
        reader.finish()?;
        check_lifetime(issued_at_ms, expires_at_ms)?;
        verify(
            &inviter_card.card.public_key,
            &domain_message(CODE_SIGNATURE_DOMAIN, &bytes[..signed_length]),
            &signature,
        )
        .map_err(|_| CollaborationError::Signature)?;
        Ok(Self {
            id,
            token,
            issued_at_ms,
            expires_at_ms,
            inviter_card,
            signature,
        })
    }

    /// Pasteable text form.
    pub fn to_text(&self) -> String {
        encode_text(CODE_TEXT_PREFIX, &self.encode())
    }

    /// Decodes the pasteable text form, see [`Self::decode`].
    pub fn from_text(text: &str) -> Result<Self, CollaborationError> {
        Self::decode(&decode_text(CODE_TEXT_PREFIX, text, MAX_CODE_BYTES)?)
    }

    /// Refuses a code issued further ahead than the clock tolerance or expired at `now_ms`.
    pub fn check_current(&self, now_ms: i64) -> Result<(), CollaborationError> {
        check_current(self.issued_at_ms, self.expires_at_ms, now_ms)
    }
}

/// A redemption of one code, signed by the redeemer.
#[derive(Clone, PartialEq, Eq)]
pub struct Redemption {
    /// The redeemed code.
    pub code_id: CodeId,
    /// The token the code carried.
    pub token: [u8; CODE_TOKEN_BYTES],
    /// The person who issued the code.
    pub inviter: PersonPublicKey,
    /// Creation time in Unix milliseconds.
    pub created_at_ms: i64,
    /// The redeemer's verified contact card.
    pub redeemer_card: SignedCard,
    /// The redeemer's person signature over the redemption domain and the unsigned encoding.
    pub signature: [u8; SIGNATURE_BYTES],
}

impl std::fmt::Debug for Redemption {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Redemption")
            .field("code_id", &self.code_id)
            .field("inviter", &self.inviter)
            .field("created_at_ms", &self.created_at_ms)
            .field("redeemer", &self.redeemer_card.card.public_key)
            .finish_non_exhaustive()
    }
}

impl Redemption {
    /// Redeems `code` as `person`, whose verified card is `own_card`, at `now_ms`.
    pub fn create(
        code: &InvitationCode,
        own_card: &SignedCard,
        person: &PersonKeyPair,
        now_ms: i64,
    ) -> Result<Self, CollaborationError> {
        code.check_current(now_ms)?;
        if own_card.card.public_key != person.public_key() {
            return Err(CollaborationError::CardMismatch);
        }
        if code.inviter() == person.public_key() {
            return Err(CollaborationError::NamesOwner);
        }
        let mut redemption = Self {
            code_id: code.id,
            token: code.token,
            inviter: code.inviter(),
            created_at_ms: now_ms,
            redeemer_card: own_card.clone(),
            signature: [0u8; SIGNATURE_BYTES],
        };
        redemption.signature = person.sign(&domain_message(
            REDEMPTION_SIGNATURE_DOMAIN,
            &redemption.unsigned_bytes(),
        ));
        Ok(redemption)
    }

    /// The redeemer's person key.
    pub fn redeemer(&self) -> PersonPublicKey {
        self.redeemer_card.card.public_key
    }

    fn unsigned_bytes(&self) -> Vec<u8> {
        let mut writer = Writer::with_capacity(MAX_REDEMPTION_BYTES);
        writer.u8(CODE_VERSION);
        writer.raw(self.code_id.as_bytes());
        writer.raw(&self.token);
        writer.raw(self.inviter.as_bytes());
        writer.i64(self.created_at_ms);
        write_card(&mut writer, &self.redeemer_card);
        writer.into_bytes()
    }

    /// Canonical encoding.
    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = self.unsigned_bytes();
        bytes.extend_from_slice(&self.signature);
        bytes
    }

    /// Decodes a complete redemption, verifying the card and the signature by the card's key.
    pub fn decode(bytes: &[u8]) -> Result<Self, CollaborationError> {
        if bytes.len() > MAX_REDEMPTION_BYTES {
            return Err(CodecError::Bounds("code redemption").into());
        }
        let mut reader = Reader::new(bytes);
        if reader.u8()? != CODE_VERSION {
            return Err(CollaborationError::Version);
        }
        let code_id = CodeId(reader.array()?);
        let token = reader.array()?;
        let inviter = read_person_key(&mut reader)?;
        let created_at_ms = reader.i64()?;
        let redeemer_card = read_card(&mut reader)?;
        let signed_length = reader.position();
        let signature = reader.array::<SIGNATURE_BYTES>()?;
        reader.finish()?;
        verify(
            &redeemer_card.card.public_key,
            &domain_message(REDEMPTION_SIGNATURE_DOMAIN, &bytes[..signed_length]),
            &signature,
        )
        .map_err(|_| CollaborationError::Signature)?;
        Ok(Self {
            code_id,
            token,
            inviter,
            created_at_ms,
            redeemer_card,
            signature,
        })
    }
}

/// The inviter's answer that a redeemed code will never be approved, because the inviter revoked
/// it or it had expired. Its mailbox message's signature proves the inviter sent it; the redeemer accepts it only
/// for a code it redeemed from that inviter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CodeRefusal {
    /// The refused code.
    pub code_id: CodeId,
    /// Why the code will never be approved.
    pub reason: CodeRefusalReason,
}

/// Why an inviter refused a redeemed code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeRefusalReason {
    /// The inviter revoked the code.
    Revoked,
    /// The code had expired when its redemption reached the inviter.
    Expired,
}

impl CodeRefusalReason {
    fn byte(self) -> u8 {
        match self {
            Self::Revoked => REFUSAL_REVOKED,
            Self::Expired => REFUSAL_EXPIRED,
        }
    }

    fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            REFUSAL_REVOKED => Some(Self::Revoked),
            REFUSAL_EXPIRED => Some(Self::Expired),
            _ => None,
        }
    }
}

impl CodeRefusal {
    /// The fixed-length encoding.
    pub fn encode(&self) -> Vec<u8> {
        let mut writer = Writer::with_capacity(CODE_REFUSAL_BYTES);
        writer.u8(CODE_VERSION);
        writer.raw(self.code_id.as_bytes());
        writer.u8(self.reason.byte());
        writer.into_bytes()
    }

    /// Decodes a refusal, refusing any other length, version, reason, or trailing bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, CollaborationError> {
        if bytes.len() != CODE_REFUSAL_BYTES {
            return Err(CodecError::Bounds("code refusal").into());
        }
        let mut reader = Reader::new(bytes);
        if reader.u8()? != CODE_VERSION {
            return Err(CollaborationError::Version);
        }
        let code_id = CodeId(reader.array()?);
        let reason = CodeRefusalReason::from_byte(reader.u8()?)
            .ok_or(CodecError::Malformed("code refusal reason"))?;
        reader.finish()?;
        Ok(Self { code_id, reason })
    }
}

/// What became of one issued code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodeState {
    /// Waiting for a redemption until the code expires.
    Issued,
    /// Redeemed once and waiting for the inviter's approval.
    Redeemed {
        /// The redeemer's verified card.
        redeemer: Box<SignedCard>,
        /// Redemption time in Unix milliseconds by the inviter's clock.
        redeemed_at_ms: i64,
    },
    /// The inviter approved the redemption; an invitation to the redeemer may follow.
    Approved {
        /// The approved redeemer's person key.
        redeemer: PersonPublicKey,
    },
    /// The inviter declined the redemption.
    Declined,
    /// The inviter revoked the code.
    Revoked,
}

/// One issued code and its state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssuedCode {
    /// The code as issued.
    pub code: InvitationCode,
    /// What became of it.
    pub state: CodeState,
}

impl IssuedCode {
    /// Whether the code counts toward the open limit at `now_ms`: issued and unexpired, or
    /// redeemed and still approvable.
    pub fn is_open(&self, now_ms: i64) -> bool {
        match self.state {
            CodeState::Issued => now_ms < self.code.expires_at_ms,
            CodeState::Redeemed { redeemed_at_ms, .. } => !approval_lapsed(redeemed_at_ms, now_ms),
            CodeState::Approved { .. } | CodeState::Declined | CodeState::Revoked => false,
        }
    }
}

/// Whether a redemption made at `redeemed_at_ms` was left unanswered for longer than an
/// invitation's lifetime at `now_ms`.
fn approval_lapsed(redeemed_at_ms: i64, now_ms: i64) -> bool {
    now_ms >= redeemed_at_ms.saturating_add(MAX_INVITATION_LIFETIME_MS)
}

/// A redemption waiting for the inviter's decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingApproval {
    /// The redeemed code.
    pub code_id: CodeId,
    /// The redeemer's verified card, to show the inviter before approval.
    pub redeemer: SignedCard,
}

/// Every code this device issued.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CodeBook {
    codes: BTreeMap<CodeId, IssuedCode>,
}

impl CodeBook {
    /// An empty code book.
    pub fn new() -> Self {
        Self::default()
    }

    /// A code book restored from persisted records, refusing a repeated id.
    pub fn from_records(
        records: impl IntoIterator<Item = IssuedCode>,
    ) -> Result<Self, CollaborationError> {
        let mut book = Self::new();
        for record in records {
            if book.codes.insert(record.code.id, record).is_some() {
                return Err(CollaborationError::Duplicate);
            }
        }
        Ok(book)
    }

    /// Every record, by id.
    pub fn records(&self) -> impl Iterator<Item = &IssuedCode> {
        self.codes.values()
    }

    /// Issues a code carrying `own_card`, signed by `person`, open for `lifetime_ms` from
    /// `now_ms`.
    pub fn issue(
        &mut self,
        own_card: &SignedCard,
        person: &PersonKeyPair,
        lifetime_ms: i64,
        now_ms: i64,
    ) -> Result<InvitationCode, CollaborationError> {
        if own_card.card.public_key != person.public_key() {
            return Err(CollaborationError::CardMismatch);
        }
        if lifetime_ms <= 0 || lifetime_ms > MAX_INVITATION_LIFETIME_MS {
            return Err(CollaborationError::Lifetime);
        }
        if self
            .codes
            .values()
            .filter(|code| code.is_open(now_ms))
            .count()
            >= MAX_OPEN_CODES
        {
            return Err(CollaborationError::Limit);
        }
        let mut code = InvitationCode {
            id: CodeId(random_array()?),
            token: random_array()?,
            issued_at_ms: now_ms,
            expires_at_ms: now_ms.saturating_add(lifetime_ms),
            inviter_card: own_card.clone(),
            signature: [0u8; SIGNATURE_BYTES],
        };
        check_lifetime(code.issued_at_ms, code.expires_at_ms)?;
        code.signature = person.sign(&domain_message(
            CODE_SIGNATURE_DOMAIN,
            &code.unsigned_bytes(),
        ));
        self.codes.insert(
            code.id,
            IssuedCode {
                code: code.clone(),
                state: CodeState::Issued,
            },
        );
        Ok(code)
    }

    /// Takes `redemption` at `now_ms` and holds it for approval.
    ///
    /// The code must be issued, unexpired, and not yet redeemed, the redemption must name this
    /// code's inviter and present its token, and the redeemer must be someone else. A wrong
    /// token leaves the code untouched; a second redemption of a redeemed code is a replay.
    pub fn redeem(
        &mut self,
        redemption: &Redemption,
        now_ms: i64,
    ) -> Result<PendingApproval, CollaborationError> {
        let record = self
            .codes
            .get_mut(&redemption.code_id)
            .ok_or(CollaborationError::Unknown)?;
        match record.state {
            CodeState::Issued => {}
            CodeState::Redeemed { .. } | CodeState::Approved { .. } | CodeState::Declined => {
                return Err(CollaborationError::Replayed);
            }
            CodeState::Revoked => return Err(CollaborationError::Revoked),
        }
        if now_ms >= record.code.expires_at_ms {
            return Err(CollaborationError::Expired);
        }
        if redemption.inviter != record.code.inviter() {
            return Err(CollaborationError::WrongInviter);
        }
        if !nonces_match(&redemption.token, &record.code.token) {
            return Err(CollaborationError::WrongToken);
        }
        if redemption.redeemer() == record.code.inviter() {
            return Err(CollaborationError::NamesOwner);
        }
        record.state = CodeState::Redeemed {
            redeemer: Box::new(redemption.redeemer_card.clone()),
            redeemed_at_ms: now_ms,
        };
        Ok(PendingApproval {
            code_id: redemption.code_id,
            redeemer: redemption.redeemer_card.clone(),
        })
    }

    /// Approves the redemption of `id` at `now_ms` and returns the redeemer's verified card, from
    /// which the inviter issues an invitation. A redemption left unanswered for longer than an
    /// invitation's lifetime lapses.
    pub fn approve(&mut self, id: &CodeId, now_ms: i64) -> Result<SignedCard, CollaborationError> {
        let record = self.codes.get_mut(id).ok_or(CollaborationError::Unknown)?;
        let CodeState::Redeemed {
            redeemer,
            redeemed_at_ms,
        } = &record.state
        else {
            return Err(CollaborationError::NotPending);
        };
        if approval_lapsed(*redeemed_at_ms, now_ms) {
            return Err(CollaborationError::Expired);
        }
        let redeemer = SignedCard::clone(redeemer);
        record.state = CodeState::Approved {
            redeemer: redeemer.card.public_key,
        };
        Ok(redeemer)
    }

    /// Declines the redemption of `id`. The code stays used.
    pub fn decline(&mut self, id: &CodeId) -> Result<(), CollaborationError> {
        let record = self.codes.get_mut(id).ok_or(CollaborationError::Unknown)?;
        if !matches!(record.state, CodeState::Redeemed { .. }) {
            return Err(CollaborationError::NotPending);
        }
        record.state = CodeState::Declined;
        Ok(())
    }

    /// Revokes `id` while it is issued or waiting for approval, and returns the card of the
    /// redeemer that was waiting, whom the inviter tells the code was revoked.
    pub fn revoke(&mut self, id: &CodeId) -> Result<Option<SignedCard>, CollaborationError> {
        let record = self.codes.get_mut(id).ok_or(CollaborationError::Unknown)?;
        let redeemer = match &record.state {
            CodeState::Issued => None,
            CodeState::Redeemed { redeemer, .. } => Some(SignedCard::clone(redeemer)),
            CodeState::Approved { .. } | CodeState::Declined | CodeState::Revoked => {
                return Err(CollaborationError::NotPending);
            }
        };
        record.state = CodeState::Revoked;
        Ok(redeemer)
    }

    /// Whether `redemption` is answered with a revoked [`CodeRefusal`]: its code was revoked,
    /// and a holder of the code sent it, as [`Self::held_code`] decides.
    pub fn answers_revoked(&self, redemption: &Redemption) -> bool {
        self.held_code(redemption)
            .is_some_and(|record| matches!(record.state, CodeState::Revoked))
    }

    /// The code `redemption` redeems, when it names this code's inviter, presents the code's
    /// token, and comes from someone else. Only a holder of the code may learn why it is
    /// refused; a guessed id or token finds nothing.
    pub fn held_code(&self, redemption: &Redemption) -> Option<&IssuedCode> {
        let record = self.codes.get(&redemption.code_id)?;
        (redemption.inviter == record.code.inviter()
            && nonces_match(&redemption.token, &record.code.token)
            && redemption.redeemer() != record.code.inviter())
        .then_some(record)
    }
}

pub(crate) fn write_card(writer: &mut Writer, card: &SignedCard) {
    writer.u16(u16::try_from(card.bytes.len()).unwrap_or(u16::MAX));
    writer.raw(&card.bytes);
}

pub(crate) fn read_card(reader: &mut Reader<'_>) -> Result<SignedCard, CollaborationError> {
    let length = usize::from(reader.u16()?);
    if length > MAX_CARD_BYTES {
        return Err(CodecError::Bounds("contact card").into());
    }
    decode_card(reader.take(length)?).map_err(|_| CollaborationError::Card)
}
