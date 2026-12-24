//! Retention of the device-local receipts that make commands safe to retry.

use sqlx::SqlitePool;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// How long a command receipt stays replayable. Clients retry a command within seconds, so a week
/// leaves wide room while the device-local receipt tables stay bounded.
pub const RECEIPT_RETENTION: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// Receipts one statement removes, so a long backlog never holds the only connection for long.
const RECEIPT_BATCH: u32 = 200;

/// How a receipt table stores the time a receipt was written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReceiptTime {
    /// Milliseconds since the Unix epoch.
    Milliseconds(&'static str),
    /// UTC text with milliseconds, as the column default writes it.
    Text(&'static str),
}

impl ReceiptTime {
    pub(crate) fn column(self) -> &'static str {
        match self {
            Self::Milliseconds(column) | Self::Text(column) => column,
        }
    }

    /// The SQL value of a cutoff bound as milliseconds in `?1`.
    fn cutoff(self) -> &'static str {
        match self {
            Self::Milliseconds(_) => "?1",
            Self::Text(_) => "strftime('%Y-%m-%dT%H:%M:%fZ', ?1 / 1000.0, 'unixepoch')",
        }
    }
}

/// Receipt tables pruned by age. Every one is device-local in the sync manifest, so removing a
/// row never replicates.
pub(crate) const RECEIPT_TABLES: &[(&str, ReceiptTime)] = &[
    (
        "calendar_edit_receipts",
        ReceiptTime::Milliseconds("created_at_ms"),
    ),
    ("notes_edit_receipts", ReceiptTime::Text("created_at")),
    (
        "music_session_receipts",
        ReceiptTime::Milliseconds("committed_at_ms"),
    ),
    (
        "music_transfer_receipts",
        ReceiptTime::Milliseconds("committed_at_ms"),
    ),
    (
        "pomodoro_execution_receipts",
        ReceiptTime::Milliseconds("committed_at_ms"),
    ),
    (
        "project_task_bulk_receipts",
        ReceiptTime::Text("created_at"),
    ),
    ("project_reorder_receipts", ReceiptTime::Text("created_at")),
    (
        "project_dependency_cascade_receipts",
        ReceiptTime::Text("created_at"),
    ),
];

/// The names of the tables [`prune_receipts`] removes rows from.
pub fn receipt_tables() -> impl Iterator<Item = &'static str> {
    RECEIPT_TABLES.iter().map(|(table, _)| *table)
}

/// Removes receipts older than [`RECEIPT_RETENTION`] at `now` and returns how many it removed.
/// Each batch is its own short transaction, and other work can use the connection in between.
///
/// # Errors
///
/// Returns the failure of the first table whose receipts could not be removed. Earlier batches
/// stay removed, and the next pass continues.
pub async fn prune_receipts(pool: &SqlitePool, now: SystemTime) -> Result<u64, String> {
    let cutoff = now
        .checked_sub(RECEIPT_RETENTION)
        .and_then(|cutoff| cutoff.duration_since(UNIX_EPOCH).ok())
        .and_then(|age| i64::try_from(age.as_millis()).ok())
        .unwrap_or(0);
    let mut removed = 0;
    for (table, time) in RECEIPT_TABLES {
        let statement = prune_statement(table, *time);
        loop {
            let batch = sqlx::query(sqlx::AssertSqlSafe(statement.as_str()))
                .bind(cutoff)
                .bind(RECEIPT_BATCH)
                .execute(pool)
                .await
                .map_err(|error| format!("prune {table}: {error}"))?
                .rows_affected();
            removed += batch;
            if batch < u64::from(RECEIPT_BATCH) {
                break;
            }
        }
    }
    Ok(removed)
}

pub(crate) fn prune_statement(table: &str, time: ReceiptTime) -> String {
    let column = time.column();
    let cutoff = time.cutoff();
    format!(
        "DELETE FROM {table} WHERE rowid IN (
           SELECT rowid FROM {table} WHERE {column} < {cutoff} ORDER BY {column} LIMIT ?2
         )"
    )
}
