use super::*;
use sqlx::{QueryBuilder, Sqlite, SqliteConnection, SqlitePool, Transaction};

pub(crate) const SEARCH_SCHEMA_VERSION: i64 = 1;
pub(crate) const SEARCH_FINGERPRINT: &str =
    "music-search-v1-title-artist-album-sources-paths-signals-playlist-names";

/// The catalog items whose search rows a refresh replaces.
#[derive(Clone, Copy)]
enum ItemScope<'a> {
    /// Every item of the catalog.
    Catalog,
    /// These item ids, which may name items that are gone.
    Items(&'a [String]),
    /// The members of one playlist.
    Playlist(&'a str),
}

/// Adds a `WHERE` clause that keeps the rows whose `column` names an item in `scope`.
fn push_scope(builder: &mut QueryBuilder<Sqlite>, column: &'static str, scope: ItemScope<'_>) {
    match scope {
        ItemScope::Catalog => {}
        ItemScope::Items(item_ids) => {
            builder.push(" WHERE ").push(column).push(" IN (");
            let mut separated = builder.separated(", ");
            for item_id in item_ids {
                separated.push_bind(item_id.clone());
            }
            builder.push(")");
        }
        ItemScope::Playlist(playlist_id) => {
            builder
                .push(" WHERE ")
                .push(column)
                .push(
                    " IN (
                        SELECT item_id FROM music_playlist_memberships WHERE playlist_id = ",
                )
                .push_bind(playlist_id.to_string())
                .push(")");
        }
    }
}

/// Adds the statement that writes the search row of each item that has an entry in
/// `music_search_rows`.
fn push_row_insert(builder: &mut QueryBuilder<Sqlite>) {
    builder.push(
        "INSERT INTO music_search_fts
            (rowid, item_id, title, artist, album, source_collections, relative_paths, signals,
             playlist_metadata)
         SELECT entry.search_rowid,
            item.id,
            COALESCE(item.title_override, item.original_title),
            COALESCE(item.artist_override, item.original_artist),
            COALESCE(item.album_override, item.original_album),
            COALESCE((
                SELECT group_concat(name, ' ') FROM (
                    SELECT DISTINCT source.name AS name
                    FROM music_source_collection_items AS source_item
                    JOIN music_source_collections AS source ON source.id = source_item.collection_id
                    WHERE source_item.item_id = item.id
                    ORDER BY source.name COLLATE NOCASE, source.id
                )
            ), ''),
            COALESCE((
                SELECT group_concat(relative_path, ' ') FROM (
                    SELECT location.relative_path
                    FROM music_local_locations AS location
                    WHERE location.item_id = item.id
                    ORDER BY location.root_id, location.relative_path
                )
            ), ''),
            COALESCE((
                SELECT group_concat(signal, ' ') FROM (
                    SELECT signal.signal
                    FROM music_item_signals AS signal
                    WHERE signal.item_id = item.id
                    ORDER BY signal.signal
                )
            ), ''),
            COALESCE((
                SELECT group_concat(metadata, ' ') FROM (
                    SELECT playlist.name AS metadata
                    FROM music_playlist_memberships AS membership
                    JOIN music_playlists AS playlist ON playlist.id = membership.playlist_id
                    WHERE membership.item_id = item.id
                    ORDER BY playlist.name COLLATE NOCASE, playlist.id
                )
            ), '')
         FROM music_library_items AS item
         JOIN music_search_rows AS entry ON entry.item_id = item.id",
    );
}

/// Replaces the search rows of the items in `scope`. `music_search_rows` names the row of each
/// item, so no statement looks an item up by its unindexed column in the full-text table.
async fn replace_rows(conn: &mut SqliteConnection, scope: ItemScope<'_>) -> MusicLibraryResult<()> {
    let mut remove_rows = QueryBuilder::<Sqlite>::new("DELETE FROM music_search_fts");
    if !matches!(scope, ItemScope::Catalog) {
        remove_rows.push(" WHERE rowid IN (SELECT search_rowid FROM music_search_rows");
        push_scope(&mut remove_rows, "item_id", scope);
        remove_rows.push(")");
    }
    let mut remove_entries = QueryBuilder::<Sqlite>::new("DELETE FROM music_search_rows");
    push_scope(&mut remove_entries, "item_id", scope);
    let mut add_entries = QueryBuilder::<Sqlite>::new(
        "INSERT INTO music_search_rows (item_id) SELECT id FROM music_library_items",
    );
    push_scope(&mut add_entries, "id", scope);
    let mut add_rows = QueryBuilder::<Sqlite>::new("");
    push_row_insert(&mut add_rows);
    push_scope(&mut add_rows, "item.id", scope);

    for (action, mut statement) in [
        ("remove stale music search rows", remove_rows),
        ("remove stale music search entries", remove_entries),
        ("add music search entries", add_entries),
        ("add music search rows", add_rows),
    ] {
        statement
            .build()
            .execute(&mut *conn)
            .await
            .map_err(|error| MusicLibraryError::database(action, error))?;
    }
    Ok(())
}

async fn replace_index_state(
    transaction: &mut Transaction<'_, Sqlite>,
    rebuilt_at_ms: i64,
) -> MusicLibraryResult<()> {
    sqlx::query(
        "INSERT INTO music_search_index_state (singleton, schema_version, fingerprint, rebuilt_at_ms)
         VALUES (1, ?, ?, ?)
         ON CONFLICT(singleton) DO UPDATE SET
            schema_version = excluded.schema_version,
            fingerprint = excluded.fingerprint,
            rebuilt_at_ms = excluded.rebuilt_at_ms",
    )
    .bind(SEARCH_SCHEMA_VERSION)
    .bind(SEARCH_FINGERPRINT)
    .bind(rebuilt_at_ms)
    .execute(&mut **transaction)
    .await
    .map_err(|error| MusicLibraryError::database("save music search index state", error))?;
    Ok(())
}

pub async fn rebuild(
    pool: &SqlitePool,
    rebuilt_at_ms: i64,
) -> MusicLibraryResult<MusicSearchRebuildResult> {
    if rebuilt_at_ms <= 0 {
        return Err(MusicLibraryError::validation(
            "rebuiltAt",
            "must be a positive Unix epoch millisecond value",
        ));
    }
    let mut transaction = pool
        .begin()
        .await
        .map_err(|error| MusicLibraryError::database("begin music search rebuild", error))?;
    replace_rows(&mut transaction, ItemScope::Catalog).await?;
    replace_index_state(&mut transaction, rebuilt_at_ms).await?;
    let indexed_item_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM music_search_fts")
        .fetch_one(&mut *transaction)
        .await
        .map_err(|error| MusicLibraryError::database("count music search index", error))?;
    transaction
        .commit()
        .await
        .map_err(|error| MusicLibraryError::database("commit music search rebuild", error))?;
    Ok(MusicSearchRebuildResult {
        indexed_item_count,
        schema_version: SEARCH_SCHEMA_VERSION,
        fingerprint: SEARCH_FINGERPRINT.to_string(),
        rebuilt_at_ms,
    })
}

pub(crate) async fn ensure(
    pool: &SqlitePool,
    now_ms: i64,
) -> MusicLibraryResult<Option<MusicSearchRebuildResult>> {
    let state: Option<(i64, String)> = sqlx::query_as(
        "SELECT schema_version, fingerprint FROM music_search_index_state WHERE singleton = 1",
    )
    .fetch_optional(pool)
    .await
    .map_err(|error| MusicLibraryError::database("load music search index state", error))?;
    if state.as_ref().is_some_and(|(version, fingerprint)| {
        *version == SEARCH_SCHEMA_VERSION && fingerprint == SEARCH_FINGERPRINT
    }) {
        Ok(None)
    } else {
        rebuild(pool, now_ms).await.map(Some)
    }
}

/// Drops the index state on `conn`, so the next search rebuilds the whole index.
pub(crate) async fn mark_stale(conn: &mut SqliteConnection) -> MusicLibraryResult<()> {
    sqlx::query("DELETE FROM music_search_index_state")
        .execute(&mut *conn)
        .await
        .map_err(|error| MusicLibraryError::database("mark music search index stale", error))?;
    Ok(())
}

pub(crate) async fn refresh_item(
    transaction: &mut Transaction<'_, Sqlite>,
    item_id: &str,
) -> MusicLibraryResult<()> {
    refresh_items(transaction, &[item_id.to_string()]).await
}

pub(crate) async fn refresh_items(
    transaction: &mut Transaction<'_, Sqlite>,
    item_ids: &[String],
) -> MusicLibraryResult<()> {
    refresh_items_on(transaction, item_ids).await
}

/// Rebuilds the search rows of `item_ids` on `conn`; ids without an item lose their row.
pub(crate) async fn refresh_items_on(
    conn: &mut SqliteConnection,
    item_ids: &[String],
) -> MusicLibraryResult<()> {
    if item_ids.is_empty() {
        return Ok(());
    }
    replace_rows(conn, ItemScope::Items(item_ids)).await
}

pub(crate) async fn refresh_playlist(
    transaction: &mut Transaction<'_, Sqlite>,
    playlist_id: &str,
) -> MusicLibraryResult<()> {
    replace_rows(transaction, ItemScope::Playlist(playlist_id)).await
}

pub(crate) fn match_expression(value: &str) -> Option<String> {
    let tokens = value
        .split_whitespace()
        .map(|token| token.trim_matches(|character: char| !character.is_alphanumeric()))
        .filter(|token| !token.is_empty())
        .map(|token| format!("\"{}\"*", token.replace('"', "\"\"")))
        .collect::<Vec<_>>();
    (!tokens.is_empty()).then(|| tokens.join(" AND "))
}
