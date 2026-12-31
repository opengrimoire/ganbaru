use super::*;
use sqlx::SqlitePool;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

async fn migrated_pool() -> SqlitePool {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    sqlx::raw_sql("PRAGMA foreign_keys=ON")
        .execute(&pool)
        .await
        .unwrap();
    ganbaru_db::test_support::apply_migrated_template(&pool)
        .await
        .unwrap();
    pool
}

async fn seed_root(pool: &SqlitePool) {
    sqlx::query(
        "INSERT INTO music_local_roots (id, name, created_at_ms, updated_at_ms)
         VALUES ('root-1', 'Test music', 1700000000000, 1700000000000)",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO music_source_collections
            (id, kind, identity_key, name, local_root_id, created_at_ms, updated_at_ms)
         VALUES ('collection-1', 'local-root', 'local-root:root-1',
                 'Test music', 'root-1', 1700000000000, 1700000000000)",
    )
    .execute(pool)
    .await
    .unwrap();
}

fn temporary_root(label: &str) -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "ganbaru-music-refresh-{label}-{}-{nonce}",
        std::process::id()
    ));
    fs::create_dir_all(&path).unwrap();
    path
}

fn request(job_id: &str, root: &Path, requested_at_ms: i64) -> MusicLocalRefreshRequest {
    MusicLocalRefreshRequest {
        job_id: job_id.to_string(),
        root_id: "root-1".to_string(),
        collection_id: "collection-1".to_string(),
        folder_path: root.to_string_lossy().to_string(),
        available_roots: vec![super::super::MusicAvailableRootPath {
            root_id: "root-1".to_string(),
            folder_path: root.to_string_lossy().to_string(),
        }],
        requested_at_ms,
    }
}

/// Files of the dense refresh: several discovery and reconcile batches, with a partial last one.
const DENSE_FILES: u32 = 1_001;

#[test]
fn complete_refresh_catalogs_large_file_sets_with_bounded_staging() {
    crate::test_support::block_on(async {
        let pool = migrated_pool().await;
        seed_root(&pool).await;
        let root = temporary_root("dense");
        for index in 0..DENSE_FILES {
            let album = root.join(format!("Album {:02}", index % 17));
            fs::create_dir_all(&album).unwrap();
            fs::write(
                album.join(format!("Track {index:05}.mp3")),
                index.to_le_bytes(),
            )
            .unwrap();
        }
        fs::write(root.join("ignored.txt"), b"not media").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("Album 00"), root.join("linked-album")).unwrap();

        let refresh = request("refresh-dense", &root, 1_700_000_000_000);
        let queued = prepare(&pool, &refresh).await.unwrap();
        assert_eq!(queued.state, super::super::MusicRefreshJobState::Queued);
        let completed = run_prepared(&pool, refresh).await.unwrap();
        assert_eq!(
            completed.state,
            super::super::MusicRefreshJobState::Completed
        );
        assert_eq!(completed.discovered_count, i64::from(DENSE_FILES));
        assert_eq!(completed.processed_count, i64::from(DENSE_FILES));
        assert!(completed.skipped_count >= 1);
        assert!(completed.absence_determined);
        assert_eq!(completed.truncated_count, 0);

        let locations: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM music_local_locations WHERE root_id = 'root-1'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        let staged: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM music_refresh_job_entries WHERE job_id = 'refresh-dense'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(locations, i64::from(DENSE_FILES));
        assert_eq!(staged, 0);
        fs::remove_dir_all(root).unwrap();
    });
}

#[test]
fn refresh_over_the_entry_limit_stops_without_marking_locations_missing() {
    crate::test_support::block_on(async {
        let pool = migrated_pool().await;
        seed_root(&pool).await;
        let root = temporary_root("crowded");
        fs::write(root.join("kept.mp3"), b"kept content").unwrap();
        let initial = request("crowded-initial", &root, 1_700_000_000_000);
        prepare(&pool, &initial).await.unwrap();
        run_prepared(&pool, initial).await.unwrap();
        for index in 0..4 {
            let folder = root.join(format!("folder-{index}"));
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join("track.mp3"), [index]).unwrap();
        }

        let crowded = request("crowded-job", &root, 1_700_000_100_000);
        prepare(&pool, &crowded).await.unwrap();
        let stopped = run_prepared_with_scan_limit(&pool, crowded, 5)
            .await
            .unwrap();
        assert_ne!(stopped.state, super::super::MusicRefreshJobState::Completed);
        assert!(!stopped.absence_determined);
        assert!(
            stopped
                .status_message
                .contains("more than 5 files and folders")
        );
        let availability: String = sqlx::query_scalar(
            "SELECT availability FROM music_local_locations WHERE relative_path = 'kept.mp3'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(availability, "available");

        let roomy = request("roomy-job", &root, 1_700_000_200_000);
        prepare(&pool, &roomy).await.unwrap();
        let completed = run_prepared_with_scan_limit(&pool, roomy, 16)
            .await
            .unwrap();
        assert_eq!(
            completed.state,
            super::super::MusicRefreshJobState::Completed
        );
        assert_eq!(completed.discovered_count, 5);
        fs::remove_dir_all(root).unwrap();
    });
}

#[test]
fn only_a_complete_current_generation_marks_absent_locations_missing() {
    crate::test_support::block_on(async {
        let pool = migrated_pool().await;
        seed_root(&pool).await;
        let root = temporary_root("reconcile");
        fs::write(root.join("kept.mp3"), b"kept media").unwrap();
        fs::write(root.join("removed.mp3"), b"removed media").unwrap();

        let first = request("refresh-first", &root, 1_700_000_000_000);
        prepare(&pool, &first).await.unwrap();
        let first_result = run_prepared(&pool, first).await.unwrap();
        assert!(first_result.absence_determined);

        fs::remove_file(root.join("removed.mp3")).unwrap();
        let stale = request("refresh-stale", &root, 1_700_000_100_000);
        prepare(&pool, &stale).await.unwrap();
        persistence::mark_running(&pool, &stale.job_id)
            .await
            .unwrap();
        let newer = request("refresh-newer", &root, 1_700_000_200_000);
        prepare(&pool, &newer).await.unwrap();
        assert!(!persistence::is_current(&pool, &stale.job_id).await.unwrap());
        let availability_before: String = sqlx::query_scalar(
            "SELECT availability FROM music_local_locations WHERE relative_path = 'removed.mp3'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(availability_before, "available");

        let completed = run_prepared(&pool, newer).await.unwrap();
        assert!(completed.absence_determined);
        let availability_after: String = sqlx::query_scalar(
            "SELECT availability FROM music_local_locations WHERE relative_path = 'removed.mp3'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(availability_after, "missing");
        let stale_progress = progress(&pool, "refresh-stale").await.unwrap();
        assert_eq!(
            stale_progress.state,
            super::super::MusicRefreshJobState::Cancelled
        );
        assert!(!stale_progress.absence_determined);

        fs::write(root.join("removed.mp3"), b"restored media").unwrap();
        let moved_root = root.with_file_name(format!(
            "{}-moved",
            root.file_name().unwrap().to_string_lossy()
        ));
        fs::rename(&root, &moved_root).unwrap();
        let restored = request("refresh-restored", &moved_root, 1_700_000_300_000);
        prepare(&pool, &restored).await.unwrap();
        run_prepared(&pool, restored).await.unwrap();
        let restored_availability: String = sqlx::query_scalar(
            "SELECT availability FROM music_local_locations WHERE relative_path = 'removed.mp3'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(restored_availability, "available");
        fs::remove_dir_all(moved_root).unwrap();
    });
}

#[test]
fn tagged_metadata_updates_without_overwriting_user_authored_fields() {
    crate::test_support::block_on(async {
        let pool = migrated_pool().await;
        seed_root(&pool).await;
        let root = temporary_root("metadata");
        fs::write(root.join("track.mp3"), id3_title("Original tagged title")).unwrap();
        let first = request("refresh-metadata-1", &root, 1_700_000_000_000);
        prepare(&pool, &first).await.unwrap();
        run_prepared(&pool, first).await.unwrap();
        sqlx::query(
            "UPDATE music_library_items SET title_override = 'My preferred title',
             review_state = 'reviewed'",
        )
        .execute(&pool)
        .await
        .unwrap();

        fs::write(root.join("track.mp3"), id3_title("Updated tagged title")).unwrap();
        let second = request("refresh-metadata-2", &root, 1_700_000_100_000);
        prepare(&pool, &second).await.unwrap();
        run_prepared(&pool, second).await.unwrap();
        let stored: (String, Option<String>, String, String, i64, i64) = sqlx::query_as(
            "SELECT original_title, title_override, review_state, media_kind,
                    file_size_bytes, modified_at_ms
             FROM music_library_items AS item
             JOIN music_local_locations AS location ON location.item_id = item.id
             WHERE location.relative_path = 'track.mp3'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(stored.0, "Updated tagged title");
        assert_eq!(stored.1.as_deref(), Some("My preferred title"));
        assert_eq!(stored.2, "reviewed");
        assert_eq!(stored.3, "audio");
        assert!(stored.4 > 0);
        assert!(stored.5 > 0);
        fs::remove_dir_all(root).unwrap();
    });
}

fn id3_title(title: &str) -> Vec<u8> {
    let mut content = vec![3];
    content.extend_from_slice(title.as_bytes());
    let mut frame = b"TIT2".to_vec();
    frame.extend_from_slice(&(content.len() as u32).to_be_bytes());
    frame.extend_from_slice(&[0, 0]);
    frame.extend(content);
    let size = frame.len() as u32;
    let mut bytes = b"ID3\x03\0\0".to_vec();
    bytes.extend_from_slice(&[
        ((size >> 21) & 0x7f) as u8,
        ((size >> 14) & 0x7f) as u8,
        ((size >> 7) & 0x7f) as u8,
        (size & 0x7f) as u8,
    ]);
    bytes.extend(frame);
    bytes
}

#[test]
fn local_paths_remain_distinct_even_when_content_matches() {
    crate::test_support::block_on(async {
        let pool = migrated_pool().await;
        seed_root(&pool).await;
        seed_extra_root(&pool, "root-2", "collection-2").await;
        seed_extra_root(&pool, "root-3", "collection-3").await;
        let root_1 = temporary_root("identity-a");
        let root_2 = temporary_root("identity-b");
        let root_3 = temporary_root("identity-copy");
        let content_a = collision_fixture(1);
        let content_b = collision_fixture(2);
        fs::write(root_1.join("Theme.mp3"), &content_a).unwrap();
        fs::write(root_2.join("Theme.mp3"), &content_b).unwrap();
        fs::write(root_3.join("Copied theme.mp3"), &content_a).unwrap();
        let roots = vec![
            available_root("root-1", &root_1),
            available_root("root-2", &root_2),
            available_root("root-3", &root_3),
        ];

        run_root_refresh(
            &pool,
            "identity-1",
            "root-1",
            "collection-1",
            &root_1,
            roots.clone(),
            1_700_000_000_000,
        )
        .await;
        run_root_refresh(
            &pool,
            "identity-2",
            "root-2",
            "collection-2",
            &root_2,
            roots.clone(),
            1_700_000_100_000,
        )
        .await;
        let distinct_after_collision: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM music_library_items")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(distinct_after_collision, 2);

        run_root_refresh(
            &pool,
            "identity-3",
            "root-3",
            "collection-3",
            &root_3,
            roots.clone(),
            1_700_000_200_000,
        )
        .await;
        let distinct_after_copy: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM music_library_items")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(distinct_after_copy, 3);
        let copied_item_locations: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM music_local_locations
             WHERE item_id = (
                SELECT item_id FROM music_local_locations
                WHERE root_id = 'root-1' AND relative_path = 'Theme.mp3'
             )",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(copied_item_locations, 1);

        let root_1_item: String = sqlx::query_scalar(
            "SELECT item_id FROM music_local_locations
             WHERE root_id = 'root-1' AND relative_path = 'Theme.mp3'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        // Identity repair runs when a file is inspected, so the stored observation is cleared to
        // make the incremental refresh inspect it again.
        sqlx::query(
            "UPDATE music_local_locations SET item_id = ?, modified_at_ms = NULL
             WHERE root_id = 'root-3' AND relative_path = 'Copied theme.mp3'",
        )
        .bind(&root_1_item)
        .execute(&pool)
        .await
        .unwrap();
        run_root_refresh(
            &pool,
            "identity-repair",
            "root-3",
            "collection-3",
            &root_3,
            roots.clone(),
            1_700_000_250_000,
        )
        .await;
        let repaired_distinct_items: i64 = sqlx::query_scalar(
            "SELECT COUNT(DISTINCT item_id) FROM music_local_locations
             WHERE (root_id = 'root-1' AND relative_path = 'Theme.mp3')
                OR (root_id = 'root-3' AND relative_path = 'Copied theme.mp3')",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(repaired_distinct_items, 2);

        fs::rename(root_1.join("Theme.mp3"), root_1.join("Renamed theme.mp3")).unwrap();
        run_root_refresh(
            &pool,
            "identity-4",
            "root-1",
            "collection-1",
            &root_1,
            roots,
            1_700_000_300_000,
        )
        .await;
        let renamed_item_matches: i64 = sqlx::query_scalar(
            "SELECT COUNT(DISTINCT item_id) FROM music_local_locations
             WHERE (root_id = 'root-1' AND relative_path = 'Renamed theme.mp3')
                OR (root_id = 'root-3' AND relative_path = 'Copied theme.mp3')",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(renamed_item_matches, 2);
        let renamed_items: Vec<(String, String)> = sqlx::query_as(
            "SELECT relative_path, item_id FROM music_local_locations WHERE root_id = 'root-1'",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(
            renamed_items,
            [("Renamed theme.mp3".to_string(), root_1_item)]
        );

        fs::remove_dir_all(root_1).unwrap();
        fs::remove_dir_all(root_2).unwrap();
        fs::remove_dir_all(root_3).unwrap();
    });
}

#[test]
fn refresh_normalizes_cross_platform_separators_without_collapsing_path_case() {
    crate::test_support::block_on(async {
        let pool = migrated_pool().await;
        seed_root(&pool).await;
        let root = temporary_root("path-normalization");
        fs::create_dir_all(root.join("Album")).unwrap();
        fs::write(root.join("Album/Track.mp3"), b"upper path content").unwrap();
        let first = request("path-first", &root, 1_700_000_000_000);
        prepare(&pool, &first).await.unwrap();
        run_prepared(&pool, first).await.unwrap();
        crate::test_support::execute_as_sync_apply(
            &pool,
            &[
                "INSERT INTO music_local_locations
                    (id, item_id, root_id, relative_path, file_size_bytes, modified_at_ms,
                     lightweight_fingerprint, strong_fingerprint, availability,
                     last_seen_generation, first_seen_at_ms, updated_at_ms)
                 SELECT 'unnormalized-location', item_id, root_id, 'Album\\Track.mp3',
                     file_size_bytes, modified_at_ms, lightweight_fingerprint,
                     strong_fingerprint, availability, last_seen_generation, first_seen_at_ms,
                     updated_at_ms
                 FROM music_local_locations WHERE root_id = 'root-1'",
                "DELETE FROM music_local_locations
                 WHERE root_id = 'root-1' AND id <> 'unnormalized-location'",
            ],
        )
        .await;
        let second = request("path-second", &root, 1_700_000_100_000);
        prepare(&pool, &second).await.unwrap();
        run_prepared(&pool, second).await.unwrap();
        let locations: Vec<(String, String)> = sqlx::query_as(
            "SELECT id, relative_path FROM music_local_locations WHERE root_id = 'root-1'",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(
            locations,
            vec![(
                crate::identity::location_id("root-1", "Album/Track.mp3"),
                "Album/Track.mp3".to_string()
            )]
        );

        #[cfg(not(target_os = "windows"))]
        {
            fs::write(root.join("Album/track.mp3"), b"lower path content").unwrap();
            let third = request("path-third", &root, 1_700_000_200_000);
            prepare(&pool, &third).await.unwrap();
            run_prepared(&pool, third).await.unwrap();
            let distinct: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM music_local_locations
                 WHERE relative_path IN ('Album/Track.mp3', 'Album/track.mp3')",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(distinct, 2);
        }
        fs::remove_dir_all(root).unwrap();
    });
}

#[test]
fn unavailable_matching_content_remains_distinct_and_available() {
    crate::test_support::block_on(async {
        let pool = migrated_pool().await;
        seed_root(&pool).await;
        seed_extra_root(&pool, "root-2", "collection-2").await;
        let old_root = temporary_root("ambiguous-unavailable-old");
        let new_root = temporary_root("ambiguous-unavailable-new");
        fs::write(old_root.join("Original.mp3"), b"shared media content").unwrap();
        fs::write(new_root.join("Copy.mp3"), b"shared media content").unwrap();
        run_root_refresh(
            &pool,
            "ambiguous-old",
            "root-1",
            "collection-1",
            &old_root,
            vec![available_root("root-1", &old_root)],
            1_700_000_000_000,
        )
        .await;
        fs::remove_dir_all(&old_root).unwrap();
        run_root_refresh(
            &pool,
            "ambiguous-new",
            "root-2",
            "collection-2",
            &new_root,
            vec![available_root("root-2", &new_root)],
            1_700_000_100_000,
        )
        .await;
        let ambiguous: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM music_library_items WHERE availability = 'ambiguous'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(ambiguous, 0);
        let canonical_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM music_library_items")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(canonical_count, 2);
        fs::remove_dir_all(new_root).unwrap();
    });
}

#[test]
fn inaccessible_refresh_preserves_last_known_availability() {
    crate::test_support::block_on(async {
        let pool = migrated_pool().await;
        seed_root(&pool).await;
        let root = temporary_root("inaccessible");
        fs::write(root.join("known.mp3"), b"known content").unwrap();
        let initial = request("accessible", &root, 1_700_000_000_000);
        prepare(&pool, &initial).await.unwrap();
        run_prepared(&pool, initial).await.unwrap();

        let failed = request("inaccessible", &root, 1_700_000_100_000);
        prepare(&pool, &failed).await.unwrap();
        fs::remove_dir_all(&root).unwrap();
        let progress = run_prepared(&pool, failed).await.unwrap();
        assert_eq!(progress.state, super::super::MusicRefreshJobState::Failed);
        assert!(!progress.absence_determined);
        let availability: String =
            sqlx::query_scalar("SELECT availability FROM music_local_locations")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(availability, "available");
    });
}

#[test]
fn partial_refresh_keeps_unseen_locations_available_and_reports_uncertainty() {
    crate::test_support::block_on(async {
        let pool = migrated_pool().await;
        seed_root(&pool).await;
        let root = temporary_root("partial");
        fs::write(root.join("seen.mp3"), b"seen content").unwrap();
        fs::write(root.join("unseen.mp3"), b"unseen content").unwrap();
        let initial = request("partial-initial", &root, 1_700_000_000_000);
        prepare(&pool, &initial).await.unwrap();
        run_prepared(&pool, initial).await.unwrap();

        let partial = request("partial-job", &root, 1_700_000_100_000);
        prepare(&pool, &partial).await.unwrap();
        persistence::mark_running(&pool, &partial.job_id)
            .await
            .unwrap();
        let initial_progress = persistence::load_progress(&pool, &partial.job_id)
            .await
            .unwrap();
        persistence::save_discovery_batch(
            &pool,
            &partial.job_id,
            "",
            &[traversal::DiscoveredEntry {
                relative_path: "seen.mp3".to_string(),
                kind: traversal::DiscoveredEntryKind::Media,
            }],
            true,
        )
        .await
        .unwrap();
        let mut artwork_cache = crate::artwork::ArtworkFolderCache::default();
        let evidence = traversal::inspect_media(&root, "seen.mp3", &mut artwork_cache).unwrap();
        persistence::reconcile_batch(&pool, &partial, initial_progress.generation, &[evidence])
            .await
            .unwrap();
        persistence::finish_incomplete(
            &pool,
            &partial,
            "A subfolder became inaccessible. Absence was not determined.",
        )
        .await
        .unwrap();
        let result = progress(&pool, &partial.job_id).await.unwrap();
        assert_eq!(result.state, super::super::MusicRefreshJobState::Partial);
        assert!(!result.absence_determined);
        let unseen_availability: String = sqlx::query_scalar(
            "SELECT availability FROM music_local_locations WHERE relative_path = 'unseen.mp3'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(unseen_availability, "available");
        fs::remove_dir_all(root).unwrap();
    });
}

type StoredScanRow = (String, String, i64, i64, String, i64, Option<i64>, String);

async fn stored_scan_rows(pool: &SqlitePool) -> Vec<StoredScanRow> {
    sqlx::query_as(
        "SELECT item.id, item.original_title, item.updated_at_ms, item.version,
                location.id, location.updated_at_ms, location.last_seen_generation,
                location.availability
         FROM music_library_items AS item
         JOIN music_local_locations AS location ON location.item_id = item.id
         ORDER BY location.relative_path",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn capture_count(pool: &SqlitePool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM sync_capture")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[test]
fn unchanged_rescan_writes_only_device_observations() {
    crate::test_support::block_on(async {
        let pool = migrated_pool().await;
        seed_root(&pool).await;
        let root = temporary_root("incremental");
        fs::write(root.join("first.mp3"), id3_title("First")).unwrap();
        fs::write(root.join("second.mp3"), id3_title("Second")).unwrap();
        let first = request("incremental-1", &root, 1_700_000_000_000);
        prepare(&pool, &first).await.unwrap();
        run_prepared(&pool, first).await.unwrap();
        let before = stored_scan_rows(&pool).await;
        assert_eq!(before.len(), 2);
        assert_eq!(
            before[0].0,
            crate::identity::local_item_id("root-1", "first.mp3")
        );
        assert_eq!(
            before[0].4,
            crate::identity::location_id("root-1", "first.mp3")
        );

        assert!(capture_count(&pool).await > 0);
        sqlx::query("DELETE FROM sync_capture")
            .execute(&pool)
            .await
            .unwrap();

        fs::remove_file(root.join("second.mp3")).unwrap();
        let second = request("incremental-2", &root, 1_700_000_100_000);
        prepare(&pool, &second).await.unwrap();
        let completed = run_prepared(&pool, second).await.unwrap();
        assert_eq!(completed.processed_count, 1);
        assert_eq!(
            capture_count(&pool).await,
            0,
            "device observations are local and capture nothing"
        );
        let after = stored_scan_rows(&pool).await;
        let portable = |row: &StoredScanRow| {
            (
                row.0.clone(),
                row.1.clone(),
                row.2,
                row.3,
                row.4.clone(),
                row.5,
            )
        };
        assert_eq!(
            after.iter().map(portable).collect::<Vec<_>>(),
            before.iter().map(portable).collect::<Vec<_>>()
        );
        assert_eq!(after[0].6, Some(completed.generation));
        assert_eq!(after[0].7, "available");
        assert_eq!(after[1].7, "missing");
        let item_availability: Vec<String> = sqlx::query_scalar(
            "SELECT availability FROM music_library_items ORDER BY original_title",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(item_availability, vec!["available", "missing"]);
        fs::remove_dir_all(root).unwrap();
    });
}

/// An MP4 file that holds only a movie header, which names a length in milliseconds.
fn mp4_of_length(milliseconds: u32) -> Vec<u8> {
    let atom = |name: &[u8; 4], payload: &[u8]| {
        let size = (payload.len() as u32 + 8).to_be_bytes();
        [size.as_slice(), name, payload].concat()
    };
    let mut header = vec![0; 20];
    header[12..16].copy_from_slice(&1_000_u32.to_be_bytes());
    header[16..20].copy_from_slice(&milliseconds.to_be_bytes());
    atom(b"moov", &atom(b"mvhd", &header))
}

#[test]
fn unchanged_rescan_fills_in_only_a_missing_length() {
    crate::test_support::block_on(async {
        let pool = migrated_pool().await;
        seed_root(&pool).await;
        let root = temporary_root("lengths");
        fs::write(root.join("opening.mp4"), mp4_of_length(95_000)).unwrap();
        let mut stored = Vec::new();
        for (index, known) in [None, Some(None), Some(Some(80_000_i64))]
            .into_iter()
            .enumerate()
        {
            if let Some(known) = known {
                sqlx::query("UPDATE music_library_items SET duration_ms = ?")
                    .bind(known)
                    .execute(&pool)
                    .await
                    .unwrap();
            }
            let request = request(
                &format!("lengths-{index}"),
                &root,
                1_700_000_000_000 + i64::try_from(index).unwrap() * 100_000,
            );
            prepare(&pool, &request).await.unwrap();
            run_prepared(&pool, request).await.unwrap();
            let length: (Option<i64>, i64, i64) = sqlx::query_as(
                "SELECT duration_ms, version, updated_at_ms FROM music_library_items",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            stored.push(length);
        }
        // The first scan adds the track at the time of the clock.
        let (_, version, added_at_ms) = stored[0];
        assert_eq!(
            stored,
            [
                (Some(95_000), version, added_at_ms),
                (Some(95_000), version + 1, 1_700_000_100_000),
                (Some(80_000), version + 1, 1_700_000_100_000),
            ]
        );
        fs::remove_dir_all(root).unwrap();
    });
}

async fn seed_extra_root(pool: &SqlitePool, root_id: &str, collection_id: &str) {
    sqlx::query(
        "INSERT INTO music_local_roots (id, name, created_at_ms, updated_at_ms) VALUES (?, ?, ?, ?)",
    )
    .bind(root_id)
    .bind(root_id)
    .bind(1_700_000_000_000_i64)
    .bind(1_700_000_000_000_i64)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO music_source_collections
            (id, kind, identity_key, name, local_root_id, created_at_ms, updated_at_ms)
         VALUES (?, 'local-root', ?, ?, ?, ?, ?)",
    )
    .bind(collection_id)
    .bind(format!("local-root:{root_id}"))
    .bind(root_id)
    .bind(root_id)
    .bind(1_700_000_000_000_i64)
    .bind(1_700_000_000_000_i64)
    .execute(pool)
    .await
    .unwrap();
}

fn available_root(root_id: &str, path: &Path) -> super::super::MusicAvailableRootPath {
    super::super::MusicAvailableRootPath {
        root_id: root_id.to_string(),
        folder_path: path.to_string_lossy().to_string(),
    }
}

async fn run_root_refresh(
    pool: &SqlitePool,
    job_id: &str,
    root_id: &str,
    collection_id: &str,
    root: &Path,
    available_roots: Vec<super::super::MusicAvailableRootPath>,
    requested_at_ms: i64,
) {
    let refresh = MusicLocalRefreshRequest {
        job_id: job_id.to_string(),
        root_id: root_id.to_string(),
        collection_id: collection_id.to_string(),
        folder_path: root.to_string_lossy().to_string(),
        available_roots,
        requested_at_ms,
    };
    prepare(pool, &refresh).await.unwrap();
    let result = run_prepared(pool, refresh).await.unwrap();
    assert_eq!(result.state, super::super::MusicRefreshJobState::Completed);
}

fn collision_fixture(middle: u8) -> Vec<u8> {
    let mut bytes = vec![7_u8; 192 * 1024];
    bytes[64 * 1024..128 * 1024].fill(middle);
    bytes
}
#[test]
fn inspection_workers_are_bounded_by_files_cpus_and_disk_pressure_cap() {
    assert_eq!(inspection_worker_count(1, 16), 1);
    assert_eq!(inspection_worker_count(64, 1), 1);
    assert_eq!(inspection_worker_count(64, 2), 2);
    assert_eq!(inspection_worker_count(64, 16), 4);
}

async fn source_refresh_row(pool: &SqlitePool) -> (String, i64, Option<i64>) {
    sqlx::query_as(
        "SELECT refresh_state, snapshot_generation, last_successful_refresh_at_ms
         FROM music_source_collections WHERE id = 'collection-1'",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

#[test]
fn cancelling_a_refresh_settles_the_source_refresh_state() {
    crate::test_support::block_on(async {
        let pool = migrated_pool().await;
        seed_root(&pool).await;
        let root = temporary_root("cancel-settles");
        fs::write(root.join("kept.mp3"), b"kept media").unwrap();

        let queued = request("cancel-queued", &root, 1_700_000_000_000);
        prepare(&pool, &queued).await.unwrap();
        assert_eq!(source_refresh_row(&pool).await.0, "queued");
        cancel(&pool, &queued.job_id, 1_700_000_000_500)
            .await
            .unwrap();
        assert_eq!(source_refresh_row(&pool).await.0, "idle");

        let running = request("cancel-running", &root, 1_700_000_100_000);
        prepare(&pool, &running).await.unwrap();
        persistence::mark_running(&pool, &running.job_id)
            .await
            .unwrap();
        cancel(&pool, &running.job_id, 1_700_000_100_500)
            .await
            .unwrap();
        assert_eq!(source_refresh_row(&pool).await.0, "idle");
        fs::remove_dir_all(root).unwrap();
    });
}

#[test]
fn cancelling_an_older_refresh_leaves_the_newer_refresh_queued() {
    crate::test_support::block_on(async {
        let pool = migrated_pool().await;
        seed_root(&pool).await;
        let root = temporary_root("cancel-older");
        let older = request("cancel-older", &root, 1_700_000_000_000);
        prepare(&pool, &older).await.unwrap();
        let newer = request("cancel-newer", &root, 1_700_000_100_000);
        prepare(&pool, &newer).await.unwrap();
        cancel(&pool, &older.job_id, 1_700_000_100_500)
            .await
            .unwrap();
        assert_eq!(source_refresh_row(&pool).await.0, "queued");
        fs::remove_dir_all(root).unwrap();
    });
}

#[test]
fn a_cancelled_refresh_cannot_finalize_its_snapshot() {
    crate::test_support::block_on(async {
        let pool = migrated_pool().await;
        seed_root(&pool).await;
        let root = temporary_root("cancel-finalize");
        fs::write(root.join("kept.mp3"), b"kept media").unwrap();
        fs::write(root.join("removed.mp3"), b"removed media").unwrap();
        let first = request("finalize-first", &root, 1_700_000_000_000);
        prepare(&pool, &first).await.unwrap();
        run_prepared(&pool, first).await.unwrap();
        let before = source_refresh_row(&pool).await;

        let cancelled = request("finalize-cancelled", &root, 1_700_000_100_000);
        let queued = prepare(&pool, &cancelled).await.unwrap();
        persistence::mark_running(&pool, &cancelled.job_id)
            .await
            .unwrap();
        cancel(&pool, &cancelled.job_id, 1_700_000_100_500)
            .await
            .unwrap();
        persistence::finalize_success(&pool, &cancelled, queued.generation)
            .await
            .unwrap();
        persistence::finish_incomplete(&pool, &cancelled, "Stopped early.")
            .await
            .unwrap();

        let missing: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM music_local_locations WHERE availability <> 'available'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(missing, 0);
        let after = source_refresh_row(&pool).await;
        assert_eq!(after.1, before.1);
        assert_eq!(after.2, before.2);
        assert_eq!(after.0, "idle");
        let job = progress(&pool, &cancelled.job_id).await.unwrap();
        assert_eq!(job.state, super::super::MusicRefreshJobState::Cancelled);
        assert!(!job.absence_determined);
        let issues: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM music_refresh_job_issues WHERE job_id = 'finalize-cancelled'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(issues, 0);
        fs::remove_dir_all(root).unwrap();
    });
}

#[test]
fn interrupted_refreshes_settle_when_the_vault_opens() {
    crate::test_support::block_on(async {
        let pool = migrated_pool().await;
        seed_root(&pool).await;
        let root = temporary_root("interrupted");
        fs::write(root.join("kept.mp3"), b"kept media").unwrap();
        let first = request("interrupted-first", &root, 1_700_000_000_000);
        prepare(&pool, &first).await.unwrap();
        run_prepared(&pool, first).await.unwrap();
        let before = source_refresh_row(&pool).await;

        let interrupted = request("interrupted-running", &root, 1_700_000_100_000);
        prepare(&pool, &interrupted).await.unwrap();
        persistence::mark_running(&pool, &interrupted.job_id)
            .await
            .unwrap();
        settle_interrupted(&pool, 1_700_000_200_000).await.unwrap();

        let job = progress(&pool, &interrupted.job_id).await.unwrap();
        assert_eq!(job.state, super::super::MusicRefreshJobState::Cancelled);
        assert!(job.finished_at_ms.is_some() && job.finished_at_ms >= job.started_at_ms);
        assert!(
            !persistence::is_current(&pool, &interrupted.job_id)
                .await
                .unwrap()
        );
        let after = source_refresh_row(&pool).await;
        assert_eq!(after.0, "idle");
        assert_eq!((after.1, after.2), (before.1, before.2));
        let available: String = sqlx::query_scalar(
            "SELECT availability FROM music_local_locations WHERE relative_path = 'kept.mp3'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(available, "available");
        fs::remove_dir_all(root).unwrap();
    });
}

#[test]
fn unchanged_rescan_follows_the_images_around_the_files() {
    crate::test_support::block_on(async {
        const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
        let pool = migrated_pool().await;
        seed_root(&pool).await;
        let root = temporary_root("covers");
        fs::write(root.join("track.mp3"), id3_title("Track")).unwrap();
        let mut stored = Vec::new();
        let steps: [&dyn Fn(); 3] = [
            &|| {},
            &|| {
                fs::create_dir(root.join("Scans")).unwrap();
                fs::write(root.join("Scans/Front.png"), PNG).unwrap();
            },
            &|| fs::rename(root.join("Scans/Front.png"), root.join("cover.png")).unwrap(),
        ];
        for (index, step) in steps.iter().enumerate() {
            step();
            if index == 1 {
                sqlx::query("DELETE FROM sync_capture")
                    .execute(&pool)
                    .await
                    .unwrap();
            }
            let request = request(
                &format!("covers-{index}"),
                &root,
                1_700_000_000_000 + i64::try_from(index).unwrap() * 100_000,
            );
            prepare(&pool, &request).await.unwrap();
            run_prepared(&pool, request).await.unwrap();
            let cover: (Option<String>, i64) = sqlx::query_as(
                "SELECT original_artwork_identity, version FROM music_library_items",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            stored.push(cover);
        }
        let version = stored[0].1;
        assert_eq!(
            stored,
            [
                (None, version),
                (Some("sidecar:Scans/Front.png".to_string()), version),
                (Some("sidecar:cover.png".to_string()), version),
            ]
        );
        assert_eq!(capture_count(&pool).await, 0, "covers stay on this device");
        fs::remove_dir_all(root).unwrap();
    });
}

#[test]
fn a_moved_or_renamed_file_stays_the_same_track() {
    crate::test_support::block_on(async {
        let pool = migrated_pool().await;
        seed_root(&pool).await;
        let root = temporary_root("moved");
        fs::write(root.join("song.mp3"), b"song content").unwrap();
        fs::write(root.join("other.mp3"), b"other content").unwrap();
        let first = request("moved-1", &root, 1_700_000_000_000);
        prepare(&pool, &first).await.unwrap();
        run_prepared(&pool, first).await.unwrap();
        let before = stored_scan_rows(&pool).await;

        fs::create_dir_all(root.join("Album")).unwrap();
        fs::rename(root.join("song.mp3"), root.join("Album/song.mp3")).unwrap();
        fs::rename(root.join("other.mp3"), root.join("Album/renamed.mp3")).unwrap();
        let second = request("moved-2", &root, 1_700_000_100_000);
        prepare(&pool, &second).await.unwrap();
        run_prepared(&pool, second).await.unwrap();

        let after = stored_scan_rows(&pool).await;
        let ids = |rows: &[StoredScanRow]| rows.iter().map(|row| row.0.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&after), ids(&before));
        assert!(after.iter().all(|row| row.7 == "available"));
        assert!(
            crate::attention::tracks(&pool, 0, 20)
                .await
                .unwrap()
                .is_empty()
        );
        fs::remove_dir_all(root).unwrap();
    });
}
