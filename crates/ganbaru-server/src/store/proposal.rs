//! The proposal lane of each space. Any credential of the current epoch deposits, and an admin of
//! the space reads the lane in arrival order and drops what it handled.
//!
//! The credential of an epoch is shared by every member, so the relay attributes a deposit only
//! to the admin key that signed it. Each admin key has its own share. A deposit without a
//! signature counts against its source address and against one part of the lane that all of them
//! share: the relay cannot tell apart devices behind one address, and cannot tell that many
//! addresses belong to one device. Such a flood can only fill the unattributed part, which no
//! admin share, record, or authorization record counts against.

use super::{RelayStore, StoreResult, from_sql, refuse, space_row, to_sql};
use crate::limits::SourceKey;
use ganbaru_sync_contracts::{AdminPublicKey, RelayProposalHeader, SpaceId};
use ganbaru_sync_network::protocol::relay::{
    MAX_RELAY_ADMIN_KEYS, MAX_RELAY_PROPOSAL_PAGE, MAX_RELAY_PROPOSALS, RELAY_PAGE_BYTES,
    RelayRefusalCode,
};
use sha2::{Digest, Sha256};
use sqlx::{Connection, Row, SqliteConnection};

/// Proposals and bytes one part of a lane holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProposalShare {
    /// Proposals the part holds.
    pub proposals: u64,
    /// Bytes the part holds.
    pub bytes: u64,
}

impl ProposalShare {
    fn holds(&self, (proposals, bytes): (u64, u64)) -> bool {
        proposals <= self.proposals && bytes <= self.bytes
    }
}

/// How much one space's proposal lane holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProposalPolicy {
    /// Share of each admin key.
    pub admin: ProposalShare,
    /// Share of each source address among the deposits without an admin signature.
    pub source: ProposalShare,
    /// Everything deposited without an admin signature.
    pub unattributed: ProposalShare,
}

const DEFAULT_SHARE: ProposalShare = ProposalShare {
    proposals: 64,
    bytes: 256 * 1024,
};
const DEFAULT_UNATTRIBUTED: ProposalShare = ProposalShare {
    proposals: 256,
    bytes: 1024 * 1024,
};

const _: () = assert!(
    MAX_RELAY_ADMIN_KEYS as u64 * DEFAULT_SHARE.proposals + DEFAULT_UNATTRIBUTED.proposals
        <= MAX_RELAY_PROPOSALS
);

impl Default for ProposalPolicy {
    fn default() -> Self {
        Self {
            admin: DEFAULT_SHARE,
            source: DEFAULT_SHARE,
            unattributed: DEFAULT_UNATTRIBUTED,
        }
    }
}

/// Whom the relay attributes a deposit to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProposalDepositor {
    /// The admin key whose signature the caller verified.
    Admin(AdminPublicKey),
    /// The source address of a deposit without an admin signature.
    Source(SourceKey),
}

/// One page of a lane.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProposalPage {
    /// Arrival position and sealed proposal, in arrival order.
    pub proposals: Vec<(u64, Vec<u8>)>,
    /// Proposals the lane holds.
    pub count: u64,
    /// Whether more proposals follow the page.
    pub more: bool,
}

async fn held(
    connection: &mut SqliteConnection,
    space: &SpaceId,
    depositor: Option<(bool, &[u8])>,
) -> StoreResult<(u64, u64)> {
    let (count, bytes): (i64, i64) = match depositor {
        Some((attributed, depositor)) => {
            sqlx::query_as(
                "SELECT COUNT(*), COALESCE(SUM(length(record)), 0) FROM relay_proposals \
                 WHERE space_id = ? AND attributed = ? AND depositor = ?",
            )
            .bind(space.as_bytes().as_slice())
            .bind(attributed)
            .bind(depositor)
            .fetch_one(connection)
            .await?
        }
        None => {
            sqlx::query_as(
                "SELECT COUNT(*), COALESCE(SUM(length(record)), 0) FROM relay_proposals \
                 WHERE space_id = ? AND attributed = 0",
            )
            .bind(space.as_bytes().as_slice())
            .fetch_one(connection)
            .await?
        }
    };
    Ok((from_sql(count), from_sql(bytes)))
}

impl RelayStore {
    /// The store with proposal lane limits `policy` instead of the defaults.
    pub fn with_proposal_policy(mut self, policy: ProposalPolicy) -> Self {
        self.proposals = policy;
        self
    }

    fn depositor_bytes(&self, depositor: &ProposalDepositor) -> Vec<u8> {
        match depositor {
            ProposalDepositor::Admin(key) => key.as_bytes().to_vec(),
            ProposalDepositor::Source(source) => {
                let mut hasher = Sha256::new();
                hasher.update(b"ganbaru-relay/proposal-source/v1");
                hasher.update(self.source_salt.0);
                hasher.update(super::mailbox::source_bytes(*source));
                hasher.finalize()[..super::mailbox::SOURCE_TAG_BYTES].to_vec()
            }
        }
    }

    /// Deposits `records`, sealed at the current `epoch`. A depositor's proposal replaces its
    /// earlier one under the same id. Past an admin key's share its oldest proposals go; without
    /// an admin signature the deposit is refused instead, because the relay cannot tell whose
    /// proposals it would drop.
    pub async fn deposit_proposals(
        &self,
        space: &SpaceId,
        epoch: u32,
        depositor: &ProposalDepositor,
        records: &[(RelayProposalHeader, Vec<u8>)],
    ) -> StoreResult<()> {
        let mut connection = self.pool.acquire().await?;
        let mut transaction = connection.begin().await?;
        let Some(row) = space_row(&mut transaction, space).await? else {
            return refuse(RelayRefusalCode::UnknownSpace, "space is not on this relay");
        };
        if epoch != row.current_epoch {
            return refuse(RelayRefusalCode::StaleEpoch, "a newer epoch is current");
        }
        let attributed = match depositor {
            ProposalDepositor::Admin(key) if !row.admins.contains(key) => {
                return refuse(RelayRefusalCode::AdminSignature, "signer is not an admin");
            }
            ProposalDepositor::Admin(_) => true,
            ProposalDepositor::Source(_) => false,
        };
        let owner = self.depositor_bytes(depositor);
        let space_bytes = space.as_bytes().as_slice();
        for (header, bytes) in records {
            if header.space != *space || header.epoch != epoch {
                return refuse(
                    RelayRefusalCode::BadRecord,
                    "proposal names another space or epoch",
                );
            }
            sqlx::query(
                "DELETE FROM relay_proposals \
                 WHERE space_id = ? AND attributed = ? AND depositor = ? AND proposal_id = ?",
            )
            .bind(space_bytes)
            .bind(attributed)
            .bind(&owner)
            .bind(header.id.as_bytes().as_slice())
            .execute(&mut *transaction)
            .await?;
            sqlx::query(
                "INSERT INTO relay_proposals \
                 (space_id, attributed, depositor, proposal_id, epoch, record) \
                 VALUES (?, ?, ?, ?, ?, ?)",
            )
            .bind(space_bytes)
            .bind(attributed)
            .bind(&owner)
            .bind(header.id.as_bytes().as_slice())
            .bind(i64::from(epoch))
            .bind(bytes)
            .execute(&mut *transaction)
            .await?;
        }
        if attributed {
            let mut kept = held(&mut transaction, space, Some((true, &owner))).await?;
            while !self.proposals.admin.holds(kept) {
                let evicted: Option<i64> = sqlx::query_scalar(
                    "DELETE FROM relay_proposals WHERE position = ( \
                         SELECT MIN(position) FROM relay_proposals \
                         WHERE space_id = ? AND attributed = 1 AND depositor = ?) \
                     RETURNING length(record)",
                )
                .bind(space_bytes)
                .bind(&owner)
                .fetch_optional(&mut *transaction)
                .await?;
                let Some(bytes) = evicted else {
                    break;
                };
                kept = (
                    kept.0.saturating_sub(1),
                    kept.1.saturating_sub(from_sql(bytes)),
                );
            }
        } else {
            let own = held(&mut transaction, space, Some((false, &owner))).await?;
            let all = held(&mut transaction, space, None).await?;
            if !self.proposals.source.holds(own) || !self.proposals.unattributed.holds(all) {
                return refuse(RelayRefusalCode::ProposalsFull, "proposal lane is full");
            }
        }
        transaction.commit().await?;
        Ok(())
    }

    /// Drops the proposals at the positions `handled` and reads the page after `after`, for
    /// `signer`, whose signature the caller verified and who must be an admin of the space at
    /// the current epoch.
    pub async fn pull_proposals(
        &self,
        space: &SpaceId,
        epoch: u32,
        signer: &AdminPublicKey,
        after: u64,
        handled: &[u64],
    ) -> StoreResult<ProposalPage> {
        let mut connection = self.pool.acquire().await?;
        let mut transaction = connection.begin().await?;
        let Some(row) = space_row(&mut transaction, space).await? else {
            return refuse(RelayRefusalCode::UnknownSpace, "space is not on this relay");
        };
        if epoch != row.current_epoch {
            return refuse(RelayRefusalCode::StaleEpoch, "a newer epoch is current");
        }
        if !row.admins.contains(signer) {
            return refuse(RelayRefusalCode::AdminSignature, "signer is not an admin");
        }
        let space_bytes = space.as_bytes().as_slice();
        for position in handled {
            sqlx::query("DELETE FROM relay_proposals WHERE space_id = ? AND position = ?")
                .bind(space_bytes)
                .bind(to_sql(*position, "proposal position is too large")?)
                .execute(&mut *transaction)
                .await?;
        }
        let count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM relay_proposals WHERE space_id = ?")
                .bind(space_bytes)
                .fetch_one(&mut *transaction)
                .await?;
        let mut page = ProposalPage {
            count: from_sql(count),
            ..ProposalPage::default()
        };
        let mut cursor = after;
        let mut total = 0usize;
        loop {
            let row = sqlx::query(
                "SELECT position, record FROM relay_proposals \
                 WHERE space_id = ? AND position > ? ORDER BY position LIMIT 1",
            )
            .bind(space_bytes)
            .bind(to_sql(cursor, "proposal position is too large")?)
            .fetch_optional(&mut *transaction)
            .await?;
            let Some(row) = row else {
                break;
            };
            let record: Vec<u8> = row.try_get("record")?;
            total = total.saturating_add(record.len());
            if page.proposals.len() >= MAX_RELAY_PROPOSAL_PAGE
                || (total > RELAY_PAGE_BYTES && !page.proposals.is_empty())
            {
                page.more = true;
                break;
            }
            cursor = from_sql(row.try_get("position")?);
            page.proposals.push((cursor, record));
        }
        transaction.commit().await?;
        Ok(page)
    }

    /// Whether the lane holds a proposal after `after`.
    pub async fn has_proposal_after(&self, space: &SpaceId, after: u64) -> StoreResult<bool> {
        let mut connection = self.pool.acquire().await?;
        let found: Option<i64> = sqlx::query_scalar(
            "SELECT 1 FROM relay_proposals WHERE space_id = ? AND position > ? LIMIT 1",
        )
        .bind(space.as_bytes().as_slice())
        .bind(to_sql(after, "proposal position is too large")?)
        .fetch_optional(&mut *connection)
        .await?;
        Ok(found.is_some())
    }
}
