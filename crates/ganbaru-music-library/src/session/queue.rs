//! Bounded canonical queue snapshots and device-local source resolution.

use super::{models::*, policy::SessionPolicy};
use crate::{
    MusicItemAvailability, MusicLibraryError, MusicLibraryResult, MusicLibrarySourceKind,
    MusicRepeatMode, MusicWeight, from_thousandths, track_files::copy_path,
};
use ganbaru_sync::domains::music::spotify_track_id;
use sqlx::{QueryBuilder, Sqlite, SqliteConnection};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

const ITEM_BATCH_SIZE: usize = 400;
const MAX_SKIP_RANGES: usize = 100_000;
const MAX_SOURCE_TEXT: usize = 16_384;

/// Where the local files of this device are.
#[derive(Clone, Debug, Default)]
pub struct DeviceFiles {
    /// The folder bound to each library root.
    pub roots: BTreeMap<String, String>,
    /// The active vault, which holds the synced copies of tracks.
    pub vault_root: Option<PathBuf>,
}

impl DeviceFiles {
    /// The synced copy that `row` names, when this device holds it.
    fn copy_of(&self, row: &QueueRow) -> Option<String> {
        if !row.file_received {
            return None;
        }
        let path = copy_path(
            self.vault_root.as_deref()?,
            row.file_sha256.as_deref()?,
            row.file_content_type.as_deref()?,
        )?;
        Some(path.to_string_lossy().into_owned())
    }
}

#[derive(sqlx::FromRow)]
struct QueueRow {
    item_id: String,
    identity_key: String,
    source_kind: String,
    media_kind: String,
    youtube_video_id: Option<String>,
    spotify_image_id: Option<String>,
    youtube_resolution_state: Option<String>,
    title: String,
    artist: Option<String>,
    album: Option<String>,
    availability: String,
    root_id: Option<String>,
    relative_path: Option<String>,
    artwork_override: Option<String>,
    original_artwork_identity: Option<String>,
    membership_id: Option<String>,
    weight: Option<String>,
    enabled: Option<i64>,
    start_ms: Option<i64>,
    end_ms: Option<i64>,
    volume_milli: Option<i64>,
    rate_milli: Option<i64>,
    snoozed_until: Option<i64>,
    snoozed_indefinitely: i64,
    file_sha256: Option<String>,
    file_content_type: Option<String>,
    file_received: bool,
}

fn validation(message: impl Into<String>) -> MusicLibraryError {
    MusicLibraryError::validation("queue", message)
}

fn bounded_text(value: &str, field: &str) -> MusicLibraryResult<()> {
    if value.is_empty() || value.len() > MAX_SOURCE_TEXT || value.contains('\0') {
        return Err(MusicLibraryError::validation(
            field,
            "must be nonempty bounded text without null characters",
        ));
    }
    Ok(())
}

pub fn validate_action_id(value: &str) -> MusicLibraryResult<()> {
    if value.is_empty()
        || value.len() > 128
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_:".contains(&byte))
    {
        return Err(MusicLibraryError::validation(
            "actionId",
            "must be a bounded action identifier",
        ));
    }
    Ok(())
}

fn local_backend(path: &str, media_kind: Option<&str>) -> SessionBackend {
    #[cfg(target_os = "android")]
    {
        let _ = (path, media_kind);
        SessionBackend::NativeAudio
    }
    #[cfg(not(target_os = "android"))]
    {
        let extension = path
            .rsplit('.')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        if media_kind == Some("video")
            || matches!(
                extension.as_str(),
                "avi"
                    | "flv"
                    | "m4v"
                    | "mkv"
                    | "mov"
                    | "mp4"
                    | "mpeg"
                    | "mpg"
                    | "ogv"
                    | "webm"
                    | "wmv"
            )
        {
            SessionBackend::Browser
        } else {
            SessionBackend::NativeAudio
        }
    }
}

/// Joins a library path to the folder of its root on this device.
///
/// A colon is an ordinary file name character everywhere except on Windows, where it can name a
/// drive or an alternate data stream.
pub fn resolve_path(root: Option<&String>, relative: Option<&str>) -> Option<String> {
    let root = root?;
    let relative = relative?;
    if relative.is_empty()
        || relative.starts_with(['/', '\\'])
        || relative.contains('\0')
        || (cfg!(windows) && relative.contains(':'))
        || relative
            .split(['/', '\\'])
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return None;
    }
    #[cfg(target_os = "android")]
    {
        fn encode(value: &str) -> String {
            use std::fmt::Write;
            let mut encoded = String::new();
            for byte in value.bytes() {
                if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
                    encoded.push(char::from(byte));
                } else {
                    let _ = write!(&mut encoded, "%{byte:02X}");
                }
            }
            encoded
        }
        if !root.starts_with("content://") {
            return None;
        }
        Some(format!("ganbaru-saf:{}#{}", encode(root), encode(relative)))
    }
    #[cfg(not(target_os = "android"))]
    {
        Some(
            std::path::Path::new(root)
                .join(relative.replace('\\', "/"))
                .to_string_lossy()
                .into_owned(),
        )
    }
}

/// Availability used by the queue policy: the device observation for local files, and the replicated
/// resolution state for online media, so media resolved on one device plays on every online device.
fn row_availability(
    local: bool,
    observed: &str,
    youtube_resolution_state: Option<&str>,
) -> MusicLibraryResult<MusicItemAvailability> {
    if local {
        return MusicItemAvailability::try_from(observed).map_err(validation);
    }
    Ok(if youtube_resolution_state == Some("unavailable") {
        MusicItemAvailability::Unavailable
    } else {
        MusicItemAvailability::Available
    })
}

fn source_kind(stored: &str) -> MusicLibraryResult<SourceKind> {
    match MusicLibrarySourceKind::try_from(stored).map_err(validation)? {
        MusicLibrarySourceKind::LocalFile => Ok(SourceKind::LocalFile),
        MusicLibrarySourceKind::YouTubeVideo => Ok(SourceKind::YoutubeVideo),
        MusicLibrarySourceKind::SpotifyTrack => Ok(SourceKind::SpotifyTrack),
    }
}

/// Where the cover of an item is stored, or `None` when only the media file itself can hold it.
///
/// The managed cover the user chose wins over the image the library scan found near the track. A
/// scanned identity names that image by its path inside the library root of the track.
fn artwork_location(
    root: Option<&String>,
    artwork_override: Option<String>,
    original_identity: Option<&str>,
) -> Option<String> {
    artwork_override
        .filter(|reference| !reference.is_empty())
        .or_else(|| resolve_path(root, original_identity?.strip_prefix("sidecar:")))
}

fn row_entry(row: QueueRow, files: &DeviceFiles) -> MusicLibraryResult<SessionQueueEntry> {
    let root = row.root_id.as_ref().and_then(|root| files.roots.get(root));
    let path = resolve_path(root, row.relative_path.as_deref()).or_else(|| files.copy_of(&row));
    let artwork_path = artwork_location(
        root,
        row.artwork_override,
        row.original_artwork_identity.as_deref(),
    );
    let kind = source_kind(&row.source_kind)?;
    let local = kind == SourceKind::LocalFile;
    let track_id = spotify_track_id(&row.identity_key).map(str::to_string);
    let (input, backend) = match kind {
        SourceKind::LocalFile => (
            path.clone().unwrap_or_default(),
            local_backend(path.as_deref().unwrap_or_default(), Some(&row.media_kind)),
        ),
        SourceKind::YoutubeVideo => (
            format!(
                "https://www.youtube.com/watch?v={}",
                row.youtube_video_id.as_deref().unwrap_or_default()
            ),
            SessionBackend::YoutubeTab,
        ),
        SourceKind::SpotifyTrack => (
            format!(
                "https://open.spotify.com/track/{}",
                track_id.as_deref().unwrap_or_default()
            ),
            SessionBackend::SpotifyTab,
        ),
    };
    let availability = row_availability(
        local,
        &row.availability,
        row.youtube_resolution_state.as_deref(),
    )?;
    let weight =
        MusicWeight::try_from(row.weight.as_deref().unwrap_or("normal")).map_err(validation)?;
    let bound = !local || path.is_some();
    Ok(SessionQueueEntry {
        item_id: Some(row.item_id),
        membership_id: row.membership_id,
        source: SessionSource {
            kind,
            identity: row.identity_key,
            original_input: input,
            title: row.title,
            artist: row.artist,
            album: row.album,
            path,
            artwork_path,
            video_id: row.youtube_video_id,
            track_id,
            image_id: row.spotify_image_id,
            start_ms: row.start_ms.and_then(|value| u64::try_from(value).ok()),
            end_ms: row.end_ms.and_then(|value| u64::try_from(value).ok()),
        },
        backend,
        availability,
        enabled: row.enabled.unwrap_or(1) != 0,
        weight,
        snoozed_until: row.snoozed_until,
        snoozed_indefinitely: row.snoozed_indefinitely != 0,
        bound,
        phase_allowed: true,
        skip_ranges: Vec::new(),
        volume: row.volume_milli.map(from_thousandths),
        rate: row.rate_milli.map(from_thousandths),
    })
}

fn row_query(playlist_id: Option<&str>, now_ms: i64) -> QueryBuilder<Sqlite> {
    let mut query = QueryBuilder::new(
        "SELECT item.id AS item_id, item.identity_key, item.source_kind, item.media_kind,
         item.youtube_video_id, item.spotify_image_id, item.youtube_resolution_state,
         COALESCE(NULLIF(item.title_override, ''), item.original_title) AS title,
         COALESCE(NULLIF(item.artist_override, ''), NULLIF(item.original_artist, '')) AS artist,
         COALESCE(NULLIF(item.album_override, ''), NULLIF(item.original_album, '')) AS album,
         item.availability, item.artwork_override, item.original_artwork_identity,
         item.file_sha256, item.file_content_type, item.file_received,
         (SELECT root_id FROM music_local_locations WHERE item_id = item.id AND availability = 'available'
          ORDER BY updated_at_ms DESC, id LIMIT 1) AS root_id,
         (SELECT relative_path FROM music_local_locations WHERE item_id = item.id AND availability = 'available'
          ORDER BY updated_at_ms DESC, id LIMIT 1) AS relative_path,
         membership.id AS membership_id, membership.weight, membership.enabled,
         membership.start_ms, membership.end_ms, membership.volume_milli, membership.rate_milli,
         (SELECT MAX(ends_at_ms) FROM music_snoozes WHERE item_id = item.id AND starts_at_ms <= ");
    query
        .push_bind(now_ms)
        .push(" AND ends_at_ms > ")
        .push_bind(now_ms);
    query
        .push(" AND (scope = 'all-playlists' OR playlist_id = ")
        .push_bind(playlist_id)
        .push(
            ")) AS snoozed_until,
         EXISTS(SELECT 1 FROM music_snoozes WHERE item_id = item.id AND starts_at_ms <= ",
        );
    query
        .push_bind(now_ms)
        .push(" AND ends_at_ms IS NULL AND (scope = 'all-playlists' OR playlist_id = ")
        .push_bind(playlist_id);
    query.push(")) AS snoozed_indefinitely FROM music_library_items AS item
         LEFT JOIN music_playlist_memberships AS membership ON membership.item_id = item.id AND membership.playlist_id = ").push_bind(playlist_id);
    query
}

/// Reads each queue from one caller-owned SQLite snapshot, with bounded children.
pub async fn load_queue(
    connection: &mut SqliteConnection,
    files: &DeviceFiles,
    definition: &SessionQueueIntent,
    state: &mut SessionPolicy,
    now_ms: i64,
) -> MusicLibraryResult<Option<String>> {
    state.playlist_id = None;
    let (mut entries, selected) = match definition {
        SessionQueueIntent::SavedPlaylist {
            playlist_id,
            explicit_item_id,
            ..
        } => {
            bounded_text(playlist_id, "playlistId")?;
            let (name, shuffle, mix, repeat): (String, i64, i64, String) = sqlx::query_as(
                "SELECT name, shuffle_enabled, mix_enabled, repeat_mode FROM music_playlists WHERE id = ?")
                .bind(playlist_id).fetch_optional(&mut *connection).await
                .map_err(|error| MusicLibraryError::database("read session playlist", error))?
                .ok_or_else(|| MusicLibraryError::not_found("playlist", playlist_id))?;
            state.queue_name = name;
            state.playlist_id = Some(playlist_id.clone());
            state.order = if mix != 0 {
                PlaybackOrder::Mix
            } else if shuffle != 0 {
                PlaybackOrder::Shuffle
            } else {
                PlaybackOrder::InOrder
            };
            state.repeat_mode = MusicRepeatMode::try_from(repeat.as_str()).map_err(validation)?;
            let mut query = row_query(Some(playlist_id), now_ms);
            query
                .push(" WHERE membership.playlist_id = ")
                .push_bind(playlist_id)
                .push(" ORDER BY membership.order_key, membership.id LIMIT ")
                .push_bind((MAX_QUEUE_ENTRIES + 1) as i64);
            let rows = query
                .build_query_as::<QueueRow>()
                .fetch_all(&mut *connection)
                .await
                .map_err(|error| MusicLibraryError::database("read session memberships", error))?;
            if rows.len() > MAX_QUEUE_ENTRIES {
                return Err(validation("playlist exceeds the native queue limit"));
            }
            let entries = rows
                .into_iter()
                .map(|row| row_entry(row, files))
                .collect::<MusicLibraryResult<Vec<_>>>()?;
            (entries, explicit_item_id.clone())
        }
        SessionQueueIntent::LibraryItems {
            item_ids,
            selected_item_id,
            name,
        } => {
            bounded_text(name, "queue.name")?;
            state.queue_name = name.clone();
            (
                load_items(connection, files, item_ids, now_ms).await?,
                selected_item_id.clone(),
            )
        }
        SessionQueueIntent::ReviewItem { item_id } => {
            state.owner = SessionOwner::Review;
            (
                load_items(connection, files, std::slice::from_ref(item_id), now_ms).await?,
                Some(item_id.clone()),
            )
        }
    };
    if entries.is_empty() {
        return Err(validation("empty queues do not replace active playback"));
    }
    if state.owner != SessionOwner::Review {
        let item_ids = entries
            .iter()
            .filter_map(|entry| entry.item_id.as_deref())
            .collect::<Vec<_>>();
        let ranges = load_skip_ranges(connection, &item_ids).await?;
        state.heard = std::sync::Arc::new(load_last_heard(connection, &item_ids).await?);
        for entry in &mut entries {
            entry.skip_ranges = entry
                .item_id
                .as_ref()
                .and_then(|id| ranges.get(id))
                .cloned()
                .unwrap_or_default();
        }
    }
    state.queue = std::sync::Arc::new(entries);
    state.definition = Some(definition.clone());
    state.queue_revision += 1;
    Ok(selected)
}

/// Reads when each item last started on any device. Items that never did are left out.
async fn load_last_heard(
    connection: &mut SqliteConnection,
    item_ids: &[&str],
) -> MusicLibraryResult<HashMap<String, i64>> {
    let mut heard = HashMap::new();
    for batch in item_ids.chunks(ITEM_BATCH_SIZE) {
        let mut query = QueryBuilder::<Sqlite>::new(
            "SELECT item_id, MAX(last_played_at_ms) FROM music_listening_statistics
             WHERE last_played_at_ms IS NOT NULL AND item_id IN (",
        );
        let mut separated = query.separated(", ");
        for id in batch {
            separated.push_bind(*id);
        }
        separated.push_unseparated(") GROUP BY item_id");
        let rows = query
            .build_query_as::<(String, i64)>()
            .fetch_all(&mut *connection)
            .await
            .map_err(|error| MusicLibraryError::database("read when tracks last started", error))?;
        heard.extend(rows);
    }
    Ok(heard)
}

/// Reads the skipped parts of tracks, in order. Tracks without any are left out.
pub async fn load_skip_ranges(
    connection: &mut SqliteConnection,
    item_ids: &[&str],
) -> MusicLibraryResult<HashMap<String, Vec<SessionSkipRange>>> {
    let mut by_item: HashMap<String, Vec<SessionSkipRange>> = HashMap::new();
    let mut remaining = MAX_SKIP_RANGES;
    for batch in item_ids.chunks(ITEM_BATCH_SIZE) {
        let mut query = QueryBuilder::<Sqlite>::new(
            "SELECT item_id, start_ms, end_ms FROM music_item_skip_ranges WHERE item_id IN (",
        );
        let mut separated = query.separated(", ");
        for id in batch {
            separated.push_bind(*id);
        }
        separated.push_unseparated(") ORDER BY item_id, ordinal LIMIT ");
        query.push_bind((remaining + 1) as i64);
        let ranges = query
            .build_query_as::<(String, i64, i64)>()
            .fetch_all(&mut *connection)
            .await
            .map_err(|error| MusicLibraryError::database("read session skip ranges", error))?;
        remaining = remaining
            .checked_sub(ranges.len())
            .ok_or_else(|| validation("skip ranges exceed the native queue limit"))?;
        for (item_id, start, end) in ranges {
            if let (Ok(start_ms), Ok(end_ms)) = (u64::try_from(start), u64::try_from(end)) {
                by_item
                    .entry(item_id)
                    .or_default()
                    .push(SessionSkipRange { start_ms, end_ms });
            }
        }
    }
    Ok(by_item)
}

async fn load_items(
    connection: &mut SqliteConnection,
    files: &DeviceFiles,
    ids: &[String],
    now_ms: i64,
) -> MusicLibraryResult<Vec<SessionQueueEntry>> {
    if ids.is_empty() || ids.len() > MAX_QUEUE_ENTRIES {
        return Err(validation("library queue size is outside its limit"));
    }
    let mut unique = HashSet::new();
    for id in ids {
        bounded_text(id, "itemId")?;
        if !unique.insert(id) {
            return Err(validation("queue item IDs must be unique"));
        }
    }
    let mut by_id = HashMap::new();
    for batch in ids.chunks(ITEM_BATCH_SIZE) {
        let mut query = row_query(None, now_ms);
        query.push(" WHERE item.id IN (");
        let mut separated = query.separated(", ");
        for id in batch {
            separated.push_bind(id);
        }
        separated.push_unseparated(")");
        let rows = query
            .build_query_as::<QueueRow>()
            .fetch_all(&mut *connection)
            .await
            .map_err(|error| MusicLibraryError::database("read session items", error))?;
        for row in rows {
            by_id.insert(row.item_id.clone(), row_entry(row, files)?);
        }
    }
    ids.iter()
        .map(|id| {
            by_id
                .remove(id)
                .ok_or_else(|| MusicLibraryError::not_found("music item", id))
        })
        .collect()
}

#[cfg(test)]
mod availability_tests {
    use super::*;

    #[test]
    fn online_availability_follows_the_replicated_resolution_state() {
        for (state, expected) in [
            (None, MusicItemAvailability::Available),
            (Some("resolving"), MusicItemAvailability::Available),
            (Some("embedding-blocked"), MusicItemAvailability::Available),
            (Some("ready"), MusicItemAvailability::Available),
            (Some("unavailable"), MusicItemAvailability::Unavailable),
        ] {
            assert_eq!(
                row_availability(false, "unknown", state).unwrap(),
                expected,
                "{state:?}"
            );
        }
    }

    #[test]
    fn local_availability_stays_the_device_observation() {
        assert_eq!(
            row_availability(true, "missing", None).unwrap(),
            MusicItemAvailability::Missing
        );
    }
}
