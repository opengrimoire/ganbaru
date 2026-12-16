//! The order a large capture backlog seals in.
//!
//! One seal call plans every capture that is not held before it takes a batch, so sealing a whole
//! seeded vault in one backlog costs the square of its size. [`seal_batches`] splits the
//! backlog into batches of one seal call each: a caller holds every capture, then releases and
//! seals one batch at a time. A batch never names a row that a later batch creates, and a
//! published parent stays with the children it publishes, so each call seals what it would
//! have sealed from the whole backlog.

use ganbaru_sync::manifest::{Manifest, TableSpec};
use ganbaru_sync::{Engine, MAX_CHANGES_PER_SEAL};
use ganbaru_sync_contracts::TableId;
use sqlx::{AssertSqlSafe, SqliteConnection};
use std::collections::HashMap;

/// The key of one capture: its table id and row key.
pub(super) type CaptureKey = (i64, String);

/// A hold that never expires on the seeded clock.
const HELD: i64 = i64::MAX;

/// Every capture split into batches of about one seal call, dependencies first.
pub(super) async fn seal_batches(
    engine: &Engine,
    conn: &mut SqliteConnection,
) -> Result<Vec<Vec<CaptureKey>>, String> {
    let rows = captures_in_table_order(engine.manifest(), conn).await?;
    let edges = dependency_edges(engine.manifest(), conn, &rows).await?;
    let mut batches: Vec<Vec<CaptureKey>> = Vec::new();
    let mut batch = Vec::new();
    for family in families(&edges) {
        if !batch.is_empty() && batch.len() + family.len() > MAX_CHANGES_PER_SEAL {
            batches.push(std::mem::take(&mut batch));
        }
        batch.extend(family.into_iter().map(|index| rows[index].clone()));
    }
    if !batch.is_empty() {
        batches.push(batch);
    }
    Ok(batches)
}

/// Holds every capture, so a seal skips it until [`release`] names it.
pub(super) async fn hold_all(conn: &mut SqliteConnection) -> Result<(), String> {
    sqlx::query("UPDATE sync_capture SET held_until_ms = ?")
        .bind(HELD)
        .execute(conn)
        .await
        .map(|_| ())
        .map_err(|e| format!("hold the captures: {e}"))
}

/// Ends the hold of the captures in `batch`.
pub(super) async fn release(
    conn: &mut SqliteConnection,
    batch: &[CaptureKey],
) -> Result<(), String> {
    let mut tx = sqlx::Connection::begin(conn)
        .await
        .map_err(|e| e.to_string())?;
    for (table, key) in batch {
        sqlx::query(
            "UPDATE sync_capture SET held_until_ms = NULL WHERE table_id = ? AND row_key = ?",
        )
        .bind(table)
        .bind(key)
        .execute(&mut *tx)
        .await
        .map_err(|e| format!("release a capture: {e}"))?;
    }
    tx.commit().await.map_err(|e| e.to_string())
}

/// Every captured row, in manifest table order and key order within a table.
async fn captures_in_table_order(
    manifest: &Manifest,
    conn: &mut SqliteConnection,
) -> Result<Vec<CaptureKey>, String> {
    let mut rows = Vec::new();
    for table in manifest.tables {
        rows.extend(
            sqlx::query_as::<_, CaptureKey>(
                "SELECT table_id, row_key FROM sync_capture WHERE table_id = ? ORDER BY row_key",
            )
            .bind(i64::from(table.id.0))
            .fetch_all(&mut *conn)
            .await
            .map_err(|e| format!("read the captures of {}: {e}", table.name))?,
        );
    }
    let captured: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sync_capture")
        .fetch_one(&mut *conn)
        .await
        .map_err(|e| format!("count the captures: {e}"))?;
    if usize::try_from(captured) != Ok(rows.len()) {
        return Err("a capture names a table the manifest lacks".to_string());
    }
    Ok(rows)
}

/// For every captured row, the positions of the captured rows that must not seal after it: its
/// key parent, the rows its reference columns and owned rows name, and the children it
/// publishes.
async fn dependency_edges(
    manifest: &Manifest,
    conn: &mut SqliteConnection,
    rows: &[CaptureKey],
) -> Result<Vec<Vec<usize>>, String> {
    let mut positions: HashMap<i64, HashMap<&str, usize>> = HashMap::new();
    for (index, (table, key)) in rows.iter().enumerate() {
        positions.entry(*table).or_default().insert(key, index);
    }
    let position = |table: TableId, key: &str| {
        positions
            .get(&i64::from(table.0))
            .and_then(|keys| keys.get(key))
            .copied()
    };
    let mut edges = vec![Vec::new(); rows.len()];
    for table in manifest.tables {
        if !positions.contains_key(&i64::from(table.id.0)) {
            continue;
        }
        if let Some(parent) = table.key_parent {
            for (key, index) in &positions[&i64::from(table.id.0)] {
                edges[*index].extend(position(parent, key));
            }
        }
        for (target, sql) in reference_queries(table) {
            let pairs: Vec<(String, String)> = sqlx::query_as(AssertSqlSafe(sql))
                .fetch_all(&mut *conn)
                .await
                .map_err(|e| format!("read the references of {}: {e}", table.name))?;
            let publishes = table
                .published_with
                .is_some_and(|published| published.parent == target);
            for (key, referenced) in pairs {
                if let (Some(row), Some(dependency)) =
                    (position(table.id, &key), position(target, &referenced))
                {
                    edges[row].push(dependency);
                    if publishes {
                        edges[dependency].push(row);
                    }
                }
            }
        }
    }
    Ok(edges)
}

/// One query per reference column of `table` and of its owned tables, which returns row keys of
/// `table` with the key each names, and the table that key belongs to.
fn reference_queries(table: &'static TableSpec) -> Vec<(TableId, String)> {
    let query = |name: &str, key: &str, column: &str| {
        format!("SELECT \"{key}\", \"{column}\" FROM \"{name}\" WHERE \"{column}\" IS NOT NULL")
    };
    table
        .references()
        .map(|(_, _, reference)| {
            (
                reference.table,
                query(table.name, table.key_column, reference.column),
            )
        })
        .chain(table.owned_references().map(|(_, _, owned, reference)| {
            (
                reference.table,
                query(owned.table, owned.parent_column, reference.column),
            )
        }))
        .collect()
}

/// The positions of `edges` grouped into families that seal together, every row after the
/// families it depends on. Rows that reach each other through a cycle share a family.
fn families(edges: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let mut visited = vec![false; edges.len()];
    let mut families = Vec::new();
    for root in 0..edges.len() {
        if std::mem::replace(&mut visited[root], true) {
            continue;
        }
        let mut family = Vec::new();
        let mut pending = vec![root];
        while let Some(row) = pending.pop() {
            family.push(row);
            for &dependency in &edges[row] {
                if !std::mem::replace(&mut visited[dependency], true) {
                    pending.push(dependency);
                }
            }
        }
        families.push(family);
    }
    families
}

#[cfg(test)]
mod tests {
    use super::families;

    #[test]
    fn a_row_never_precedes_the_family_of_a_row_it_depends_on() {
        // 0 needs 3, 3 needs 4, 1 needs 0, 2 and 5 need each other.
        let edges = vec![vec![3], vec![0], vec![5], vec![4], vec![], vec![2]];
        let families = families(&edges);
        let family_of = |row: usize| {
            families
                .iter()
                .position(|family| family.contains(&row))
                .unwrap()
        };
        for (row, dependencies) in edges.iter().enumerate() {
            for dependency in dependencies {
                assert!(family_of(*dependency) <= family_of(row));
            }
        }
        assert_eq!(family_of(2), family_of(5));
        assert_eq!(families.iter().map(Vec::len).sum::<usize>(), edges.len());
    }
}
