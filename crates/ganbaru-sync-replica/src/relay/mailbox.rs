//! The device side of relay mailboxes: creating a mailbox with a setup token or as an admin of a
//! space the relay holds, depositing a sealed message into someone else's mailbox, and the
//! owner's poll, acknowledge, and remove.
//!
//! The relay is untrusted, so everything a poll returns is hostile input. Each entry is bounded
//! before it is decoded, sequences must rise past the polled one, and a message reaches the
//! application only through [`MailboxInbox::admit`], which opens the seal, verifies the sender's
//! signature and the lifetime, drops message ids already admitted, and caps what one sender
//! the application does not know may leave.
//!
//! The relay can serve a message again, before its owner acknowledged it or by misbehaving
//! after, so the inbox is the replay check of one running installation and the application's
//! own store, keyed by the request id, stays the durable one.

use super::connection::{Claimant, RelayStream, dial, exchange};
use super::{RelayError, RelayProblem, RelayTarget, unexpected};
use ganbaru_collaboration::mailbox_body_is_newer;
use ganbaru_contacts::{PersonEncryptionKey, PersonKeyPair, PersonPublicKey};
use ganbaru_sync_contracts::mailbox::{
    ContactRequestBody, ContactResponseBody, MAILBOX_MESSAGE_ID_BYTES, MAX_MAILBOX_MESSAGE_BYTES,
    MailboxError, MailboxId, MailboxMessage, MailboxMessageKind, NewerMailboxMessage,
    OpenedMailboxMessage, SealedMailboxMessage, mailbox_owner_key,
};
use ganbaru_sync_contracts::{EncryptionKeyPair, EncryptionPublicKey, MailboxOwnerKeyPair};
use ganbaru_sync_network::dial::LoopbackPolicy;
use ganbaru_sync_network::protocol::relay::{
    MAX_RELAY_MAILBOX_PAGE_MESSAGES, MailboxBinding, RELAY_EXPORTER_BYTES,
    RELAY_MAILBOX_AUTH_DOMAIN, RELAY_MAILBOX_CLAIM_DOMAIN, RELAY_MAILBOX_CREATE_DOMAIN,
    RELAY_PROTOCOL_VERSION, RelayDepositOutcome, RelayMailboxEntry, RelayRefusalCode, RelayRequest,
    RelayResponse, RelaySetupToken, decode_relay_bytes, encode_relay_bytes,
};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fmt;
use zeroize::Zeroizing;

/// Most message ids one inbox remembers. Admitted messages are current, so ids lapse with the
/// longest message lifetime; a hostile relay that fills the set only delays further messages.
pub const MAX_INBOX_SEEN_MESSAGES: usize = 4096;
/// Bytes one remembered id takes in [`MailboxInbox::seen_bytes`]: the id and its expiry.
const INBOX_SEEN_RECORD_BYTES: usize = MAILBOX_MESSAGE_ID_BYTES + 8;
/// Most bytes [`MailboxInbox::seen_bytes`] writes.
pub const MAX_INBOX_SEEN_BYTES: usize = MAX_INBOX_SEEN_MESSAGES * INBOX_SEEN_RECORD_BYTES;
/// Most messages one sender the application does not know may have admitted at once, within
/// the longest message lifetime.
pub const MAX_UNKNOWN_SENDER_MESSAGES: usize = 4;
/// Most distinct senders the application does not know an inbox tracks at once.
pub const MAX_UNKNOWN_SENDERS: usize = 256;
/// Most messages one sender the application knows may have admitted at once, within the longest
/// message lifetime. A share well below [`MAX_INBOX_SEEN_MESSAGES`], so one contact cannot fill
/// the inbox and hold back every other sender's mail.
pub const MAX_KNOWN_SENDER_MESSAGES: usize = MAX_INBOX_SEEN_MESSAGES / 16;

/// One TLS connection to the relay, working on one mailbox.
pub struct MailboxConnection {
    stream: RelayStream,
    exporter: Zeroizing<[u8; RELAY_EXPORTER_BYTES]>,
    mailbox: MailboxId,
}

impl fmt::Debug for MailboxConnection {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("MailboxConnection")
            .field("mailbox", &self.mailbox)
            .finish_non_exhaustive()
    }
}

/// One page of a mailbox poll, oldest first.
#[derive(Debug)]
pub struct MailboxPage {
    /// The polled entries.
    pub entries: Vec<PolledMessage>,
    /// Whether the relay holds more after the last entry.
    pub more: bool,
}

impl MailboxPage {
    /// The sequence to poll after and acknowledge through once the page is handled, or `None`
    /// for an empty page.
    pub fn last_seq(&self) -> Option<u64> {
        self.entries.last().map(|entry| entry.seq)
    }
}

/// One polled entry. An entry whose framing does not decode keeps its sequence, so the owner
/// can still acknowledge past it.
#[derive(Debug)]
pub struct PolledMessage {
    /// The relay's sequence of the entry.
    pub seq: u64,
    /// When the relay says it stored the entry, by the relay's clock.
    pub stored_at_ms: u64,
    /// The sealed message, or why its framing was refused.
    pub sealed: Result<SealedMailboxMessage, String>,
}

impl PolledMessage {
    /// When the entry reached the relay, as the owner may rely on it at `now_ms`: the relay's
    /// storage time, never later than the owner's own clock, so a relay clock that runs ahead
    /// cannot stretch anything judged by it.
    pub fn received_at_ms(&self, now_ms: i64) -> i64 {
        i64::try_from(self.stored_at_ms).map_or(now_ms, |stored| stored.min(now_ms))
    }
}

impl MailboxConnection {
    /// Dials the target and opens the exchange for `mailbox`.
    pub async fn open(
        target: &RelayTarget,
        mailbox: MailboxId,
        loopback: LoopbackPolicy,
    ) -> Result<Self, RelayError> {
        let (stream, exporter) = dial(target, loopback).await?;
        let mut connection = Self {
            stream,
            exporter,
            mailbox,
        };
        let request = RelayRequest::MailboxHello {
            protocol_version: RELAY_PROTOCOL_VERSION,
            mailbox: mailbox.to_hex(),
        };
        match connection.request(&request).await? {
            RelayResponse::Welcome { protocol_version }
                if protocol_version == RELAY_PROTOCOL_VERSION =>
            {
                Ok(connection)
            }
            other => Err(unexpected("Welcome", &other)),
        }
    }

    /// The signature context of this connection.
    pub fn binding(&self) -> MailboxBinding {
        MailboxBinding {
            exporter: *self.exporter,
            mailbox: self.mailbox,
        }
    }

    async fn request(&mut self, request: &RelayRequest) -> Result<RelayResponse, RelayError> {
        exchange(&mut self.stream, request).await
    }

    /// Creates the mailbox with a one-time setup token, owned by `owner`.
    pub async fn create(
        &mut self,
        token: &RelaySetupToken,
        owner: &MailboxOwnerKeyPair,
    ) -> Result<(), RelayError> {
        let payload = self.binding().payload();
        let request = RelayRequest::MailboxCreate {
            token: token.clone(),
            owner_key: encode_relay_bytes(owner.public_key().as_bytes()),
            signature: encode_relay_bytes(&owner.sign(RELAY_MAILBOX_CREATE_DOMAIN, &payload)),
        };
        match self.request(&request).await? {
            RelayResponse::MailboxCreated => Ok(()),
            other => Err(unexpected("MailboxCreated", &other)),
        }
    }

    /// Creates the mailbox without a setup token, owned by `owner`, on the authority of
    /// `claimant`: its admin key, which the relay holds in the claimed space's admin set, signs
    /// the mailbox, the claimant, and the owner key bound to this connection.
    pub async fn create_authorized(
        &mut self,
        claimant: &Claimant<'_>,
        owner: &MailboxOwnerKeyPair,
    ) -> Result<(), RelayError> {
        let binding = self.binding();
        let owner_key = owner.public_key();
        let claim = binding.claim_payload(&claimant.space, &owner_key);
        let request = RelayRequest::MailboxCreateAuthorized {
            claimant: claimant.space.to_hex(),
            claimant_signer: encode_relay_bytes(claimant.admin.public_key().as_bytes()),
            claimant_signature: encode_relay_bytes(
                &claimant.admin.sign(RELAY_MAILBOX_CLAIM_DOMAIN, &claim),
            ),
            owner_key: encode_relay_bytes(owner_key.as_bytes()),
            signature: encode_relay_bytes(
                &owner.sign(RELAY_MAILBOX_CREATE_DOMAIN, &binding.payload()),
            ),
        };
        match self.request(&request).await? {
            RelayResponse::MailboxCreated => Ok(()),
            other => Err(unexpected("MailboxCreated", &other)),
        }
    }

    /// Leaves `message` in the mailbox.
    pub async fn deposit(
        &mut self,
        message: &SealedMailboxMessage,
    ) -> Result<RelayDepositOutcome, RelayError> {
        let request = RelayRequest::MailboxDeposit {
            message: encode_relay_bytes(&message.encode()),
        };
        match self.request(&request).await? {
            RelayResponse::MailboxDeposited { outcome } => Ok(outcome),
            RelayResponse::Refused {
                code: RelayRefusalCode::MailboxFull,
                ..
            } => Err(RelayError::new(
                RelayProblem::MailboxFull,
                "the mailbox is at its quota",
            )),
            other => Err(unexpected("MailboxDeposited", &other)),
        }
    }

    /// Authenticates as the mailbox owner.
    pub async fn authenticate(&mut self, owner: &MailboxOwnerKeyPair) -> Result<(), RelayError> {
        let payload = self.binding().payload();
        let request = RelayRequest::MailboxAuth {
            signature: encode_relay_bytes(&owner.sign(RELAY_MAILBOX_AUTH_DOMAIN, &payload)),
        };
        match self.request(&request).await? {
            RelayResponse::MailboxAuthenticated => Ok(()),
            other => Err(unexpected("MailboxAuthenticated", &other)),
        }
    }

    /// Fetches the page of messages after sequence `after`. Needs [`Self::authenticate`].
    pub async fn poll(&mut self, after: u64) -> Result<MailboxPage, RelayError> {
        match self.request(&RelayRequest::MailboxPoll { after }).await? {
            RelayResponse::MailboxMessages { messages, more } => page_of(after, messages, more),
            other => Err(unexpected("MailboxMessages", &other)),
        }
    }

    /// Drops the messages up to sequence `through`. Needs [`Self::authenticate`].
    pub async fn acknowledge(&mut self, through: u64) -> Result<(), RelayError> {
        match self.request(&RelayRequest::MailboxAck { through }).await? {
            RelayResponse::MailboxAcknowledged { through: dropped } if dropped == through => Ok(()),
            other => Err(unexpected("MailboxAcknowledged", &other)),
        }
    }

    /// Removes the mailbox and everything it holds; the relay closes the connection after.
    /// Needs [`Self::authenticate`].
    pub async fn remove(mut self) -> Result<(), RelayError> {
        match self.request(&RelayRequest::MailboxRemove).await? {
            RelayResponse::MailboxRemoved => Ok(()),
            other => Err(unexpected("MailboxRemoved", &other)),
        }
    }
}

/// Checks a poll page the relay served: no more entries than a page holds and sequences that
/// rise past `after`. Each entry's framing is decoded on its own, bounded first.
fn page_of(
    after: u64,
    messages: Vec<RelayMailboxEntry>,
    more: bool,
) -> Result<MailboxPage, RelayError> {
    if messages.len() > MAX_RELAY_MAILBOX_PAGE_MESSAGES {
        return Err(RelayError::new(
            RelayProblem::Refused,
            "the relay served a mailbox page past its bound",
        ));
    }
    let mut previous = after;
    let mut entries = Vec::with_capacity(messages.len());
    for entry in messages {
        if entry.seq <= previous {
            return Err(RelayError::new(
                RelayProblem::Refused,
                "the relay served mailbox sequences out of order",
            ));
        }
        previous = entry.seq;
        let sealed = decode_relay_bytes(
            "relay mailbox message",
            &entry.message,
            MAX_MAILBOX_MESSAGE_BYTES,
        )
        .and_then(|bytes| {
            SealedMailboxMessage::decode(&bytes)
                .map_err(|error| format!("relay mailbox message is invalid: {error}"))
        });
        entries.push(PolledMessage {
            seq: entry.seq,
            stored_at_ms: entry.stored_at_ms,
            sealed,
        });
    }
    if more && entries.is_empty() {
        return Err(RelayError::new(
            RelayProblem::NoProgress,
            "the relay reported more mailbox messages but sent none",
        ));
    }
    Ok(MailboxPage { entries, more })
}

/// Creates `mailbox` on the relay `target` names, see [`MailboxConnection::create`].
pub async fn create_mailbox(
    target: &RelayTarget,
    mailbox: MailboxId,
    loopback: LoopbackPolicy,
    token: &RelaySetupToken,
    owner: &MailboxOwnerKeyPair,
) -> Result<(), RelayError> {
    let mut connection = MailboxConnection::open(target, mailbox, loopback).await?;
    connection.create(token, owner).await
}

/// Creates `mailbox` on the relay `target` names without a setup token, see
/// [`MailboxConnection::create_authorized`].
pub async fn create_mailbox_authorized(
    target: &RelayTarget,
    mailbox: MailboxId,
    loopback: LoopbackPolicy,
    claimant: &Claimant<'_>,
    owner: &MailboxOwnerKeyPair,
) -> Result<(), RelayError> {
    let mut connection = MailboxConnection::open(target, mailbox, loopback).await?;
    connection.create_authorized(claimant, owner).await
}

/// Leaves `message` in `mailbox` on the relay `target` names, see
/// [`MailboxConnection::deposit`].
pub async fn deposit_message(
    target: &RelayTarget,
    mailbox: MailboxId,
    loopback: LoopbackPolicy,
    message: &SealedMailboxMessage,
) -> Result<RelayDepositOutcome, RelayError> {
    let mut connection = MailboxConnection::open(target, mailbox, loopback).await?;
    connection.deposit(message).await
}

/// A message the inbox admitted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Admitted {
    /// A message this build reads, for the application to route.
    Message(MailboxMessage),
    /// An authentic message this build cannot read yet, for the application to keep sealed
    /// until an update reads it.
    Newer(NewerMailboxMessage),
}

impl Admitted {
    /// The message id, sender, and expiry the inbox's replay and share rules use.
    fn identity(&self) -> ([u8; MAILBOX_MESSAGE_ID_BYTES], PersonPublicKey, i64) {
        match self {
            Self::Message(message) => (message.message_id, message.sender, message.expires_at_ms),
            Self::Newer(newer) => (newer.message_id, newer.sender, newer.expires_at_ms),
        }
    }
}

/// Why the inbox refused a polled message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InboxRefusal {
    /// The message does not open for this recipient, or its signature or lifetime does not
    /// hold.
    Unreadable(MailboxError),
    /// The inbox already admitted this message id.
    Replayed,
    /// A sender the application does not know already left the most messages it may.
    SenderOverQuota,
    /// A sender the application knows already left [`MAX_KNOWN_SENDER_MESSAGES`] current
    /// messages.
    ContactOverQuota,
    /// The inbox tracks the most message ids it may. The message is not lost: the owner leaves
    /// it on the relay unacknowledged and polls it again once tracked ids lapse.
    Saturated,
    /// The inbox tracks the most unknown senders it may, and this sender is another one.
    TooManyUnknownSenders,
}

impl fmt::Display for InboxRefusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable(error) => write!(formatter, "{error}"),
            Self::Replayed => formatter.write_str("mailbox message was already handled"),
            Self::SenderOverQuota => {
                formatter.write_str("an unknown sender left too many mailbox messages")
            }
            Self::ContactOverQuota => {
                formatter.write_str("a contact left too many mailbox messages")
            }
            Self::Saturated => formatter.write_str("mailbox inbox is full"),
            Self::TooManyUnknownSenders => {
                formatter.write_str("mailbox inbox tracks too many unknown senders")
            }
        }
    }
}

impl std::error::Error for InboxRefusal {}

/// The recipient's admission of polled messages for one mailbox: open, verify, drop replays,
/// and cap each sender. Every set it keeps is bounded, and each entry lapses with the message
/// that added it.
///
/// An acceptance whose body repeats one the inbox admitted from the same sender is a resend
/// asking for a lost grant: it is admitted again without taking a sender share or an id
/// slot, so an invitee that keeps resending never pushes its other mail over the share.
#[derive(Debug)]
pub struct MailboxInbox {
    mailbox: MailboxId,
    seen: HashMap<[u8; MAILBOX_MESSAGE_ID_BYTES], i64>,
    unknown: HashMap<PersonPublicKey, Vec<i64>>,
    known: HashMap<PersonPublicKey, Vec<i64>>,
    /// Digests of admitted acceptance bodies by sender, at most one per tracked id.
    acceptances: HashMap<(PersonPublicKey, [u8; 32]), i64>,
}

impl MailboxInbox {
    /// An empty inbox for `mailbox`.
    pub fn new(mailbox: MailboxId) -> Self {
        Self {
            mailbox,
            seen: HashMap::new(),
            unknown: HashMap::new(),
            known: HashMap::new(),
            acceptances: HashMap::new(),
        }
    }

    /// Admits a message as [`MailboxInbox::admit_or_defer`] does for an application with no room
    /// to keep newer messages: such a message is refused as [`InboxRefusal::Saturated`] and
    /// stays on the relay.
    pub fn admit(
        &mut self,
        sealed: &SealedMailboxMessage,
        pair: &EncryptionKeyPair,
        now_ms: i64,
        known_sender: impl Fn(&PersonPublicKey) -> bool,
    ) -> Result<MailboxMessage, InboxRefusal> {
        match self.admit_or_defer(sealed, pair, now_ms, known_sender, false)? {
            Admitted::Message(message) => Ok(message),
            // Only a replayed acceptance skips the room check, and it is never newer.
            Admitted::Newer(_) => Err(InboxRefusal::Saturated),
        }
    }

    /// Opens `sealed` with `pair` at `now_ms` and admits it once. `known_sender` tells whether
    /// the application already trusts a sender; such a sender is capped at
    /// [`MAX_KNOWN_SENDER_MESSAGES`], and others at [`MAX_UNKNOWN_SENDER_MESSAGES`] each.
    ///
    /// An authentic message of a newer mailbox format or a newer collaboration body version is
    /// admitted under the same replay and share rules as [`Admitted::Newer`], for the
    /// application to keep until an update reads it. `defer_room` tells whether the application
    /// has room to keep one; without it such a message is refused as
    /// [`InboxRefusal::Saturated`] before it takes an id slot, so it stays on the relay.
    pub fn admit_or_defer(
        &mut self,
        sealed: &SealedMailboxMessage,
        pair: &EncryptionKeyPair,
        now_ms: i64,
        known_sender: impl Fn(&PersonPublicKey) -> bool,
        defer_room: bool,
    ) -> Result<Admitted, InboxRefusal> {
        self.lapse(now_ms);
        let admitted = match sealed
            .open_any(&self.mailbox, pair, now_ms)
            .map_err(InboxRefusal::Unreadable)?
        {
            OpenedMailboxMessage::Readable(message) if mailbox_body_is_newer(&message) => {
                Admitted::Newer(NewerMailboxMessage {
                    message_id: message.message_id,
                    created_at_ms: message.created_at_ms,
                    expires_at_ms: message.expires_at_ms,
                    sender: message.sender,
                })
            }
            OpenedMailboxMessage::Readable(message) => Admitted::Message(message),
            OpenedMailboxMessage::Newer(newer) => Admitted::Newer(newer),
        };
        let (message_id, sender, expires_at_ms) = admitted.identity();
        if self.seen.contains_key(&message_id) {
            return Err(InboxRefusal::Replayed);
        }
        let acceptance = match &admitted {
            Admitted::Message(message) if message.kind == MailboxMessageKind::Acceptance => {
                Some((message.sender, Sha256::digest(&message.body).into()))
            }
            _ => None,
        };
        if acceptance
            .as_ref()
            .is_some_and(|key| self.acceptances.contains_key(key))
        {
            return Ok(admitted);
        }
        if self.seen.len() >= MAX_INBOX_SEEN_MESSAGES
            || (matches!(admitted, Admitted::Newer(_)) && !defer_room)
        {
            return Err(InboxRefusal::Saturated);
        }
        if known_sender(&sender) {
            let held = self.known.entry(sender).or_default();
            if held.len() >= MAX_KNOWN_SENDER_MESSAGES {
                return Err(InboxRefusal::ContactOverQuota);
            }
            held.push(expires_at_ms);
        } else {
            match self.unknown.get(&sender) {
                Some(held) if held.len() >= MAX_UNKNOWN_SENDER_MESSAGES => {
                    return Err(InboxRefusal::SenderOverQuota);
                }
                None if self.unknown.len() >= MAX_UNKNOWN_SENDERS => {
                    return Err(InboxRefusal::TooManyUnknownSenders);
                }
                _ => {}
            }
            self.unknown.entry(sender).or_default().push(expires_at_ms);
        }
        self.seen.insert(message_id, expires_at_ms);
        if let Some(key) = acceptance {
            self.acceptances.insert(key, expires_at_ms);
        }
        Ok(admitted)
    }

    /// Forgets ids, acceptance digests, and sender counts whose messages expired by `now_ms`.
    fn lapse(&mut self, now_ms: i64) {
        self.seen.retain(|_, expires| *expires > now_ms);
        self.acceptances.retain(|_, expires| *expires > now_ms);
        for senders in [&mut self.unknown, &mut self.known] {
            senders.retain(|_, held| {
                held.retain(|expires| *expires > now_ms);
                !held.is_empty()
            });
        }
    }

    /// How many message ids the inbox tracks.
    pub fn tracked(&self) -> usize {
        self.seen.len()
    }

    /// The admitted message ids with their expiry, in the form [`MailboxInbox::restore`]
    /// reads: each id followed by its big-endian expiry, at most [`MAX_INBOX_SEEN_BYTES`].
    pub fn seen_bytes(&self) -> Vec<u8> {
        let mut seen: Vec<_> = self.seen.iter().collect();
        seen.sort_unstable();
        let mut bytes = Vec::with_capacity(seen.len() * INBOX_SEEN_RECORD_BYTES);
        for (id, expires_at_ms) in seen {
            bytes.extend_from_slice(id);
            bytes.extend_from_slice(&expires_at_ms.to_be_bytes());
        }
        bytes
    }

    /// An inbox for `mailbox` that remembers the ids [`MailboxInbox::seen_bytes`] wrote, so a
    /// restart does not admit a message again. Ids that expired by `now_ms` are dropped, and
    /// bytes past the bound or of another shape restore nothing, since this device wrote them.
    /// Sender counts are not kept and start empty.
    pub fn restore(mailbox: MailboxId, bytes: &[u8], now_ms: i64) -> Self {
        let mut inbox = Self::new(mailbox);
        if bytes.len() > MAX_INBOX_SEEN_BYTES
            || !bytes.len().is_multiple_of(INBOX_SEEN_RECORD_BYTES)
        {
            return inbox;
        }
        for record in bytes.as_chunks::<INBOX_SEEN_RECORD_BYTES>().0 {
            let (id, expires) = record.split_at(MAILBOX_MESSAGE_ID_BYTES);
            let (Ok(id), Ok(expires)) = (id.try_into(), expires.try_into()) else {
                return Self::new(mailbox);
            };
            let expires_at_ms = i64::from_be_bytes(expires);
            if expires_at_ms > now_ms {
                inbox.seen.insert(id, expires_at_ms);
            }
        }
        inbox
    }
}

/// The key pair that opens messages sealed to `person`'s card: the person encryption key, in
/// the form [`SealedMailboxMessage::open`] takes.
pub fn person_inbox_key(person: &PersonKeyPair) -> Result<EncryptionKeyPair, MailboxError> {
    let secret = Zeroizing::new(*person.encryption_key_pair().secret_bytes());
    Ok(EncryptionKeyPair::from_secret(secret)?)
}

/// The owner key of `person`'s mailbox `mailbox`, derived from the person encryption secret
/// under the mailbox owner label, so every device holding the person key derives the same key
/// and the relay learns nothing that links mailboxes of one person.
pub fn person_owner_key(
    person: &PersonKeyPair,
    mailbox: &MailboxId,
) -> Result<MailboxOwnerKeyPair, MailboxError> {
    mailbox_owner_key(person.encryption_key_pair().secret_bytes(), mailbox)
}

/// Seals `message` from `sender` for the contact whose verified card publishes `recipient` and
/// `mailbox`.
pub fn seal_for_contact(
    message: &MailboxMessage,
    sender: &PersonKeyPair,
    mailbox: &MailboxId,
    recipient: &PersonEncryptionKey,
) -> Result<SealedMailboxMessage, MailboxError> {
    let recipient = EncryptionPublicKey::from_bytes(*recipient.as_bytes())?;
    message.seal(sender, mailbox, &recipient)
}

/// The readable content of an admitted message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MailboxContent {
    /// A contact request, admitted by the application through its LAN request checks.
    ContactRequest(ContactRequestBody),
    /// The answer to a contact request.
    ContactResponse(ContactResponseBody),
}

impl MailboxContent {
    /// Decodes the body of `message` by its kind.
    pub fn of(message: &MailboxMessage) -> Result<Self, MailboxError> {
        match message.kind {
            MailboxMessageKind::ContactRequest => {
                ContactRequestBody::decode(&message.body).map(Self::ContactRequest)
            }
            MailboxMessageKind::ContactResponse => {
                ContactResponseBody::decode(&message.body).map(Self::ContactResponse)
            }
            kind => Err(MailboxError::UnsupportedKind(kind)),
        }
    }

    /// A message from `sender` carrying this content, created at `now_ms`, ready to seal with
    /// [`MailboxMessage::seal`].
    pub fn message(
        &self,
        sender: &PersonKeyPair,
        now_ms: i64,
    ) -> Result<MailboxMessage, MailboxError> {
        let (kind, body) = match self {
            Self::ContactRequest(body) => (MailboxMessageKind::ContactRequest, body.encode()?),
            Self::ContactResponse(body) => (MailboxMessageKind::ContactResponse, body.encode()?),
        };
        MailboxMessage::new(kind, sender.public_key(), now_ms, body)
    }
}

#[cfg(test)]
mod tests;
