//! SQLite access for the person's collaboration records in `collaboration_records`: issued
//! invitations and codes, received invitations, and joins of shared spaces.
//!
//! The rows replicate in the personal space. A save writes only rows whose state outranks the
//! stored one and never rewrites a written-once record, and a concurrent write by another device
//! of the person merges by the same rank; a reload decodes every row under the collaboration crate's
//! bounds before it is trusted.

use ganbaru_collaboration::{CollaborationRecords, RecordKind, StoredRecord};
use sqlx::{FromRow, SqliteConnection, SqlitePool};

#[derive(FromRow)]
struct Row {
    key: String,
    kind: String,
    record: String,
    state: String,
}

/// Loads and decodes every collaboration record. Rows that do not decode are listed in
/// [`CollaborationRecords::undecodable`] and left untouched.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the join service and the mailbox poll call it")
)]
pub(crate) async fn load(pool: &SqlitePool) -> Result<CollaborationRecords, String> {
    let rows: Vec<Row> =
        sqlx::query_as("SELECT key, kind, record, state FROM collaboration_records ORDER BY key")
            .fetch_all(pool)
            .await
            .map_err(|error| format!("failed to read collaboration records: {error}"))?;
    let mut unknown_kinds = Vec::new();
    let stored: Vec<StoredRecord> = rows
        .into_iter()
        .filter_map(|row| match RecordKind::parse(&row.kind) {
            Some(kind) => Some(StoredRecord {
                key: row.key,
                kind,
                record: row.record,
                state: row.state,
            }),
            None => {
                unknown_kinds.push(row.key);
                None
            }
        })
        .collect();
    let mut records = CollaborationRecords::from_rows(stored);
    records.undecodable.extend(unknown_kinds);
    Ok(records)
}

/// Writes every record of `records` whose row is new or whose state outranks the stored one,
/// in one transaction, and returns the keys of the rows it wrote. A stored state of the same or
/// a higher rank stays, so a save from a stale copy never moves a record back or swaps one
/// final state for another. The write is a compare and set: a caller sends the proposal, grant,
/// or approval a new state stands for only when its key is returned.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the join service and the mailbox poll call it")
)]
pub(crate) async fn save(
    pool: &SqlitePool,
    records: &CollaborationRecords,
) -> Result<Vec<String>, String> {
    let mut transaction = pool
        .begin()
        .await
        .map_err(|error| format!("failed to start a collaboration save: {error}"))?;
    let mut written = Vec::new();
    for row in records.rows() {
        if upsert(&mut transaction, &row).await? {
            written.push(row.key);
        }
    }
    transaction
        .commit()
        .await
        .map_err(|error| format!("failed to commit collaboration records: {error}"))?;
    Ok(written)
}

async fn upsert(connection: &mut SqliteConnection, row: &StoredRecord) -> Result<bool, String> {
    let written = sqlx::query(
        "INSERT INTO collaboration_records (key, kind, record, state) VALUES (?, ?, ?, ?)
         ON CONFLICT (key) DO UPDATE SET state = excluded.state
         WHERE substr(collaboration_records.state, 1, 2) < substr(excluded.state, 1, 2)",
    )
    .bind(&row.key)
    .bind(row.kind.as_str())
    .bind(&row.record)
    .bind(&row.state)
    .execute(connection)
    .await
    .map_err(|error| format!("failed to write collaboration record {}: {error}", row.key))?;
    Ok(written.rows_affected() > 0)
}
