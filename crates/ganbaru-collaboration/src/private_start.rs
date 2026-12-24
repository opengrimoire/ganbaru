//! Private conversation starts: a request one of a person's devices records for one of their
//! desktops to found a private channel or direct conversation on its behalf.
//!
//! Founding a private conversation signs a charter with the person key and names the founding
//! desktop as the child space's anchor, which only a desktop holding the person key can do. A
//! phone records the request as a `start` row of the personal `collaboration_records` table,
//! which only the person's own devices replicate, and names the desktop that acts on it first.
//! A desktop claims the start before founding and records the outcome in the row's state, which
//! every device of the person then reads. When the named desktop stays silent past
//! [`START_FAILOVER_MS`], or a claim lapses after [`START_CLAIM_LEASE_MS`], another live desktop
//! of the person may claim it in turn. A desktop that does not hold the person key hands the
//! start on at once: it adds itself to the desktops that passed it, and every other live desktop
//! may claim it right away. The start fails for lack of the key only once every live desktop
//! passed it.
//!
//! Two desktops never found the same start twice: the conversation's root ids derive from the
//! start id, and the project's authorization log binds a root at most once, so a second founding
//! is refused before anything of it seals.
//!
//! The record is written once. The state leads with its merge rank: waiting, passed, claimed,
//! failed, discarded, then founded. A later stage always wins a concurrent write, so a discarded request
//! never reopens, while a founding that raced a discard still shows its conversation.

use crate::error::CollaborationError;
use crate::wire::random_array;
use ganbaru_contacts::{PUBLIC_KEY_BYTES, PersonPublicKey};
use ganbaru_sync_contracts::bounds::MAX_DEVICE_ID_BYTES;
use ganbaru_sync_contracts::codec::{Reader, Writer};
use ganbaru_sync_contracts::ids::{hex, parse_hex};
use ganbaru_sync_contracts::{CodecError, validate_device_id};

/// Bytes of a start id.
pub const PRIVATE_START_ID_BYTES: usize = 16;

/// Version of the start record encoding.
const PRIVATE_START_VERSION: u8 = 1;

/// Longest project id a start names, in bytes.
pub const MAX_START_PROJECT_ID_BYTES: usize = 128;

/// Longest channel name a start carries, in bytes: 80 characters of up to four bytes.
pub const MAX_START_NAME_BYTES: usize = 4 * 80;

/// Longest channel topic a start carries, in bytes: 250 characters of up to four bytes.
pub const MAX_START_TOPIC_BYTES: usize = 4 * 250;

/// Longest conversation id a founded start names, in bytes.
pub const MAX_START_CONVERSATION_ID_BYTES: usize = 128;

/// The largest start record before its members: the version, the id, two device ids, the
/// project id, the time, and the largest channel name and topic with the member count.
const MAX_START_FIXED_BYTES: usize = 1
    + PRIVATE_START_ID_BYTES
    + 2 * (1 + MAX_DEVICE_ID_BYTES)
    + 1
    + MAX_START_PROJECT_ID_BYTES
    + 8
    + 1
    + 2
    + MAX_START_NAME_BYTES
    + 2
    + MAX_START_TOPIC_BYTES
    + 1;

/// The most people a private channel start lists besides the person: as many as fit one
/// collaboration record beside its largest other fields. A start carries every first member in
/// one record; a private channel founded on a desktop lists any number.
pub const MAX_START_MEMBERS: usize = (ganbaru_sync_contracts::bounds::MAX_COLLABORATION_RECORD_BYTES
    - MAX_START_FIXED_BYTES)
    / PUBLIC_KEY_BYTES;

/// The largest start record.
pub const MAX_START_RECORD_BYTES: usize =
    MAX_START_FIXED_BYTES + MAX_START_MEMBERS * PUBLIC_KEY_BYTES;

const _: () = assert!(MAX_START_MEMBERS <= u8::MAX as usize);

const _: () = assert!(
    MAX_START_RECORD_BYTES <= ganbaru_sync_contracts::bounds::MAX_COLLABORATION_RECORD_BYTES
);
const _: () = assert!(
    3 + MAX_START_CONVERSATION_ID_BYTES
        <= ganbaru_sync_contracts::bounds::MAX_COLLABORATION_STATE_BYTES
);
const _: () = assert!(
    3 + MAX_DEVICE_ID_BYTES + 8 <= ganbaru_sync_contracts::bounds::MAX_COLLABORATION_STATE_BYTES
);
const _: () = assert!(
    3 + MAX_START_PASSED_DESKTOPS * (1 + MAX_DEVICE_ID_BYTES)
        <= ganbaru_sync_contracts::bounds::MAX_COLLABORATION_STATE_BYTES
);

/// Most desktops a start records as having passed it. A start that would name more fails for
/// lack of the person key.
pub const MAX_START_PASSED_DESKTOPS: usize = 12;

/// The random id of one start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PrivateStartId([u8; PRIVATE_START_ID_BYTES]);

impl PrivateStartId {
    /// A fresh random id.
    pub fn generate() -> Result<Self, CollaborationError> {
        Ok(Self(random_array()?))
    }

    /// Wraps raw id bytes.
    pub const fn from_bytes(bytes: [u8; PRIVATE_START_ID_BYTES]) -> Self {
        Self(bytes)
    }

    /// Raw id bytes.
    pub const fn as_bytes(&self) -> &[u8; PRIVATE_START_ID_BYTES] {
        &self.0
    }

    /// Lowercase hex of the id, the form the interface names it by.
    pub fn to_hex(&self) -> String {
        hex(&self.0)
    }

    /// The id whose lowercase hex is `text`.
    pub fn from_hex(text: &str) -> Option<Self> {
        if text.bytes().any(|byte| byte.is_ascii_uppercase()) {
            return None;
        }
        parse_hex(text).map(Self)
    }
}

/// What a start asks the acting desktop to found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrivateStartRequest {
    /// The direct conversation with one other person.
    Direct {
        /// The other person.
        person: PersonPublicKey,
    },
    /// A private channel with its first members.
    Channel {
        /// The channel name as the person typed it.
        name: String,
        /// The channel topic, empty when none.
        topic: String,
        /// The people to admit besides the person, at most [`MAX_START_MEMBERS`].
        members: Vec<PersonPublicKey>,
    },
}

/// Why the acting desktop did not found a start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartFailure {
    /// The acting desktop does not hold the person key that signs a founding.
    KeyUnavailable,
    /// The person may not start this conversation in the project.
    NotPermitted,
    /// The project is not shared, or no longer.
    NotShared,
    /// A picked person or the name cannot be used: blocked, not a member, or a taken name.
    Invalid,
    /// The project's anchor or the acting desktop refused or failed the founding.
    Failed,
}

impl StartFailure {
    fn code(self) -> u8 {
        match self {
            Self::KeyUnavailable => 0,
            Self::NotPermitted => 1,
            Self::NotShared => 2,
            Self::Invalid => 3,
            Self::Failed => 4,
        }
    }

    fn from_code(code: u8) -> Option<Self> {
        Some(match code {
            0 => Self::KeyUnavailable,
            1 => Self::NotPermitted,
            2 => Self::NotShared,
            3 => Self::Invalid,
            4 => Self::Failed,
            _ => return None,
        })
    }
}

/// How long a waiting start waits for its named desktop before any other live desktop of the
/// person may claim it. The collaboration pass of a desktop that is on runs at least every
/// minute, so a named desktop that stays silent this long is off or cannot reach the others.
pub const START_FAILOVER_MS: i64 = 3 * 60 * 1000;

/// How long a claim holds before another desktop may take the start over. A founding waits at
/// most a few minutes for the project's anchor, so a claim this old belongs to a desktop that
/// went off while founding.
pub const START_CLAIM_LEASE_MS: i64 = 10 * 60 * 1000;

/// How long a failed or discarded start is kept before any device of the person prunes it. A
/// founding that raced the discard records its conversation over the discard within this time.
pub const FINISHED_START_RETENTION_MS: i64 = 30 * 24 * 60 * 60 * 1000;

/// Where a start stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrivateStartState {
    /// No desktop has claimed it yet.
    Waiting,
    /// Desktops without the person key handed it on; any other live desktop may claim it at
    /// once.
    Passed {
        /// The desktops that passed it, at most [`MAX_START_PASSED_DESKTOPS`].
        by: Vec<String>,
    },
    /// A desktop is founding it.
    Claimed {
        /// The desktop founding it.
        device_id: String,
        /// When it claimed the start, by its own clock.
        at_ms: i64,
    },
    /// A desktop did not found it; nothing of it was written.
    Failed(StartFailure),
    /// The person dropped the request.
    Discarded,
    /// A desktop founded the conversation, or found the direct conversation that already
    /// existed.
    Founded {
        /// The conversation, which reaches the requesting device through the project's space.
        conversation_id: String,
    },
}

impl PrivateStartState {
    /// The merge rank: a higher rank wins a concurrent write, and equal ranks merge by clock.
    pub fn rank(&self) -> u8 {
        match self {
            Self::Waiting => 0,
            Self::Passed { .. } => 1,
            Self::Claimed { .. } => 2,
            Self::Failed(_) => 3,
            Self::Discarded => 4,
            Self::Founded { .. } => 5,
        }
    }

    /// Whether a desktop may still act on the start.
    pub fn pending(&self) -> bool {
        matches!(
            self,
            Self::Waiting | Self::Passed { .. } | Self::Claimed { .. }
        )
    }

    /// The desktops that passed the start for lack of the person key, empty unless it was
    /// passed.
    pub fn passed_by(&self) -> &[String] {
        match self {
            Self::Passed { by } => by,
            _ => &[],
        }
    }
}

/// Highest merge rank a start state carries.
pub const MAX_START_STATE_RANK: u8 = 5;

/// One start: who asked, which desktop acts, the request, and where it stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrivateStart {
    /// The start's id.
    pub id: PrivateStartId,
    /// The device that recorded the request.
    pub requested_by: String,
    /// The one desktop that acts on it.
    pub actor: String,
    /// The project the conversation belongs to.
    pub project_id: String,
    /// When it was recorded.
    pub created_at_ms: i64,
    /// What to found.
    pub request: PrivateStartRequest,
    /// Where it stands.
    pub state: PrivateStartState,
}

impl PrivateStart {
    /// A waiting start under a fresh id, refused when a field is outside its bounds.
    pub fn new(
        requested_by: &str,
        actor: &str,
        project_id: &str,
        request: PrivateStartRequest,
        created_at_ms: i64,
    ) -> Result<Self, CollaborationError> {
        let start = Self {
            id: PrivateStartId::generate()?,
            requested_by: requested_by.to_string(),
            actor: actor.to_string(),
            project_id: project_id.to_string(),
            created_at_ms,
            request,
            state: PrivateStartState::Waiting,
        };
        start.check()?;
        Ok(start)
    }

    /// Records that `device_id` founds the start from `now_ms`: a waiting start, a renewal of
    /// its own claim, or a take-over that [`Self::due_for`] allowed.
    pub fn claim(&mut self, device_id: &str, now_ms: i64) -> Result<(), CollaborationError> {
        if !self.state.pending() {
            return Err(CollaborationError::NotPending);
        }
        validate_device_id(device_id).map_err(|_| CollaborationError::Endpoint)?;
        self.state = PrivateStartState::Claimed {
            device_id: device_id.to_string(),
            at_ms: now_ms,
        };
        Ok(())
    }

    /// Records that a desktop founded `conversation_id`. A founding outranks every other
    /// outcome, a discard that raced it included, so only a founded start refuses.
    pub fn found(&mut self, conversation_id: &str) -> Result<(), CollaborationError> {
        if matches!(self.state, PrivateStartState::Founded { .. }) {
            return Err(CollaborationError::NotPending);
        }
        check_text(
            conversation_id,
            MAX_START_CONVERSATION_ID_BYTES,
            "conversation id",
        )?;
        self.state = PrivateStartState::Founded {
            conversation_id: conversation_id.to_string(),
        };
        Ok(())
    }

    /// Records that a desktop did not found it. Only a pending start moves.
    pub fn fail(&mut self, failure: StartFailure) -> Result<(), CollaborationError> {
        if !self.state.pending() {
            return Err(CollaborationError::NotPending);
        }
        self.state = PrivateStartState::Failed(failure);
        Ok(())
    }

    /// Drops a pending or failed start. A founded start keeps its conversation.
    pub fn discard(&mut self) -> Result<(), CollaborationError> {
        match self.state {
            PrivateStartState::Waiting
            | PrivateStartState::Passed { .. }
            | PrivateStartState::Claimed { .. }
            | PrivateStartState::Failed(_) => {
                self.state = PrivateStartState::Discarded;
                Ok(())
            }
            PrivateStartState::Founded { .. } | PrivateStartState::Discarded => {
                Err(CollaborationError::NotPending)
            }
        }
    }

    /// Records that the desktop `device_id`, which lacks the person key, hands the waiting or
    /// passed start on. The start fails with [`StartFailure::KeyUnavailable`] once every desktop
    /// in `live_desktops` passed it, or once no more desktops fit. Returns whether it failed.
    pub fn pass(
        &mut self,
        device_id: &str,
        live_desktops: &[&str],
    ) -> Result<bool, CollaborationError> {
        let mut by = match &self.state {
            PrivateStartState::Waiting => Vec::new(),
            PrivateStartState::Passed { by } => by.clone(),
            _ => return Err(CollaborationError::NotPending),
        };
        validate_device_id(device_id).map_err(|_| CollaborationError::Endpoint)?;
        if !by.iter().any(|passed| passed == device_id) {
            by.push(device_id.to_string());
        }
        let exhausted = by.len() >= MAX_START_PASSED_DESKTOPS
            || live_desktops
                .iter()
                .all(|desktop| by.iter().any(|passed| passed == desktop));
        if exhausted {
            self.state = PrivateStartState::Failed(StartFailure::KeyUnavailable);
        } else {
            self.state = PrivateStartState::Passed { by };
        }
        Ok(exhausted)
    }

    /// Whether the live desktop `device_id` may claim this start at `now_ms`: the named desktop
    /// at once, any other once the named one stayed silent past [`START_FAILOVER_MS`], any
    /// desktop that did not pass a passed start at once, the claiming desktop again to resume,
    /// and any other once the claim lapsed after [`START_CLAIM_LEASE_MS`].
    pub fn due_for(&self, device_id: &str, now_ms: i64) -> bool {
        match &self.state {
            PrivateStartState::Waiting => {
                self.actor == device_id
                    || now_ms.saturating_sub(self.created_at_ms) >= START_FAILOVER_MS
            }
            PrivateStartState::Passed { by } => !by.iter().any(|passed| passed == device_id),
            PrivateStartState::Claimed {
                device_id: claimer,
                at_ms,
            } => claimer == device_id || now_ms.saturating_sub(*at_ms) >= START_CLAIM_LEASE_MS,
            _ => false,
        }
    }

    /// Whether every device of the person may drop the row at `now_ms`. A pending start is
    /// always kept. A founded one goes once its conversation `arrived` on the requesting
    /// device, a failed or discarded one after [`FINISHED_START_RETENTION_MS`], and either once
    /// the requesting device is no longer `requester_live` in the personal log.
    pub fn prunable(&self, now_ms: i64, arrived: bool, requester_live: bool) -> bool {
        match self.state {
            PrivateStartState::Waiting
            | PrivateStartState::Passed { .. }
            | PrivateStartState::Claimed { .. } => false,
            PrivateStartState::Founded { .. } => arrived || !requester_live,
            PrivateStartState::Failed(_) | PrivateStartState::Discarded => {
                !requester_live
                    || now_ms.saturating_sub(self.created_at_ms) >= FINISHED_START_RETENTION_MS
            }
        }
    }

    fn check(&self) -> Result<(), CollaborationError> {
        validate_device_id(&self.requested_by).map_err(|_| CollaborationError::Endpoint)?;
        validate_device_id(&self.actor).map_err(|_| CollaborationError::Endpoint)?;
        check_text(&self.project_id, MAX_START_PROJECT_ID_BYTES, "project id")?;
        if let PrivateStartRequest::Channel {
            name,
            topic,
            members,
        } = &self.request
        {
            check_text(name, MAX_START_NAME_BYTES, "channel name")?;
            if topic.len() > MAX_START_TOPIC_BYTES {
                return Err(CodecError::Bounds("channel topic").into());
            }
            if members.len() > MAX_START_MEMBERS {
                return Err(CodecError::Bounds("channel members").into());
            }
            let mut seen = std::collections::BTreeSet::new();
            if !members.iter().all(|member| seen.insert(*member.as_bytes())) {
                return Err(malformed("repeated channel member"));
            }
        }
        Ok(())
    }

    /// The record, written once.
    pub(crate) fn encode_record(&self) -> Vec<u8> {
        let mut body = Writer::with_capacity(512);
        body.u8(PRIVATE_START_VERSION);
        body.raw(self.id.as_bytes());
        body.bytes_u8(self.requested_by.as_bytes());
        body.bytes_u8(self.actor.as_bytes());
        body.bytes_u8(self.project_id.as_bytes());
        body.i64(self.created_at_ms);
        match &self.request {
            PrivateStartRequest::Direct { person } => {
                body.u8(0);
                body.raw(person.as_bytes());
            }
            PrivateStartRequest::Channel {
                name,
                topic,
                members,
            } => {
                body.u8(1);
                write_text_u16(&mut body, name);
                write_text_u16(&mut body, topic);
                body.u8(u8::try_from(members.len()).unwrap_or(u8::MAX));
                for member in members {
                    body.raw(member.as_bytes());
                }
            }
        }
        body.into_bytes()
    }

    /// The state, rank first.
    pub(crate) fn encode_state(&self) -> Vec<u8> {
        let mut state = Writer::with_capacity(160);
        state.u8(self.state.rank());
        match &self.state {
            PrivateStartState::Waiting => state.u8(0),
            PrivateStartState::Founded { conversation_id } => {
                state.u8(1);
                state.bytes_u8(conversation_id.as_bytes());
            }
            PrivateStartState::Failed(failure) => {
                state.u8(2);
                state.u8(failure.code());
            }
            PrivateStartState::Discarded => state.u8(3),
            PrivateStartState::Claimed { device_id, at_ms } => {
                state.u8(4);
                state.bytes_u8(device_id.as_bytes());
                state.i64(*at_ms);
            }
            PrivateStartState::Passed { by } => {
                state.u8(5);
                state.u8(u8::try_from(by.len()).unwrap_or(u8::MAX));
                for device_id in by {
                    state.bytes_u8(device_id.as_bytes());
                }
            }
        }
        state.into_bytes()
    }

    /// Decodes a stored record and state, refusing anything outside the bounds.
    pub(crate) fn decode(record: &[u8], state: &[u8]) -> Result<Self, CollaborationError> {
        let mut reader = Reader::new(record);
        if reader.u8()? != PRIVATE_START_VERSION {
            return Err(CollaborationError::Version);
        }
        let id = PrivateStartId::from_bytes(reader.array()?);
        let requested_by = read_text_u8(&mut reader, MAX_DEVICE_ID_BYTES, "device id")?;
        let actor = read_text_u8(&mut reader, MAX_DEVICE_ID_BYTES, "device id")?;
        let project_id = read_text_u8(&mut reader, MAX_START_PROJECT_ID_BYTES, "project id")?;
        let created_at_ms = reader.i64()?;
        let request = match reader.u8()? {
            0 => PrivateStartRequest::Direct {
                person: read_person(&mut reader)?,
            },
            1 => {
                let name = read_text_u16(&mut reader, MAX_START_NAME_BYTES, "channel name")?;
                let topic = read_text_u16(&mut reader, MAX_START_TOPIC_BYTES, "channel topic")?;
                let count = usize::from(reader.u8()?);
                if count > MAX_START_MEMBERS {
                    return Err(CodecError::Bounds("channel members").into());
                }
                let members = (0..count)
                    .map(|_| read_person(&mut reader))
                    .collect::<Result<_, _>>()?;
                PrivateStartRequest::Channel {
                    name,
                    topic,
                    members,
                }
            }
            _ => return Err(malformed("start request kind")),
        };
        reader.finish()?;
        let mut reader = Reader::new(state);
        let rank = reader.u8()?;
        let state = match reader.u8()? {
            0 => PrivateStartState::Waiting,
            1 => PrivateStartState::Founded {
                conversation_id: read_text_u8(
                    &mut reader,
                    MAX_START_CONVERSATION_ID_BYTES,
                    "conversation id",
                )?,
            },
            2 => PrivateStartState::Failed(
                StartFailure::from_code(reader.u8()?).ok_or(malformed("start failure"))?,
            ),
            3 => PrivateStartState::Discarded,
            4 => {
                let device_id = read_text_u8(&mut reader, MAX_DEVICE_ID_BYTES, "device id")?;
                validate_device_id(&device_id).map_err(|_| CollaborationError::Endpoint)?;
                PrivateStartState::Claimed {
                    device_id,
                    at_ms: reader.i64()?,
                }
            }
            5 => {
                let count = usize::from(reader.u8()?);
                if count == 0 || count > MAX_START_PASSED_DESKTOPS {
                    return Err(CodecError::Bounds("passed desktops").into());
                }
                let mut by = Vec::with_capacity(count);
                for _ in 0..count {
                    let device_id = read_text_u8(&mut reader, MAX_DEVICE_ID_BYTES, "device id")?;
                    validate_device_id(&device_id).map_err(|_| CollaborationError::Endpoint)?;
                    if by.contains(&device_id) {
                        return Err(malformed("repeated passed desktop"));
                    }
                    by.push(device_id);
                }
                PrivateStartState::Passed { by }
            }
            _ => return Err(malformed("start state")),
        };
        reader.finish()?;
        if rank != state.rank() {
            return Err(malformed("start rank"));
        }
        let start = Self {
            id,
            requested_by,
            actor,
            project_id,
            created_at_ms,
            request,
            state,
        };
        start.check()?;
        Ok(start)
    }
}

/// A device the person's personal log enrolls, as the choice of an acting desktop reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartCandidate {
    /// The device's id.
    pub device_id: String,
    /// Whether the device is a desktop, the only kind that founds a private conversation.
    pub desktop: bool,
    /// The revision that enrolled it, 0 for the charter's anchor.
    pub enrolled_revision: u64,
    /// Whether the device is enrolled and neither removed nor held by a contest.
    pub live: bool,
}

/// The desktop a new start names to act first: the personal log's anchor when it is a live
/// desktop, otherwise the live desktop enrolled earliest, ties broken by device id. A desktop
/// in `refused` already reported that it lacks the person key, so a new request skips it.
/// `None` when no desktop can act.
pub fn choose_start_actor<'a>(
    anchor_device_id: &str,
    candidates: &'a [StartCandidate],
    refused: &[&str],
) -> Option<&'a str> {
    let eligible = |candidate: &&StartCandidate| {
        candidate.desktop && candidate.live && !refused.contains(&candidate.device_id.as_str())
    };
    if let Some(anchor) = candidates
        .iter()
        .filter(eligible)
        .find(|candidate| candidate.device_id == anchor_device_id)
    {
        return Some(&anchor.device_id);
    }
    candidates
        .iter()
        .filter(eligible)
        .min_by(|left, right| {
            (left.enrolled_revision, &left.device_id)
                .cmp(&(right.enrolled_revision, &right.device_id))
        })
        .map(|candidate| candidate.device_id.as_str())
}

fn malformed(what: &'static str) -> CollaborationError {
    CodecError::Malformed(what).into()
}

fn check_text(text: &str, max: usize, field: &'static str) -> Result<(), CollaborationError> {
    if text.is_empty() {
        return Err(malformed(field));
    }
    if text.len() > max {
        return Err(CodecError::Bounds(field).into());
    }
    Ok(())
}

fn write_text_u16(writer: &mut Writer, text: &str) {
    writer.u16(u16::try_from(text.len()).unwrap_or(u16::MAX));
    writer.raw(text.as_bytes());
}

fn read_text_u8(
    reader: &mut Reader<'_>,
    max: usize,
    field: &'static str,
) -> Result<String, CollaborationError> {
    let bytes = reader.bytes_u8(max, field)?;
    std::str::from_utf8(bytes)
        .map(str::to_owned)
        .map_err(|_| malformed(field))
}

fn read_text_u16(
    reader: &mut Reader<'_>,
    max: usize,
    field: &'static str,
) -> Result<String, CollaborationError> {
    let length = usize::from(reader.u16()?);
    if length > max {
        return Err(CodecError::Bounds(field).into());
    }
    std::str::from_utf8(reader.take(length)?)
        .map(str::to_owned)
        .map_err(|_| malformed(field))
}

fn read_person(reader: &mut Reader<'_>) -> Result<PersonPublicKey, CollaborationError> {
    PersonPublicKey::from_slice(&reader.array::<PUBLIC_KEY_BYTES>()?)
        .map_err(|_| malformed("person key"))
}
