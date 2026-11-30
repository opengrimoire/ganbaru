//! The total order of creations that compete for one row key in different spaces, and the
//! detection of an applied creation that loses under it.
//!
//! The personal space wins over any shared space, so a private row of a vault never moves into
//! a shared space because a member of that space guessed its key. Between shared spaces the
//! lowest space id wins, and creations of one space fall back to the writer and the sequence.
//! The order reads nothing of arrival, so replicas holding the same creations rank them alike.
//!
//! The order is derived: the applied claim is the recorded home of the row, and the competing
//! claims are the creations recorded in `sync_key_collisions`. Two recorded creations compete
//! with no applied one. One of the home space itself is a change the base of a bind refused
//! (see [`crate::seal::baseline`]). One of a space the row was created in and a bind then moved
//! it out of is spent: ranking it would let a writer of the log's space take a moved row back
//! out of the bound space.

use ganbaru_sync_contracts::{Seq, SpaceId, TableId, WriterId};
use sqlx::SqliteConnection;

use crate::error::{SyncResult, corrupt};
use crate::log::{seq_i64, stored_u64, writer_id};
use crate::merge::{self, table_param};
use crate::scope;

/// One creation competing for a row key. The lowest claim wins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Claim {
    /// Whether the space is a shared one. Declared first, so the personal space ranks first.
    shared: bool,
    space: SpaceId,
    /// Writer and sequence of the creation. A row that waits for its creation has none.
    creation: Option<(WriterId, Seq)>,
}

impl Claim {
    pub(crate) fn new(
        personal: Option<SpaceId>,
        space: SpaceId,
        creation: Option<(WriterId, Seq)>,
    ) -> Self {
        Self {
            shared: personal != Some(space),
            space,
            creation,
        }
    }
}

/// Records that operation `(writer, seq)` of `space` created row `key` of `table`, which its
/// space collided on.
pub(crate) async fn record(
    conn: &mut SqliteConnection,
    space: SpaceId,
    (table, key): (TableId, &str),
    (writer, seq): (WriterId, Seq),
) -> SyncResult<()> {
    sqlx::query(
        "INSERT INTO sync_key_collisions (table_id, row_key, space_id, writer_id, seq)
         VALUES (?, ?, ?, ?, ?) ON CONFLICT DO NOTHING",
    )
    .bind(table_param(table))
    .bind(key)
    .bind(space.as_bytes().as_slice())
    .bind(writer.as_bytes().as_slice())
    .bind(seq_i64(seq)?)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// The lowest recorded creation of row `key` of `table` by a writer of `space`.
async fn creation_in(
    conn: &mut SqliteConnection,
    space: SpaceId,
    table: TableId,
    key: &str,
) -> SyncResult<Option<(WriterId, Seq)>> {
    let row: Option<(Vec<u8>, i64)> = sqlx::query_as(
        "SELECT c.writer_id, c.seq FROM sync_row_creations c
         JOIN sync_writers w ON w.writer_id = c.writer_id AND w.space_id = ?
         WHERE c.table_id = ? AND c.row_key = ?
         ORDER BY c.writer_id, c.seq LIMIT 1",
    )
    .bind(space.as_bytes().as_slice())
    .bind(table_param(table))
    .bind(key)
    .fetch_optional(&mut *conn)
    .await?;
    row.map(|(writer, seq)| creation(&writer, seq)).transpose()
}

/// Whether an operation of `space` created row `key` of `table`. For a row that lives in
/// another space, a bind moved it out of `space`.
pub(crate) async fn created_in(
    conn: &mut SqliteConnection,
    space: SpaceId,
    table: TableId,
    key: &str,
) -> SyncResult<bool> {
    Ok(creation_in(conn, space, table, key).await?.is_some())
}

/// The creation of another space that outranks the applied creation of row `key` of `table`:
/// the winning claim among the recorded collisions, when it ranks before the row's home.
pub(crate) async fn outranking(
    conn: &mut SqliteConnection,
    table: TableId,
    key: &str,
) -> SyncResult<Option<Claim>> {
    let Some(home) = merge::row_home(conn, table, key).await? else {
        return Ok(None);
    };
    let personal = scope::personal_space(conn).await?;
    let applied = Claim::new(personal, home, creation_in(conn, home, table, key).await?);
    let rows: Vec<(Vec<u8>, Vec<u8>, i64)> = sqlx::query_as(
        "SELECT space_id, writer_id, seq FROM sync_key_collisions
         WHERE table_id = ? AND row_key = ? AND space_id <> ?",
    )
    .bind(table_param(table))
    .bind(key)
    .bind(home.as_bytes().as_slice())
    .fetch_all(&mut *conn)
    .await?;
    let mut winner: Option<Claim> = None;
    for (space, writer, seq) in rows {
        let space = SpaceId::from_slice(&space).ok_or_else(|| corrupt("stored space id"))?;
        let claim = Claim::new(personal, space, Some(creation(&writer, seq)?));
        if claim < winner.unwrap_or(applied) && !created_in(conn, space, table, key).await? {
            winner = Some(claim);
        }
    }
    Ok(winner)
}

fn creation(writer: &[u8], seq: i64) -> SyncResult<(WriterId, Seq)> {
    Ok((writer_id(writer)?, stored_u64(seq, "creation sequence")?))
}
