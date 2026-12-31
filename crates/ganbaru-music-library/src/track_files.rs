//! Synced copies of local files. A playlist carries the choice to sync its files, and each item
//! names the one copy of its file by digest, so a track in several playlists is stored once.
//!
//! The device that holds a file publishes its copy, and every other device keeps the received copy
//! in the vault. Whether this device holds the copy is device-local.

use super::writes::{commit, map_database_error};
use super::*;
use ganbaru_sync::assets::{AssetRef, file_name};
use ganbaru_sync::domains::music::{MAX_TRACK_BYTES, track_content_type};
use ganbaru_sync::manifest::vault::music::TRACK_CLASS;
use sqlx::{Sqlite, SqlitePool, Transaction};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The content type of a library file, or `None` for a file that does not sync, such as a video.
pub fn content_type_of(relative_path: &str) -> Option<&'static str> {
    let name = relative_path.rsplit(['/', '\\']).next()?;
    track_content_type(name.rsplit_once('.')?.1)
}

/// Checks a received track before it enters the vault. The digest already matched, and the
/// decoder judges the content, so this only refuses what is no regular audio file name.
pub fn check_synced_track(asset: &AssetRef, path: &Path) -> Result<(), String> {
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|error| format!("inspect the received track: {error}"))?;
    if !metadata.is_file() {
        return Err("the received track is not a regular file".to_string());
    }
    if content_type_of(&asset.file_name()).is_none() {
        return Err("the received track is no supported audio file".to_string());
    }
    Ok(())
}

/// Path of a synced copy below `vault_root`, or `None` for a damaged reference.
pub fn copy_path(vault_root: &Path, sha256: &str, content_type: &str) -> Option<PathBuf> {
    let name = file_name(sha256, content_type).ok()?;
    Some(TRACK_CLASS.directory(vault_root).join(name))
}

/// A synced copy that an item names.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TrackCopy {
    /// Lowercase hex SHA-256 of the file.
    pub sha256: String,
    /// Media type of the file.
    pub content_type: String,
    /// Bytes in the file.
    pub byte_size: u32,
}

/// One place of a local file inside a library root.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TrackLocation {
    /// The library root.
    pub root_id: String,
    /// Path of the file inside the root.
    pub relative_path: String,
    /// Whether this device saw the file there.
    pub available: bool,
}

/// A local file that a playlist syncs or that still names a synced copy.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SyncedTrack {
    /// The library item.
    pub item_id: String,
    /// Whether a playlist that syncs its files holds the item.
    pub wanted: bool,
    /// The copy that the item names.
    pub copy: Option<TrackCopy>,
    /// Whether this device recorded that it holds the copy.
    pub received: bool,
    /// Every known place of the file, whether or not this device has it.
    pub locations: Vec<TrackLocation>,
}

#[derive(sqlx::FromRow)]
struct SyncedTrackRow {
    id: String,
    wanted: bool,
    file_sha256: Option<String>,
    file_content_type: Option<String>,
    file_byte_size: Option<i64>,
    file_received: bool,
    root_id: Option<String>,
    relative_path: Option<String>,
    location_available: bool,
}

/// Every local file that a playlist syncs, and every one that still names or holds a copy.
pub async fn synced_tracks(pool: &SqlitePool) -> MusicLibraryResult<Vec<SyncedTrack>> {
    let rows = sqlx::query_as::<_, SyncedTrackRow>(
        "WITH wanted AS (
            SELECT DISTINCT membership.item_id AS id
            FROM music_playlists AS playlist
            JOIN music_playlist_memberships AS membership ON membership.playlist_id = playlist.id
            WHERE playlist.sync_files = 1
         )
         SELECT item.id, item.id IN (SELECT id FROM wanted) AS wanted,
                item.file_sha256, item.file_content_type, item.file_byte_size, item.file_received,
                location.root_id, location.relative_path,
                location.availability IS 'available' AS location_available
         FROM music_library_items AS item
         LEFT JOIN music_local_locations AS location ON location.item_id = item.id
         WHERE item.source_kind = 'local-file'
           AND (item.id IN (SELECT id FROM wanted)
                OR item.file_sha256 IS NOT NULL OR item.file_received = 1)
         ORDER BY item.id, location.root_id, location.relative_path",
    )
    .fetch_all(pool)
    .await
    .map_err(|error| MusicLibraryError::database("load synced music files", error))?;
    let mut tracks: Vec<SyncedTrack> = Vec::new();
    for row in rows {
        let location = row
            .root_id
            .zip(row.relative_path)
            .map(|(root_id, relative_path)| TrackLocation {
                root_id,
                relative_path,
                available: row.location_available,
            });
        if let Some(track) = tracks.last_mut().filter(|track| track.item_id == row.id) {
            track.locations.extend(location);
            continue;
        }
        let byte_size = row.file_byte_size.and_then(|size| u32::try_from(size).ok());
        let copy = match (row.file_sha256, row.file_content_type, byte_size) {
            (Some(sha256), Some(content_type), Some(byte_size)) => Some(TrackCopy {
                sha256,
                content_type,
                byte_size,
            }),
            _ => None,
        };
        tracks.push(SyncedTrack {
            item_id: row.id,
            wanted: row.wanted,
            copy,
            received: row.file_received,
            locations: location.into_iter().collect(),
        });
    }
    Ok(tracks)
}

/// Names `copy` as the synced copy of an item, or none, when the item still names the copy with
/// the digest `expected`. Returns whether the item changed. The version of the item stays, since
/// this write never competes with an edit of the user.
pub async fn set_copy(
    pool: &SqlitePool,
    item_id: &str,
    expected: Option<&str>,
    copy: Option<&TrackCopy>,
) -> MusicLibraryResult<bool> {
    let changed = sqlx::query(
        "UPDATE music_library_items
         SET file_sha256 = ?, file_content_type = ?, file_byte_size = ?
         WHERE id = ? AND source_kind = 'local-file' AND file_sha256 IS ?",
    )
    .bind(copy.map(|copy| copy.sha256.as_str()))
    .bind(copy.map(|copy| copy.content_type.as_str()))
    .bind(copy.map(|copy| i64::from(copy.byte_size)))
    .bind(item_id)
    .bind(expected)
    .execute(pool)
    .await
    .map_err(|error| map_database_error("name the synced music file", error))?
    .rows_affected()
        > 0;
    Ok(changed)
}

/// Records whether this device holds the synced copy of each item, and makes the availability of
/// the changed items follow.
pub async fn record_received(
    pool: &SqlitePool,
    changes: &BTreeMap<String, bool>,
) -> MusicLibraryResult<()> {
    if changes.is_empty() {
        return Ok(());
    }
    let mut transaction = begin(pool, "begin recording received music files").await?;
    for (item_id, received) in changes {
        sqlx::query(
            "UPDATE music_library_items SET file_received = ?1, availability = CASE
                WHEN ?1 = 1 OR EXISTS (
                    SELECT 1 FROM music_local_locations AS location
                    WHERE location.item_id = ?2 AND location.availability = 'available'
                ) THEN 'available'
                WHEN EXISTS (
                    SELECT 1 FROM music_local_locations AS location
                    WHERE location.item_id = ?2 AND location.availability = 'ambiguous'
                ) THEN 'ambiguous'
                WHEN EXISTS (
                    SELECT 1 FROM music_local_locations AS location
                    WHERE location.item_id = ?2 AND location.availability = 'missing'
                ) THEN 'missing'
                ELSE 'unknown'
             END
             WHERE id = ?2 AND source_kind = 'local-file'",
        )
        .bind(i64::from(*received))
        .bind(item_id)
        .execute(&mut *transaction)
        .await
        .map_err(|error| MusicLibraryError::database("record received music file", error))?;
    }
    commit(transaction, "commit received music files").await
}

async fn begin(
    pool: &SqlitePool,
    context: &str,
) -> MusicLibraryResult<Transaction<'static, Sqlite>> {
    pool.begin()
        .await
        .map_err(|error| MusicLibraryError::database(context, error))
}

#[derive(sqlx::FromRow)]
struct FileSizeRow {
    file_byte_size: Option<i64>,
    relative_path: Option<String>,
    location_size: Option<i64>,
    shared: bool,
}

/// What syncing the files of a playlist transfers now.
pub async fn playlist_file_sync_size(
    pool: &SqlitePool,
    playlist_id: &str,
) -> MusicLibraryResult<MusicPlaylistFileSyncSize> {
    validate_id(playlist_id, "playlistId")?;
    let rows = sqlx::query_as::<_, FileSizeRow>(
        "SELECT item.file_byte_size,
                (SELECT location.relative_path FROM music_local_locations AS location
                 WHERE location.item_id = item.id
                 ORDER BY location.availability = 'available' DESC, location.id LIMIT 1)
                    AS relative_path,
                (SELECT location.file_size_bytes FROM music_local_locations AS location
                 WHERE location.item_id = item.id
                 ORDER BY location.availability = 'available' DESC, location.id LIMIT 1)
                    AS location_size,
                EXISTS (
                    SELECT 1 FROM music_playlist_memberships AS other
                    JOIN music_playlists AS playlist ON playlist.id = other.playlist_id
                    WHERE other.item_id = item.id AND playlist.sync_files = 1
                      AND playlist.id <> ?1
                ) AS shared
         FROM music_playlist_memberships AS membership
         JOIN music_library_items AS item ON item.id = membership.item_id
         WHERE membership.playlist_id = ?1 AND item.source_kind = 'local-file'",
    )
    .bind(playlist_id)
    .fetch_all(pool)
    .await
    .map_err(|error| MusicLibraryError::database("measure playlist files", error))?;
    let mut size = MusicPlaylistFileSyncSize::default();
    for row in rows {
        let syncs = row.file_byte_size.is_some()
            || row
                .relative_path
                .as_deref()
                .is_some_and(|path| content_type_of(path).is_some());
        let bytes = row.file_byte_size.or(row.location_size);
        if !syncs || bytes.is_some_and(|bytes| bytes > i64::from(MAX_TRACK_BYTES)) {
            size.excluded_count += 1;
            continue;
        }
        size.track_count += 1;
        match bytes {
            Some(bytes) => {
                size.total_bytes += bytes;
                if row.shared {
                    size.shared_bytes += bytes;
                }
            }
            None => size.unknown_size_count += 1,
        }
    }
    Ok(size)
}

/// Chooses whether the local files of a playlist sync to the other devices of the user.
pub async fn set_playlist_file_sync(
    pool: &SqlitePool,
    request: MusicPlaylistFileSyncWrite,
) -> MusicLibraryResult<MusicWriteReceipt> {
    validate_id(&request.playlist_id, "playlistId")?;
    if request.updated_at_ms <= 0 {
        return Err(MusicLibraryError::validation(
            "updatedAtMs",
            "must be positive",
        ));
    }
    let mut transaction = begin(pool, "begin playlist file sync").await?;
    let version: Option<i64> =
        sqlx::query_scalar("SELECT version FROM music_playlists WHERE id = ?")
            .bind(&request.playlist_id)
            .fetch_optional(&mut *transaction)
            .await
            .map_err(|error| MusicLibraryError::database("load music playlist version", error))?;
    match version {
        None => {
            return Err(MusicLibraryError::not_found(
                "music playlist",
                &request.playlist_id,
            ));
        }
        Some(version) if version != request.expected_version => {
            return Err(MusicLibraryError::stale(
                "music playlist",
                &request.playlist_id,
            ));
        }
        Some(_) => {}
    }
    let changed = sqlx::query(
        "UPDATE music_playlists SET sync_files = ?1, updated_at_ms = ?2, version = version + 1
         WHERE id = ?3 AND sync_files <> ?1",
    )
    .bind(i64::from(request.sync_files))
    .bind(request.updated_at_ms)
    .bind(&request.playlist_id)
    .execute(&mut *transaction)
    .await
    .map_err(|error| map_database_error("set playlist file sync", error))?
    .rows_affected()
        > 0;
    commit(transaction, "commit playlist file sync").await?;
    Ok(MusicWriteReceipt {
        id: request.playlist_id,
        version: request.expected_version + i64::from(changed),
    })
}

#[cfg(test)]
mod tests;
