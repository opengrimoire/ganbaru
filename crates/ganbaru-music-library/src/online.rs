//! Library writes shared by the services whose media plays in a tab of the user's browser.
//!
//! Each service names its media and playlists by its own ids. The modules of the services check
//! those ids and their requests, and this module stores the rows.

use crate::identity::{
    self, RetirableTable, collection_id, creatable_key, spotify_item_id,
    spotify_playlist_identity_key, spotify_track_identity_key, youtube_item_id,
    youtube_playlist_identity_key, youtube_video_identity_key,
};
use sqlx::{AssertSqlSafe, Sqlite, SqlitePool, Transaction};
use std::{borrow::Cow, collections::HashSet};

use super::*;

/// A service whose media plays in a tab of the user's browser.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum OnlineService {
    YouTube,
    Spotify,
}

impl OnlineService {
    fn source_kind(self) -> MusicLibrarySourceKind {
        match self {
            Self::YouTube => MusicLibrarySourceKind::YouTubeVideo,
            Self::Spotify => MusicLibrarySourceKind::SpotifyTrack,
        }
    }

    fn collection_kind(self) -> MusicCollectionKind {
        match self {
            Self::YouTube => MusicCollectionKind::YouTubePlaylist,
            Self::Spotify => MusicCollectionKind::SpotifyPlaylist,
        }
    }

    fn media_kind(self) -> MusicMediaKind {
        match self {
            Self::YouTube => MusicMediaKind::Video,
            Self::Spotify => MusicMediaKind::Audio,
        }
    }

    fn item_identity_key(self, media_id: &str) -> String {
        match self {
            Self::YouTube => youtube_video_identity_key(media_id),
            Self::Spotify => spotify_track_identity_key(media_id),
        }
    }

    fn base_item_id(self, media_id: &str) -> String {
        match self {
            Self::YouTube => youtube_item_id(media_id),
            Self::Spotify => spotify_item_id(media_id),
        }
    }

    fn playlist_identity_key(self, playlist_id: &str) -> String {
        match self {
            Self::YouTube => youtube_playlist_identity_key(playlist_id),
            Self::Spotify => spotify_playlist_identity_key(playlist_id),
        }
    }

    /// The condition that finds the one item of a media id, and the value it takes. A video is
    /// found by its own column, since an imported one can carry another identity key.
    fn item_match(self, media_id: &str) -> (&'static str, String) {
        match self {
            Self::YouTube => ("youtube_video_id = ?", media_id.to_string()),
            Self::Spotify => ("identity_key = ?", spotify_track_identity_key(media_id)),
        }
    }
}

/// What is known about one song or video.
#[derive(Clone, Debug)]
pub(crate) struct OnlineMedia<'request> {
    pub media_id: &'request str,
    pub title: &'request str,
    pub artist: &'request str,
    pub duration_ms: Option<i64>,
    pub cover_id: Option<Cow<'request, str>>,
    pub resolution_state: MusicYouTubeResolutionState,
}

/// The songs or videos that a playlist lists, in its order.
#[derive(Clone, Debug)]
pub(crate) struct OnlineSnapshot<'request> {
    pub playlist_id: &'request str,
    pub name: &'request str,
    /// The cover of the playlist itself, when the read found one.
    pub cover_id: Option<Cow<'request, str>>,
    pub media: Vec<OnlineMedia<'request>>,
    /// The playlist holds more than `media` lists.
    pub partial: bool,
    pub resolved_at_ms: i64,
}

/// What a saved snapshot changed.
#[derive(Clone, Debug)]
pub(crate) struct OnlineSnapshotOutcome {
    pub collection_id: String,
    pub canonical_item_count: i64,
    pub newly_discovered_count: i64,
    pub repeated_count: i64,
    pub generation: i64,
}

/// What asks for a row to be written.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum WriteOrigin {
    /// A save for one item: playback starting or reporting its metadata or failure, or the user
    /// adding it. It records the resolution it carries, except that `resolving` never replaces
    /// `ready`.
    Item,
    /// A playlist refresh naming the item. It never replaces a resolution already recorded;
    /// only playing the item resolves it again.
    PlaylistSnapshot,
}

/// Counts the known items among `media_ids`, whose ids the caller checked.
pub(crate) async fn duplicate_count(
    pool: &SqlitePool,
    service: OnlineService,
    media_ids: &HashSet<String>,
) -> MusicLibraryResult<i64> {
    let (column, values) = match service {
        OnlineService::YouTube => ("youtube_video_id", media_ids.iter().cloned().collect()),
        OnlineService::Spotify => (
            "identity_key",
            media_ids
                .iter()
                .map(|id| service.item_identity_key(id))
                .collect::<Vec<_>>(),
        ),
    };
    let encoded = serde_json::to_string(&values)
        .map_err(|error| MusicLibraryError::runtime("encode online media ids", error))?;
    sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT COUNT(*) FROM music_library_items
         WHERE {column} IN (SELECT value FROM json_each(?))"
    )))
    .bind(encoded)
    .fetch_one(pool)
    .await
    .map_err(|error| MusicLibraryError::database("count known online media", error))
}

/// Saves one item, adding it when the library does not have it.
pub(crate) async fn upsert(
    pool: &SqlitePool,
    service: OnlineService,
    media: &OnlineMedia<'_>,
    at_ms: i64,
) -> MusicLibraryResult<MusicWriteReceipt> {
    let mut transaction = begin(pool).await?;
    let receipt = save(&mut transaction, service, media, at_ms).await?;
    commit(transaction).await?;
    Ok(receipt)
}

/// Saves what playback reports about an item that the library still has, and returns whether the
/// report changed it. A queue can outlive the items it lists, and playing one must not add it
/// again.
pub(crate) async fn update(
    pool: &SqlitePool,
    service: OnlineService,
    media: &OnlineMedia<'_>,
    at_ms: i64,
) -> MusicLibraryResult<bool> {
    let mut transaction = begin(pool).await?;
    let (condition, value) = service.item_match(media.media_id);
    let known_version: Option<i64> = sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT version FROM music_library_items WHERE {condition}"
    )))
    .bind(value)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(|error| MusicLibraryError::database("find reported online media", error))?;
    let Some(known_version) = known_version else {
        return Ok(false);
    };
    let receipt = save(&mut transaction, service, media, at_ms).await?;
    commit(transaction).await?;
    Ok(receipt.version != known_version)
}

async fn begin(pool: &SqlitePool) -> MusicLibraryResult<Transaction<'_, Sqlite>> {
    pool.begin()
        .await
        .map_err(|error| MusicLibraryError::database("begin online media save", error))
}

async fn commit(transaction: Transaction<'_, Sqlite>) -> MusicLibraryResult<()> {
    transaction
        .commit()
        .await
        .map_err(|error| MusicLibraryError::database("commit online media save", error))
}

async fn save(
    transaction: &mut Transaction<'_, Sqlite>,
    service: OnlineService,
    media: &OnlineMedia<'_>,
    at_ms: i64,
) -> MusicLibraryResult<MusicWriteReceipt> {
    let item_id = canonical_item(transaction, service, media.media_id)
        .await?
        .0;
    upsert_row(
        transaction,
        service,
        &item_id,
        media,
        at_ms,
        WriteOrigin::Item,
    )
    .await?;
    super::search::refresh_item(transaction, &item_id).await?;
    let version: i64 = sqlx::query_scalar("SELECT version FROM music_library_items WHERE id = ?")
        .bind(&item_id)
        .fetch_one(&mut **transaction)
        .await
        .map_err(|error| MusicLibraryError::database("load saved online media", error))?;
    Ok(MusicWriteReceipt {
        id: item_id,
        version,
    })
}

/// Saves a playlist of the service with everything it lists.
pub(crate) async fn apply_snapshot(
    pool: &SqlitePool,
    service: OnlineService,
    snapshot: &OnlineSnapshot<'_>,
) -> MusicLibraryResult<OnlineSnapshotOutcome> {
    let mut seen = HashSet::new();
    let listed = snapshot
        .media
        .iter()
        .filter(|media| seen.insert(media.media_id))
        .collect::<Vec<_>>();
    let at_ms = snapshot.resolved_at_ms;
    let mut transaction = begin(pool).await?;
    let collection_id = ensure_collection(
        &mut transaction,
        service,
        snapshot.playlist_id,
        snapshot.name,
        snapshot.cover_id.as_deref(),
        at_ms,
    )
    .await?;
    let generation: i64 = sqlx::query_scalar(
        "SELECT snapshot_generation + 1 FROM music_source_collections WHERE id = ?",
    )
    .bind(&collection_id)
    .fetch_one(&mut *transaction)
    .await
    .map_err(|error| MusicLibraryError::database("allocate playlist generation", error))?;
    let mut newly_discovered_count = 0_i64;
    for (position, media) in listed.iter().enumerate() {
        let (item_id, exists) = canonical_item(&mut transaction, service, media.media_id).await?;
        if !exists {
            newly_discovered_count += 1;
        }
        upsert_row(
            &mut transaction,
            service,
            &item_id,
            media,
            at_ms,
            WriteOrigin::PlaylistSnapshot,
        )
        .await?;
        sqlx::query(
            "INSERT INTO music_source_collection_items
                (collection_id, item_id, source_position, first_discovered_at_ms,
                 last_seen_generation, missing_from_latest_snapshot, sync_key)
             VALUES (?, ?, ?, ?, ?, 0, ?)
             ON CONFLICT(collection_id, item_id) DO UPDATE SET
                source_position = excluded.source_position,
                last_seen_generation = excluded.last_seen_generation,
                missing_from_latest_snapshot = 0",
        )
        .bind(&collection_id)
        .bind(&item_id)
        .bind(position as i64)
        .bind(at_ms)
        .bind(generation)
        .bind(ganbaru_music::sync_keys::collection_item_key(
            &collection_id,
            &item_id,
        )?)
        .execute(&mut *transaction)
        .await
        .map_err(|error| MusicLibraryError::database("save playlist order", error))?;
        super::search::refresh_item(&mut transaction, &item_id).await?;
    }
    if snapshot.partial {
        order_unlisted_items(&mut transaction, &collection_id, generation, listed.len()).await?;
    } else {
        mark_unlisted_items_missing(&mut transaction, &collection_id, generation).await?;
    }
    sqlx::query(
        "UPDATE music_source_collections
         SET refresh_state = 'idle', last_successful_refresh_at_ms = ?,
             previous_successful_refresh_at_ms = last_successful_refresh_at_ms,
             last_refresh_error_code = NULL, snapshot_generation = ?
         WHERE id = ?",
    )
    .bind(at_ms)
    .bind(generation)
    .bind(&collection_id)
    .execute(&mut *transaction)
    .await
    .map_err(|error| MusicLibraryError::database("complete playlist refresh", error))?;
    resolve_collection_failures(&mut transaction, service, &collection_id, at_ms).await?;
    commit(transaction).await?;
    Ok(OnlineSnapshotOutcome {
        collection_id,
        canonical_item_count: listed.len() as i64,
        newly_discovered_count,
        repeated_count: (snapshot.media.len() - listed.len()) as i64,
        generation,
    })
}

async fn mark_unlisted_items_missing(
    transaction: &mut Transaction<'_, Sqlite>,
    collection_id: &str,
    generation: i64,
) -> MusicLibraryResult<()> {
    sqlx::query(
        "UPDATE music_source_collection_items
         SET missing_from_latest_snapshot = 1
         WHERE collection_id = ? AND last_seen_generation < ?",
    )
    .bind(collection_id)
    .bind(generation)
    .execute(&mut **transaction)
    .await
    .map_err(|error| MusicLibraryError::database("reconcile playlist snapshot", error))?;
    Ok(())
}

/// Places the present items that a partial snapshot does not list after the listed ones, in their
/// existing order. Positions sync, so rows that keep theirs are not written.
async fn order_unlisted_items(
    transaction: &mut Transaction<'_, Sqlite>,
    collection_id: &str,
    generation: i64,
    listed_count: usize,
) -> MusicLibraryResult<()> {
    sqlx::query(
        "UPDATE music_source_collection_items AS target
         SET source_position = ordered.position
         FROM (
            SELECT item_id,
                   ? + ROW_NUMBER() OVER (ORDER BY source_position, item_id) - 1 AS position
            FROM music_source_collection_items
            WHERE collection_id = ? AND last_seen_generation < ?
              AND missing_from_latest_snapshot = 0
         ) AS ordered
         WHERE target.collection_id = ? AND target.item_id = ordered.item_id
           AND target.source_position <> ordered.position",
    )
    .bind(listed_count as i64)
    .bind(collection_id)
    .bind(generation)
    .bind(collection_id)
    .execute(&mut **transaction)
    .await
    .map_err(|error| MusicLibraryError::database("order unlisted playlist items", error))?;
    Ok(())
}

/// The resolution state a write leaves, or `None` when the stored one stays.
fn next_resolution_state(
    origin: WriteOrigin,
    stored: Option<MusicYouTubeResolutionState>,
    requested: MusicYouTubeResolutionState,
) -> Option<MusicYouTubeResolutionState> {
    let stored_resolving =
        stored.is_none_or(|state| state == MusicYouTubeResolutionState::Resolving);
    let keeps_stored = match origin {
        WriteOrigin::Item => {
            requested == MusicYouTubeResolutionState::Resolving
                && stored == Some(MusicYouTubeResolutionState::Ready)
        }
        WriteOrigin::PlaylistSnapshot => !stored_resolving,
    };
    (!keeps_stored).then_some(requested)
}

#[derive(sqlx::FromRow)]
struct StoredMedia {
    original_title: String,
    original_artist: String,
    duration_ms: Option<i64>,
    spotify_image_id: Option<String>,
    youtube_resolution_state: Option<String>,
    metadata_resolved: bool,
}

async fn upsert_row(
    transaction: &mut Transaction<'_, Sqlite>,
    service: OnlineService,
    item_id: &str,
    media: &OnlineMedia<'_>,
    at_ms: i64,
    origin: WriteOrigin,
) -> MusicLibraryResult<()> {
    let supplied_title = media.title.trim();
    // Metadata is resolved once ready media supplies its own title; a placeholder named by its
    // media id loses to it when devices write both concurrently.
    let supplies_metadata =
        media.resolution_state == MusicYouTubeResolutionState::Ready && !supplied_title.is_empty();
    let availability = match media.resolution_state {
        MusicYouTubeResolutionState::Ready => "available",
        MusicYouTubeResolutionState::Resolving => "unknown",
        MusicYouTubeResolutionState::Unavailable => "unavailable",
    };
    let existing = sqlx::query_as::<_, StoredMedia>(
        "SELECT original_title, original_artist, duration_ms, spotify_image_id,
                youtube_resolution_state, metadata_resolved
         FROM music_library_items WHERE id = ?",
    )
    .bind(item_id)
    .fetch_optional(&mut **transaction)
    .await
    .map_err(|error| MusicLibraryError::database("load canonical online media", error))?;
    let Some(stored) = existing else {
        sqlx::query(
            "INSERT INTO music_library_items
                (id, identity_key, source_kind, media_kind, youtube_video_id, spotify_image_id,
                 original_title, original_artist, duration_ms, metadata_resolved, availability,
                 youtube_resolution_state, discovered_at_ms, updated_at_ms)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(item_id)
        .bind(service.item_identity_key(media.media_id))
        .bind(service.source_kind().as_ref())
        .bind(service.media_kind().as_ref())
        .bind((service == OnlineService::YouTube).then_some(media.media_id))
        .bind(media.cover_id.as_deref())
        .bind(if supplied_title.is_empty() {
            media.media_id
        } else {
            supplied_title
        })
        .bind(media.artist.trim())
        .bind(media.duration_ms)
        .bind(supplies_metadata)
        .bind(availability)
        .bind(media.resolution_state.as_ref())
        .bind(at_ms)
        .bind(at_ms)
        .execute(&mut **transaction)
        .await
        .map_err(|error| MusicLibraryError::database("save canonical online media", error))?;
        return Ok(());
    };
    let resolution = next_resolution_state(
        origin,
        resolution_state(stored.youtube_resolution_state.as_deref())?,
        media.resolution_state,
    );
    let supplied = |value: &str, stored: String| match value.trim() {
        "" => stored,
        value => value.to_string(),
    };
    let next_metadata_resolved = stored.metadata_resolved || supplies_metadata;
    let next_title = supplied(media.title, stored.original_title);
    let next_artist = supplied(media.artist, stored.original_artist);
    let next_duration = media.duration_ms.or(stored.duration_ms);
    let next_cover = media
        .cover_id
        .as_deref()
        .map(str::to_string)
        .or(stored.spotify_image_id);
    let next_state = resolution.map_or(stored.youtube_resolution_state, |resolution| {
        Some(resolution.as_ref().to_string())
    });
    sqlx::query(
        "UPDATE music_library_items
         SET original_title = ?1, original_artist = ?2, duration_ms = ?3, metadata_resolved = ?4,
             youtube_resolution_state = ?5, spotify_image_id = ?6, updated_at_ms = ?7,
             version = version + 1
         WHERE id = ?8
           AND (original_title, original_artist, duration_ms, metadata_resolved,
                youtube_resolution_state, spotify_image_id)
               IS NOT (?1, ?2, ?3, ?4, ?5, ?6)",
    )
    .bind(next_title)
    .bind(next_artist)
    .bind(next_duration)
    .bind(next_metadata_resolved)
    .bind(next_state)
    .bind(next_cover)
    .bind(at_ms)
    .bind(item_id)
    .execute(&mut **transaction)
    .await
    .map_err(|error| MusicLibraryError::database("save canonical online media", error))?;
    if resolution.is_some() {
        // Availability is observed by this device, so it changes without advancing the item.
        sqlx::query(
            "UPDATE music_library_items SET availability = ?1
             WHERE id = ?2 AND availability IS NOT ?1",
        )
        .bind(availability)
        .bind(item_id)
        .execute(&mut **transaction)
        .await
        .map_err(|error| MusicLibraryError::database("save online media availability", error))?;
    }
    Ok(())
}

/// Finds the collection that mirrors `playlist_id`, or creates it under the derived collection
/// key, and marks it running on this device. The table checks tie the identity key of a
/// collection to its playlist id, so the key alone finds it.
async fn ensure_collection(
    transaction: &mut Transaction<'_, Sqlite>,
    service: OnlineService,
    playlist_id: &str,
    name: &str,
    cover_id: Option<&str>,
    at_ms: i64,
) -> MusicLibraryResult<String> {
    let kind = service.collection_kind();
    let identity_key = service.playlist_identity_key(playlist_id);
    let name = name.trim();
    let existing: Option<(String, i64)> = sqlx::query_as(
        "SELECT id, discovery_enabled FROM music_source_collections
         WHERE kind = ? AND identity_key = ?",
    )
    .bind(kind.as_ref())
    .bind(&identity_key)
    .fetch_optional(&mut **transaction)
    .await
    .map_err(|error| MusicLibraryError::database("match playlist source", error))?;
    let collection_id = match existing {
        Some((_, 0)) => {
            return Err(MusicLibraryError::conflict(
                "discovery is disabled for this playlist source",
            ));
        }
        Some((id, _)) => {
            sqlx::query(
                "UPDATE music_source_collections
                 SET name = ?1, spotify_image_id = COALESCE(?4, spotify_image_id),
                     updated_at_ms = ?2, version = version + 1
                 WHERE id = ?3
                   AND (name IS NOT ?1 OR spotify_image_id IS NOT COALESCE(?4, spotify_image_id))",
            )
            .bind(name)
            .bind(at_ms)
            .bind(&id)
            .bind(cover_id)
            .execute(&mut **transaction)
            .await
            .map_err(|error| MusicLibraryError::database("update playlist source", error))?;
            id
        }
        None => {
            let id = creatable_key(
                transaction,
                RetirableTable::Collections,
                collection_id(&identity_key),
            )
            .await?;
            sqlx::query(
                "INSERT INTO music_source_collections
                    (id, kind, identity_key, name, youtube_playlist_id, spotify_image_id,
                     created_at_ms, updated_at_ms)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(&id)
            .bind(kind.as_ref())
            .bind(&identity_key)
            .bind(name)
            .bind((service == OnlineService::YouTube).then_some(playlist_id))
            .bind(cover_id)
            .bind(at_ms)
            .bind(at_ms)
            .execute(&mut **transaction)
            .await
            .map_err(|error| super::writes::map_database_error("create playlist source", error))?;
            id
        }
    };
    sqlx::query(
        "UPDATE music_source_collections
         SET refresh_state = 'running', last_refresh_error_code = NULL WHERE id = ?",
    )
    .bind(&collection_id)
    .execute(&mut **transaction)
    .await
    .map_err(|error| MusicLibraryError::database("start playlist refresh", error))?;
    Ok(collection_id)
}

async fn resolve_collection_failures(
    transaction: &mut Transaction<'_, Sqlite>,
    service: OnlineService,
    collection_id: &str,
    resolved_at_ms: i64,
) -> MusicLibraryResult<()> {
    sqlx::query(
        "UPDATE music_refresh_jobs SET status_message = 'A later refresh succeeded.',
             updated_at_ms = ?
         WHERE source_collection_id = ? AND kind = ? AND state = 'failed'",
    )
    .bind(resolved_at_ms)
    .bind(collection_id)
    .bind(service.collection_kind().as_ref())
    .execute(&mut **transaction)
    .await
    .map_err(|error| MusicLibraryError::database("resolve playlist failures", error))?;
    Ok(())
}

/// The key of the item of `media_id` and whether the library has it already.
async fn canonical_item(
    transaction: &mut Transaction<'_, Sqlite>,
    service: OnlineService,
    media_id: &str,
) -> MusicLibraryResult<(String, bool)> {
    let (condition, value) = service.item_match(media_id);
    let existing: Option<String> = sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT id FROM music_library_items WHERE {condition}"
    )))
    .bind(value)
    .fetch_optional(&mut **transaction)
    .await
    .map_err(|error| MusicLibraryError::database("match canonical online media", error))?;
    match existing {
        Some(item_id) => Ok((item_id, true)),
        None => {
            let base = service.base_item_id(media_id);
            identity::creatable_key(transaction, RetirableTable::Items, base)
                .await
                .map(|item_id| (item_id, false))
        }
    }
}

pub(crate) fn validate_duration(duration_ms: Option<i64>, field: &str) -> MusicLibraryResult<()> {
    if duration_ms.is_some_and(|duration| duration < 0) {
        return Err(MusicLibraryError::validation(
            field,
            "must be zero or greater",
        ));
    }
    Ok(())
}

pub(crate) fn validate_text(value: &str, field: &str, max_chars: usize) -> MusicLibraryResult<()> {
    if value.chars().count() > max_chars {
        return Err(MusicLibraryError::validation(
            field,
            format!("exceeds the {max_chars} character limit"),
        ));
    }
    Ok(())
}

pub(crate) fn validate_time(value: i64, field: &str) -> MusicLibraryResult<()> {
    if value <= 0 {
        return Err(MusicLibraryError::validation(
            field,
            "must be a positive Unix epoch millisecond value",
        ));
    }
    Ok(())
}

pub(crate) fn validate_playlist_name(name: &str, max_chars: usize) -> MusicLibraryResult<()> {
    if name.trim().is_empty() || name.chars().count() > max_chars {
        return Err(MusicLibraryError::validation(
            "name",
            "is required and exceeds the title limit",
        ));
    }
    Ok(())
}
