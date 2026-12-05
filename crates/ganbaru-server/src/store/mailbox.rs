//! Person mailboxes: creation with a setup token or on the authority of a claimed space's admin
//! under a global cap, deposits bounded per mailbox and per source, owner polls in pages,
//! acknowledgements, and retention.
//!
//! The relay stores each sealed message as deposited with its SHA-256 digest. The digest keeps a
//! replayed deposit from taking quota twice; it is not the recipient's replay defense, which
//! checks the message id and lifetime inside the envelope.

use super::{
    RelayStore, StoreError, StoreResult, from_sql, live_setup_token, may_claim, refuse, to_sql,
};
use crate::limits::SourceKey;
use ganbaru_sync_contracts::mailbox::{
    MAILBOX_CLOCK_TOLERANCE_MS, MAX_MAILBOX_MESSAGE_BYTES, MAX_MAILBOX_MESSAGE_LIFETIME_MS,
    MailboxId,
};
use ganbaru_sync_contracts::{AdminPublicKey, MailboxOwnerPublicKey, SpaceId};
use ganbaru_sync_network::protocol::relay::{
    MAX_RELAY_MAILBOX_PAGE_MESSAGES, RelayDepositOutcome, RelayRefusalCode, RelaySetupToken,
};
use sha2::{Digest, Sha256};
use sqlx::sqlite::SqliteConnection;
use sqlx::{Connection, Row};

/// Default number of mailboxes one relay holds.
pub const DEFAULT_MAX_MAILBOXES: u64 = 1024;
/// Default number of messages one mailbox holds. With messages of at most 8 KiB, a mailbox holds
/// at most 1 MiB and the default relay at most 1 GiB of mailbox data.
pub const DEFAULT_MAX_MAILBOX_MESSAGES: u64 = 128;
/// Default number of messages one source may have waiting in one mailbox, so a single sender
/// cannot fill a mailbox and lock everyone else out.
pub const DEFAULT_MAX_MAILBOX_MESSAGES_PER_SOURCE: u64 = 8;
/// How long the relay keeps a message or the digest of an acknowledged one: the longest
/// lifetime an envelope may claim plus the clock tolerance of its recipient.
const MAILBOX_RETENTION_MS: i64 = MAX_MAILBOX_MESSAGE_LIFETIME_MS + MAILBOX_CLOCK_TOLERANCE_MS;
/// Bytes of a stored source tag.
pub(super) const SOURCE_TAG_BYTES: usize = 16;
/// Acknowledged digests one mailbox keeps per message it may hold. Past the cap the oldest
/// digests go first, so a replay of an old message may be stored again; the recipient's inbox
/// still refuses it as a duplicate or an expired message.
const ACKNOWLEDGED_DIGESTS_PER_HELD_MESSAGE: u64 = 8;

/// How many mailboxes and messages a relay holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MailboxPolicy {
    /// Mailboxes the relay holds at once; zero turns mailboxes off, refusing every mailbox
    /// connection, including connections to mailboxes created before.
    pub max_mailboxes: u64,
    /// Messages one mailbox holds.
    pub max_messages: u64,
    /// Messages one source may have waiting in one mailbox.
    pub max_messages_per_source: u64,
}

impl Default for MailboxPolicy {
    fn default() -> Self {
        Self {
            max_mailboxes: DEFAULT_MAX_MAILBOXES,
            max_messages: DEFAULT_MAX_MAILBOX_MESSAGES,
            max_messages_per_source: DEFAULT_MAX_MAILBOX_MESSAGES_PER_SOURCE,
        }
    }
}

/// One stored mailbox message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredMailboxMessage {
    /// The relay's sequence of the message in the mailbox.
    pub seq: u64,
    /// The sealed message as deposited.
    pub message: Vec<u8>,
    /// When the relay stored the message, by its own clock.
    pub stored_at_ms: u64,
}

/// One page of mailbox messages.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MailboxPage {
    /// The messages, oldest first.
    pub messages: Vec<StoredMailboxMessage>,
    /// Whether more messages were left out of the page.
    pub more: bool,
}

/// What allows a mailbox creation.
#[derive(Clone, Copy)]
enum MailboxAuthority<'a> {
    /// A one-time setup token, which the creation consumes.
    SetupToken(&'a RelaySetupToken),
    /// An admin of a space claimed with a setup token, after its signature verified.
    Claimant {
        claimant: &'a SpaceId,
        signer: &'a AdminPublicKey,
    },
}

pub(super) fn source_bytes(source: SourceKey) -> Vec<u8> {
    match source {
        SourceKey::V4(octets) => [&[4u8][..], &octets].concat(),
        SourceKey::V6(prefix) => [&[6u8][..], &prefix].concat(),
    }
}

fn unknown_mailbox<T>() -> StoreResult<T> {
    refuse(
        RelayRefusalCode::UnknownMailbox,
        "mailbox is not on this relay",
    )
}

fn page_limit() -> i64 {
    i64::try_from(MAX_RELAY_MAILBOX_PAGE_MESSAGES).unwrap_or(i64::MAX)
}

async fn owner_key(
    connection: &mut SqliteConnection,
    mailbox: &MailboxId,
) -> StoreResult<Option<MailboxOwnerPublicKey>> {
    let stored: Option<Vec<u8>> =
        sqlx::query_scalar("SELECT owner_key FROM relay_mailboxes WHERE mailbox_id = ?")
            .bind(mailbox.as_bytes().as_slice())
            .fetch_optional(&mut *connection)
            .await?;
    stored
        .map(|bytes| {
            MailboxOwnerPublicKey::from_slice(&bytes).map_err(|_| {
                StoreError::Database(sqlx::Error::Protocol("stored mailbox owner key".into()))
            })
        })
        .transpose()
}

/// Refuses unless `mailbox` exists with owner key `owner`. A session that authenticated before
/// the mailbox was removed and created again under another key never reaches the new one.
async fn check_owner(
    connection: &mut SqliteConnection,
    mailbox: &MailboxId,
    owner: &MailboxOwnerPublicKey,
) -> StoreResult<()> {
    match owner_key(connection, mailbox).await? {
        Some(stored) if stored == *owner => Ok(()),
        _ => unknown_mailbox(),
    }
}

impl RelayStore {
    fn source_tag(&self, source: SourceKey) -> [u8; SOURCE_TAG_BYTES] {
        let mut hasher = Sha256::new();
        hasher.update(b"ganbaru-relay/mailbox-source/v1");
        hasher.update(self.source_salt.0);
        hasher.update(source_bytes(source));
        let digest = hasher.finalize();
        let mut tag = [0u8; SOURCE_TAG_BYTES];
        tag.copy_from_slice(&digest[..SOURCE_TAG_BYTES]);
        tag
    }

    /// Creates `mailbox` for `owner` with a setup token, consuming the token. The token is
    /// checked first, so a caller without one learns nothing about which mailboxes exist.
    pub async fn create_mailbox(
        &self,
        mailbox: &MailboxId,
        owner: &MailboxOwnerPublicKey,
        token: &RelaySetupToken,
        now_ms: i64,
    ) -> StoreResult<()> {
        self.insert_mailbox(mailbox, owner, MailboxAuthority::SetupToken(token), now_ms)
            .await
    }

    /// Creates `mailbox` for `owner` on the authority of `signer`, an admin of `claimant`, after
    /// its signature verified. The claimant must have been claimed with a setup token, and the
    /// mailbox counts toward the claimant's claim limit as well as the global cap. The claimant is
    /// checked first, so only its admins learn whether the mailbox exists. The mailbox stays when
    /// the claimant is removed.
    pub async fn create_mailbox_authorized(
        &self,
        mailbox: &MailboxId,
        owner: &MailboxOwnerPublicKey,
        claimant: &SpaceId,
        signer: &AdminPublicKey,
        now_ms: i64,
    ) -> StoreResult<()> {
        self.insert_mailbox(
            mailbox,
            owner,
            MailboxAuthority::Claimant { claimant, signer },
            now_ms,
        )
        .await
    }

    async fn insert_mailbox(
        &self,
        mailbox: &MailboxId,
        owner: &MailboxOwnerPublicKey,
        authority: MailboxAuthority<'_>,
        now_ms: i64,
    ) -> StoreResult<()> {
        let mut connection = self.pool.acquire().await?;
        let mut transaction = connection.begin().await?;
        let (token, claimant) = match authority {
            MailboxAuthority::SetupToken(token) => {
                let Some(matched) = live_setup_token(&mut transaction, token, now_ms).await? else {
                    transaction.commit().await?;
                    return refuse(
                        RelayRefusalCode::Token,
                        "setup token is unknown, expired, or used",
                    );
                };
                (Some(matched), None)
            }
            MailboxAuthority::Claimant { claimant, signer } => {
                if !may_claim(&mut transaction, claimant, signer).await? {
                    return refuse(
                        RelayRefusalCode::AdminSignature,
                        "signer is not an admin of a space that may claim",
                    );
                }
                (None, Some(claimant))
            }
        };
        if owner_key(&mut transaction, mailbox).await?.is_some() {
            transaction.commit().await?;
            return refuse(RelayRefusalCode::MailboxExists, "mailbox already exists");
        }
        if let Some(claimant) = claimant {
            self.check_claim_limit(&mut transaction, claimant).await?;
        }
        let held: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM relay_mailboxes")
            .fetch_one(&mut *transaction)
            .await?;
        if from_sql(held) >= self.mailboxes.max_mailboxes {
            transaction.commit().await?;
            return refuse(
                RelayRefusalCode::MailboxFull,
                "relay holds its most mailboxes",
            );
        }
        if let Some(token) = token {
            sqlx::query("DELETE FROM relay_setup_tokens WHERE token_hash = ?")
                .bind(token.as_slice())
                .execute(&mut *transaction)
                .await?;
        }
        sqlx::query(
            "INSERT INTO relay_mailboxes (mailbox_id, owner_key, created_at_ms, claimant_id) \
             VALUES (?, ?, ?, ?)",
        )
        .bind(mailbox.as_bytes().as_slice())
        .bind(owner.as_bytes().as_slice())
        .bind(now_ms)
        .bind(claimant.map(|claimant| claimant.as_bytes().as_slice()))
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(())
    }

    /// The owner key of `mailbox`.
    pub async fn mailbox_owner(&self, mailbox: &MailboxId) -> StoreResult<MailboxOwnerPublicKey> {
        let mut connection = self.pool.acquire().await?;
        match owner_key(&mut connection, mailbox).await? {
            Some(owner) => Ok(owner),
            None => unknown_mailbox(),
        }
    }

    /// Stores one sealed message deposited by `source`. A message already waiting or recently
    /// acknowledged is not stored again and takes no quota.
    pub async fn deposit(
        &self,
        mailbox: &MailboxId,
        message: &[u8],
        source: SourceKey,
        now_ms: i64,
    ) -> StoreResult<RelayDepositOutcome> {
        if message.is_empty() || message.len() > MAX_MAILBOX_MESSAGE_BYTES {
            return refuse(
                RelayRefusalCode::BadRequest,
                "mailbox message has an invalid size",
            );
        }
        let digest: [u8; 32] = Sha256::digest(message).into();
        let tag = self.source_tag(source);
        let mut connection = self.pool.acquire().await?;
        let mut transaction = connection.begin().await?;
        if owner_key(&mut transaction, mailbox).await?.is_none() {
            transaction.commit().await?;
            return unknown_mailbox();
        }
        let seen: i64 = sqlx::query_scalar(
            "SELECT (SELECT COUNT(*) FROM relay_mailbox_messages \
             WHERE mailbox_id = ?1 AND digest = ?2) + \
             (SELECT COUNT(*) FROM relay_mailbox_acknowledged \
             WHERE mailbox_id = ?1 AND digest = ?2)",
        )
        .bind(mailbox.as_bytes().as_slice())
        .bind(digest.as_slice())
        .fetch_one(&mut *transaction)
        .await?;
        if seen > 0 {
            transaction.commit().await?;
            return Ok(RelayDepositOutcome::Duplicate);
        }
        let row = sqlx::query(
            "SELECT COUNT(*), COALESCE(SUM(source_tag = ?2), 0) FROM relay_mailbox_messages \
             WHERE mailbox_id = ?1",
        )
        .bind(mailbox.as_bytes().as_slice())
        .bind(tag.as_slice())
        .fetch_one(&mut *transaction)
        .await?;
        let held = from_sql(row.try_get(0)?);
        let from_source = from_sql(row.try_get(1)?);
        if held >= self.mailboxes.max_messages {
            transaction.commit().await?;
            return refuse(RelayRefusalCode::MailboxFull, "mailbox is full");
        }
        if from_source >= self.mailboxes.max_messages_per_source {
            transaction.commit().await?;
            return refuse(
                RelayRefusalCode::MailboxFull,
                "this source has its most messages waiting in the mailbox",
            );
        }
        sqlx::query(
            "INSERT INTO relay_mailbox_messages \
             (mailbox_id, digest, message, source_tag, stored_at_ms) VALUES (?, ?, ?, ?, ?)",
        )
        .bind(mailbox.as_bytes().as_slice())
        .bind(digest.as_slice())
        .bind(message)
        .bind(tag.as_slice())
        .bind(now_ms)
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(RelayDepositOutcome::Stored)
    }

    /// The messages of `mailbox` after sequence `after`, oldest first.
    pub async fn poll_mailbox(
        &self,
        mailbox: &MailboxId,
        owner: &MailboxOwnerPublicKey,
        after: u64,
    ) -> StoreResult<MailboxPage> {
        let after = to_sql(after, "mailbox sequence is too large")?;
        let mut connection = self.pool.acquire().await?;
        let mut transaction = connection.begin().await?;
        check_owner(&mut transaction, mailbox, owner).await?;
        let rows = sqlx::query(
            "SELECT seq, message, stored_at_ms FROM relay_mailbox_messages \
             WHERE mailbox_id = ? AND seq > ? \
             ORDER BY seq LIMIT ?",
        )
        .bind(mailbox.as_bytes().as_slice())
        .bind(after)
        .bind(page_limit().saturating_add(1))
        .fetch_all(&mut *transaction)
        .await?;
        transaction.commit().await?;
        let mut page = MailboxPage::default();
        for row in rows {
            if page.messages.len() == MAX_RELAY_MAILBOX_PAGE_MESSAGES {
                page.more = true;
                break;
            }
            page.messages.push(StoredMailboxMessage {
                seq: from_sql(row.try_get(0)?),
                message: row.try_get(1)?,
                stored_at_ms: from_sql(row.try_get(2)?),
            });
        }
        Ok(page)
    }

    /// Drops the messages of `mailbox` up to sequence `through`, keeping their digests until
    /// they would have expired, at most [`ACKNOWLEDGED_DIGESTS_PER_HELD_MESSAGE`] times the
    /// policy's messages per mailbox, newest kept.
    pub async fn acknowledge_mailbox(
        &self,
        mailbox: &MailboxId,
        owner: &MailboxOwnerPublicKey,
        through: u64,
    ) -> StoreResult<()> {
        let through = to_sql(through, "mailbox sequence is too large")?;
        let mut connection = self.pool.acquire().await?;
        let mut transaction = connection.begin().await?;
        check_owner(&mut transaction, mailbox, owner).await?;
        sqlx::query(
            "INSERT OR IGNORE INTO relay_mailbox_acknowledged (mailbox_id, digest, stored_at_ms) \
             SELECT mailbox_id, digest, stored_at_ms FROM relay_mailbox_messages \
             WHERE mailbox_id = ? AND seq <= ? ORDER BY seq",
        )
        .bind(mailbox.as_bytes().as_slice())
        .bind(through)
        .execute(&mut *transaction)
        .await?;
        sqlx::query("DELETE FROM relay_mailbox_messages WHERE mailbox_id = ? AND seq <= ?")
            .bind(mailbox.as_bytes().as_slice())
            .bind(through)
            .execute(&mut *transaction)
            .await?;
        let keep = self
            .mailboxes
            .max_messages
            .saturating_mul(ACKNOWLEDGED_DIGESTS_PER_HELD_MESSAGE);
        sqlx::query(
            "DELETE FROM relay_mailbox_acknowledged WHERE mailbox_id = ?1 AND rowid NOT IN \
             (SELECT rowid FROM relay_mailbox_acknowledged WHERE mailbox_id = ?1 \
             ORDER BY stored_at_ms DESC, rowid DESC LIMIT ?2)",
        )
        .bind(mailbox.as_bytes().as_slice())
        .bind(i64::try_from(keep).unwrap_or(i64::MAX))
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(())
    }

    /// Removes `mailbox` with its messages and digests on its owner's request.
    pub async fn remove_mailbox(
        &self,
        mailbox: &MailboxId,
        owner: &MailboxOwnerPublicKey,
    ) -> StoreResult<()> {
        let mut connection = self.pool.acquire().await?;
        let mut transaction = connection.begin().await?;
        check_owner(&mut transaction, mailbox, owner).await?;
        sqlx::query("DELETE FROM relay_mailboxes WHERE mailbox_id = ?")
            .bind(mailbox.as_bytes().as_slice())
            .execute(&mut *transaction)
            .await?;
        transaction.commit().await?;
        Ok(())
    }

    /// Mailboxes the relay holds.
    pub async fn mailbox_count(&self) -> StoreResult<u64> {
        let held: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM relay_mailboxes")
            .fetch_one(&self.pool)
            .await?;
        Ok(from_sql(held))
    }

    /// Drops messages and acknowledged digests older than any envelope may live.
    pub(super) async fn sweep_mailboxes(&self, now_ms: i64) -> StoreResult<()> {
        let cutoff = now_ms.saturating_sub(MAILBOX_RETENTION_MS);
        sqlx::query("DELETE FROM relay_mailbox_messages WHERE stored_at_ms <= ?")
            .bind(cutoff)
            .execute(&self.pool)
            .await?;
        sqlx::query("DELETE FROM relay_mailbox_acknowledged WHERE stored_at_ms <= ?")
            .bind(cutoff)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}
