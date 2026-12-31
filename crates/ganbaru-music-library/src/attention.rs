//! Library tracks that cannot play here: what the user sees about them, where their files moved,
//! and how they leave the library.
//!
//! A scan knows files by path, so a file that moved looks like one missing track and one new
//! track. This module pairs the two. Copies of the same file are paired by each scan, and files
//! that only look alike are offered to the user.

use std::collections::{HashMap, HashSet};

use sqlx::{QueryBuilder, Sqlite, SqliteConnection, SqlitePool, Transaction};

use super::*;
use crate::queries::item_issue_sql;

/// Tracks that one removal or one move request can name.
pub const MAX_ATTENTION_ITEMS: usize = 10_000;

/// Items that one statement names.
const ITEM_BATCH: usize = 400;

/// How far the lengths of two files of the same recording can differ.
const LENGTH_TOLERANCE_MS: i64 = 1_500;

/// How sure it is that a file is the moved file of a missing track, best first.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum MoveCertainty {
    /// The same content under the same file name.
    SameFile,
    /// The same content under another file name.
    Renamed,
    /// Another file of the same length with the same title and artist.
    Similar,
}

/// A missing track and the newer track whose file takes its place.
#[derive(Clone, Debug)]
struct MovePair {
    missing_item_id: String,
    found_item_id: String,
    found_location_id: String,
    /// Name of the source folder of the file, when it is another one.
    found_source_name: Option<String>,
    found_path: String,
    certainty: MoveCertainty,
}

#[derive(sqlx::FromRow)]
struct MoveRow {
    missing_item_id: String,
    missing_root_id: String,
    missing_path: String,
    found_item_id: String,
    found_location_id: String,
    found_root_id: String,
    found_root_name: String,
    found_path: String,
    same_content: bool,
    sampled_content: bool,
}

#[derive(sqlx::FromRow)]
struct AttentionRow {
    item_id: String,
    title: String,
    artist: String,
    source_kind: String,
    availability: String,
    collection_id: Option<String>,
    collection_name: Option<String>,
    root_id: Option<String>,
    relative_path: Option<String>,
}

/// Loads a window of the tracks that cannot play here, ordered by source and then path.
pub async fn tracks(
    pool: &SqlitePool,
    offset: i64,
    limit: i64,
) -> MusicLibraryResult<Vec<MusicAttentionTrack>> {
    validation::validate_summary_window(offset, limit)?;
    let mut connection = pool
        .acquire()
        .await
        .map_err(|error| MusicLibraryError::database("open music attention query", error))?;
    let rows: Vec<AttentionRow> = sqlx::query_as(concat!(
        "SELECT item.id AS item_id,
                COALESCE(item.title_override, item.original_title) AS title,
                COALESCE(item.artist_override, item.original_artist) AS artist,
                item.source_kind, item.availability,
                source.id AS collection_id, source.name AS collection_name,
                location.root_id, location.relative_path
         FROM music_library_items AS item
         LEFT JOIN music_local_locations AS location ON location.id = (
             SELECT candidate.id FROM music_local_locations AS candidate
             WHERE candidate.item_id = item.id
             ORDER BY candidate.root_id, candidate.relative_path LIMIT 1
         )
         LEFT JOIN music_source_collections AS source ON source.id = (
             SELECT provenance.collection_id FROM music_source_collection_items AS provenance
             JOIN music_source_collections AS candidate ON candidate.id = provenance.collection_id
             WHERE provenance.item_id = item.id
             ORDER BY candidate.local_root_id IS NULL, provenance.collection_id
             LIMIT 1
         )
         WHERE ",
        item_issue_sql!(),
        "
         ORDER BY source.name COLLATE NOCASE, source.id, location.relative_path COLLATE NOCASE,
                  item.id
         LIMIT ? OFFSET ?",
    ))
    .bind(limit)
    .bind(offset)
    .fetch_all(&mut *connection)
    .await
    .map_err(|error| MusicLibraryError::database("load music attention tracks", error))?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let item_ids: Vec<String> = rows.iter().map(|row| row.item_id.clone()).collect();
    let mut playlists = playlist_names(&mut connection, &item_ids).await?;
    let mut moves: HashMap<String, MovePair> = move_pairs(&mut connection)
        .await?
        .into_iter()
        .map(|pair| (pair.missing_item_id.clone(), pair))
        .collect();
    Ok(rows
        .into_iter()
        .map(|row| {
            let (found_source_name, found_path) = moves
                .remove(&row.item_id)
                .map(|pair| (pair.found_source_name, pair.found_path))
                .unzip();
            MusicAttentionTrack {
                playlist_names: playlists.remove(&row.item_id).unwrap_or_default(),
                found_source_name: found_source_name.flatten(),
                found_path,
                item_id: row.item_id,
                title: row.title,
                artist: row.artist,
                source_kind: row.source_kind,
                availability: row.availability,
                collection_id: row.collection_id,
                collection_name: row.collection_name,
                root_id: row.root_id,
                relative_path: row.relative_path,
            }
        })
        .collect())
}

/// Removes tracks that cannot play here from the library, with their playlist entries.
///
/// A track that became available since the user saw it stays. Returns how many were removed.
pub async fn remove_tracks(
    pool: &SqlitePool,
    request: MusicAttentionRequest,
) -> MusicLibraryResult<MusicAttentionResult> {
    let item_ids = requested_items(&request)?;
    let mut transaction = begin(pool, "begin removing music tracks").await?;
    let mut removable = Vec::with_capacity(item_ids.len());
    for batch in item_ids.chunks(ITEM_BATCH) {
        let mut query = QueryBuilder::<Sqlite>::new(concat!(
            "SELECT item.id FROM music_library_items AS item WHERE ",
            item_issue_sql!(),
            " AND item.id IN ("
        ));
        push_ids(&mut query, batch);
        removable.extend(
            query
                .build_query_scalar::<String>()
                .fetch_all(&mut *transaction)
                .await
                .map_err(|error| {
                    MusicLibraryError::database("select removable music tracks", error)
                })?,
        );
    }
    delete_items(&mut transaction, &removable).await?;
    writes::commit(transaction, "commit removing music tracks").await?;
    Ok(MusicAttentionResult {
        changed_count: count(removable.len()),
    })
}

/// Points missing tracks at the files that took their place, so their playlists, edits, and
/// history stay. A track without such a file is left as it is.
pub async fn use_found_files(
    pool: &SqlitePool,
    request: MusicAttentionRequest,
) -> MusicLibraryResult<MusicAttentionResult> {
    let item_ids: HashSet<String> = requested_items(&request)?.into_iter().collect();
    let mut transaction = begin(pool, "begin moving music tracks").await?;
    let mut pairs = move_pairs(&mut transaction).await?;
    pairs.retain(|pair| item_ids.contains(&pair.missing_item_id));
    adopt_pairs(&mut transaction, &pairs, request.requested_at_ms).await?;
    writes::commit(transaction, "commit moving music tracks").await?;
    Ok(MusicAttentionResult {
        changed_count: count(pairs.len()),
    })
}

/// Follows files that moved or were renamed since the last scan, in every folder.
///
/// Only the same content is followed. Call it after a complete scan has marked what is missing.
pub(crate) async fn follow_moved_files(
    transaction: &mut Transaction<'_, Sqlite>,
    now_ms: i64,
) -> MusicLibraryResult<()> {
    let mut pairs = move_pairs(transaction).await?;
    pairs.retain(|pair| pair.certainty != MoveCertainty::Similar);
    adopt_pairs(transaction, &pairs, now_ms).await
}

/// Deletes catalog items with their search rows. Foreign keys remove what belongs to them.
async fn delete_items(
    transaction: &mut Transaction<'_, Sqlite>,
    item_ids: &[String],
) -> MusicLibraryResult<()> {
    for batch in item_ids.chunks(ITEM_BATCH) {
        for (action, head, tail) in [
            (
                "remove music search rows",
                "DELETE FROM music_search_fts WHERE rowid IN (
                     SELECT search_rowid FROM music_search_rows WHERE item_id IN (",
                "))",
            ),
            (
                "remove music search entries",
                "DELETE FROM music_search_rows WHERE item_id IN (",
                ")",
            ),
            (
                "remove music tracks",
                "DELETE FROM music_library_items WHERE id IN (",
                ")",
            ),
        ] {
            let mut query = QueryBuilder::<Sqlite>::new(head);
            let mut separated = query.separated(", ");
            for item_id in batch {
                separated.push_bind(item_id);
            }
            query.push(tail);
            query
                .build()
                .execute(&mut **transaction)
                .await
                .map_err(|error| MusicLibraryError::database(action, error))?;
        }
    }
    Ok(())
}

/// Pairs each missing local track with the best newer file, using each file once.
///
/// A file is newer when it was first seen after the missing one, and it belongs to a track with
/// no other place, so a copy that was always there is never taken.
async fn move_pairs(connection: &mut SqliteConnection) -> MusicLibraryResult<Vec<MovePair>> {
    const FOUND: &str = "found.item_id <> missing.item_id
           AND found.availability = 'available'
           AND found.file_size_bytes > 0
           AND found.first_seen_at_ms > missing.first_seen_at_ms
           AND NOT EXISTS (
               SELECT 1 FROM music_local_locations AS other
               WHERE other.item_id = found.item_id AND other.id <> found.id
           )";
    const MISSING: &str = "missing.availability = 'missing'
           AND item.source_kind = 'local-file' AND item.availability = 'missing'";
    let any_missing: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM music_library_items
                        WHERE source_kind = 'local-file' AND availability = 'missing')",
    )
    .fetch_one(&mut *connection)
    .await
    .map_err(|error| MusicLibraryError::database("look for missing music", error))?;
    if !any_missing {
        return Ok(Vec::new());
    }
    // A document tree names a file by size and modification time, which says nothing without them.
    let sql = format!(
        "SELECT missing.item_id AS missing_item_id, missing.root_id AS missing_root_id,
                missing.relative_path AS missing_path,
                found.item_id AS found_item_id, found.id AS found_location_id,
                found.root_id AS found_root_id, root.name AS found_root_name,
                found.relative_path AS found_path,
                1 AS same_content,
                missing.lightweight_fingerprint LIKE 'sample-sha256:%' AS sampled_content
         FROM music_library_items AS item
         JOIN music_local_locations AS missing ON missing.item_id = item.id
         JOIN music_local_locations AS found
           ON found.lightweight_fingerprint = missing.lightweight_fingerprint
         JOIN music_library_items AS found_item ON found_item.id = found.item_id
         JOIN music_local_roots AS root ON root.id = found.root_id
         WHERE {MISSING} AND {FOUND}
           AND COALESCE(found_item.duration_ms = item.duration_ms, 1)
           AND missing.lightweight_fingerprint NOT LIKE 'saf:%:0'
         UNION ALL
         SELECT missing.item_id, missing.root_id, missing.relative_path, found.item_id, found.id,
                found.root_id, root.name, found.relative_path, 0, 0
         FROM music_library_items AS item
         JOIN music_local_locations AS missing ON missing.item_id = item.id
         JOIN music_library_items AS found_item
           ON found_item.original_title = item.original_title
          AND found_item.original_artist = item.original_artist
          AND found_item.source_kind = 'local-file'
         JOIN music_local_locations AS found ON found.item_id = found_item.id
         JOIN music_local_roots AS root ON root.id = found.root_id
         WHERE {MISSING} AND {FOUND}
           AND trim(item.original_title) <> ''
           AND abs(found_item.duration_ms - item.duration_ms) <= {LENGTH_TOLERANCE_MS}"
    );
    let rows: Vec<MoveRow> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .fetch_all(&mut *connection)
        .await
        .map_err(|error| MusicLibraryError::database("look for moved music", error))?;
    let mut ranked: Vec<(MoveCertainty, MoveRow)> =
        rows.into_iter().map(|row| (certainty(&row), row)).collect();
    // A file that stayed in its source folder is the likelier one among files with the same content.
    ranked.sort_by_cached_key(|(certainty, row)| {
        (
            *certainty == MoveCertainty::Similar,
            row.missing_root_id != row.found_root_id,
            *certainty,
            row.missing_path.clone(),
            row.found_path.clone(),
            row.found_root_id.clone(),
        )
    });
    let mut used = HashSet::new();
    let mut paired = HashSet::new();
    let mut pairs = Vec::new();
    for (certainty, row) in ranked {
        if paired.contains(&row.missing_item_id) || !used.insert(row.found_item_id.clone()) {
            continue;
        }
        paired.insert(row.missing_item_id.clone());
        pairs.push(MovePair {
            found_source_name: (row.missing_root_id != row.found_root_id)
                .then_some(row.found_root_name),
            missing_item_id: row.missing_item_id,
            found_item_id: row.found_item_id,
            found_location_id: row.found_location_id,
            found_path: row.found_path,
            certainty,
        });
    }
    Ok(pairs)
}

fn certainty(row: &MoveRow) -> MoveCertainty {
    if !row.same_content {
        return MoveCertainty::Similar;
    }
    if file_name(&row.missing_path) == file_name(&row.found_path) {
        return MoveCertainty::SameFile;
    }
    // Size and modification time alone do not prove the content of a file with another name.
    if row.sampled_content {
        MoveCertainty::Renamed
    } else {
        MoveCertainty::Similar
    }
}

fn file_name(relative_path: &str) -> &str {
    relative_path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(relative_path)
}

async fn adopt_pairs(
    transaction: &mut Transaction<'_, Sqlite>,
    pairs: &[MovePair],
    now_ms: i64,
) -> MusicLibraryResult<()> {
    for pair in pairs {
        adopt_file(transaction, pair, now_ms).await?;
    }
    let found: Vec<String> = pairs
        .iter()
        .map(|pair| pair.found_item_id.clone())
        .collect();
    delete_items(transaction, &found).await?;
    let kept: Vec<String> = pairs
        .iter()
        .map(|pair| pair.missing_item_id.clone())
        .collect();
    for batch in kept.chunks(ITEM_BATCH) {
        search::refresh_items(transaction, batch).await?;
    }
    Ok(())
}

/// Moves the file of the newer track to the missing one, with the choices the user already made
/// for the newer track where the missing one has none.
async fn adopt_file(
    transaction: &mut Transaction<'_, Sqlite>,
    pair: &MovePair,
    now_ms: i64,
) -> MusicLibraryResult<()> {
    copy_memberships(transaction, pair).await?;
    let provenance: Vec<String> = sqlx::query_scalar(
        "SELECT collection_id FROM music_source_collection_items WHERE item_id = ?",
    )
    .bind(&pair.found_item_id)
    .fetch_all(&mut **transaction)
    .await
    .map_err(|error| MusicLibraryError::database("load moved music sources", error))?;
    for collection_id in provenance {
        sqlx::query(
            "INSERT INTO music_source_collection_items
                (collection_id, item_id, source_position, first_discovered_at_ms,
                 last_seen_generation, missing_from_latest_snapshot, sync_key)
             SELECT collection_id, ?1, source_position, first_discovered_at_ms,
                    last_seen_generation, missing_from_latest_snapshot, ?2
             FROM music_source_collection_items WHERE collection_id = ?3 AND item_id = ?4
             ON CONFLICT(collection_id, item_id) DO UPDATE SET
                source_position = COALESCE(excluded.source_position, source_position),
                last_seen_generation = excluded.last_seen_generation,
                missing_from_latest_snapshot = excluded.missing_from_latest_snapshot",
        )
        .bind(&pair.missing_item_id)
        .bind(ganbaru_music::sync_keys::collection_item_key(
            &collection_id,
            &pair.missing_item_id,
        )?)
        .bind(&collection_id)
        .bind(&pair.found_item_id)
        .execute(&mut **transaction)
        .await
        .map_err(|error| MusicLibraryError::database("move music source provenance", error))?;
    }
    sqlx::query("DELETE FROM music_local_locations WHERE item_id = ? AND availability = 'missing'")
        .bind(&pair.missing_item_id)
        .execute(&mut **transaction)
        .await
        .map_err(|error| MusicLibraryError::database("forget the former music place", error))?;
    for (action, sql) in [
        (
            "forget the former source of moved music",
            "DELETE FROM music_source_collection_items
             WHERE item_id = ?1 AND missing_from_latest_snapshot = 1
               AND collection_id NOT IN (
                   SELECT collection_id FROM music_source_collection_items WHERE item_id = ?2)
               AND collection_id IN (
                   SELECT id FROM music_source_collections WHERE local_root_id IS NOT NULL)",
        ),
        (
            "keep the skipped parts of moved music",
            "INSERT INTO music_item_skip_ranges (item_id, ordinal, start_ms, end_ms)
             SELECT ?1, ordinal, start_ms, end_ms FROM music_item_skip_ranges
             WHERE item_id = ?2 AND NOT EXISTS (
                 SELECT 1 FROM music_item_skip_ranges WHERE item_id = ?1)",
        ),
    ] {
        sqlx::query(sql)
            .bind(&pair.missing_item_id)
            .bind(&pair.found_item_id)
            .execute(&mut **transaction)
            .await
            .map_err(|error| MusicLibraryError::database(action, error))?;
    }
    sqlx::query("UPDATE music_local_locations SET item_id = ?, updated_at_ms = ? WHERE id = ?")
        .bind(&pair.missing_item_id)
        .bind(now_ms)
        .bind(&pair.found_location_id)
        .execute(&mut **transaction)
        .await
        .map_err(|error| MusicLibraryError::database("move the music location", error))?;
    sqlx::query(
        "UPDATE music_library_items AS item
         SET media_kind = found.media_kind, original_title = found.original_title,
             original_artist = found.original_artist, original_album = found.original_album,
             original_track_number = found.original_track_number,
             original_artwork_identity = found.original_artwork_identity,
             duration_ms = COALESCE(found.duration_ms, item.duration_ms),
             title_override = COALESCE(item.title_override, found.title_override),
             artist_override = COALESCE(item.artist_override, found.artist_override),
             album_override = COALESCE(item.album_override, found.album_override),
             review_changed_at_ms = CASE WHEN item.review_state = 'unreviewed'
                 THEN found.review_changed_at_ms ELSE item.review_changed_at_ms END,
             review_deferred_until_ms = CASE WHEN item.review_state = 'unreviewed'
                 THEN found.review_deferred_until_ms ELSE item.review_deferred_until_ms END,
             review_state = CASE WHEN item.review_state = 'unreviewed'
                 THEN found.review_state ELSE item.review_state END,
             availability = 'available', updated_at_ms = ?3, version = item.version + 1
         FROM music_library_items AS found
         WHERE item.id = ?1 AND found.id = ?2",
    )
    .bind(&pair.missing_item_id)
    .bind(&pair.found_item_id)
    .bind(now_ms)
    .execute(&mut **transaction)
    .await
    .map_err(|error| MusicLibraryError::database("restore moved music", error))?;
    Ok(())
}

/// Adds the missing track to the playlists that hold only the newer one, in the same place.
async fn copy_memberships(
    transaction: &mut Transaction<'_, Sqlite>,
    pair: &MovePair,
) -> MusicLibraryResult<()> {
    sqlx::query("UPDATE music_playlist_memberships SET break_item_id = ? WHERE break_item_id = ?")
        .bind(&pair.missing_item_id)
        .bind(&pair.found_item_id)
        .execute(&mut **transaction)
        .await
        .map_err(|error| MusicLibraryError::database("move music break tracks", error))?;
    let playlist_ids: Vec<String> = sqlx::query_scalar(
        "SELECT found.playlist_id FROM music_playlist_memberships AS found
         WHERE found.item_id = ? AND NOT EXISTS (
             SELECT 1 FROM music_playlist_memberships AS kept
             WHERE kept.playlist_id = found.playlist_id AND kept.item_id = ?)",
    )
    .bind(&pair.found_item_id)
    .bind(&pair.missing_item_id)
    .fetch_all(&mut **transaction)
    .await
    .map_err(|error| MusicLibraryError::database("load moved music playlists", error))?;
    for playlist_id in playlist_ids {
        sqlx::query(
            "INSERT INTO music_playlist_memberships
                (id, playlist_id, item_id, weight, enabled, start_ms, end_ms, volume_milli,
                 rate_milli, break_item_id, break_start_ms, break_end_ms, break_volume_milli,
                 break_rate_milli, order_key, created_at_ms, updated_at_ms)
             SELECT ?, playlist_id, ?, weight, enabled, start_ms, end_ms, volume_milli,
                 rate_milli, break_item_id, break_start_ms, break_end_ms, break_volume_milli,
                 break_rate_milli, order_key, created_at_ms, updated_at_ms
             FROM music_playlist_memberships WHERE playlist_id = ? AND item_id = ?",
        )
        .bind(identity::membership_id(
            &playlist_id,
            &pair.missing_item_id,
        )?)
        .bind(&pair.missing_item_id)
        .bind(&playlist_id)
        .bind(&pair.found_item_id)
        .execute(&mut **transaction)
        .await
        .map_err(|error| MusicLibraryError::database("move music playlist entry", error))?;
    }
    Ok(())
}

async fn playlist_names(
    connection: &mut SqliteConnection,
    item_ids: &[String],
) -> MusicLibraryResult<HashMap<String, Vec<String>>> {
    let mut names: HashMap<String, Vec<String>> = HashMap::new();
    for batch in item_ids.chunks(ITEM_BATCH) {
        let mut query = QueryBuilder::<Sqlite>::new(
            "SELECT membership.item_id, playlist.name
             FROM music_playlist_memberships AS membership
             JOIN music_playlists AS playlist ON playlist.id = membership.playlist_id
             WHERE membership.item_id IN (",
        );
        push_ids(&mut query, batch);
        query.push(" ORDER BY playlist.name COLLATE NOCASE, playlist.id");
        let rows: Vec<(String, String)> = query
            .build_query_as()
            .fetch_all(&mut *connection)
            .await
            .map_err(|error| {
                MusicLibraryError::database("load playlists of missing music", error)
            })?;
        for (item_id, name) in rows {
            names.entry(item_id).or_default().push(name);
        }
    }
    Ok(names)
}

/// Adds the ids and the closing parenthesis of an `IN (` list.
fn push_ids(query: &mut QueryBuilder<Sqlite>, item_ids: &[String]) {
    let mut separated = query.separated(", ");
    for item_id in item_ids {
        separated.push_bind(item_id.clone());
    }
    query.push(")");
}

/// The distinct ids of a request, refused when the request is empty or too large.
fn requested_items(request: &MusicAttentionRequest) -> MusicLibraryResult<Vec<String>> {
    if request.requested_at_ms <= 0 {
        return Err(MusicLibraryError::validation(
            "requestedAt",
            "must be a positive Unix epoch millisecond value",
        ));
    }
    if request.item_ids.is_empty() || request.item_ids.len() > MAX_ATTENTION_ITEMS {
        return Err(MusicLibraryError::validation(
            "itemIds",
            format!("must name between 1 and {MAX_ATTENTION_ITEMS} tracks"),
        ));
    }
    let mut seen = HashSet::new();
    Ok(request
        .item_ids
        .iter()
        .filter(|item_id| seen.insert(item_id.as_str()))
        .cloned()
        .collect())
}

async fn begin<'a>(
    pool: &'a SqlitePool,
    context: &str,
) -> MusicLibraryResult<Transaction<'a, Sqlite>> {
    pool.begin()
        .await
        .map_err(|error| MusicLibraryError::database(context, error))
}

fn count(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}
