//! Content-derived keys for Music rows whose identity follows from their content.
//!
//! Two devices that discover the same file, follow the same online playlist, or add the same item
//! to the same playlist compute the same key, so concurrent creation converges on one row. Roots,
//! playlists, presets, user soundscapes, and snoozes are user decisions and keep random keys.
//! A recreated row can hold a successor key (see [`creatable_key`]), so writers match an existing
//! row by its identity columns first. Playlist memberships always store their derived key, which
//! the sync manifest checks. Tables with composite primary keys carry a derived `sync_key` from
//! [`ganbaru_music::sync_keys`].

use crate::{MusicLibraryError, MusicLibraryResult};
use ganbaru_music::sync_keys;
use ganbaru_sync::domains::music::{
    SPOTIFY_PLAYLIST_IDENTITY_PREFIX, SPOTIFY_TRACK_IDENTITY_PREFIX,
};
use sha2::{Digest, Sha256};
use sqlx::{AssertSqlSafe, SqliteConnection};

/// Returns `music-{kind}-{hex}`, where `hex` is the SHA-256 of `kind` followed by a zero byte and
/// each value in order.
pub fn stable_id(kind: &str, values: &[&str]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(kind.as_bytes());
    for value in values {
        hasher.update([0]);
        hasher.update(value.as_bytes());
    }
    format!("music-{kind}-{:x}", hasher.finalize())
}

/// Returns a root-relative media path with forward slashes, the stored and keyed form.
pub fn normalize_relative_path(relative_path: &str) -> String {
    relative_path.replace('\\', "/")
}

/// Key of a local media item first discovered at `relative_path` under `root_id`.
pub fn local_item_id(root_id: &str, relative_path: &str) -> String {
    stable_id("item", &[root_id, &normalize_relative_path(relative_path)])
}

/// Key of an imported item without a derived key of its own service, derived from its portable identity key.
pub fn import_item_id(identity_key: &str) -> String {
    stable_id("import-item", &[identity_key])
}

/// Key of the library item for one YouTube video.
pub fn youtube_item_id(video_id: &str) -> String {
    format!("music-youtube-{video_id}")
}

/// Key of the library item for one Spotify song.
pub fn spotify_item_id(track_id: &str) -> String {
    format!("music-spotify-{track_id}")
}

/// Identity key of the library item that a YouTube video creates.
pub fn youtube_video_identity_key(video_id: &str) -> String {
    format!("youtube:video:{video_id}")
}

/// Identity key of the library item for one Spotify song, the only place that stores its id.
pub fn spotify_track_identity_key(track_id: &str) -> String {
    format!("{SPOTIFY_TRACK_IDENTITY_PREFIX}{track_id}")
}

/// Key of the location of a media file at `relative_path` under `root_id`.
pub fn location_id(root_id: &str, relative_path: &str) -> String {
    stable_id(
        "location",
        &[root_id, &normalize_relative_path(relative_path)],
    )
}

/// Identity key of the source collection that mirrors a local root.
pub fn local_root_identity_key(root_id: &str) -> String {
    format!("local-root:{root_id}")
}

/// Identity key of the source collection that mirrors a YouTube playlist.
pub fn youtube_playlist_identity_key(playlist_id: &str) -> String {
    format!("youtube-playlist:{playlist_id}")
}

/// Identity key of the source collection that mirrors a Spotify playlist.
pub fn spotify_playlist_identity_key(playlist_id: &str) -> String {
    format!("{SPOTIFY_PLAYLIST_IDENTITY_PREFIX}{playlist_id}")
}

/// Key of a source collection with the given identity key.
pub fn collection_id(identity_key: &str) -> String {
    stable_id("collection", &[identity_key])
}

/// A Music table whose rows take content-derived keys without a sync existence register, so a
/// published deletion retires the key: sync refuses to create a row under it again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetirableTable {
    /// `music_library_items`.
    Items,
    /// `music_local_locations`.
    Locations,
    /// `music_source_collections`.
    Collections,
}

impl RetirableTable {
    fn spec(self) -> &'static ganbaru_sync::manifest::TableSpec {
        use ganbaru_sync::manifest::vault::music;
        match self {
            Self::Items => &music::ITEMS,
            Self::Locations => &music::LOCATIONS,
            Self::Collections => &music::COLLECTIONS,
        }
    }
}

/// Successor generations tried before a create is refused. Each one needs a published create
/// and deletion of the previous key, so reaching the bound means a writer is looping.
const MAX_SUCCESSOR_GENERATION: u32 = 1_000;

/// Returns the key a writer creates a row of `table` under when its content derives `base`:
/// `base` itself unless a published deletion retired it, and otherwise the first successor
/// `{base}-{generation}` from generation 2 that is not retired.
///
/// A key is retired when the sync row registry knows it and the domain table holds no row under
/// it, the condition of the recreate guard trigger, and no held deletion of it awaits Undo.
/// Successors are deterministic, so devices that saw the same deletions re-add the same content
/// under the same key and concurrent re-adds converge on one row; the table's unique identity
/// columns settle devices that disagree.
pub async fn creatable_key(
    connection: &mut SqliteConnection,
    table: RetirableTable,
    base: String,
) -> MusicLibraryResult<String> {
    first_free_key(connection, table, base, None).await
}

/// Returns the key of a new item for the file at `relative_path` under `root_id`.
///
/// A track that moved keeps the key of its first path. Another file that appears at that path
/// takes the first successor, so it does not become part of the track that left.
pub async fn new_local_item_id(
    connection: &mut SqliteConnection,
    root_id: &str,
    relative_path: &str,
) -> MusicLibraryResult<String> {
    first_free_key(
        connection,
        RetirableTable::Items,
        local_item_id(root_id, relative_path),
        Some((root_id, relative_path)),
    )
    .await
}

/// Finds the first of `base` and its successors that is not retired. With a `place`, given as a
/// root and a relative path, it also passes over an item whose files are all at other places.
async fn first_free_key(
    connection: &mut SqliteConnection,
    table: RetirableTable,
    base: String,
    place: Option<(&str, &str)>,
) -> MusicLibraryResult<String> {
    let spec = table.spec();
    let sql = format!(
        "SELECT (EXISTS (SELECT 1 FROM sync_rows WHERE table_id = ?1 AND row_key = ?2)
            AND NOT EXISTS (SELECT 1 FROM {name} WHERE {key} = ?2)
            AND NOT EXISTS (
                SELECT 1 FROM sync_capture
                WHERE table_id = ?1 AND row_key = ?2 AND held_until_ms IS NOT NULL
            )) OR (?3 IS NOT NULL
            AND EXISTS (SELECT 1 FROM music_local_locations WHERE item_id = ?2)
            AND NOT EXISTS (
                SELECT 1 FROM music_local_locations
                WHERE item_id = ?2 AND root_id = ?3 AND relative_path = ?4
            ))",
        name = spec.name,
        key = spec.key_column,
    );
    let mut candidate = base.clone();
    for generation in 2..=MAX_SUCCESSOR_GENERATION + 1 {
        let retired: bool = sqlx::query_scalar(AssertSqlSafe(sql.as_str()))
            .bind(i64::from(spec.id.0))
            .bind(&candidate)
            .bind(place.map(|(root_id, _)| root_id))
            .bind(place.map(|(_, relative_path)| relative_path))
            .fetch_one(&mut *connection)
            .await
            .map_err(|error| MusicLibraryError::database("check retired music key", error))?;
        if !retired {
            return Ok(candidate);
        }
        candidate = format!("{base}-{generation}");
        if candidate.len() > crate::validation::MAX_ID_BYTES {
            return Err(MusicLibraryError::conflict(format!(
                "{} key {base} is retired and has no successor within the id limit",
                spec.name
            )));
        }
    }
    Err(MusicLibraryError::conflict(format!(
        "{} key {base} was deleted and recreated too many times",
        spec.name
    )))
}

/// Key of the membership of `item_id` in `playlist_id`, unique per pair. It is the derived row
/// key the sync manifest checks, so it fails only for a part holding a NUL byte.
pub fn membership_id(playlist_id: &str, item_id: &str) -> MusicLibraryResult<String> {
    sync_keys::membership_key(playlist_id, item_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ganbaru_music::sync_keys::CompositeKeyTable;
    use sqlx::Row;

    #[test]
    fn identity_stable_id_hashes_kind_then_zero_separated_values() {
        assert_eq!(
            stable_id("item", &["root-1", "a/b.mp3"]),
            "music-item-0bc7749f6ec41f483604e58a2f6ed2a6973325d6ffc88e6abd80f492f4413af5"
        );
        assert_ne!(
            stable_id("item", &["root-1a", "/b.mp3"]),
            stable_id("item", &["root-1", "a/b.mp3"]),
            "the separator keeps value boundaries distinct"
        );
    }

    #[test]
    fn identity_local_keys_reproduce_scanned_ids_and_normalize_separators() {
        assert_eq!(
            local_item_id("root-1", "a/b.mp3"),
            "music-item-0bc7749f6ec41f483604e58a2f6ed2a6973325d6ffc88e6abd80f492f4413af5"
        );
        assert_eq!(
            local_item_id("root-1", "a\\b.mp3"),
            local_item_id("root-1", "a/b.mp3")
        );
        assert_eq!(
            location_id("root-1", "a\\b.mp3"),
            "music-location-b607cb434e270354620db1cb7a2da220d0f9debeeb2025977343157f07a22330"
        );
        assert_ne!(
            local_item_id("root-1", "a/b.mp3"),
            local_item_id("root-2", "a/b.mp3")
        );
    }

    #[test]
    fn identity_collection_membership_and_import_keys_match_the_formula() {
        assert_eq!(local_root_identity_key("root-1"), "local-root:root-1");
        assert_eq!(
            youtube_playlist_identity_key("PL123"),
            "youtube-playlist:PL123"
        );
        assert_eq!(
            collection_id(&local_root_identity_key("root-1")),
            "music-collection-b340de7f2cec6f37f126f7933ef29463ff3bb4d1de69ae49f84adc8e044cbb2c"
        );
        assert_eq!(
            membership_id("playlist-1", "item-1").unwrap(),
            ganbaru_sync_contracts::derived_key("music-membership", &["playlist-1", "item-1"])
                .unwrap()
                .into_string()
        );
        assert_ne!(
            membership_id("playlist-1", "item-1").unwrap(),
            membership_id("item-1", "playlist-1").unwrap()
        );
        assert!(membership_id("playlist\0", "item-1").is_err());
        assert_eq!(
            import_item_id("local-file:sha256:abc"),
            "music-import-item-4ca95b8c1fb675c8ba7cc15d3accf03f303d8127c419590992ca97aad4b01ff3"
        );
        assert_eq!(youtube_item_id("dQw4w9WgXcQ"), "music-youtube-dQw4w9WgXcQ");
    }

    #[test]
    fn identity_writer_keys_use_the_prefixes_and_inputs_the_manifest_checks() {
        use ganbaru_sync::manifest::vault::music;
        let composite = [
            (&music::SIGNALS, sync_keys::SIGNALS),
            (&music::STATISTICS, sync_keys::STATISTICS),
            (&music::COLLECTION_ITEMS, sync_keys::COLLECTION_ITEMS),
            (&music::PRESET_SOUNDS, sync_keys::PRESET_SOUNDS),
            (&music::ASSIGNMENTS, sync_keys::ASSIGNMENTS),
        ];
        assert_eq!(composite.len(), sync_keys::COMPOSITE_KEY_TABLES.len());
        for (spec, table) in composite {
            let derived = spec
                .derived_key
                .expect("composite tables derive their keys");
            assert_eq!(spec.name, table.table);
            assert_eq!(derived.prefix, Some(table.prefix), "{}", table.table);
            assert_eq!(derived.key_inputs, table.columns, "{}", table.table);
        }
        let memberships = music::MEMBERSHIPS
            .derived_key
            .expect("memberships derive their keys");
        assert_eq!(memberships.prefix, Some(sync_keys::MEMBERSHIP_PREFIX));
        assert_eq!(memberships.key_inputs, ["playlist_id", "item_id"]);
    }

    #[test]
    fn identity_derived_keys_fit_the_id_limit() {
        let longest = [
            local_item_id("r", "p"),
            location_id("r", "p"),
            collection_id("c"),
            membership_id("p", "i").unwrap(),
            import_item_id("k"),
        ]
        .into_iter()
        .map(|id| id.len())
        .max()
        .unwrap_or_default();
        assert!(longest <= crate::validation::MAX_ID_BYTES);
    }

    /// Seeds every composite key table: the dense fixture covers signals, statistics, and source
    /// provenance, the migration seeds preset sounds, and one project default
    /// adds context assignments.
    async fn seeded_pool() -> sqlx::SqlitePool {
        use ganbaru_music::assignments::{
            MusicActivityPhase, MusicAssignmentBehavior, MusicAssignmentOwnerKind,
            MusicAssignmentProvenanceKind, MusicContextAssignmentDraft, MusicSoundscapeBehavior,
            replace_assignments_in_transaction,
        };
        let pool = crate::tests::pool().await;
        crate::fixtures::seed_dense_music_fixture(&pool)
            .await
            .unwrap();
        let mut transaction = pool.begin().await.unwrap();
        replace_assignments_in_transaction(
            &mut transaction,
            MusicAssignmentOwnerKind::ProjectDefault,
            "benchmark-music-project",
            vec![MusicContextAssignmentDraft {
                phase: MusicActivityPhase::Focus,
                behavior: MusicAssignmentBehavior::PauseMusic,
                playlist_id: None,
                soundscape_preset_id: None,
                soundscape_behavior: MusicSoundscapeBehavior::Inherit,
                provenance_kind: MusicAssignmentProvenanceKind::Explicit,
                provenance_id: None,
            }],
            1_700_000_000_000,
        )
        .await
        .unwrap();
        transaction.commit().await.unwrap();
        pool
    }

    /// Returns each row's stored key and the key derived from its composite columns.
    async fn stored_and_derived(
        pool: &sqlx::SqlitePool,
        table: &CompositeKeyTable,
    ) -> Vec<(String, String)> {
        let select = format!(
            "SELECT {key}, {columns} FROM {name} ORDER BY rowid",
            key = sync_keys::SYNC_KEY_COLUMN,
            columns = table.columns.join(", "),
            name = table.table,
        );
        let rows = sqlx::query(AssertSqlSafe(select))
            .fetch_all(pool)
            .await
            .unwrap();
        rows.iter()
            .map(|row| {
                let parts = (1..=table.columns.len())
                    .map(|index| row.get::<String, _>(index))
                    .collect::<Vec<_>>();
                let parts = parts.iter().map(String::as_str).collect::<Vec<_>>();
                (row.get(0), table.key(&parts).unwrap())
            })
            .collect()
    }

    #[test]
    fn identity_creatable_key_skips_only_retired_keys() {
        crate::test_support::block_on(async {
            let pool = crate::tests::pool().await;
            let base = collection_id("youtube-playlist:PLretired");
            let mut connection = pool.acquire().await.unwrap();
            assert_eq!(
                creatable_key(&mut connection, RetirableTable::Collections, base.clone())
                    .await
                    .unwrap(),
                base
            );
            for key in [base.clone(), format!("{base}-2")] {
                sqlx::query(
                    "INSERT OR IGNORE INTO sync_spaces (space_id, vault_id, created_at_ms)
                     VALUES (zeroblob(16), 'vault', 0)",
                )
                .execute(&mut *connection)
                .await
                .unwrap();
                sqlx::query(
                    "INSERT INTO sync_rows (table_id, row_key, space_id, state)
         VALUES (?, ?, (SELECT space_id FROM sync_spaces WHERE kind = 'personal'), 'tombstoned')",
                )
                .bind(i64::from(
                    ganbaru_sync::manifest::vault::music::COLLECTIONS_TABLE.0,
                ))
                .bind(&key)
                .execute(&mut *connection)
                .await
                .unwrap();
            }
            assert_eq!(
                creatable_key(&mut connection, RetirableTable::Collections, base.clone())
                    .await
                    .unwrap(),
                format!("{base}-3")
            );
            sqlx::query(
                "INSERT INTO music_source_collections
                    (id, kind, identity_key, name, youtube_playlist_id, created_at_ms, updated_at_ms)
                 VALUES (?, 'youtube-playlist', 'youtube-playlist:PLretired', 'Live', 'PLretired', 1, 1)",
            )
            .bind(format!("{base}-2"))
            .execute(&mut *connection)
            .await
            .expect_err("sync refuses a retired successor");
            let other = creatable_key(&mut connection, RetirableTable::Items, base.clone())
                .await
                .unwrap();
            assert_eq!(other, base, "retirement is per table");
        });
    }

    #[test]
    fn identity_writers_store_the_derived_key_of_every_composite_row() {
        crate::test_support::block_on(async {
            let pool = seeded_pool().await;
            for table in sync_keys::COMPOSITE_KEY_TABLES {
                let rows = stored_and_derived(&pool, &table).await;
                assert!(!rows.is_empty(), "{} has seeded rows", table.table);
                for (stored, derived) in rows {
                    assert_eq!(stored, derived, "{} key", table.table);
                }
            }
        });
    }
}
