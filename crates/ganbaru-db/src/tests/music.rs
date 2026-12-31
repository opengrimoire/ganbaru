use super::helpers::{migrated_memory_pool, unseeded_memory_pool};
use crate::run_migrations;
use sqlx::Row;

/// A vault before its first migration.
async fn empty_memory_pool() -> sqlx::SqlitePool {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    sqlx::raw_sql("PRAGMA foreign_keys=ON")
        .execute(&pool)
        .await
        .unwrap();
    pool
}

/// The migrations that a vault at version `last` has.
fn up_to(last: i64) -> sqlx::migrate::Migrator {
    sqlx::migrate::Migrator::with_migrations(
        crate::up_migrations()
            .filter(|migration| migration.version <= last)
            .cloned()
            .collect(),
    )
}

#[test]
fn repeated_migration_startup_preserves_music_data() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        sqlx::query(
            "INSERT INTO music_playlists (id, name, icon, order_key, created_at_ms, updated_at_ms)
             VALUES ('playlist-1', 'Deep focus', 'emoji:🎧', 'a0', 1, 1)",
        )
        .execute(&pool)
        .await
        .unwrap();
        let migration_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM _sqlx_migrations")
            .fetch_one(&pool)
            .await
            .unwrap();

        run_migrations(&pool).await.unwrap();

        let playlist: (String, String) =
            sqlx::query_as("SELECT name, icon FROM music_playlists WHERE id = 'playlist-1'")
                .fetch_one(&pool)
                .await
                .unwrap();
        let repeated_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM _sqlx_migrations")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(playlist, ("Deep focus".into(), "emoji:🎧".into()));
        assert_eq!(repeated_count, migration_count);
    });
}

#[test]
fn canonical_music_schema_keeps_device_paths_out_of_logical_roots() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;

        for object in [
            "music_library_items",
            "music_local_roots",
            "music_local_locations",
            "music_source_collections",
            "music_source_collection_items",
            "music_item_signals",
            "music_playlist_memberships",
            "music_item_skip_ranges",
            "music_snoozes",
            "music_listening_statistics",
            "music_recent_selections",
            "music_search_index_state",
            "music_search_fts",
            "music_search_rows",
            "idx_music_library_items_review",
            "idx_music_local_locations_root_availability",
            "idx_music_source_collection_items_order",
            "idx_music_playlist_memberships_order",
            "idx_music_playlist_memberships_break_item",
            "idx_music_playlists_order",
            "idx_music_listening_statistics_item",
            "idx_music_snoozes_active_item",
            "idx_music_recent_selections_playlist",
            "idx_music_library_items_review_deferred_until",
        ] {
            let exists: Option<i64> =
                sqlx::query_scalar("SELECT 1 FROM sqlite_schema WHERE name = ?")
                    .bind(object)
                    .fetch_optional(&pool)
                    .await
                    .unwrap();
            assert_eq!(exists, Some(1), "{object} should exist");
        }

        let root_columns = sqlx::query("SELECT name FROM pragma_table_info('music_local_roots')")
            .fetch_all(&pool)
            .await
            .unwrap()
            .into_iter()
            .map(|row| row.get::<String, _>("name"))
            .collect::<Vec<_>>();
        assert!(!root_columns.iter().any(|column| {
            column.contains("path") || column.contains("folder") || column.contains("directory")
        }));
        let item_columns = sqlx::query("SELECT name FROM pragma_table_info('music_library_items')")
            .fetch_all(&pool)
            .await
            .unwrap()
            .into_iter()
            .map(|row| row.get::<String, _>("name"))
            .collect::<Vec<_>>();
        assert!(
            item_columns
                .iter()
                .any(|column| column == "review_deferred_until_ms")
        );
    });
}

#[test]
fn canonical_music_schema_enforces_identity_membership_and_snooze_invariants() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        sqlx::query(
            "INSERT INTO music_playlists (id, name, order_key, created_at_ms, updated_at_ms)
             VALUES ('playlist-1', 'Focus', 'a0', 1700000000000, 1700000000000)",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO music_library_items
                (id, identity_key, source_kind, youtube_video_id, original_title,
                 availability, review_state, discovered_at_ms, updated_at_ms)
             VALUES
                ('item-1', 'local:item-1', 'local-file', NULL, 'Focus',
                 'available', 'unreviewed', 1700000000000, 1700000000000),
                ('item-2', 'youtube:video-2', 'youtube-video', 'video-2', 'Online',
                 'available', 'reviewed', 1700000000000, 1700000000000)",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO music_playlist_memberships
                (id, playlist_id, item_id, order_key, created_at_ms, updated_at_ms)
             VALUES ('membership-1', 'playlist-1', 'item-1', 'a0', 1700000000000, 1700000000000)",
        )
        .execute(&pool)
        .await
        .unwrap();

        let duplicate_membership = sqlx::query(
            "INSERT INTO music_playlist_memberships
                (id, playlist_id, item_id, order_key, created_at_ms, updated_at_ms)
             VALUES ('membership-2', 'playlist-1', 'item-1', 'a1', 1700000000000, 1700000000000)",
        )
        .execute(&pool)
        .await;
        assert!(duplicate_membership.is_err());

        let local_item_with_youtube_id = sqlx::query(
            "INSERT INTO music_library_items
                (id, identity_key, source_kind, youtube_video_id, discovered_at_ms, updated_at_ms)
             VALUES ('bad-item', 'local:bad', 'local-file', 'video-bad', 1700000000000, 1700000000000)",
        )
        .execute(&pool)
        .await;
        assert!(local_item_with_youtube_id.is_err());

        let playlist_snooze_without_playlist = sqlx::query(
            "INSERT INTO music_snoozes
                (id, item_id, scope, playlist_id, starts_at_ms, created_at_ms)
             VALUES ('bad-snooze', 'item-1', 'playlist', NULL, 1700000000000, 1700000000000)",
        )
        .execute(&pool)
        .await;
        assert!(playlist_snooze_without_playlist.is_err());

        let invalid_weight = sqlx::query(
            "UPDATE music_playlist_memberships SET weight = 'always' WHERE id = 'membership-1'",
        )
        .execute(&pool)
        .await;
        assert!(invalid_weight.is_err());
    });
}

#[test]
fn fresh_vaults_have_no_playlists() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;

        let playlists: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM music_playlists")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(playlists, 0);
    });
}

/// Version of the migration that layers the seeded soundscapes.
const SOUNDSCAPE_LAYERS_VERSION: i64 = 20_261_230_200_000;
/// Version of the migration that tells the layers of the seeded soundscapes apart.
const DISTINCT_LAYERS_VERSION: i64 = 20_261_230_235_500;
/// Version of the migration that quiets the leaves of the seeded forest and tiles the roof.
const QUIET_LEAVES_VERSION: i64 = 20_261_231_024_000;
/// Version of the migration that adds rare thunder to the seeded forest and removes the roof.
const RARE_THUNDER_VERSION: i64 = 20_261_231_043_000;
/// Version of the migration that removes the drops in puddles.
const NO_PUDDLES_VERSION: i64 = 20_261_231_053_000;
/// Version of the migration that adds a fire, animals, rooms, and a train.
const BEYOND_WATER_VERSION: i64 = 20_261_231_061_500;
/// Version that replaces the sounds of people and paper with recordings of real places.
const RECORDED_PLACES_VERSION: i64 = 20_261_231_070_500;
/// Version that removes those recordings.
const NO_RECORDED_PLACES_VERSION: i64 = 20_261_231_181_500;
/// Version that adds a café, and people to the library.
const PEOPLE_VERSION: i64 = 20_261_231_203_500;
/// Version that removes those people, the café, and the library.
const NO_PEOPLE_VERSION: i64 = 20_261_231_211_500;

/// The layers of a seeded soundscape as `(soundscape, level, variation)`, in order.
async fn layers_of(pool: &sqlx::SqlitePool, preset: &str) -> Vec<(String, i64, i64)> {
    sqlx::query_as(
        "SELECT soundscape_id, level_milli, variation_milli FROM music_soundscape_preset_sounds
         WHERE preset_id = ? ORDER BY order_key",
    )
    .bind(preset)
    .fetch_all(pool)
    .await
    .unwrap()
}

#[test]
fn fresh_vaults_seed_layered_soundscapes_over_every_built_in_layer() {
    super::block_on(async {
        let pool = unseeded_memory_pool().await;
        let presets: Vec<(String, i64, i64)> = sqlx::query_as(
            "SELECT p.name, p.level_milli, COUNT(*)
             FROM music_soundscape_presets p
             JOIN music_soundscape_preset_sounds s ON s.preset_id = p.id
             GROUP BY p.id ORDER BY p.name",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(
            presets,
            [
                ("Campfire", 1000, 3),
                ("Fireplace", 1000, 2),
                ("Forest morning", 1000, 3),
                ("Night train", 1000, 2),
                ("Ocean waves", 700, 2),
                ("Rain (forest)", 1576, 5),
                ("Rain (heavy)", 1000, 2),
                ("Rain (moderate)", 1000, 3),
                ("Rain (soft)", 1000, 2),
                ("Rain (window)", 1250, 3),
                ("Stream", 650, 2),
                ("Summer night", 1000, 3),
                ("Thunderstorm", 1200, 3),
            ]
            .map(|(name, level, layers)| (name.to_owned(), level, layers))
        );
        assert_eq!(
            layers_of(&pool, "preset-generated-pink-noise").await,
            [
                ("generated-rain-steady-noise".into(), 1000, 300),
                ("generated-rain-distant-noise".into(), 500, 200),
                ("generated-rain-dripping-noise".into(), 600, 300),
            ]
        );
        let state: (Option<String>, i64) = sqlx::query_as(
            "SELECT active_preset_id, desired_playing FROM music_soundscape_state WHERE singleton = 1",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(state, (None, 0));
        let mislabeled: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM music_soundscapes
             WHERE id <> coalesce('generated-' || generated_kind || '-noise', '')
                OR icon NOT LIKE 'lucide:%'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(mislabeled, 0);
        let layers: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM music_soundscapes")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(layers, 19);
        let shared_names: Vec<String> = sqlx::query_scalar(
            "SELECT s.name FROM music_soundscapes s JOIN music_soundscape_presets p ON p.name = s.name",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(shared_names, Vec::<String>::new());
        let captured: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sync_capture")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(captured, 0, "the first publication sends every row anyway");
        for sql in [
            "INSERT INTO music_soundscapes (id, source_kind, generated_kind, name, availability, created_at_ms, updated_at_ms)
             VALUES ('second-white', 'generated-noise', 'white', 'White noise', 'available', 1, 1)",
            "INSERT INTO music_soundscapes (id, source_kind, generated_kind, name, availability, created_at_ms, updated_at_ms)
             VALUES ('generated-lava-noise', 'generated-noise', 'lava', 'Lava', 'available', 1, 1)",
            "UPDATE music_soundscape_presets SET level_milli = 2001",
            "UPDATE music_soundscape_preset_sounds SET level_milli = 1001",
            "UPDATE music_soundscape_preset_sounds SET level_milli = -1",
            "UPDATE music_soundscape_preset_sounds SET variation_milli = 1001",
            "UPDATE music_soundscape_preset_sounds SET variation_milli = -1",
            "UPDATE music_soundscape_preset_sounds SET pause_seconds = 14",
            "UPDATE music_soundscape_preset_sounds SET pause_seconds = 1801",
            "UPDATE music_soundscape_preset_sounds SET order_key = ''",
        ] {
            assert!(sqlx::query(sql).execute(&pool).await.is_err(), "{sql}");
        }
    });
}

#[test]
fn layered_seeds_replace_only_the_plain_rains_nobody_changed() {
    super::block_on(async {
        let pool = empty_memory_pool().await;
        up_to(SOUNDSCAPE_LAYERS_VERSION - 1)
            .run(&pool)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO sync_spaces (space_id, vault_id, created_at_ms) VALUES (zeroblob(16), 'vault', 0);
             INSERT INTO sync_seeded_tables (table_id) VALUES (59), (60), (61);
             UPDATE music_soundscape_presets SET level_milli = 650, name = 'My rain'
             WHERE id = 'preset-generated-brown-noise';
             UPDATE music_soundscape_preset_sounds SET level_milli = 700
             WHERE preset_id = 'preset-generated-pink-noise';
             DELETE FROM music_soundscape_presets WHERE id = 'preset-generated-white-noise';
             UPDATE music_soundscape_state SET active_preset_id = 'preset-generated-brown-noise';
             INSERT INTO music_soundscapes
                 (id, source_kind, name, icon, availability, created_at_ms, updated_at_ms, version)
             VALUES ('cafe', 'local-loop', 'Café', 'lucide:coffee', 'missing', 3, 4, 5);
             INSERT INTO music_soundscape_presets
                 (id, name, icon, level_milli, created_at_ms, updated_at_ms, version)
             VALUES ('desk', 'Desk', 'lucide:moon', 1500, 3, 4, 5);
             INSERT INTO music_soundscape_preset_sounds
                 (preset_id, soundscape_id, order_key, level_milli, sync_key)
             VALUES ('desk', 'cafe', 'a0', 400, 'desk-cafe'),
                    ('desk', 'generated-white-noise', 'a1', 250, 'desk-white');
             DELETE FROM sync_capture;",
        )
        .execute(&pool)
        .await
        .unwrap();

        up_to(SOUNDSCAPE_LAYERS_VERSION).run(&pool).await.unwrap();

        // An untouched mix becomes the layered one, at the same distance from its default level.
        let soft = "preset-generated-brown-noise";
        assert_eq!(
            layers_of(&pool, soft).await,
            [
                ("generated-rain-distant-noise".into(), 1000, 250),
                ("generated-rain-leaves-noise".into(), 500, 400),
                ("generated-rain-dripping-noise".into(), 350, 300),
            ]
        );
        let upgraded: (String, i64, i64) = sqlx::query_as(
            "SELECT name, level_milli, version FROM music_soundscape_presets WHERE id = ?",
        )
        .bind(soft)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(upgraded, ("My rain".into(), 338, 2));
        let active: Option<String> =
            sqlx::query_scalar("SELECT active_preset_id FROM music_soundscape_state")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(active.as_deref(), Some(soft));

        // A changed mix, a deleted seed, and the listener's own soundscapes stay as they were.
        assert_eq!(
            layers_of(&pool, "preset-generated-pink-noise").await,
            [("generated-pink-noise".into(), 700, 0)]
        );
        let recreated: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM music_soundscape_presets WHERE id = 'preset-generated-white-noise'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(recreated, 0);
        assert_eq!(
            layers_of(&pool, "desk").await,
            [
                ("cafe".into(), 400, 0),
                ("generated-white-noise".into(), 250, 0),
            ]
        );
        let own: (String, String, String, i64, i64, i64) = sqlx::query_as(
            "SELECT name, icon, availability, created_at_ms, updated_at_ms, version
             FROM music_soundscapes WHERE id = 'cafe'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            own,
            (
                "Café".into(),
                "lucide:coffee".into(),
                "missing".into(),
                3,
                4,
                5
            )
        );

        // These tables are already published, so only what changed waits to be published: rebuilding
        // the tables captures nothing.
        let captured: Vec<(i64, i64)> = sqlx::query_as(
            "SELECT table_id, COUNT(*) FROM sync_capture GROUP BY table_id ORDER BY table_id",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        // 12 layers, 6 new soundscapes and the upgraded one, and their layers with the noise it lost.
        assert_eq!(captured, [(59, 12), (60, 7), (61, 19 + 3 + 1)]);
        let violations = sqlx::query("PRAGMA foreign_key_check")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert!(violations.is_empty());
    });
}

#[test]
fn distinct_layers_change_only_the_seeded_mixes_and_names_nobody_changed() {
    super::block_on(async {
        let pool = empty_memory_pool().await;
        up_to(DISTINCT_LAYERS_VERSION - 1).run(&pool).await.unwrap();
        sqlx::raw_sql(
            "INSERT INTO sync_spaces (space_id, vault_id, created_at_ms) VALUES (zeroblob(16), 'vault', 0);
             INSERT INTO sync_seeded_tables (table_id) VALUES (59), (60), (61);
             UPDATE music_soundscapes SET name = 'Drip' WHERE generated_kind = 'rain-dripping';
             UPDATE music_soundscape_presets SET level_milli = 325, name = 'My rain'
             WHERE id = 'preset-generated-brown-noise';
             UPDATE music_soundscape_preset_sounds SET variation_milli = 0
             WHERE preset_id = 'preset-generated-pink-noise'
               AND soundscape_id = 'generated-rain-steady-noise';
             DELETE FROM music_soundscape_preset_sounds
             WHERE preset_id = 'preset-generated-white-noise' AND soundscape_id = 'generated-wind-noise';
             INSERT INTO music_soundscape_preset_sounds
                 (preset_id, soundscape_id, order_key, level_milli, sync_key)
             VALUES ('preset-generated-rain-forest', 'generated-stream-noise', 'c005', 400, 'forest-stream');
             DELETE FROM music_soundscape_presets WHERE id = 'preset-generated-rain-roof';
             DELETE FROM sync_capture;",
        )
        .execute(&pool)
        .await
        .unwrap();

        up_to(DISTINCT_LAYERS_VERSION).run(&pool).await.unwrap();

        // An untouched mix moves on, at the same distance from its default level.
        let soft = "preset-generated-brown-noise";
        assert_eq!(
            layers_of(&pool, soft).await,
            [
                ("generated-rain-distant-noise".into(), 700, 250),
                ("generated-rain-dripping-noise".into(), 1000, 300),
            ]
        );
        let upgraded: (String, i64, i64) = sqlx::query_as(
            "SELECT name, level_milli, version FROM music_soundscape_presets WHERE id = ?",
        )
        .bind(soft)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(upgraded, ("My rain".into(), 500, 3));

        // A mix with another variation, one layer less, or one layer more belongs to the listener.
        for (preset, layers, level) in [
            ("preset-generated-pink-noise", 4, 800),
            ("preset-generated-white-noise", 3, 1250),
            ("preset-generated-rain-forest", 5, 900),
        ] {
            assert_eq!(layers_of(&pool, preset).await.len(), layers, "{preset}");
            let kept: i64 =
                sqlx::query_scalar("SELECT level_milli FROM music_soundscape_presets WHERE id = ?")
                    .bind(preset)
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            assert_eq!(kept, level, "{preset}");
        }
        let names: Vec<String> = sqlx::query_scalar(
            "SELECT name FROM music_soundscapes
             WHERE generated_kind IN ('rain-dripping', 'rain-leaves', 'thunder') ORDER BY name",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(names, ["Drip", "Drops on leaves", "Thunder"]);

        // 9 of the 10 new names, the 3 untouched mixes, and their layers that changed or left:
        // 3 in the soft rain, 3 at the window, and 1 in the thunderstorm.
        let captured: Vec<(i64, i64)> = sqlx::query_as(
            "SELECT table_id, COUNT(*) FROM sync_capture GROUP BY table_id ORDER BY table_id",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(captured, [(59, 9), (60, 3), (61, 3 + 3 + 1)]);
    });
}

#[test]
fn the_seeded_forest_quiets_its_leaves_unless_somebody_changed_it() {
    super::block_on(async {
        let forest = "preset-generated-rain-forest";
        // Nothing changed, another level, another order, and one layer less.
        for (change, moves_on) in [
            ("", true),
            (
                "UPDATE music_soundscape_presets SET level_milli = 600, name = 'My forest'",
                true,
            ),
            (
                "UPDATE music_soundscape_preset_sounds SET level_milli = 900
                 WHERE soundscape_id = 'generated-rain-leaves-noise'",
                false,
            ),
            (
                "UPDATE music_soundscape_preset_sounds SET order_key = 'c009'
                 WHERE soundscape_id = 'generated-rain-leaves-noise'",
                false,
            ),
            (
                "DELETE FROM music_soundscape_preset_sounds
                 WHERE soundscape_id = 'generated-rain-distant-noise'",
                false,
            ),
            ("DELETE FROM music_soundscape_presets", false),
        ] {
            let pool = empty_memory_pool().await;
            up_to(QUIET_LEAVES_VERSION - 1).run(&pool).await.unwrap();
            for sql in [
                "INSERT INTO sync_spaces (space_id, vault_id, created_at_ms) VALUES (zeroblob(16), 'vault', 0);
                 INSERT INTO sync_seeded_tables (table_id) VALUES (59), (60), (61)",
                change,
                "DELETE FROM sync_capture",
            ] {
                sqlx::raw_sql(sql).execute(&pool).await.unwrap();
            }
            let before = layers_of(&pool, forest).await;
            let level = "SELECT level_milli FROM music_soundscape_presets WHERE id = ?";
            let level_before: Option<i64> = sqlx::query_scalar(level)
                .bind(forest)
                .fetch_optional(&pool)
                .await
                .unwrap();

            up_to(QUIET_LEAVES_VERSION).run(&pool).await.unwrap();

            let after = layers_of(&pool, forest).await;
            let captured: Vec<(i64, i64)> = sqlx::query_as(
                "SELECT table_id, COUNT(*) FROM sync_capture GROUP BY table_id ORDER BY table_id",
            )
            .fetch_all(&pool)
            .await
            .unwrap();
            if moves_on {
                assert_eq!(
                    after,
                    [
                        ("generated-rain-steady-noise".into(), 500, 300),
                        ("generated-rain-distant-noise".into(), 500, 250),
                        ("generated-rain-leaves-noise".into(), 1000, 400),
                        ("generated-wind-noise".into(), 300, 500),
                    ],
                    "{change}"
                );
                assert_eq!(captured, [(59, 1), (60, 1), (61, 4)], "{change}");
            } else {
                assert_eq!(after, before, "{change}");
                assert_eq!(captured, [(59, 1)], "{change}");
            }
            let level_after: Option<i64> = sqlx::query_scalar(level)
                .bind(forest)
                .fetch_optional(&pool)
                .await
                .unwrap();
            assert_eq!(level_after, level_before, "{change}");
        }
    });
}

#[test]
fn the_roof_is_named_for_its_tiles_unless_somebody_renamed_it() {
    super::block_on(async {
        for (name, expected) in [
            ("Drops on a tin roof", "Drops on roof tiles"),
            ("Attic", "Attic"),
        ] {
            let pool = empty_memory_pool().await;
            up_to(QUIET_LEAVES_VERSION - 1).run(&pool).await.unwrap();
            sqlx::query("UPDATE music_soundscapes SET name = ? WHERE generated_kind = 'rain-roof'")
                .bind(name)
                .execute(&pool)
                .await
                .unwrap();
            up_to(QUIET_LEAVES_VERSION).run(&pool).await.unwrap();
            let renamed: String = sqlx::query_scalar(
                "SELECT name FROM music_soundscapes WHERE generated_kind = 'rain-roof'",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(renamed, expected);
        }
    });
}

/// A vault that already publishes its Music rows, right before the migration `version`.
async fn publishing_pool_before(version: i64, changes: &str) -> sqlx::SqlitePool {
    let pool = empty_memory_pool().await;
    up_to(version - 1).run(&pool).await.unwrap();
    for sql in [
        "INSERT INTO sync_spaces (space_id, vault_id, created_at_ms) VALUES (zeroblob(16), 'vault', 0);
         INSERT INTO sync_seeded_tables (table_id) VALUES (59), (60), (61)",
        changes,
        "DELETE FROM sync_capture",
    ] {
        sqlx::raw_sql(sqlx::AssertSqlSafe(sql)).execute(&pool).await.unwrap();
    }
    pool
}

#[test]
fn the_seeded_forest_gets_rare_thunder_unless_somebody_changed_it() {
    super::block_on(async {
        let forest = "preset-generated-rain-forest";
        for (change, level) in [
            ("", Some(1576)),
            (
                "UPDATE music_soundscape_presets SET level_milli = 1800, name = 'My forest'",
                Some(2000),
            ),
            (
                "UPDATE music_soundscape_preset_sounds SET level_milli = 400
                 WHERE soundscape_id = 'generated-wind-noise'",
                None,
            ),
            (
                "DELETE FROM music_soundscape_preset_sounds
                 WHERE soundscape_id = 'generated-wind-noise'",
                None,
            ),
            ("DELETE FROM music_soundscape_presets", None),
        ] {
            let pool = publishing_pool_before(RARE_THUNDER_VERSION, change).await;
            let before = layers_of(&pool, forest).await;
            up_to(RARE_THUNDER_VERSION).run(&pool).await.unwrap();

            let after = layers_of(&pool, forest).await;
            let thunder: Option<(i64, i64)> = sqlx::query_as(
                "SELECT s.pause_seconds, p.level_milli
                 FROM music_soundscape_preset_sounds s
                 JOIN music_soundscape_presets p ON p.id = s.preset_id
                 WHERE p.id = ? AND s.soundscape_id = 'generated-thunder-noise'",
            )
            .bind(forest)
            .fetch_optional(&pool)
            .await
            .unwrap();
            assert_eq!(thunder, level.map(|level| (600, level)), "{change}");
            let kept = before.len();
            assert_eq!(after[..kept], before, "{change}");
            assert_eq!(after.len(), kept + usize::from(level.is_some()), "{change}");
            let captured: Vec<i64> = sqlx::query_scalar(
                "SELECT c.mask FROM sync_capture c
                 JOIN music_soundscape_preset_sounds s ON s.sync_key = c.row_key
                 WHERE c.table_id = 61",
            )
            .fetch_all(&pool)
            .await
            .unwrap();
            assert_eq!(captured, level.map(|_| 63).into_iter().collect::<Vec<_>>());
        }
    });
}

#[test]
fn the_roof_goes_away_but_a_soundscape_rebuilt_around_other_sounds_stays() {
    super::block_on(async {
        let roof = "preset-generated-rain-roof";
        let add = |preset: &str, sound: &str, key: &str| {
            format!(
                "INSERT INTO music_soundscape_preset_sounds
                    (preset_id, soundscape_id, order_key, level_milli, variation_milli, sync_key)
                 VALUES ('{preset}', '{sound}', 'c008', 700, 100, '{key}');"
            )
        };
        let play = |preset: &str| {
            format!(
                "UPDATE music_soundscape_state SET active_preset_id = '{preset}', desired_playing = 1;"
            )
        };
        let own =
            "INSERT INTO music_soundscape_presets (id, name, icon, created_at_ms, updated_at_ms)
                   VALUES ('own', 'Attic', 'lucide:house', 1, 1);";
        let tiles = "generated-rain-roof-noise";
        let removed = Vec::<(String, i64, i64)>::new();
        for (changes, preset, layers, playing) in [
            (play(roof), roof, removed.clone(), (None, 0)),
            (
                add(roof, "generated-wind-noise", "k1") + &play(roof),
                roof,
                vec![
                    ("generated-rain-distant-noise".into(), 250, 250),
                    ("generated-wind-noise".into(), 700, 100),
                ],
                (Some(roof.to_owned()), 1),
            ),
            (
                own.to_owned() + &add("own", tiles, "k1") + &play("own"),
                "own",
                removed,
                (Some("own".to_owned()), 0),
            ),
            (
                own.to_owned()
                    + &add("own", tiles, "k1")
                    + &add("own", "generated-wind-noise", "k2")
                    + &play("own"),
                "own",
                vec![("generated-wind-noise".into(), 700, 100)],
                (Some("own".to_owned()), 1),
            ),
        ] {
            let pool = publishing_pool_before(RARE_THUNDER_VERSION, &changes).await;
            up_to(RARE_THUNDER_VERSION).run(&pool).await.unwrap();
            assert_eq!(layers_of(&pool, preset).await, layers, "{changes}");
            let state: (Option<String>, i64) = sqlx::query_as(
                "SELECT active_preset_id, desired_playing FROM music_soundscape_state",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(state, playing, "{changes}");
            let roof_left: i64 = sqlx::query_scalar(
                "SELECT (SELECT COUNT(*) FROM music_soundscapes WHERE generated_kind = 'rain-roof')
                      + (SELECT COUNT(*) FROM music_soundscape_presets p WHERE id = ?1
                         AND NOT EXISTS (SELECT 1 FROM music_soundscape_preset_sounds
                                         WHERE preset_id = p.id))",
            )
            .bind(roof)
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(roof_left, 0, "{changes}");
            let deletions: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM sync_capture WHERE table_id = 59 AND deleted = 1",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(deletions, 1, "other devices lose the roof too");
        }
    });
}

#[test]
fn the_drops_in_puddles_leave_every_soundscape_that_has_them() {
    super::block_on(async {
        let puddles = "generated-rain-puddles-noise";
        let wind = "generated-wind-noise";
        for (sounds, left, playing) in [
            (vec![puddles, wind], vec![(wind.to_owned(), 700, 100)], 1),
            (vec![puddles], vec![], 0),
        ] {
            let mut changes =
                "INSERT INTO music_soundscape_presets (id, name, icon, created_at_ms, updated_at_ms)
                 VALUES ('own', 'Yard', 'lucide:house', 1, 1);
                 UPDATE music_soundscape_state SET active_preset_id = 'own', desired_playing = 1;"
                    .to_owned();
            for (index, sound) in sounds.iter().enumerate() {
                changes += &format!(
                    "INSERT INTO music_soundscape_preset_sounds
                        (preset_id, soundscape_id, order_key, level_milli, variation_milli, sync_key)
                     VALUES ('own', '{sound}', 'c00{index}', 700, 100, 'k{index}');"
                );
            }
            let pool = publishing_pool_before(NO_PUDDLES_VERSION, &changes).await;
            up_to(NO_PUDDLES_VERSION).run(&pool).await.unwrap();
            assert_eq!(layers_of(&pool, "own").await, left);
            let state: (Option<String>, i64) = sqlx::query_as(
                "SELECT active_preset_id, desired_playing FROM music_soundscape_state",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(state, (Some("own".to_owned()), playing));
            let deletions: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM sync_capture
                 WHERE deleted = 1 AND row_key IN ('k0', 'generated-rain-puddles-noise')",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(deletions, 2, "other devices lose the sound too");
        }
    });
}

#[test]
fn sounds_beyond_water_join_a_vault_without_touching_its_own_soundscapes() {
    super::block_on(async {
        let own = |sql: &str| sqlx::AssertSqlSafe(sql.to_owned());
        let pool = publishing_pool_before(
            BEYOND_WATER_VERSION,
            "UPDATE music_soundscape_presets SET name = 'My storm', level_milli = 900
             WHERE id = 'preset-generated-thunderstorm';
             UPDATE music_soundscape_state SET active_preset_id = 'preset-generated-thunderstorm';
             INSERT INTO music_soundscapes
                 (id, source_kind, name, icon, availability, created_at_ms, updated_at_ms, version)
             VALUES ('cafe', 'local-loop', 'Café', 'lucide:coffee', 'missing', 3, 4, 5);
             INSERT INTO music_soundscape_presets
                 (id, name, icon, level_milli, created_at_ms, updated_at_ms, version)
             VALUES ('desk', 'Desk', 'lucide:moon', 1500, 3, 4, 5);
             INSERT INTO music_soundscape_preset_sounds
                 (preset_id, soundscape_id, order_key, level_milli, variation_milli, pause_seconds, sync_key)
             VALUES ('desk', 'cafe', 'a0', 400, 100, 30, 'desk-cafe'),
                    ('desk', 'generated-thunder-noise', 'a1', 250, 200, 900, 'desk-thunder');",
        )
        .await;
        let stored = "SELECT group_concat(line, char(10)) FROM (
                 SELECT 'sound|' || id || '|' || source_kind || '|' || coalesce(generated_kind, '') || '|'
                     || name || '|' || icon || '|' || availability || '|' || version || '|'
                     || created_at_ms || '|' || updated_at_ms AS line
                 FROM music_soundscapes WHERE created_at_ms <> 1798697700000
                 UNION ALL
                 SELECT 'preset|' || id || '|' || name || '|' || level_milli || '|' || version
                 FROM music_soundscape_presets WHERE created_at_ms <> 1798697700000
                 UNION ALL
                 SELECT 'layer|' || preset_id || '|' || soundscape_id || '|' || sync_key || '|'
                     || order_key || '|' || level_milli || '|' || variation_milli || '|' || pause_seconds
                 FROM music_soundscape_preset_sounds WHERE preset_id IN
                     (SELECT id FROM music_soundscape_presets WHERE created_at_ms <> 1798697700000)
                 UNION ALL
                 SELECT 'active|' || coalesce(active_preset_id, '') FROM music_soundscape_state
                 ORDER BY line)";
        let before: String = sqlx::query_scalar(own(stored))
            .fetch_one(&pool)
            .await
            .unwrap();
        up_to(BEYOND_WATER_VERSION).run(&pool).await.unwrap();
        let after: String = sqlx::query_scalar(own(stored))
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(before, after);

        let published: Vec<(i64, i64, i64)> = sqlx::query_as(
            "SELECT table_id, COUNT(*), SUM(created) FROM sync_capture WHERE deleted = 0
             GROUP BY table_id ORDER BY table_id",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(published, [(59, 11, 11), (60, 7, 7), (61, 20, 20)]);
        let deleted: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM sync_capture WHERE deleted = 1")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(deleted, 0);

        sqlx::raw_sql("DELETE FROM sync_capture; DELETE FROM music_soundscapes WHERE id = 'cafe';")
            .execute(&pool)
            .await
            .unwrap();
        let removed: Vec<(i64, String)> = sqlx::query_as(
            "SELECT table_id, row_key FROM sync_capture WHERE deleted = 1 ORDER BY table_id",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(
            removed,
            [(59, "cafe".to_owned()), (61, "desk-cafe".to_owned())],
            "the new tables still cascade and capture"
        );
    });
}

#[test]
fn recorded_places_replace_the_sounds_of_people_and_paper() {
    super::block_on(async {
        let (cafe, library) = ("preset-generated-coffee-shop", "preset-generated-library");
        let air = "generated-ventilation-noise";
        let own =
            "INSERT INTO music_soundscape_presets (id, name, icon, created_at_ms, updated_at_ms)
                   VALUES ('own', 'Desk', 'lucide:house', 1, 1);
                   UPDATE music_soundscape_state SET active_preset_id = 'own', desired_playing = 1;
                   INSERT INTO music_soundscape_preset_sounds
                       (preset_id, soundscape_id, order_key, level_milli, variation_milli, sync_key)
                   VALUES ('own', 'generated-pencil-noise', 'a0', 700, 100, 'own-pencil')";
        let with_wind =
            format!("{own}, ('own', 'generated-wind-noise', 'a1', 600, 100, 'own-wind');");
        let louder = "UPDATE music_soundscape_preset_sounds SET level_milli = 400
                      WHERE soundscape_id = 'generated-ventilation-noise';
                      UPDATE music_soundscape_presets SET level_milli = 1500;";
        let rebuilt = "DELETE FROM music_soundscape_preset_sounds
                       WHERE preset_id = 'preset-generated-library'
                         AND soundscape_id <> 'generated-ventilation-noise';";
        let layer = |id: &str, level: i64, variation: i64| (id.to_owned(), level, variation);
        for (changes, preset, layers, level, playing) in [
            ("", cafe, vec![layer("bundled-cafe", 1000, 250)], 1000, 0),
            (
                "",
                library,
                vec![
                    layer("bundled-reading-room", 1000, 250),
                    layer(air, 250, 150),
                ],
                1200,
                0,
            ),
            (
                louder,
                cafe,
                vec![layer("bundled-cafe", 1000, 250), layer(air, 400, 100)],
                1500,
                0,
            ),
            (
                louder,
                library,
                vec![
                    layer("bundled-reading-room", 1000, 250),
                    layer(air, 400, 150),
                ],
                1500,
                0,
            ),
            (rebuilt, library, vec![layer(air, 700, 150)], 1400, 0),
            (
                with_wind.as_str(),
                "own",
                vec![layer("generated-wind-noise", 600, 100)],
                500,
                1,
            ),
            (own, "own", vec![], 500, 0),
        ] {
            let pool = publishing_pool_before(RECORDED_PLACES_VERSION, changes).await;
            up_to(RECORDED_PLACES_VERSION).run(&pool).await.unwrap();
            assert_eq!(layers_of(&pool, preset).await, layers, "{changes}");
            let state: (i64, i64) = sqlx::query_as(
                "SELECT p.level_milli, s.desired_playing
                 FROM music_soundscape_presets p, music_soundscape_state s WHERE p.id = ?",
            )
            .bind(preset)
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(state, (level, playing), "{changes}");
            let published: (i64, i64) = sqlx::query_as(
                "SELECT count(*) FILTER (WHERE deleted = 1), count(*) FILTER (WHERE created = 1)
                 FROM sync_capture WHERE table_id = 59",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(published, (5, 2), "other devices get the same sounds");
        }
    });
}

#[test]
fn the_recorded_places_go_away_and_the_library_keeps_its_air() {
    super::block_on(async {
        let (cafe, library) = ("preset-generated-coffee-shop", "preset-generated-library");
        let (air, wind) = ("generated-ventilation-noise", "generated-wind-noise");
        let play = |preset: &str| {
            format!(
                "UPDATE music_soundscape_state SET active_preset_id = '{preset}', desired_playing = 1;"
            )
        };
        let add = |preset: &str, sounds: &[&str]| {
            let rows: String = sounds
                .iter()
                .enumerate()
                .map(|(index, sound)| {
                    format!(
                        "INSERT INTO music_soundscape_preset_sounds
                            (preset_id, soundscape_id, order_key, level_milli, variation_milli, sync_key)
                         VALUES ('{preset}', '{sound}', 'c01{index}', 700, 100, 'own-{sound}');"
                    )
                })
                .collect();
            rows + &play(preset)
        };
        let desk =
            "INSERT INTO music_soundscape_presets (id, name, icon, created_at_ms, updated_at_ms)
                    VALUES ('own', 'Desk', 'lucide:house', 1, 1);";
        let quieter = "UPDATE music_soundscape_presets SET level_milli = 600;";
        let louder_air = "UPDATE music_soundscape_preset_sounds SET level_milli = 400
                          WHERE soundscape_id = 'generated-ventilation-noise';";
        let layer = |id: &str, level: i64, variation: i64| (id.to_owned(), level, variation);
        let active = |preset: &str| Some(preset.to_owned());
        for (changes, preset, layers, level, state) in [
            (play(cafe), cafe, vec![], None, (None, 0)),
            (
                add(cafe, &[wind]),
                cafe,
                vec![layer(wind, 700, 100)],
                Some(1000),
                (active(cafe), 1),
            ),
            (
                play(library),
                library,
                vec![layer(air, 1000, 150)],
                Some(800),
                (active(library), 1),
            ),
            (
                quieter.to_owned(),
                library,
                vec![layer(air, 1000, 150)],
                Some(600),
                (None, 0),
            ),
            (
                louder_air.to_owned(),
                library,
                vec![layer(air, 400, 150)],
                Some(1200),
                (None, 0),
            ),
            (
                add(library, &[wind]),
                library,
                vec![layer(air, 250, 150), layer(wind, 700, 100)],
                Some(1200),
                (active(library), 1),
            ),
            (
                desk.to_owned() + &add("own", &["bundled-cafe", wind]),
                "own",
                vec![layer(wind, 700, 100)],
                Some(500),
                (active("own"), 1),
            ),
            (
                desk.to_owned() + &add("own", &["bundled-cafe", "bundled-reading-room"]),
                "own",
                vec![],
                Some(500),
                (active("own"), 0),
            ),
        ] {
            let pool = publishing_pool_before(NO_RECORDED_PLACES_VERSION, &changes).await;
            up_to(NO_RECORDED_PLACES_VERSION).run(&pool).await.unwrap();
            assert_eq!(layers_of(&pool, preset).await, layers, "{changes}");
            let stored: Option<i64> =
                sqlx::query_scalar("SELECT level_milli FROM music_soundscape_presets WHERE id = ?")
                    .bind(preset)
                    .fetch_optional(&pool)
                    .await
                    .unwrap();
            assert_eq!(stored, level, "{changes}");
            let playing: (Option<String>, i64) = sqlx::query_as(
                "SELECT active_preset_id, desired_playing FROM music_soundscape_state",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(playing, state, "{changes}");
            let deletions: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM sync_capture WHERE table_id = 59 AND deleted = 1",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(deletions, 2, "other devices lose the recordings too");
        }
    });
}

#[test]
fn people_join_an_empty_library_and_a_cafe_without_touching_changed_soundscapes() {
    super::block_on(async {
        let (cafe, library) = ("preset-generated-cafe", "preset-generated-library");
        let (air, wind) = ("generated-ventilation-noise", "generated-wind-noise");
        let layer = |id: &str, level: i64, variation: i64| (id.to_owned(), level, variation);
        let readers = vec![
            layer(air, 1000, 150),
            layer("generated-page-turns-noise", 350, 250),
            layer("generated-footsteps-noise", 700, 250),
        ];
        let own =
            "INSERT INTO music_soundscapes
                 (id, source_kind, name, icon, availability, created_at_ms, updated_at_ms, version)
             VALUES ('rain', 'local-loop', 'Rain', 'lucide:coffee', 'missing', 3, 4, 5);
             INSERT INTO music_soundscape_presets (id, name, icon, created_at_ms, updated_at_ms)
             VALUES ('own', 'Desk', 'lucide:house', 1, 1);
             INSERT INTO music_soundscape_preset_sounds
                 (preset_id, soundscape_id, order_key, level_milli, variation_milli, pause_seconds, sync_key)
             VALUES ('own', 'rain', 'a0', 400, 100, 900, 'own-rain');";
        for (changes, preset, layers, level, published) in [
            (
                "",
                cafe,
                vec![
                    layer("generated-conversation-noise", 1000, 250),
                    layer("generated-tableware-noise", 500, 300),
                    layer(air, 250, 100),
                ],
                Some(1350),
                5,
            ),
            ("", library, readers.clone(), Some(1700), 5),
            (
                "UPDATE music_soundscape_presets SET name = 'Archive', level_milli = 1200;",
                library,
                readers,
                Some(2000),
                5,
            ),
            (
                "UPDATE music_soundscape_preset_sounds SET level_milli = 400
                 WHERE soundscape_id = 'generated-ventilation-noise';",
                library,
                vec![layer(air, 400, 150)],
                Some(800),
                3,
            ),
            (
                "INSERT INTO music_soundscape_preset_sounds
                     (preset_id, soundscape_id, order_key, level_milli, variation_milli, sync_key)
                 VALUES ('preset-generated-library', 'generated-wind-noise', 'c010', 700, 100, 'k');",
                library,
                vec![layer(air, 1000, 150), layer(wind, 700, 100)],
                Some(800),
                3,
            ),
            (
                "DELETE FROM music_soundscape_presets WHERE id = 'preset-generated-library';",
                library,
                vec![],
                None,
                3,
            ),
            (own, "own", vec![layer("rain", 400, 100)], Some(500), 5),
        ] {
            let pool = publishing_pool_before(PEOPLE_VERSION, changes).await;
            up_to(PEOPLE_VERSION).run(&pool).await.unwrap();
            assert_eq!(layers_of(&pool, preset).await, layers, "{changes}");
            let stored: Option<i64> =
                sqlx::query_scalar("SELECT level_milli FROM music_soundscape_presets WHERE id = ?")
                    .bind(preset)
                    .fetch_optional(&pool)
                    .await
                    .unwrap();
            assert_eq!(stored, level, "{changes}");
            let captured: Vec<(i64, i64, i64)> = sqlx::query_as(
                "SELECT table_id, SUM(created), SUM(deleted) FROM sync_capture
                 GROUP BY table_id ORDER BY table_id",
            )
            .fetch_all(&pool)
            .await
            .unwrap();
            assert_eq!(
                captured,
                [(59, 4, 0), (60, 1, 0), (61, published, 0)],
                "other devices get only the new sounds: {changes}"
            );

            sqlx::raw_sql(
                "DELETE FROM sync_capture;
                 DELETE FROM music_soundscapes WHERE id = 'generated-tableware-noise';",
            )
            .execute(&pool)
            .await
            .unwrap();
            let removed: Vec<i64> = sqlx::query_scalar(
                "SELECT table_id FROM sync_capture WHERE deleted = 1 ORDER BY table_id",
            )
            .fetch_all(&pool)
            .await
            .unwrap();
            assert_eq!(
                removed,
                [59, 61],
                "the new tables still cascade and capture"
            );
        }
    });
}

#[test]
fn the_cafe_and_the_library_go_away_with_their_people_and_the_air_stays_a_layer() {
    super::block_on(async {
        let (cafe, library) = ("preset-generated-cafe", "preset-generated-library");
        let (talk, air, wind) = (
            "generated-conversation-noise",
            "generated-ventilation-noise",
            "generated-wind-noise",
        );
        let play = |preset: &str| {
            format!(
                "UPDATE music_soundscape_state SET active_preset_id = '{preset}', desired_playing = 1;"
            )
        };
        let add = |preset: &str, sounds: &[&str]| {
            let rows: String = sounds
                .iter()
                .enumerate()
                .map(|(index, sound)| {
                    format!(
                        "INSERT INTO music_soundscape_preset_sounds
                            (preset_id, soundscape_id, order_key, level_milli, variation_milli, sync_key)
                         VALUES ('{preset}', '{sound}', 'c01{index}', 700, 100, 'own-{sound}');"
                    )
                })
                .collect();
            rows + &play(preset)
        };
        let desk =
            "INSERT INTO music_soundscape_presets (id, name, icon, created_at_ms, updated_at_ms)
                    VALUES ('own', 'Desk', 'lucide:house', 1, 1);";
        let only_air = "DELETE FROM music_soundscape_preset_sounds
                        WHERE preset_id = 'preset-generated-library'
                          AND soundscape_id <> 'generated-ventilation-noise';";
        let layer = |id: &str, level: i64, variation: i64| (id.to_owned(), level, variation);
        let active = |preset: &str| Some(preset.to_owned());
        // The changes, the soundscape to look at, its layers and version afterwards, what plays, and
        // how many soundscapes go away.
        for (changes, preset, layers, version, state, removed) in [
            (play(cafe), cafe, vec![], None, (None, 0), 2),
            (play(library), library, vec![], None, (None, 0), 2),
            (
                only_air.to_owned() + &play(library),
                library,
                vec![],
                None,
                (None, 0),
                2,
            ),
            (
                add(cafe, &[wind]),
                cafe,
                vec![layer(air, 250, 100), layer(wind, 700, 100)],
                Some(2),
                (active(cafe), 1),
                1,
            ),
            (
                desk.to_owned() + &add("own", &[talk, air]),
                "own",
                vec![layer(air, 700, 100)],
                Some(2),
                (active("own"), 1),
                2,
            ),
            (
                desk.to_owned() + &add("own", &[talk]),
                "own",
                vec![],
                Some(2),
                (active("own"), 0),
                2,
            ),
            (
                desk.to_owned() + &add("own", &[air, wind]),
                "own",
                vec![layer(air, 700, 100), layer(wind, 700, 100)],
                Some(1),
                (active("own"), 1),
                2,
            ),
        ] {
            let pool = publishing_pool_before(NO_PEOPLE_VERSION, &changes).await;
            up_to(NO_PEOPLE_VERSION).run(&pool).await.unwrap();
            assert_eq!(layers_of(&pool, preset).await, layers, "{changes}");
            let stored: Option<i64> =
                sqlx::query_scalar("SELECT version FROM music_soundscape_presets WHERE id = ?")
                    .bind(preset)
                    .fetch_optional(&pool)
                    .await
                    .unwrap();
            assert_eq!(stored, version, "{changes}");
            let playing: (Option<String>, i64) = sqlx::query_as(
                "SELECT active_preset_id, desired_playing FROM music_soundscape_state",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(playing, state, "{changes}");
            let air_layers: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM music_soundscapes WHERE id = 'generated-ventilation-noise'",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(air_layers, 1);
            let deletions: (i64, i64) = sqlx::query_as(
                "SELECT COALESCE(SUM(table_id = 59), 0), COALESCE(SUM(table_id = 60), 0)
                 FROM sync_capture WHERE deleted = 1",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(
                deletions,
                (4, removed),
                "other devices lose them too: {changes}"
            );
        }
    });
}

#[test]
fn deleting_a_break_item_keeps_its_range_and_deleting_a_preset_clears_it() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        sqlx::raw_sql(
            "INSERT INTO music_library_items
                (id, identity_key, source_kind, availability, review_state, discovered_at_ms, updated_at_ms)
             VALUES ('item-1', 'local:1', 'local-file', 'available', 'reviewed', 1, 1),
                    ('item-2', 'local:2', 'local-file', 'available', 'reviewed', 1, 1);
             INSERT INTO music_playlists (id, name, order_key, created_at_ms, updated_at_ms)
             VALUES ('playlist-1', 'Playlist', 'a0', 1, 1);
             INSERT INTO music_playlist_memberships
                (id, playlist_id, item_id, order_key, break_item_id, break_start_ms, break_end_ms,
                 created_at_ms, updated_at_ms)
             VALUES ('membership-1', 'playlist-1', 'item-1', 'a0', 'item-2', 1000, 2000, 1, 1);
             UPDATE music_soundscape_state SET active_preset_id = 'preset-generated-pink-noise';
             DELETE FROM music_library_items WHERE id = 'item-2';
             DELETE FROM music_soundscape_presets WHERE id = 'preset-generated-pink-noise';",
        )
        .execute(&pool)
        .await
        .unwrap();

        let cleared: (Option<String>, Option<i64>) = sqlx::query_as(
            "SELECT break_item_id, break_start_ms FROM music_playlist_memberships
             WHERE id = 'membership-1'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(cleared, (None, Some(1000)));
        let active: Option<String> = sqlx::query_scalar(
            "SELECT active_preset_id FROM music_soundscape_state WHERE singleton = 1",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(active, None);
        let orphaned_sounds: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM music_soundscape_preset_sounds
             WHERE preset_id = 'preset-generated-pink-noise'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(orphaned_sounds, 0);
    });
}

#[test]
fn music_sync_shape_rejects_missing_keys_bad_ranges_and_extra_skips() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        sqlx::raw_sql(
            "INSERT INTO music_library_items
                (id, identity_key, source_kind, availability, review_state, discovered_at_ms, updated_at_ms)
             VALUES ('item-1', 'local:1', 'local-file', 'available', 'reviewed', 1, 1);
             INSERT INTO music_playlists (id, name, order_key, created_at_ms, updated_at_ms)
             VALUES ('p', 'P', 'a0', 1, 1);
             INSERT INTO music_playlist_memberships
                (id, playlist_id, item_id, order_key, created_at_ms, updated_at_ms)
             VALUES ('m', 'p', 'item-1', 'a0', 1, 1);
             INSERT INTO music_listening_statistics
                (device_id, item_id, play_count, updated_at_ms, sync_key)
             VALUES ('device-a', 'item-1', 2, 1, 'statistics-a'), ('device-b', 'item-1', 3, 1, 'statistics-b');",
        )
        .execute(&pool)
        .await
        .unwrap();

        for sql in [
            "INSERT INTO music_playlists (id, name, created_at_ms, updated_at_ms) VALUES ('q', 'Q', 1, 1)",
            "UPDATE music_playlists SET order_key = '' WHERE id = 'p'",
            "INSERT INTO music_playlist_memberships (id, playlist_id, item_id, created_at_ms, updated_at_ms)
             VALUES ('n', 'p', 'item-1', 1, 1)",
            "UPDATE music_playlist_memberships SET order_key = '' WHERE id = 'm'",
            "UPDATE music_playlist_memberships SET volume_milli = 1001",
            "UPDATE music_playlist_memberships SET rate_milli = 249",
            "UPDATE music_playlist_memberships SET break_start_ms = 10, break_end_ms = 5",
            "UPDATE music_playlist_memberships SET break_rate_milli = 2001",
            "INSERT INTO music_item_skip_ranges (item_id, ordinal, start_ms, end_ms)
             VALUES ('item-1', 64, 0, 1)",
            "INSERT INTO music_item_skip_ranges (item_id, ordinal, start_ms, end_ms)
             VALUES ('item-1', 0, -1, 5)",
            "INSERT INTO music_listening_statistics (device_id, item_id, updated_at_ms, sync_key)
             VALUES (' ', 'item-1', 1, 'statistics-blank')",
            "INSERT INTO music_item_signals (item_id, signal, created_at_ms)
             VALUES ('item-1', 'calm', 1)",
        ] {
            assert!(sqlx::query(sql).execute(&pool).await.is_err(), "{sql}");
        }
        let total: i64 = sqlx::query_scalar(
            "SELECT SUM(play_count) FROM music_listening_statistics WHERE item_id = 'item-1'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(total, 5);
    });
}

#[test]
fn artwork_overrides_require_a_managed_reference_with_its_size() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        sqlx::raw_sql(
            "INSERT INTO music_library_items
                (id, identity_key, source_kind, availability, review_state, discovered_at_ms, updated_at_ms)
             VALUES ('item-1', 'local:1', 'local-file', 'available', 'reviewed', 1, 1);",
        )
        .execute(&pool)
        .await
        .unwrap();
        let reference = format!("music/artwork/{}.png", "a".repeat(64));

        for (artwork, size) in [
            (Some("/home/user/cover.png"), Some(10)),
            (Some(reference.as_str()), None),
            (None, Some(10)),
            (Some(reference.as_str()), Some(0)),
            (Some(reference.as_str()), Some(10_485_761)),
        ] {
            let result = sqlx::query(
                "UPDATE music_library_items
                 SET artwork_override = ?, artwork_override_byte_size = ? WHERE id = 'item-1'",
            )
            .bind(artwork)
            .bind(size)
            .execute(&pool)
            .await;
            assert!(result.is_err(), "{artwork:?} {size:?}");
        }
        for (artwork, size) in [(Some(reference.as_str()), Some(10_485_760)), (None, None)] {
            sqlx::query(
                "UPDATE music_library_items
                 SET artwork_override = ?, artwork_override_byte_size = ? WHERE id = 'item-1'",
            )
            .bind(artwork)
            .bind(size)
            .execute(&pool)
            .await
            .unwrap();
        }
    });
}

#[test]
fn refresh_job_times_agree_with_its_state() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        sqlx::raw_sql(
            "INSERT INTO music_source_collections
                (id, kind, identity_key, name, youtube_playlist_id, created_at_ms, updated_at_ms)
             VALUES ('source-1', 'youtube-playlist', 'youtube-playlist:PL1', 'Online', 'PL1', 1, 1);",
        )
        .execute(&pool)
        .await
        .unwrap();
        let insert =
            |id: &'static str, state: &'static str, started: Option<i64>, finished: Option<i64>| {
                sqlx::query(
                    "INSERT INTO music_refresh_jobs
                    (id, source_collection_id, kind, state, generation, requested_at_ms,
                     started_at_ms, finished_at_ms, updated_at_ms)
                 VALUES (?, 'source-1', 'youtube-playlist', ?, 1, 1, ?, ?, 1)",
                )
                .bind(id)
                .bind(state)
                .bind(started)
                .bind(finished)
            };

        let accepted = [
            ("queued", None, None),
            ("running", Some(2), None),
            ("completed", Some(2), Some(3)),
            ("partial", Some(2), Some(3)),
            ("failed", Some(2), Some(3)),
            ("cancelled", None, Some(3)),
            ("cancelled", Some(2), Some(3)),
        ];
        let ids = ["a", "b", "c", "d", "e", "f", "g"];
        for (id, (state, started, finished)) in ids.into_iter().zip(accepted) {
            insert(id, state, started, finished)
                .execute(&pool)
                .await
                .unwrap_or_else(|error| panic!("{state} {started:?} {finished:?}: {error}"));
        }

        let rejected = [
            ("queued", Some(2), None),
            ("queued", None, Some(3)),
            ("running", None, None),
            ("running", Some(2), Some(3)),
            ("completed", None, Some(3)),
            ("completed", Some(2), None),
            ("partial", Some(2), None),
            ("failed", None, Some(3)),
            ("cancelled", Some(2), None),
            ("cancelled", None, None),
        ];
        for (state, started, finished) in rejected {
            let result = insert("rejected", state, started, finished)
                .execute(&pool)
                .await;
            assert!(result.is_err(), "{state} {started:?} {finished:?}");
        }

        let start_without_time =
            sqlx::query("UPDATE music_refresh_jobs SET state = 'running' WHERE id = 'a'")
                .execute(&pool)
                .await;
        assert!(start_without_time.is_err());
        let finish_without_time =
            sqlx::query("UPDATE music_refresh_jobs SET state = 'completed' WHERE id = 'b'")
                .execute(&pool)
                .await;
        assert!(finish_without_time.is_err());
        let reopen =
            sqlx::query("UPDATE music_refresh_jobs SET finished_at_ms = NULL WHERE id = 'c'")
                .execute(&pool)
                .await;
        assert!(reopen.is_err());
        sqlx::query(
            "UPDATE music_refresh_jobs SET state = 'running', started_at_ms = 2 WHERE id = 'a'",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "UPDATE music_refresh_jobs SET state = 'completed', finished_at_ms = 3 WHERE id = 'b'",
        )
        .execute(&pool)
        .await
        .unwrap();
    });
}

/// Version of the migration that rebuilds the item, source collection, and refresh job tables.
const SPOTIFY_SOURCES_VERSION: i64 = 20_261_226_012_000;

/// Every row of every table whose name starts with `prefix`, as JSON text without the columns
/// the Spotify migration adds.
pub(super) async fn table_rows(
    pool: &sqlx::SqlitePool,
    prefix: &str,
) -> Vec<(String, Vec<String>)> {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM sqlite_schema WHERE type = 'table' AND substr(name, 1, length(?1)) = ?1
         AND sql NOT LIKE 'CREATE VIRTUAL%' ORDER BY name",
    )
    .bind(prefix)
    .fetch_all(pool)
    .await
    .unwrap();
    let mut rows = Vec::new();
    for table in tables {
        let columns: Vec<String> = sqlx::query_scalar(
            "SELECT name FROM pragma_table_info(?) WHERE name <> 'spotify_image_id' ORDER BY cid",
        )
        .bind(&table)
        .fetch_all(pool)
        .await
        .unwrap();
        let values = columns
            .iter()
            .map(|column| format!("quote(\"{column}\")"))
            .collect::<Vec<_>>()
            .join(" || '|' || ");
        let stored: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT {values} FROM \"{table}\" ORDER BY 1"
        )))
        .fetch_all(pool)
        .await
        .unwrap();
        rows.push((table, stored));
    }
    rows
}

#[test]
fn spotify_migration_keeps_every_music_row_and_what_references_it() {
    super::block_on(async {
        let pool = empty_memory_pool().await;
        up_to(SPOTIFY_SOURCES_VERSION - 1).run(&pool).await.unwrap();
        sqlx::raw_sql(
            "INSERT INTO sync_spaces (space_id, vault_id, created_at_ms) VALUES (zeroblob(16), 'vault', 0);
             INSERT INTO music_local_roots (id, name, created_at_ms, updated_at_ms)
             VALUES ('root', 'Music', 1, 1);
             INSERT INTO music_library_items
                 (id, identity_key, source_kind, youtube_video_id, original_title, title_override,
                  availability, review_state, youtube_resolution_state, metadata_resolved,
                  duration_ms, discovered_at_ms, version, updated_at_ms)
             VALUES ('song', 'local:root:a.mp3', 'local-file', NULL, 'Song', 'Mine', 'available',
                     'reviewed', NULL, 1, 1000, 1, 3, 2),
                    ('video', 'youtube:abcDEF_1234', 'youtube-video', 'abcDEF_1234', 'Video', NULL,
                     'available', 'unreviewed', 'ready', 1, 2000, 1, 1, 2);
             INSERT INTO music_item_signals (item_id, signal, sync_key, created_at_ms)
             VALUES ('song', 'calm', 'signal', 1);
             INSERT INTO music_listening_statistics
                 (device_id, item_id, sync_key, play_count, updated_at_ms)
             VALUES ('device', 'video', 'statistics', 4, 1);
             INSERT INTO music_local_locations
                 (id, item_id, root_id, relative_path, first_seen_at_ms, updated_at_ms)
             VALUES ('location', 'song', 'root', 'a.mp3', 1, 1);
             INSERT INTO music_playlists (id, name, order_key, created_at_ms, updated_at_ms)
             VALUES ('playlist', 'Deep focus', 'a0', 1, 1);
             INSERT INTO music_playlist_memberships
                 (id, playlist_id, item_id, break_item_id, order_key, created_at_ms, updated_at_ms)
             VALUES ('member', 'playlist', 'song', 'video', 'a0', 1, 1);
             INSERT INTO music_membership_skip_ranges (membership_id, ordinal, start_ms, end_ms)
             VALUES ('member', 0, 1, 2);
             INSERT INTO music_recent_selections
                 (playlist_id, item_id, selection_kind, selected_at_ms)
             VALUES ('playlist', 'video', 'manual', 1);
             INSERT INTO music_snoozes (id, item_id, scope, starts_at_ms, created_at_ms)
             VALUES ('snooze', 'video', 'all-playlists', 1, 1);
             INSERT INTO music_source_collections
                 (id, kind, identity_key, name, local_root_id, youtube_playlist_id, created_at_ms,
                  updated_at_ms)
             VALUES ('folder', 'local-root', 'local-root:root', 'Music', 'root', NULL, 1, 1),
                    ('list', 'youtube-playlist', 'youtube-playlist:PL1', 'List', NULL, 'PL1', 1, 1);
             INSERT INTO music_source_collection_items
                 (collection_id, item_id, sync_key, first_discovered_at_ms)
             VALUES ('folder', 'song', 'folder-song', 1), ('list', 'video', 'list-video', 1);
             INSERT INTO music_refresh_jobs
                 (id, source_collection_id, local_root_id, kind, state, generation,
                  requested_at_ms, started_at_ms, finished_at_ms, updated_at_ms)
             VALUES ('job', 'folder', 'root', 'local-root', 'completed', 1, 1, 1, 2, 2);
             INSERT INTO music_refresh_job_entries (job_id, relative_path, entry_kind)
             VALUES ('job', 'a.mp3', 'media');
             INSERT INTO music_refresh_job_issues
                 (id, job_id, issue_code, item_id, message, created_at_ms)
             VALUES ('issue', 'job', 'code', 'song', 'Message', 1);
             INSERT INTO sync_rows (table_id, row_key, space_id, state)
             VALUES (49, 'song', zeroblob(16), 'live'), (53, 'list', zeroblob(16), 'live');",
        )
        .execute(&pool)
        .await
        .unwrap();
        let before = (
            table_rows(&pool, "music_").await,
            table_rows(&pool, "sync_").await,
        );
        assert!(before.0.iter().filter(|(_, rows)| !rows.is_empty()).count() >= 14);

        up_to(SPOTIFY_SOURCES_VERSION).run(&pool).await.unwrap();

        // The rebuild copies rows without capturing them, so no device publishes them again.
        let after = (
            table_rows(&pool, "music_").await,
            table_rows(&pool, "sync_").await,
        );
        assert_eq!(after, before);
        let violations = sqlx::query("PRAGMA foreign_key_check")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert!(violations.is_empty());
        let legacy: i64 = sqlx::query_scalar("PRAGMA legacy_alter_table")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(legacy, 0);

        // References still act on the rebuilt tables.
        sqlx::raw_sql("DELETE FROM sync_rows; DELETE FROM music_library_items WHERE id = 'video';")
            .execute(&pool)
            .await
            .unwrap();
        let left: (i64, i64, Option<String>) = sqlx::query_as(
            "SELECT (SELECT COUNT(*) FROM music_snoozes),
                    (SELECT COUNT(*) FROM music_source_collection_items),
                    (SELECT break_item_id FROM music_playlist_memberships)",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(left, (0, 1, None));
    });
}

#[test]
fn spotify_rows_need_an_exact_identity_and_image_id() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        let id = "4PTG3Z6ehGkBFwjybzWkR8";
        let image = "ab67616d0000b2734121faee8df82c526cbab2be";
        let item = |identity: String, video: Option<&'static str>, image: Option<String>| {
            let pool = pool.clone();
            async move {
                let result = sqlx::query(
                    "INSERT INTO music_library_items
                         (id, identity_key, source_kind, youtube_video_id, spotify_image_id,
                          discovered_at_ms, updated_at_ms)
                     VALUES (?1, ?1, 'spotify-track', ?2, ?3, 1, 1)",
                )
                .bind(identity)
                .bind(video)
                .bind(image)
                .execute(&pool)
                .await;
                result.is_ok()
            }
        };
        let track = format!("spotify-track:{id}");
        assert!(!item(format!("spotify:{id}"), None, None).await);
        assert!(!item(format!("{track}x"), None, None).await);
        assert!(!item(track.replace('Z', "-"), None, None).await);
        assert!(!item(track.clone(), Some("abcDEF_1234"), None).await);
        assert!(!item(track.clone(), None, Some(image.to_uppercase())).await);
        assert!(!item(track.clone(), None, Some(image[1..].to_string())).await);
        assert!(item(track, None, Some(image.to_string())).await);

        let collection = |identity: String| {
            let pool = pool.clone();
            async move {
                let result = sqlx::query(
                    "INSERT INTO music_source_collections
                         (id, kind, identity_key, name, created_at_ms, updated_at_ms)
                     VALUES (?1, 'spotify-playlist', ?1, 'List', 1, 1)",
                )
                .bind(identity)
                .execute(&pool)
                .await;
                result.is_ok()
            }
        };
        assert!(!collection(format!("spotify-track:{id}")).await);
        assert!(!collection(format!("spotify-playlist:{}", &id[1..])).await);
        assert!(collection(format!("spotify-playlist:{id}")).await);
        let cover = |image: String| {
            sqlx::query("UPDATE music_source_collections SET spotify_image_id = ?")
                .bind(image)
                .execute(&pool)
        };
        assert!(cover(image.to_uppercase()).await.is_err());
        assert!(cover(image[1..].to_string()).await.is_err());
        assert!(cover(image.to_string()).await.is_ok());
    });
}

/// Version of the migration that moves skip ranges from playlist memberships to their items.
const ITEM_SKIP_RANGES_VERSION: i64 = 20_261_230_183_500;

#[test]
fn skip_ranges_of_one_membership_move_to_their_item_and_leave_no_sync_state() {
    super::block_on(async {
        let pool = empty_memory_pool().await;
        up_to(ITEM_SKIP_RANGES_VERSION - 1)
            .run(&pool)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO sync_spaces (space_id, vault_id, created_at_ms) VALUES (zeroblob(16), 'vault', 0);
             INSERT INTO music_library_items
                 (id, identity_key, source_kind, discovered_at_ms, updated_at_ms)
             VALUES ('twice', 'local:root:a.mp3', 'local-file', 1, 1),
                    ('plain', 'local:root:b.mp3', 'local-file', 1, 1);
             INSERT INTO music_playlists (id, name, order_key, created_at_ms, updated_at_ms)
             VALUES ('p', 'P', 'a0', 1, 1), ('q', 'Q', 'a1', 1, 1), ('r', 'R', 'a2', 1, 1);
             INSERT INTO music_playlist_memberships
                 (id, playlist_id, item_id, order_key, created_at_ms, updated_at_ms)
             VALUES ('m1', 'p', 'twice', 'a0', 1, 1), ('m2', 'q', 'twice', 'a0', 1, 1),
                    ('m3', 'r', 'twice', 'a0', 1, 1), ('m4', 'p', 'plain', 'a1', 1, 1);
             INSERT INTO sync_rows (table_id, row_key, space_id, state)
             VALUES (57, 'm2', zeroblob(16), 'live');
             INSERT INTO sync_register_versions
                 (table_id, row_key, group_id, writer_id, seq, clock, value_hash, value)
             VALUES (57, 'm2', 7, zeroblob(16), 1, 1, zeroblob(32), x'00'),
                    (57, 'm2', 8, zeroblob(16), 1, 1, zeroblob(32), x'00');
             DELETE FROM sync_capture;
             UPDATE music_playlist_memberships SET weight = 'more-often' WHERE id = 'm3';
             INSERT INTO music_membership_skip_ranges (membership_id, ordinal, start_ms, end_ms)
             VALUES ('m1', 0, 7, 7),
                    ('m2', 0, 5, 5), ('m2', 1, 10, 20), ('m2', 2, 30, 40),
                    ('m3', 0, 50, 60);",
        )
        .execute(&pool)
        .await
        .unwrap();

        up_to(ITEM_SKIP_RANGES_VERSION).run(&pool).await.unwrap();

        // The lowest membership with a usable range wins, and unusable ranges leave no gap.
        let ranges: Vec<(String, i64, i64, i64)> =
            sqlx::query_as("SELECT * FROM music_item_skip_ranges ORDER BY item_id, ordinal")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(
            ranges,
            [("twice".into(), 0, 10, 20), ("twice".into(), 1, 30, 40)]
        );
        // The copy waits to be published, and nothing names the retired membership group.
        let captures: Vec<(i64, String, i64)> = sqlx::query_as(
            "SELECT table_id, row_key, mask FROM sync_capture ORDER BY table_id, row_key",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(captures, [(49, "twice".into(), 4096), (57, "m3".into(), 8)]);
        let groups: Vec<i64> = sqlx::query_scalar("SELECT group_id FROM sync_register_versions")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert_eq!(groups, [7]);
        sqlx::query("DELETE FROM music_library_items WHERE id = 'twice'")
            .execute(&pool)
            .await
            .unwrap();
        let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM music_item_skip_ranges")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(left, 0);
    });
}
