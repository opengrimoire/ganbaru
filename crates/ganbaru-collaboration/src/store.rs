//! The stored form of a person's collaboration records: issued invitations, issued codes,
//! received invitations, joins, and private conversation starts, as the rows of the personal
//! `collaboration_records` table.
//!
//! A row is a key, a kind, a record written once, and a state. Records and states are lowercase
//! hex of the encodings below; every state leads with its merge rank, so when two devices of the
//! person write one row concurrently the later lifecycle stage wins and a handled invitation or
//! code never reopens. Rows come from the person's own devices, yet every one is decoded under
//! fixed bounds, refuses trailing bytes, has its signatures verified again, and must carry the
//! id its key names. A row that does not decode is set aside with its key, never trusted.
//!
//! Only the device that issued an invitation or code honors its acceptance or redemption, so a
//! single-use item is consumed by one writer; other devices of the person see it and may
//! revoke it.

use crate::acceptance::{AcceptingDevice, accept_invitation};
use crate::code::{CodeBook, CodeId, CodeState, InvitationCode, IssuedCode, read_card, write_card};
use crate::error::CollaborationError;
use crate::inbox::{InvitationInbox, Receipt, ReceivedInvitation, ReceivedState};
use crate::invitation::{INVITATION_ID_BYTES, InvitationId, SignedInvitation};
use crate::join::{Join, JoinEnd, JoinRecord, JoinStatus, LogAnchor};
use crate::ledger::{InvitationLedger, IssuedInvitation, IssuedState};
use crate::message::acceptance_message;
use crate::private_start::{PrivateStart, PrivateStartId};
use crate::wire::{read_presence, write_presence};
use ganbaru_contacts::{PUBLIC_KEY_BYTES, PersonKeyPair, PersonPublicKey};
use ganbaru_sync_contracts::bounds::{
    MAX_COLLABORATION_RECORD_BYTES, MAX_COLLABORATION_STATE_BYTES, MAX_DEVICE_ID_BYTES,
};
use ganbaru_sync_contracts::codec::{Reader, Writer};
use ganbaru_sync_contracts::ids::hex;
use ganbaru_sync_contracts::mailbox::MailboxMessage;
use ganbaru_sync_contracts::{CodecError, ScopeKind, SpaceId, validate_device_id};
use std::collections::BTreeMap;

/// Version of the join record encoding.
const JOIN_RECORD_VERSION: u8 = 1;

const _: () =
    assert!(crate::invitation::MAX_INVITATION_BYTES + 3 <= MAX_COLLABORATION_RECORD_BYTES);
const _: () = assert!(
    1 + MAX_DEVICE_ID_BYTES + crate::code::MAX_CODE_BYTES <= MAX_COLLABORATION_RECORD_BYTES
);
const _: () =
    assert!(2 + 8 + 2 + ganbaru_contacts::MAX_CARD_BYTES <= MAX_COLLABORATION_STATE_BYTES);
const _: () = assert!(
    2 + 1 + MAX_DEVICE_ID_BYTES + ganbaru_sync_contracts::bounds::TLS_FINGERPRINT_BYTES
        <= MAX_COLLABORATION_STATE_BYTES
);

/// Which ledger a row belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RecordKind {
    /// An invitation this person issued.
    Issued,
    /// An invitation code this person issued.
    Code,
    /// An invitation this person received.
    Received,
    /// A join of a shared space, the registry entry once joined.
    Join,
    /// A private conversation start one of the person's desktops acts on.
    Start,
}

impl RecordKind {
    /// Every kind.
    pub const ALL: [Self; 5] = [
        Self::Issued,
        Self::Code,
        Self::Received,
        Self::Join,
        Self::Start,
    ];

    /// The stored kind, also the prefix of the row key before `:`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Issued => "issued",
            Self::Code => "code",
            Self::Received => "received",
            Self::Join => "join",
            Self::Start => "start",
        }
    }

    /// The kind stored as `text`.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == text)
    }

    fn key(self, id: &[u8]) -> String {
        format!("{}:{}", self.as_str(), hex(id))
    }
}

/// One row as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredRecord {
    /// Row key: the kind, `:`, and the hex id.
    pub key: String,
    /// The kind.
    pub kind: RecordKind,
    /// Hex of the record, written once.
    pub record: String,
    /// Hex of the state, rank first.
    pub state: String,
}

/// An issued code with the device that issued it, the only device that honors its redemption.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredCode {
    /// The handoff device id of the issuing device.
    pub issuer_device: String,
    /// The code and its state.
    pub code: IssuedCode,
}

/// A person's collaboration records, decoded.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CollaborationRecords {
    /// Issued invitations.
    pub ledger: InvitationLedger,
    /// Issued codes.
    pub codes: CodeBook,
    /// The issuing device of each code. A code without an entry here is not written back, so
    /// the caller records the issuer whenever it issues a code.
    pub code_issuers: BTreeMap<CodeId, String>,
    /// Received invitations.
    pub inbox: InvitationInbox,
    /// Joins and the joined-spaces registry, by invitation.
    pub joins: BTreeMap<InvitationId, JoinRecord>,
    /// Private conversation starts, by id.
    pub starts: BTreeMap<PrivateStartId, PrivateStart>,
    /// Keys of rows that did not decode and were left out.
    pub undecodable: Vec<String>,
}

impl CollaborationRecords {
    /// Decodes stored rows. A row that does not decode is left out and its key listed in
    /// [`Self::undecodable`]: an unknown invitation or code is refused when answered, so leaving
    /// a row out never reopens it.
    pub fn from_rows(rows: impl IntoIterator<Item = StoredRecord>) -> Self {
        let mut issued = Vec::new();
        let mut codes = Vec::new();
        let mut received = Vec::new();
        let mut joins = BTreeMap::new();
        let mut starts = BTreeMap::new();
        let mut undecodable = Vec::new();
        for row in rows {
            let decoded = match row.kind {
                RecordKind::Issued => decode_issued(&row).map(|record| issued.push(record)),
                RecordKind::Code => decode_code(&row).map(|record| codes.push(record)),
                RecordKind::Received => decode_received(&row).map(|record| received.push(record)),
                RecordKind::Join => decode_join(&row).map(|record| {
                    joins.insert(record.invitation, record);
                }),
                RecordKind::Start => decode_start(&row).map(|start| {
                    starts.insert(start.id, start);
                }),
            };
            if decoded.is_err() {
                undecodable.push(row.key);
            }
        }
        let code_issuers = codes
            .iter()
            .map(|stored: &StoredCode| (stored.code.code.id, stored.issuer_device.clone()))
            .collect();
        Self {
            ledger: InvitationLedger::from_records(issued).unwrap_or_default(),
            codes: CodeBook::from_records(codes.into_iter().map(|stored| stored.code))
                .unwrap_or_default(),
            code_issuers,
            inbox: InvitationInbox::from_entries(received).unwrap_or_default(),
            joins,
            starts,
            undecodable,
        }
    }

    /// Accepts the pending received invitation `id` as `person` from `accepting` at `now_ms`,
    /// once the person chose to: signs the acceptance, marks the invitation accepted, records
    /// the join the accepting device drives, and returns the mailbox message that carries the
    /// acceptance to the inviter.
    ///
    /// Refuses an unknown, answered, or expired invitation and one this person already holds a
    /// join for; nothing changes when the acceptance cannot be signed. The caller saves the
    /// records before sending the message, so a join exists for every acceptance sent.
    pub fn accept_received(
        &mut self,
        id: &InvitationId,
        person: &PersonKeyPair,
        accepting: AcceptingDevice<'_>,
        now_ms: i64,
    ) -> Result<MailboxMessage, CollaborationError> {
        let entry = self.inbox.get(id).ok_or(CollaborationError::Unknown)?;
        if entry.state != ReceivedState::Pending {
            return Err(CollaborationError::NotPending);
        }
        if now_ms >= entry.invitation.invitation.expires_at_ms {
            return Err(CollaborationError::Expired);
        }
        if self.joins.contains_key(id) {
            return Err(CollaborationError::Duplicate);
        }
        let invitation = entry.invitation.clone();
        let device = accepting.certificate.certificate.device_id.clone();
        let acceptance = accept_invitation(&invitation, person, accepting, now_ms)?;
        let message = acceptance_message(&acceptance, now_ms)?;
        self.inbox.accept(id, now_ms)?;
        self.joins
            .insert(*id, Join::accepted(&invitation, &device).record());
        Ok(message)
    }

    /// Whether `device_id` issued the invitation `id`, the only device that honors its
    /// acceptance.
    pub fn issued_invitation_here(&self, id: &InvitationId, device_id: &str) -> bool {
        self.ledger.get(id).is_some_and(|record| {
            record
                .invitation
                .invitation
                .inviter_device
                .certificate
                .device_id
                == device_id
        })
    }

    /// Whether `device_id` issued the code `id`, the only device that honors its redemption.
    pub fn issued_code_here(&self, id: &CodeId, device_id: &str) -> bool {
        self.code_issuers
            .get(id)
            .is_some_and(|issuer| issuer == device_id)
    }

    /// Every row the records encode, keyed uniquely.
    pub fn rows(&self) -> Vec<StoredRecord> {
        let mut rows = Vec::new();
        rows.extend(self.ledger.records().map(issued_row));
        rows.extend(self.codes.records().filter_map(|code| {
            self.code_issuers
                .get(&code.code.id)
                .map(|issuer| code_row(code, issuer))
        }));
        rows.extend(self.inbox.entries().map(received_row));
        rows.extend(self.joins.values().map(join_row));
        rows.extend(self.starts.values().map(start_row));
        rows
    }
}

/// The row of a private conversation start.
pub fn start_row(start: &PrivateStart) -> StoredRecord {
    StoredRecord {
        key: RecordKind::Start.key(start.id.as_bytes()),
        kind: RecordKind::Start,
        record: hex(&start.encode_record()),
        state: hex(&start.encode_state()),
    }
}

fn decode_start(row: &StoredRecord) -> Result<PrivateStart, CollaborationError> {
    let start = PrivateStart::decode(&record_bytes(row)?, &state_bytes(row)?)?;
    check_key(row, start.id.as_bytes())?;
    Ok(start)
}

/// The row of an issued invitation.
pub fn issued_row(record: &IssuedInvitation) -> StoredRecord {
    let mut state = Writer::with_capacity(42);
    match record.state {
        IssuedState::Pending => {
            state.u8(0);
            state.u8(0);
        }
        IssuedState::Accepted {
            accepted_at_ms,
            enrollment,
        } => {
            state.u8(1);
            state.u8(1);
            state.i64(accepted_at_ms);
            state.raw(&enrollment);
        }
        IssuedState::Revoked { revoked_at_ms } => {
            state.u8(1);
            state.u8(2);
            state.i64(revoked_at_ms);
        }
    }
    StoredRecord {
        key: RecordKind::Issued.key(record.invitation.invitation.id.as_bytes()),
        kind: RecordKind::Issued,
        record: hex(&record.invitation.encode()),
        state: hex(&state.into_bytes()),
    }
}

/// The row of a code `issuer_device` issued.
pub fn code_row(record: &IssuedCode, issuer_device: &str) -> StoredRecord {
    let mut body = Writer::with_capacity(1024);
    write_device_id(&mut body, issuer_device);
    body.raw(&record.code.encode());
    let mut state = Writer::with_capacity(64);
    match &record.state {
        CodeState::Issued => {
            state.u8(0);
            state.u8(0);
        }
        CodeState::Redeemed {
            redeemer,
            redeemed_at_ms,
        } => {
            state.u8(1);
            state.u8(1);
            state.i64(*redeemed_at_ms);
            write_card(&mut state, redeemer);
        }
        CodeState::Approved { redeemer } => {
            state.u8(2);
            state.u8(2);
            state.raw(redeemer.as_bytes());
        }
        CodeState::Declined => {
            state.u8(2);
            state.u8(3);
        }
        CodeState::Revoked => {
            state.u8(2);
            state.u8(4);
        }
    }
    StoredRecord {
        key: RecordKind::Code.key(record.code.id.as_bytes()),
        kind: RecordKind::Code,
        record: hex(&body.into_bytes()),
        state: hex(&state.into_bytes()),
    }
}

/// The row of a received invitation.
pub fn received_row(entry: &ReceivedInvitation) -> StoredRecord {
    let mut body = Writer::with_capacity(4096);
    match entry.receipt {
        Receipt::Presented { consumes_once } => {
            body.u8(0);
            write_presence(&mut body, consumes_once);
        }
        Receipt::Held => {
            body.u8(1);
            write_presence(&mut body, false);
        }
        Receipt::Dropped => {
            body.u8(2);
            write_presence(&mut body, false);
        }
    }
    write_presence(&mut body, entry.from_unknown);
    body.raw(&entry.invitation.encode());
    let (rank, tag) = match entry.state {
        ReceivedState::Pending => (0, 0),
        ReceivedState::Accepted => (1, 1),
        ReceivedState::Declined => (1, 2),
    };
    StoredRecord {
        key: RecordKind::Received.key(entry.invitation.invitation.id.as_bytes()),
        kind: RecordKind::Received,
        record: hex(&body.into_bytes()),
        state: hex(&[rank, tag]),
    }
}

/// The row of a join.
pub fn join_row(record: &JoinRecord) -> StoredRecord {
    let mut body = Writer::with_capacity(256);
    body.u8(JOIN_RECORD_VERSION);
    body.raw(record.invitation.as_bytes());
    write_device_id(&mut body, &record.device);
    body.raw(record.space.as_bytes());
    body.raw(&record.charter);
    body.u8(record.scope.map_or(0, ScopeKind::code));
    body.i64(record.enroll_by_ms);
    let mut state = Writer::with_capacity(256);
    state.u8(record.status.rank());
    match &record.status {
        JoinStatus::Waiting => state.u8(0),
        JoinStatus::Joined { anchor } => {
            state.u8(1);
            write_device_id(&mut state, &anchor.device_id);
            state.raw(&anchor.tls_fingerprint);
        }
        JoinStatus::Ended(end) => {
            state.u8(2);
            state.u8(match end {
                JoinEnd::Lapsed => 0,
                JoinEnd::Refused => 1,
                JoinEnd::Removed => 2,
                JoinEnd::Left => 3,
            });
        }
    }
    StoredRecord {
        key: RecordKind::Join.key(record.invitation.as_bytes()),
        kind: RecordKind::Join,
        record: hex(&body.into_bytes()),
        state: hex(&state.into_bytes()),
    }
}

fn decode_issued(row: &StoredRecord) -> Result<IssuedInvitation, CollaborationError> {
    let invitation = SignedInvitation::decode(&record_bytes(row)?)?;
    check_key(row, invitation.invitation.id.as_bytes())?;
    let state = state_bytes(row)?;
    let mut reader = Reader::new(&state);
    let rank = reader.u8()?;
    let state = match (rank, reader.u8()?) {
        (0, 0) => IssuedState::Pending,
        (1, 1) => IssuedState::Accepted {
            accepted_at_ms: reader.i64()?,
            enrollment: reader.array()?,
        },
        (1, 2) => IssuedState::Revoked {
            revoked_at_ms: reader.i64()?,
        },
        _ => return Err(malformed("issued invitation state")),
    };
    reader.finish()?;
    Ok(IssuedInvitation { invitation, state })
}

fn decode_code(row: &StoredRecord) -> Result<StoredCode, CollaborationError> {
    let body = record_bytes(row)?;
    let mut reader = Reader::new(&body);
    let issuer_device = read_device_id(&mut reader)?;
    let code = InvitationCode::decode(reader.take(reader.remaining())?)?;
    check_key(row, code.id.as_bytes())?;
    let state = state_bytes(row)?;
    let mut reader = Reader::new(&state);
    let rank = reader.u8()?;
    let state = match (rank, reader.u8()?) {
        (0, 0) => CodeState::Issued,
        (1, 1) => {
            let redeemed_at_ms = reader.i64()?;
            CodeState::Redeemed {
                redeemer: Box::new(read_card(&mut reader)?),
                redeemed_at_ms,
            }
        }
        (2, 2) => CodeState::Approved {
            redeemer: PersonPublicKey::from_slice(&reader.array::<PUBLIC_KEY_BYTES>()?)
                .map_err(|_| malformed("redeemer key"))?,
        },
        (2, 3) => CodeState::Declined,
        (2, 4) => CodeState::Revoked,
        _ => return Err(malformed("code state")),
    };
    reader.finish()?;
    Ok(StoredCode {
        issuer_device,
        code: IssuedCode { code, state },
    })
}

fn decode_received(row: &StoredRecord) -> Result<ReceivedInvitation, CollaborationError> {
    let body = record_bytes(row)?;
    let mut reader = Reader::new(&body);
    let receipt = match reader.u8()? {
        0 => Receipt::Presented {
            consumes_once: read_presence(&mut reader)?,
        },
        1 if !read_presence(&mut reader)? => Receipt::Held,
        2 if !read_presence(&mut reader)? => Receipt::Dropped,
        _ => return Err(malformed("receipt")),
    };
    let from_unknown = read_presence(&mut reader)?;
    let invitation = SignedInvitation::decode(reader.take(reader.remaining())?)?;
    check_key(row, invitation.invitation.id.as_bytes())?;
    let state = state_bytes(row)?;
    let state = match state.as_slice() {
        [0, 0] => ReceivedState::Pending,
        [1, 1] => ReceivedState::Accepted,
        [1, 2] => ReceivedState::Declined,
        _ => return Err(malformed("received invitation state")),
    };
    Ok(ReceivedInvitation {
        invitation,
        receipt,
        from_unknown,
        state,
    })
}

fn decode_join(row: &StoredRecord) -> Result<JoinRecord, CollaborationError> {
    let body = record_bytes(row)?;
    let mut reader = Reader::new(&body);
    if reader.u8()? != JOIN_RECORD_VERSION {
        return Err(CollaborationError::Version);
    }
    let invitation = InvitationId::from_bytes(reader.array::<INVITATION_ID_BYTES>()?);
    let device = read_device_id(&mut reader)?;
    let space = SpaceId::from_bytes(reader.array()?);
    let charter = reader.array()?;
    let scope = match reader.u8()? {
        0 => None,
        code => Some(ScopeKind::from_code(code).ok_or(malformed("scope kind"))?),
    };
    let enroll_by_ms = reader.i64()?;
    reader.finish()?;
    check_key(row, invitation.as_bytes())?;
    let state = state_bytes(row)?;
    let mut reader = Reader::new(&state);
    let rank = reader.u8()?;
    let status = match reader.u8()? {
        0 => JoinStatus::Waiting,
        1 => JoinStatus::Joined {
            anchor: LogAnchor {
                device_id: read_device_id(&mut reader)?,
                tls_fingerprint: reader.array()?,
            },
        },
        2 => JoinStatus::Ended(match reader.u8()? {
            0 => JoinEnd::Lapsed,
            1 => JoinEnd::Refused,
            2 => JoinEnd::Removed,
            3 => JoinEnd::Left,
            _ => return Err(malformed("join end")),
        }),
        _ => return Err(malformed("join status")),
    };
    reader.finish()?;
    if rank != status.rank() {
        return Err(malformed("join rank"));
    }
    Ok(JoinRecord {
        invitation,
        device,
        space,
        charter,
        scope,
        enroll_by_ms,
        status,
    })
}

fn malformed(what: &'static str) -> CollaborationError {
    CodecError::Malformed(what).into()
}

fn check_key(row: &StoredRecord, id: &[u8]) -> Result<(), CollaborationError> {
    if row.key == row.kind.key(id) {
        Ok(())
    } else {
        Err(malformed("record key"))
    }
}

fn record_bytes(row: &StoredRecord) -> Result<Vec<u8>, CollaborationError> {
    let bytes = decode_hex(&row.record, MAX_COLLABORATION_RECORD_BYTES)?;
    if bytes.is_empty() {
        return Err(malformed("empty record"));
    }
    Ok(bytes)
}

fn state_bytes(row: &StoredRecord) -> Result<Vec<u8>, CollaborationError> {
    decode_hex(&row.state, MAX_COLLABORATION_STATE_BYTES)
}

fn write_device_id(writer: &mut Writer, device_id: &str) {
    writer.u8(u8::try_from(device_id.len()).unwrap_or(u8::MAX));
    writer.raw(device_id.as_bytes());
}

fn read_device_id(reader: &mut Reader<'_>) -> Result<String, CollaborationError> {
    let length = usize::from(reader.u8()?);
    if length > MAX_DEVICE_ID_BYTES {
        return Err(CodecError::Bounds("device id").into());
    }
    let id = std::str::from_utf8(reader.take(length)?)
        .map_err(|_| malformed("device id"))?
        .to_owned();
    validate_device_id(&id).map_err(|_| CollaborationError::Endpoint)?;
    Ok(id)
}

/// The bytes of canonical lowercase hex of at most `max_bytes` bytes.
fn decode_hex(text: &str, max_bytes: usize) -> Result<Vec<u8>, CollaborationError> {
    let digits = text.as_bytes();
    if !digits.len().is_multiple_of(2) || digits.len() > 2 * max_bytes {
        return Err(CodecError::Bounds("hex record").into());
    }
    let digit = |byte: u8| match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        _ => Err(malformed("hex digit")),
    };
    digits
        .as_chunks::<2>()
        .0
        .iter()
        .map(|[high, low]| Ok((digit(*high)? << 4) | digit(*low)?))
        .collect()
}
