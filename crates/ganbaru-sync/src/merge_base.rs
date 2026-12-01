//! Retained merge bases: superseded versions of the groups [`Manifest::retains_bases`] names,
//! kept on this device so concurrent versions can be merged against what they started from.
//!
//! The retained set is bounded per row and group and per space. Every version it drops to stay
//! within those bounds advances the row and group's evicted frontier, so a reader can tell a
//! complete history from one a base may be missing from. Only versions of writers of the row's
//! home space are retained, so every member of the space can hold the same ones.
//!
//! Rolling back operations removes their retained versions and leaves the frontier, which can
//! only make a reader find no base. Retained versions lost with their row, or never retained
//! because the row was unknown, advance the space's floor instead.
//!
//! [`derive`] finds the base of two concurrent versions, or nothing where another device could
//! find another one; the sync algorithm documentation argues why that holds.
//!
//! [`Manifest::retains_bases`]: crate::manifest::Manifest::retains_bases

use ganbaru_sync_contracts::{GroupId, Seq, SpaceId, TableId, Value, VersionVector, WriterId};
use sqlx::{Row, SqliteConnection};

use crate::bind;
use crate::error::{SyncResult, corrupt};
use crate::hooks::{ConcurrentVersion, MergeBase};
use crate::log::{self, seq_i64, stored_u64};
use crate::merge::{self, Stored, table_param};

/// Versions retained per row and group at most.
pub(crate) const VERSIONS_PER_GROUP: i64 = 8;

/// Bytes the retained versions of one space are charged at most.
pub(crate) const BYTES_PER_SPACE: i64 = 4 * 1024 * 1024;

/// Bytes a retained version is charged besides its value, which also bounds how many a space
/// holds.
pub(crate) const VERSION_OVERHEAD_BYTES: i64 = 512;

/// Versions per row and group and bytes per space that are retained.
#[cfg(not(test))]
fn caps() -> (i64, i64) {
    (VERSIONS_PER_GROUP, BYTES_PER_SPACE)
}

#[cfg(test)]
thread_local! {
    static CAPS: std::cell::Cell<(i64, i64)> =
        const { std::cell::Cell::new((VERSIONS_PER_GROUP, BYTES_PER_SPACE)) };
}

#[cfg(test)]
fn caps() -> (i64, i64) {
    CAPS.get()
}

/// Other retention caps for the tests of the current thread, until it is dropped.
#[cfg(test)]
pub(crate) struct CapsOverride(());

#[cfg(test)]
impl CapsOverride {
    pub(crate) fn new(versions_per_group: i64, bytes_per_space: i64) -> Self {
        CAPS.set((versions_per_group, bytes_per_space));
        Self(())
    }
}

#[cfg(test)]
impl Drop for CapsOverride {
    fn drop(&mut self) {
        CAPS.set((VERSIONS_PER_GROUP, BYTES_PER_SPACE));
    }
}

/// Retains `stored` with `value`, a version the operations of `space` superseded, and evicts
/// the oldest retained versions past the caps. A row homed in another space retains nothing.
pub(crate) async fn retain(
    conn: &mut SqliteConnection,
    space: SpaceId,
    table: TableId,
    key: &str,
    stored: &Stored,
    value: &Value,
) -> SyncResult<()> {
    let encoded = value.encode();
    let bytes =
        i64::try_from(encoded.len()).map_err(|_| corrupt("a version value length out of range"))?;
    let retained = sqlx::query(
        "INSERT INTO sync_merge_bases
            (table_id, row_key, group_id, writer_id, seq, space_id, clock, value_hash,
             value_bytes, value)
         SELECT table_id, row_key, ?, ?, ?, space_id, ?, ?, ?, ?
         FROM sync_rows WHERE table_id = ? AND row_key = ? AND space_id = ?
         ON CONFLICT DO NOTHING",
    )
    .bind(i64::from(stored.group.get()))
    .bind(stored.writer.as_bytes().as_slice())
    .bind(seq_i64(stored.seq)?)
    .bind(log::clamp_ms(stored.clock.as_u64()))
    .bind(stored.hash.as_slice())
    .bind(bytes)
    .bind(encoded)
    .bind(table_param(table))
    .bind(key)
    .bind(space.as_bytes().as_slice())
    .execute(&mut *conn)
    .await?
    .rows_affected();
    if retained == 0 {
        return Ok(());
    }
    trim_group(conn, table, key, stored.group).await?;
    trim_space(conn, space).await
}

/// Evicts the oldest versions of a row and group past [`VERSIONS_PER_GROUP`].
async fn trim_group(
    conn: &mut SqliteConnection,
    table: TableId,
    key: &str,
    group: GroupId,
) -> SyncResult<()> {
    let past: Vec<i64> = sqlx::query_scalar(
        "SELECT retained_order FROM sync_merge_bases
         WHERE table_id = ? AND row_key = ? AND group_id = ?
         ORDER BY retained_order DESC LIMIT -1 OFFSET ?",
    )
    .bind(table_param(table))
    .bind(key)
    .bind(i64::from(group.get()))
    .bind(caps().0)
    .fetch_all(&mut *conn)
    .await?;
    for order in past {
        evict(conn, order).await?;
    }
    Ok(())
}

/// Evicts the oldest versions of a space past [`BYTES_PER_SPACE`].
async fn trim_space(conn: &mut SqliteConnection, space: SpaceId) -> SyncResult<()> {
    let mut charged: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(value_bytes + ?), 0) FROM sync_merge_bases WHERE space_id = ?",
    )
    .bind(VERSION_OVERHEAD_BYTES)
    .bind(space.as_bytes().as_slice())
    .fetch_one(&mut *conn)
    .await?;
    while charged > caps().1 {
        let (order, bytes): (i64, i64) = sqlx::query_as(
            "SELECT retained_order, value_bytes FROM sync_merge_bases
             WHERE space_id = ? ORDER BY retained_order LIMIT 1",
        )
        .bind(space.as_bytes().as_slice())
        .fetch_one(&mut *conn)
        .await?;
        evict(conn, order).await?;
        charged -= bytes + VERSION_OVERHEAD_BYTES;
    }
    Ok(())
}

/// Drops a retained version and advances the evicted frontier of its row and group past it.
pub(crate) async fn evict(conn: &mut SqliteConnection, order: i64) -> SyncResult<()> {
    sqlx::query(
        "INSERT INTO sync_merge_base_frontier (table_id, row_key, group_id, writer_id, seq)
         SELECT table_id, row_key, group_id, writer_id, seq
         FROM sync_merge_bases WHERE retained_order = ?
         ON CONFLICT (table_id, row_key, group_id, writer_id)
            DO UPDATE SET seq = MAX(seq, excluded.seq)",
    )
    .bind(order)
    .execute(&mut *conn)
    .await?;
    sqlx::query("DELETE FROM sync_merge_bases WHERE retained_order = ?")
        .bind(order)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// Raises the floor of `space` to what it stored of every writer, because retained versions of
/// a row it holds are lost together with the frontier that would say so.
pub(crate) async fn lose_history(conn: &mut SqliteConnection, space: SpaceId) -> SyncResult<()> {
    sqlx::query(
        "INSERT INTO sync_merge_base_floor (space_id, writer_id, seq)
         SELECT space_id, writer_id, stored_seq FROM sync_writers
         WHERE space_id = ? AND stored_seq >= 1
         ON CONFLICT (space_id, writer_id) DO UPDATE SET seq = MAX(seq, excluded.seq)",
    )
    .bind(space.as_bytes().as_slice())
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Raises the floor of `space` past operation `(writer, seq)`, which applies without recording
/// a change it makes.
pub(crate) async fn skip_operation(
    conn: &mut SqliteConnection,
    space: SpaceId,
    writer: WriterId,
    seq: Seq,
) -> SyncResult<()> {
    sqlx::query(
        "INSERT INTO sync_merge_base_floor (space_id, writer_id, seq) VALUES (?, ?, ?)
         ON CONFLICT (space_id, writer_id) DO UPDATE SET seq = MAX(seq, excluded.seq)",
    )
    .bind(space.as_bytes().as_slice())
    .bind(writer.as_bytes().as_slice())
    .bind(seq_i64(seq)?)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// The version of the row and group that the concurrent `versions` started from: the newest
/// write among those both contexts cover. `None` unless every device that derives a base for
/// the same two versions derives this one.
pub(crate) async fn derive(
    conn: &mut SqliteConnection,
    space: SpaceId,
    table: TableId,
    key: &str,
    group: GroupId,
    versions: &[ConcurrentVersion],
) -> SyncResult<Option<MergeBase>> {
    Ok(decide(conn, space, table, key, group, versions).await?.ok())
}

/// Why [`decide`] finds no base.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NoBase {
    /// There are not exactly two versions.
    NotTwo,
    /// The context of a version is unknown, or it covers the other version.
    Context,
    /// The row is homed in another space, two spaces created its key, or the space is suspended.
    Row,
    /// A version saw an operation this device does not apply.
    Unapplied,
    /// A writer is not of the space, or is cut below what both versions saw of it.
    Writer,
    /// No usable version that both versions saw is retained.
    NoCandidate,
    /// No retained version both versions saw covers every other one.
    Incomparable,
    /// A version this device no longer holds could be a better base.
    Lost,
    /// A writer of neither version wrote the only candidate, which is named here.
    ThirdWriterBase(#[cfg_attr(not(test), allow(dead_code))] MergeBase),
    /// Both versions saw an operation of a third writer that the only candidate, which is named
    /// here, did not.
    Unpinned(#[cfg_attr(not(test), allow(dead_code))] MergeBase),
}

/// [`derive`] with the reason there is no base. The reasons about a third writer are found last,
/// so they name a pair that nothing else leaves without a base.
pub(crate) async fn decide(
    conn: &mut SqliteConnection,
    space: SpaceId,
    table: TableId,
    key: &str,
    group: GroupId,
    versions: &[ConcurrentVersion],
) -> SyncResult<Result<MergeBase, NoBase>> {
    let [one, two] = versions else {
        return Ok(Err(NoBase::NotTwo));
    };
    let (Some(seen_by_one), Some(seen_by_two)) = (&one.context, &two.context) else {
        return Ok(Err(NoBase::Context));
    };
    if seen_by_one.covers(&two.writer, two.seq) || seen_by_two.covers(&one.writer, one.seq) {
        return Ok(Err(NoBase::Context));
    }
    if merge::row_home(conn, table, key).await? != Some(space)
        || collided(conn, table, key).await?
        || bind::suspended(conn, space).await?
    {
        return Ok(Err(NoBase::Row));
    }
    let applied = log::applied_vector(conn, space).await?;
    if !applied.dominates(seen_by_one) || !applied.dominates(seen_by_two) {
        return Ok(Err(NoBase::Unapplied));
    }
    let mut shared = seen_by_one.clone();
    shared.meet(seen_by_two);
    for version in [one, two] {
        if log::writer(conn, space, version.writer).await?.is_none() {
            return Ok(Err(NoBase::Writer));
        }
    }
    for (writer, seq) in shared.iter() {
        let Some(row) = log::writer(conn, space, writer).await? else {
            return Ok(Err(NoBase::Writer));
        };
        // The branch a forked or removed device keeps of its own writer is no other device's.
        if row.state.cutoff().is_some_and(|cutoff| cutoff < seq) {
            return Ok(Err(NoBase::Writer));
        }
    }
    let (base, seen_by_base) = match newest(conn, space, table, key, group, &shared).await? {
        Ok(newest) => newest,
        Err(reason) => return Ok(Err(reason)),
    };
    for (writer, seq) in lost(conn, space, table, key, group).await? {
        if !seen_by_base.covers(&writer, seq.min(shared.get(&writer))) {
            return Ok(Err(NoBase::Lost));
        }
    }
    // A context names an operation of another writer by its sequence only, so only the two
    // writers' own chains say which operations, of a writer that could have signed two, they
    // started from.
    if base.writer != one.writer && base.writer != two.writer {
        return Ok(Err(NoBase::ThirdWriterBase(base)));
    }
    for (writer, seq) in shared.iter() {
        if writer != one.writer && writer != two.writer && !seen_by_base.covers(&writer, seq) {
            return Ok(Err(NoBase::Unpinned(base)));
        }
    }
    Ok(Ok(base))
}

/// The retained version `shared` covers whose context covers every other such version, with its
/// context and itself, or why there is none.
async fn newest(
    conn: &mut SqliteConnection,
    space: SpaceId,
    table: TableId,
    key: &str,
    group: GroupId,
    shared: &VersionVector,
) -> SyncResult<Result<(MergeBase, VersionVector), NoBase>> {
    let rows = sqlx::query(
        "SELECT writer_id, seq, value_hash, value FROM sync_merge_bases
         WHERE table_id = ? AND row_key = ? AND group_id = ? AND space_id = ?
         ORDER BY writer_id, seq",
    )
    .bind(table_param(table))
    .bind(key)
    .bind(i64::from(group.get()))
    .bind(space.as_bytes().as_slice())
    .fetch_all(&mut *conn)
    .await?;
    let mut candidates = Vec::new();
    for row in &rows {
        let writer = log::writer_id(row.try_get(0)?)?;
        let seq = stored_u64(row.try_get(1)?, "merge base sequence")?;
        if !shared.covers(&writer, seq) {
            continue;
        }
        let Some(Some(mut seen)) = log::load_context(conn, space, writer, seq).await? else {
            return Ok(Err(NoBase::NoCandidate));
        };
        seen.advance(writer, seq);
        candidates.push((writer, seq, row, seen));
    }
    if candidates.is_empty() {
        return Ok(Err(NoBase::NoCandidate));
    }
    // Contexts come from their writers, so one version that no other covers need not cover
    // every candidate itself.
    let Some((writer, seq, row, seen)) = candidates.iter().find(|(.., seen)| {
        candidates
            .iter()
            .all(|(writer, seq, ..)| seen.covers(writer, *seq))
    }) else {
        return Ok(Err(NoBase::Incomparable));
    };
    let encoded: Vec<u8> = row.try_get(3)?;
    let Ok(value) = Value::decode(&encoded) else {
        return Ok(Err(NoBase::NoCandidate));
    };
    if value.hash(table, group) != log::digest(row.try_get(2)?)? {
        return Ok(Err(NoBase::NoCandidate));
    }
    let base = MergeBase {
        writer: *writer,
        seq: *seq,
        value,
    };
    Ok(Ok((base, seen.clone())))
}

/// Per writer, the highest sequence up to which retained versions of the row and group can be
/// missing: the evicted frontier and the space's floor.
async fn lost(
    conn: &mut SqliteConnection,
    space: SpaceId,
    table: TableId,
    key: &str,
    group: GroupId,
) -> SyncResult<Vec<(WriterId, Seq)>> {
    let rows: Vec<(Vec<u8>, i64)> = sqlx::query_as(
        "SELECT writer_id, seq FROM sync_merge_base_frontier
         WHERE table_id = ? AND row_key = ? AND group_id = ?
         UNION ALL
         SELECT writer_id, seq FROM sync_merge_base_floor WHERE space_id = ?",
    )
    .bind(table_param(table))
    .bind(key)
    .bind(i64::from(group.get()))
    .bind(space.as_bytes().as_slice())
    .fetch_all(&mut *conn)
    .await?;
    rows.iter()
        .map(|(writer, seq)| {
            Ok((
                log::writer_id(writer)?,
                stored_u64(*seq, "merge base frontier")?,
            ))
        })
        .collect()
}

/// Whether two spaces created the row's key.
async fn collided(conn: &mut SqliteConnection, table: TableId, key: &str) -> SyncResult<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM sync_key_collisions WHERE table_id = ? AND row_key = ?)",
    )
    .bind(table_param(table))
    .bind(key)
    .fetch_one(&mut *conn)
    .await?)
}

/// Forgets the retained versions and the evicted frontier of a row a bind moves to another
/// space, whose writers start from its restated values.
pub(crate) async fn clear_row(
    conn: &mut SqliteConnection,
    table: TableId,
    key: &str,
) -> SyncResult<()> {
    for retention in ["sync_merge_bases", "sync_merge_base_frontier"] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "DELETE FROM {retention} WHERE table_id = ? AND row_key = ?"
        )))
        .bind(table_param(table))
        .bind(key)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}
