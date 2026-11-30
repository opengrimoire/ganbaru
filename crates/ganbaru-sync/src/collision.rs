//! The total order of creations that compete for one row key in different spaces, and the
//! detection of an applied creation that loses under it.
//!
//! The personal space wins over any shared space, so a private row of a vault never moves into
//! a shared space because a member of that space guessed its key. Between shared spaces the
//! lowest space id wins, and creations of one space fall back to the writer and the sequence.
//!
//! Every creation an admitted operation carries competes, in the space its writer wrote it
//! into: the applied ones are in `sync_row_creations`, and the ones apply skipped, as a key
//! collision or because a bind moves the row, are in `sync_row_claims`. The winner reads only
//! those, never the recorded home or the order of arrival, so replicas that admitted the same
//! operations name the same winner.
//!
//! A bind changes where the creations of its log's space live, never their rank. `sync_row_moves`
//! keeps the creations a bind moved, through the removal of their writer, and a creation a bind
//! skipped names the space the bind moves it into. An applied row loses when it lives somewhere
//! other than where the winner's space ends up.

use ganbaru_sync_contracts::{Seq, SpaceId, TableId, WriterId};
use sqlx::SqliteConnection;

use crate::bind::MAX_SPACE_DEPTH;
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
    /// Writer and sequence of the creation.
    creation: (WriterId, Seq),
}

impl Claim {
    pub(crate) fn new(
        personal: Option<SpaceId>,
        space: SpaceId,
        creation: (WriterId, Seq),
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

/// Records that operation `(writer, seq)` of `space` created row `key` of `table` and apply
/// skipped it, because of a bind that moves the row into `moved_to` if it names one.
pub(crate) async fn record_claim(
    conn: &mut SqliteConnection,
    space: SpaceId,
    (table, key): (TableId, &str),
    (writer, seq): (WriterId, Seq),
    moved_to: Option<SpaceId>,
) -> SyncResult<()> {
    sqlx::query(
        "INSERT INTO sync_row_claims (table_id, row_key, space_id, writer_id, seq, moved_to)
         VALUES (?, ?, ?, ?, ?, ?)
         ON CONFLICT DO UPDATE SET moved_to = excluded.moved_to",
    )
    .bind(table_param(table))
    .bind(key)
    .bind(space.as_bytes().as_slice())
    .bind(writer.as_bytes().as_slice())
    .bind(seq_i64(seq)?)
    .bind(moved_to.as_ref().map(|space| space.as_bytes().as_slice()))
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Records that a bind of `space` moves the row `key` of `table`, which operation
/// `(writer, seq)` of `space` created, into `to`.
pub(crate) async fn record_move(
    conn: &mut SqliteConnection,
    space: SpaceId,
    (table, key): (TableId, &str),
    (writer, seq): (WriterId, Seq),
    to: SpaceId,
) -> SyncResult<()> {
    sqlx::query(
        "INSERT INTO sync_row_moves (table_id, row_key, space_id, writer_id, seq, moved_to)
         VALUES (?, ?, ?, ?, ?, ?)
         ON CONFLICT DO UPDATE SET moved_to = excluded.moved_to",
    )
    .bind(table_param(table))
    .bind(key)
    .bind(space.as_bytes().as_slice())
    .bind(writer.as_bytes().as_slice())
    .bind(seq_i64(seq)?)
    .bind(to.as_bytes().as_slice())
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Records that a bind of `space` moves row `key` of `table`, with every applied creation of it,
/// into `to`. That includes the creations an earlier bind moved into `space`.
pub(crate) async fn record_row_move(
    conn: &mut SqliteConnection,
    space: SpaceId,
    (table, key): (TableId, &str),
    to: SpaceId,
) -> SyncResult<()> {
    sqlx::query(
        "INSERT INTO sync_row_moves (table_id, row_key, space_id, writer_id, seq, moved_to)
         SELECT table_id, row_key, ?, writer_id, seq, ? FROM sync_row_creations
         WHERE table_id = ? AND row_key = ?
         ON CONFLICT DO UPDATE SET moved_to = excluded.moved_to",
    )
    .bind(space.as_bytes().as_slice())
    .bind(to.as_bytes().as_slice())
    .bind(table_param(table))
    .bind(key)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// The space a settled bind moved row `key` of `table` into out of `space`, if one did.
pub(crate) async fn moved(
    conn: &mut SqliteConnection,
    space: SpaceId,
    table: TableId,
    key: &str,
) -> SyncResult<Option<SpaceId>> {
    let to: Option<Vec<u8>> = sqlx::query_scalar(
        "SELECT min(moved_to) FROM sync_row_moves
         WHERE table_id = ? AND row_key = ? AND space_id = ?",
    )
    .bind(table_param(table))
    .bind(key)
    .bind(space.as_bytes().as_slice())
    .fetch_one(&mut *conn)
    .await?;
    stored_space(to)
}

/// The space the creations of row `key` of `table` in `space` moved into, or would have had a
/// bind not skipped them.
pub(crate) async fn leaves_for(
    conn: &mut SqliteConnection,
    space: SpaceId,
    table: TableId,
    key: &str,
) -> SyncResult<Option<SpaceId>> {
    if let Some(to) = moved(conn, space, table, key).await? {
        return Ok(Some(to));
    }
    let to: Option<Vec<u8>> = sqlx::query_scalar(
        "SELECT min(moved_to) FROM sync_row_claims
         WHERE table_id = ?1 AND row_key = ?2 AND space_id = ?3 AND NOT EXISTS (
            SELECT 1 FROM sync_row_creations c
            JOIN sync_writers w ON w.writer_id = c.writer_id AND w.space_id = ?3
            WHERE c.table_id = ?1 AND c.row_key = ?2
         )",
    )
    .bind(table_param(table))
    .bind(key)
    .bind(space.as_bytes().as_slice())
    .fetch_one(&mut *conn)
    .await?;
    stored_space(to)
}

/// Forgets what operations of `writer` past `keep` claimed and what binds moved of it, for
/// operations this replica drops.
pub(crate) async fn forget(
    conn: &mut SqliteConnection,
    writer: WriterId,
    keep: Seq,
) -> SyncResult<()> {
    for table in ["sync_row_claims", "sync_row_moves"] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "DELETE FROM {table} WHERE writer_id = ? AND seq > ?"
        )))
        .bind(writer.as_bytes().as_slice())
        .bind(seq_i64(keep)?)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// The lowest claim on row `key` of `table`, applied or skipped. Between creations of one
/// space the lowest writer and sequence win, so the claim is a function of the set alone.
pub(crate) async fn winner(
    conn: &mut SqliteConnection,
    table: TableId,
    key: &str,
) -> SyncResult<Option<Claim>> {
    let personal = scope::personal_space(conn).await?;
    let rows: Vec<(Vec<u8>, Vec<u8>, i64)> = sqlx::query_as(
        "SELECT w.space_id, c.writer_id, c.seq FROM sync_row_creations c
         JOIN sync_writers w ON w.writer_id = c.writer_id
         WHERE c.table_id = ?1 AND c.row_key = ?2
         UNION
         SELECT space_id, writer_id, seq FROM sync_row_claims
         WHERE table_id = ?1 AND row_key = ?2",
    )
    .bind(table_param(table))
    .bind(key)
    .fetch_all(&mut *conn)
    .await?;
    let mut winner: Option<Claim> = None;
    for (space, writer, seq) in rows {
        let space = SpaceId::from_slice(&space).ok_or_else(|| corrupt("stored space id"))?;
        let creation = (writer_id(&writer)?, stored_u64(seq, "creation sequence")?);
        let claim = Claim::new(personal, space, creation);
        if winner.is_none_or(|lowest| claim < lowest) {
            winner = Some(claim);
        }
    }
    Ok(winner)
}

/// The winning claim on row `key` of `table`, when the row lives somewhere other than where the
/// binds place the creations of the winner's space.
pub(crate) async fn outranking(
    conn: &mut SqliteConnection,
    table: TableId,
    key: &str,
) -> SyncResult<Option<Claim>> {
    let contested: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM sync_row_claims WHERE table_id = ? AND row_key = ?)",
    )
    .bind(table_param(table))
    .bind(key)
    .fetch_one(&mut *conn)
    .await?;
    if !contested {
        return Ok(None);
    }
    let Some(home) = merge::row_home(conn, table, key).await? else {
        return Ok(None);
    };
    let Some(winner) = winner(conn, table, key).await? else {
        return Ok(None);
    };
    let mut place = winner.space;
    for _ in 0..=MAX_SPACE_DEPTH {
        match leaves_for(conn, place, table, key).await? {
            Some(next) => place = next,
            None => break,
        }
    }
    Ok((place != home).then_some(winner))
}

fn stored_space(space: Option<Vec<u8>>) -> SyncResult<Option<SpaceId>> {
    space
        .map(|space| SpaceId::from_slice(&space).ok_or_else(|| corrupt("stored space id")))
        .transpose()
}
