//! Which devices sealed a replicated row, as read from the operation log.
//!
//! Domain columns such as a Chat message's author or display label are writer claims: an enrolled
//! device can seal any value there. The creating device comes from the signed log instead, and
//! the person behind a device from the selected authorization chain of the row's space.

use crate::error::{SyncError, SyncResult, corrupt};
use crate::log;
use crate::manifest::{Manifest, TableSpec};
use crate::merge::{group_id, keeps_immutable, table_param};
use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync_contracts::{SpaceId, TableId, WriterId};
use sqlx::{AssertSqlSafe, Row, SqliteConnection};
use std::collections::{BTreeSet, HashMap};

/// Returns the devices whose writers created `row_key` of `table` in `manifest`, ordered by
/// device id.
///
/// A Create that left the row's Immutable groups as they were, because the row already held a
/// version it saw or one of its own writer's, still counts as a creation for exclusion, but its
/// device is named only while its writer holds a version of one of those groups. An exclusion
/// that lets the kept value in therefore names it. Empty when the row was never captured or sync
/// state was reset.
pub async fn row_creating_devices(
    connection: &mut SqliteConnection,
    manifest: &Manifest,
    table: TableId,
    row_key: &str,
) -> SyncResult<Vec<String>> {
    let spec = manifest
        .table(table)
        .ok_or(SyncError::InvalidRequest("provenance of an unknown table"))?;
    let creators = sqlx::query(
        "SELECT DISTINCT w.device_id, c.writer_id
         FROM sync_row_creations c JOIN sync_writers w ON w.writer_id = c.writer_id
         WHERE c.table_id = ? AND c.row_key = ?",
    )
    .bind(table_param(table))
    .bind(row_key)
    .fetch_all(&mut *connection)
    .await?;
    let kept = if spec.groups.iter().any(|group| keeps_immutable(spec, group)) {
        Some(immutable_writers(connection, spec, row_key).await?)
    } else {
        None
    };
    let mut devices = BTreeSet::new();
    for row in &creators {
        let writer = log::writer_id(&row.try_get::<Vec<u8>, _>(1)?)?;
        if kept.as_ref().is_none_or(|kept| kept.contains(&writer)) {
            devices.insert(row.try_get::<String, _>(0)?);
        }
    }
    Ok(devices.into_iter().collect())
}

/// Writers holding a version of an Immutable group of `row_key` that a Create leaves as it is.
async fn immutable_writers(
    connection: &mut SqliteConnection,
    spec: &TableSpec,
    row_key: &str,
) -> SyncResult<BTreeSet<WriterId>> {
    let rows = sqlx::query(
        "SELECT DISTINCT group_id, writer_id FROM sync_register_versions
         WHERE table_id = ? AND row_key = ?",
    )
    .bind(table_param(spec.id))
    .bind(row_key)
    .fetch_all(&mut *connection)
    .await?;
    let mut writers = BTreeSet::new();
    for row in &rows {
        let group = group_id(row.try_get(0)?)?;
        if spec
            .group(group)
            .is_some_and(|group| keeps_immutable(spec, group))
        {
            writers.insert(log::writer_id(&row.try_get::<Vec<u8>, _>(1)?)?);
        }
    }
    Ok(writers)
}

/// Returns the label of every device the authorization log enrolled, keyed by device id.
///
/// A removed device keeps its label, so a row it created can still name it.
pub async fn device_labels(
    connection: &mut SqliteConnection,
) -> SyncResult<HashMap<String, String>> {
    let rows = sqlx::query("SELECT device_id, label FROM sync_devices WHERE label IS NOT NULL")
        .fetch_all(&mut *connection)
        .await?;
    rows.iter()
        .map(|row| Ok((row.try_get("device_id")?, row.try_get("label")?)))
        .collect()
}

/// Returns the space merge state homes `row_key` of `table` in, or `None` for a row without
/// merge state.
pub async fn row_space(
    connection: &mut SqliteConnection,
    table: TableId,
    row_key: &str,
) -> SyncResult<Option<SpaceId>> {
    let space: Option<Vec<u8>> =
        sqlx::query_scalar("SELECT space_id FROM sync_rows WHERE table_id = ? AND row_key = ?")
            .bind(table_param(table))
            .bind(row_key)
            .fetch_optional(&mut *connection)
            .await?;
    space
        .map(|bytes| SpaceId::from_slice(&bytes).ok_or_else(|| corrupt("stored row space")))
        .transpose()
}

/// Returns the keys of `row_keys` whose row of `table` lives in a shared space, as merge state
/// records its home. A row without merge state counts as personal.
pub async fn shared_rows(
    connection: &mut SqliteConnection,
    table: TableId,
    row_keys: &[String],
) -> SyncResult<BTreeSet<String>> {
    let mut shared = BTreeSet::new();
    for chunk in row_keys.chunks(ROWS_PER_QUERY) {
        let keys = serde_json::to_string(chunk)
            .map_err(|_| SyncError::InvalidRequest("row keys of a shared row read"))?;
        let found: Vec<String> = sqlx::query_scalar(
            "SELECT r.row_key FROM sync_rows AS r
             JOIN sync_spaces AS s ON s.space_id = r.space_id
             WHERE r.table_id = ? AND s.kind = 'shared'
               AND r.row_key IN (SELECT value FROM json_each(?))",
        )
        .bind(table_param(table))
        .bind(keys)
        .fetch_all(&mut *connection)
        .await?;
        shared.extend(found);
    }
    Ok(shared)
}

/// Returns the person the selected chain of `space` names for each device it enrolled, keyed by
/// device id. A removed device keeps its person, so a version it wrote can still name them; a
/// device the chain names without a person is left out.
pub async fn device_people(
    connection: &mut SqliteConnection,
    space: SpaceId,
) -> SyncResult<HashMap<String, PersonPublicKey>> {
    let rows: Vec<(String, Vec<u8>)> = sqlx::query_as(
        "SELECT device_id, person_key FROM sync_devices
         WHERE space_id = ? AND person_key IS NOT NULL",
    )
    .bind(space.as_bytes().as_slice())
    .fetch_all(&mut *connection)
    .await?;
    rows.into_iter()
        .map(|(device, key)| {
            PersonPublicKey::from_slice(&key)
                .map(|person| (device, person))
                .map_err(|_| corrupt("stored device person"))
        })
        .collect()
}

/// Rows one [`latest_version_person`] statement covers, well under SQLite's bound on bound
/// parameters.
const ROWS_PER_QUERY: usize = 200;

/// Returns the person behind the newest retained version of any of `rows` by operation clock,
/// as the selected chain of the row's home space names the version's device. `None` when no row
/// has a retained version, or when the chain names no person for that device.
pub async fn latest_version_person(
    connection: &mut SqliteConnection,
    rows: &[(TableId, &str)],
) -> SyncResult<Option<PersonPublicKey>> {
    let mut newest: Option<(i64, Option<Vec<u8>>)> = None;
    for chunk in rows.chunks(ROWS_PER_QUERY) {
        let filter = vec!["(v.table_id = ? AND v.row_key = ?)"; chunk.len()].join(" OR ");
        let sql = format!(
            "SELECT v.clock, d.person_key FROM sync_register_versions v
             JOIN sync_rows r ON r.table_id = v.table_id AND r.row_key = v.row_key
             JOIN sync_writers w ON w.space_id = r.space_id AND w.writer_id = v.writer_id
             LEFT JOIN sync_devices d ON d.space_id = r.space_id AND d.device_id = w.device_id
             WHERE {filter}
             ORDER BY v.clock DESC, v.writer_id DESC LIMIT 1"
        );
        let mut query = sqlx::query_as::<_, (i64, Option<Vec<u8>>)>(AssertSqlSafe(sql.as_str()));
        for (table, key) in chunk {
            query = query.bind(table_param(*table)).bind(*key);
        }
        if let Some(found) = query.fetch_optional(&mut *connection).await?
            && newest.as_ref().is_none_or(|(clock, _)| found.0 > *clock)
        {
            newest = Some(found);
        }
    }
    newest
        .and_then(|(_, key)| key)
        .map(|key| PersonPublicKey::from_slice(&key).map_err(|_| corrupt("stored device person")))
        .transpose()
}
