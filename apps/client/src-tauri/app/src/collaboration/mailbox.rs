//! The person's relay mailbox as this device created it, in the device-local
//! `collaboration_mailbox` row: the relay it lives on, the mailbox id, and how far this device
//! acknowledged it.
//!
//! The row is never replicated. Only the creating device polls the mailbox and names it in the
//! cards it signs, so one device acknowledges each message and answers each acceptance against
//! its own regrant budget.

#[cfg(desktop)]
use super::CollaborationError;
use ganbaru_contacts::{CardMailbox, RELAY_PIN_BYTES, RelayAddress};
use ganbaru_sync_contracts::mailbox::{MAILBOX_ID_BYTES, MailboxId};
#[cfg(any(desktop, test))]
use ganbaru_sync_contracts::mailbox::{
    MAILBOX_MESSAGE_ID_BYTES, NewerMailboxMessage, SealedMailboxMessage,
};
use sqlx::{Row, SqlitePool};

/// The mailbox this device polls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PersonMailbox {
    /// The relay as a card names it.
    pub relay: RelayAddress,
    /// SHA-256 of the relay's TLS certificate.
    pub relay_pin: [u8; RELAY_PIN_BYTES],
    /// The random mailbox id on the relay.
    pub id: MailboxId,
    /// The last sequence this device acknowledged.
    pub read_through: u64,
    /// The admitted message ids as [`MailboxInbox::seen_bytes`] wrote them when this device
    /// last acknowledged a page.
    ///
    /// [`MailboxInbox::seen_bytes`]: ganbaru_sync_replica::relay::mailbox::MailboxInbox::seen_bytes
    pub seen: Vec<u8>,
}

impl PersonMailbox {
    /// The mailbox as a signed card publishes it.
    pub(crate) fn card_mailbox(&self) -> CardMailbox {
        CardMailbox {
            relay_address: self.relay.clone(),
            relay_pin: self.relay_pin,
            mailbox_id: *self.id.as_bytes(),
        }
    }
}

/// Refuses with [`CollaborationError::NoMailbox`] when this device polls no person mailbox:
/// invitations and codes are answered there, so nothing is shared or issued without one.
#[cfg(desktop)]
pub(crate) async fn require(pool: &SqlitePool) -> Result<(), CollaborationError> {
    match load(pool).await? {
        Some(_) => Ok(()),
        None => Err(CollaborationError::NoMailbox(
            "sharing starts on a device that polls the person mailbox".to_string(),
        )),
    }
}

/// The mailbox row, or `None` when this device created none. A row that no longer passes the
/// card bounds is refused rather than published.
pub(crate) async fn load(pool: &SqlitePool) -> Result<Option<PersonMailbox>, String> {
    let row = sqlx::query(
        "SELECT relay_address, relay_pin, mailbox_id, read_through, seen
         FROM collaboration_mailbox WHERE singleton = 1",
    )
    .fetch_optional(pool)
    .await
    .map_err(|error| format!("read the person mailbox: {error}"))?;
    let Some(row) = row else {
        return Ok(None);
    };
    let relay: String = row.get("relay_address");
    let pin: Vec<u8> = row.get("relay_pin");
    let id: Vec<u8> = row.get("mailbox_id");
    let read_through: i64 = row.get("read_through");
    let seen: Vec<u8> = row.get("seen");
    let relay = RelayAddress::parse(&relay)
        .map_err(|error| format!("the stored mailbox relay is malformed: {error}"))?;
    let relay_pin = <[u8; RELAY_PIN_BYTES]>::try_from(pin.as_slice())
        .map_err(|_| "the stored mailbox relay pin is malformed".to_string())?;
    let id = <[u8; MAILBOX_ID_BYTES]>::try_from(id.as_slice())
        .map_err(|_| "the stored mailbox id is malformed".to_string())?;
    let read_through = u64::try_from(read_through)
        .map_err(|_| "the stored mailbox sequence is malformed".to_string())?;
    Ok(Some(PersonMailbox {
        relay,
        relay_pin,
        id: MailboxId::from_bytes(id),
        read_through,
        seen,
    }))
}

/// Stores `mailbox` as the one this device polls, unless it already polls one. Returns whether
/// the row was written.
#[cfg(any(desktop, test))]
pub(crate) async fn insert(pool: &SqlitePool, mailbox: &PersonMailbox) -> Result<bool, String> {
    let read_through = i64::try_from(mailbox.read_through)
        .map_err(|_| "the mailbox sequence is out of range".to_string())?;
    let result = sqlx::query(
        "INSERT INTO collaboration_mailbox
           (singleton, relay_address, relay_pin, mailbox_id, read_through)
         VALUES (1, ?, ?, ?, ?)
         ON CONFLICT (singleton) DO NOTHING",
    )
    .bind(mailbox.relay.as_str())
    .bind(mailbox.relay_pin.as_slice())
    .bind(mailbox.id.as_bytes().as_slice())
    .bind(read_through)
    .execute(pool)
    .await
    .map_err(|error| format!("store the person mailbox: {error}"))?;
    Ok(result.rows_affected() == 1)
}

/// Gives the mailbox on the relay with the certificate `pin` the address `relay`. Returns whether
/// this device polls a mailbox there.
#[cfg(any(desktop, test))]
pub(crate) async fn follow_relay(
    pool: &SqlitePool,
    relay: &RelayAddress,
    pin: &[u8; RELAY_PIN_BYTES],
) -> Result<bool, String> {
    let result = sqlx::query(
        "UPDATE collaboration_mailbox SET relay_address = ? WHERE singleton = 1 AND relay_pin = ?",
    )
    .bind(relay.as_str())
    .bind(pin.as_slice())
    .execute(pool)
    .await
    .map_err(|error| format!("update the person mailbox address: {error}"))?;
    Ok(result.rows_affected() == 1)
}

/// Records that this device acknowledged `id` through `through` and had admitted the message
/// ids `seen` by then. The stored sequence only rises, and a row for another mailbox is left
/// alone.
#[cfg(any(desktop, test))]
pub(crate) async fn acknowledged(
    pool: &SqlitePool,
    id: &MailboxId,
    through: u64,
    seen: &[u8],
) -> Result<(), String> {
    let through =
        i64::try_from(through).map_err(|_| "the mailbox sequence is out of range".to_string())?;
    sqlx::query(
        "UPDATE collaboration_mailbox SET read_through = max(read_through, ?), seen = ?
         WHERE singleton = 1 AND mailbox_id = ?",
    )
    .bind(through)
    .bind(seen)
    .bind(id.as_bytes().as_slice())
    .execute(pool)
    .await
    .map_err(|error| format!("store the mailbox sequence: {error}"))?;
    Ok(())
}

/// Most messages this device keeps for an update in `collaboration_mailbox_deferred`. A poll
/// that finds no room leaves newer messages unacknowledged on the relay, so they are delayed,
/// never dropped.
#[cfg(any(desktop, test))]
pub(crate) const MAX_DEFERRED_MESSAGES: usize = 256;

/// A mailbox message kept sealed until an update reads it.
#[cfg(any(desktop, test))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DeferredMessage {
    /// The message id.
    pub message_id: [u8; MAILBOX_MESSAGE_ID_BYTES],
    /// The mailbox the message was sealed into.
    pub mailbox: MailboxId,
    /// The message as the relay served it.
    pub sealed: Vec<u8>,
    /// When the relay stored it.
    pub received_at_ms: i64,
}

/// How many messages wait for an update.
#[cfg(any(desktop, test))]
pub(crate) async fn deferred_count(pool: &SqlitePool) -> Result<usize, String> {
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM collaboration_mailbox_deferred")
        .fetch_one(pool)
        .await
        .map_err(|error| format!("count mailbox messages waiting for an update: {error}"))?;
    Ok(usize::try_from(count).unwrap_or(0))
}

/// Keeps the sealed message `message` of `mailbox` for an update. A message already kept stays
/// as it is.
#[cfg(any(desktop, test))]
pub(crate) async fn defer(
    pool: &SqlitePool,
    mailbox: &MailboxId,
    message: &NewerMailboxMessage,
    sealed: &SealedMailboxMessage,
    received_at_ms: i64,
) -> Result<(), String> {
    sqlx::query(
        "INSERT INTO collaboration_mailbox_deferred
           (message_id, mailbox_id, sealed, received_at_ms, expires_at_ms)
         VALUES (?, ?, ?, ?, ?)
         ON CONFLICT (message_id) DO NOTHING",
    )
    .bind(message.message_id.as_slice())
    .bind(mailbox.as_bytes().as_slice())
    .bind(sealed.encode())
    .bind(received_at_ms)
    .bind(message.expires_at_ms)
    .execute(pool)
    .await
    .map_err(|error| format!("keep a mailbox message for an update: {error}"))?;
    Ok(())
}

/// Removes the kept messages that expired by `now_ms` and returns the rest, oldest first. A
/// row of another shape is removed, since this device wrote it.
#[cfg(any(desktop, test))]
pub(crate) async fn deferred(
    pool: &SqlitePool,
    now_ms: i64,
) -> Result<Vec<DeferredMessage>, String> {
    sqlx::query("DELETE FROM collaboration_mailbox_deferred WHERE expires_at_ms <= ?")
        .bind(now_ms)
        .execute(pool)
        .await
        .map_err(|error| format!("drop expired mailbox messages: {error}"))?;
    let rows = sqlx::query(
        "SELECT message_id, mailbox_id, sealed, received_at_ms
         FROM collaboration_mailbox_deferred ORDER BY received_at_ms, message_id",
    )
    .fetch_all(pool)
    .await
    .map_err(|error| format!("read mailbox messages waiting for an update: {error}"))?;
    let mut kept = Vec::with_capacity(rows.len());
    for row in rows {
        let id: Vec<u8> = row.get("message_id");
        let mailbox: Vec<u8> = row.get("mailbox_id");
        let parsed = (
            <[u8; MAILBOX_MESSAGE_ID_BYTES]>::try_from(id.as_slice()),
            <[u8; MAILBOX_ID_BYTES]>::try_from(mailbox.as_slice()),
        );
        let (Ok(message_id), Ok(mailbox)) = parsed else {
            remove_deferred_id(pool, &id).await?;
            continue;
        };
        kept.push(DeferredMessage {
            message_id,
            mailbox: MailboxId::from_bytes(mailbox),
            sealed: row.get("sealed"),
            received_at_ms: row.get("received_at_ms"),
        });
    }
    Ok(kept)
}

/// Removes the kept message `message_id`.
#[cfg(any(desktop, test))]
pub(crate) async fn remove_deferred(
    pool: &SqlitePool,
    message_id: &[u8; MAILBOX_MESSAGE_ID_BYTES],
) -> Result<(), String> {
    remove_deferred_id(pool, message_id).await
}

#[cfg(any(desktop, test))]
async fn remove_deferred_id(pool: &SqlitePool, message_id: &[u8]) -> Result<(), String> {
    sqlx::query("DELETE FROM collaboration_mailbox_deferred WHERE message_id = ?")
        .bind(message_id)
        .execute(pool)
        .await
        .map_err(|error| format!("remove a mailbox message kept for an update: {error}"))?;
    Ok(())
}
