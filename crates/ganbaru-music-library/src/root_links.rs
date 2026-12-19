//! Which devices link a folder to each local root.
//!
//! Folder paths stay in device-local app state. This module keeps the replicated record of
//! whether each device has one, so every device can tell whose folder a local source comes from.
//! Each device writes only its own rows; unlinking clears `linked` and keeps the row, because the
//! derived key of a deleted row could not be written again when the device links the root anew.

use std::collections::BTreeSet;

use ganbaru_sync_contracts::music_root_links::root_link_key;
use sqlx::SqlitePool;

use crate::{MusicLibraryError, MusicLibraryResult};

/// One device with a folder linked to one local root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RootDeviceLink {
    /// The local root.
    pub root_id: String,
    /// The device whose folder is linked to it.
    pub device_id: String,
}

/// Makes `device_id`'s rows match the roots it has a folder bound to: each bound root that
/// exists is linked, and each other root this device linked before is unlinked. Bindings to
/// roots that no longer exist are ignored, and nothing changes when the rows already match.
pub async fn reconcile_root_links(
    pool: &SqlitePool,
    device_id: &str,
    bound_root_ids: &[String],
    now_ms: i64,
) -> MusicLibraryResult<()> {
    if device_id.trim().is_empty() {
        return Err(MusicLibraryError::validation("deviceId", "is required"));
    }
    let bound: BTreeSet<&str> = bound_root_ids.iter().map(String::as_str).collect();
    let mut transaction = pool
        .begin()
        .await
        .map_err(|error| MusicLibraryError::database("begin root link update", error))?;
    for root_id in &bound {
        let key = root_link_key(device_id, root_id)
            .map_err(|_| MusicLibraryError::validation("rootId", "cannot name a root link"))?;
        sqlx::query(
            "INSERT INTO music_root_device_links (id, device_id, root_id, linked, updated_at_ms)
             SELECT ?, ?, ?, 1, ?
             WHERE EXISTS (SELECT 1 FROM music_local_roots WHERE id = ?)
             ON CONFLICT (id) DO UPDATE SET
                linked = excluded.linked, updated_at_ms = excluded.updated_at_ms
             WHERE linked IS NOT excluded.linked",
        )
        .bind(key.as_str())
        .bind(device_id)
        .bind(root_id)
        .bind(now_ms)
        .bind(root_id)
        .execute(&mut *transaction)
        .await
        .map_err(|error| MusicLibraryError::database("link music root", error))?;
    }
    let linked: Vec<(String, String)> = sqlx::query_as(
        "SELECT id, root_id FROM music_root_device_links WHERE device_id = ? AND linked = 1",
    )
    .bind(device_id)
    .fetch_all(&mut *transaction)
    .await
    .map_err(|error| MusicLibraryError::database("load music root links", error))?;
    for (id, root_id) in linked {
        if bound.contains(root_id.as_str()) {
            continue;
        }
        sqlx::query(
            "UPDATE music_root_device_links SET linked = 0, updated_at_ms = ? WHERE id = ?",
        )
        .bind(now_ms)
        .bind(id)
        .execute(&mut *transaction)
        .await
        .map_err(|error| MusicLibraryError::database("unlink music root", error))?;
    }
    transaction
        .commit()
        .await
        .map_err(|error| MusicLibraryError::database("commit root link update", error))
}

/// Every device with a folder linked to a root, ordered by root and then device.
pub async fn linked_root_devices(pool: &SqlitePool) -> MusicLibraryResult<Vec<RootDeviceLink>> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT root_id, device_id FROM music_root_device_links
         WHERE linked = 1
         ORDER BY root_id, device_id",
    )
    .fetch_all(pool)
    .await
    .map_err(|error| MusicLibraryError::database("load music root links", error))?;
    Ok(rows
        .into_iter()
        .map(|(root_id, device_id)| RootDeviceLink { root_id, device_id })
        .collect())
}
