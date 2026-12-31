use super::super::document_tree_refresh::{DocumentTrack, DocumentTreeScan, record_scan};
use super::super::*;
use super::pool;
use crate::test_support::block_on;
use sqlx::SqlitePool;

const START_MS: i64 = 1_700_000_000_000;
const TREE: &str = "content://documents/tree/music";

async fn library() -> SqlitePool {
    let pool = pool().await;
    sqlx::raw_sql(
        "INSERT INTO music_local_roots (id, name, created_at_ms, updated_at_ms)
         VALUES ('root-1', 'Phone', 1, 1);
         INSERT INTO music_source_collections
            (id, kind, identity_key, name, local_root_id, created_at_ms, updated_at_ms)
         VALUES ('collection-1', 'local-root', 'local-root:root-1', 'Phone', 'root-1', 1, 1);
         INSERT INTO music_playlists (id, name, order_key, created_at_ms, updated_at_ms)
         VALUES ('focus', 'Focus', 'a0', 1, 1), ('rest', 'Rest', 'a1', 1, 1);",
    )
    .execute(&pool)
    .await
    .unwrap();
    pool
}

/// A file as a scan reports it: path, modification time, title, and length.
type File<'a> = (&'a str, i64, &'a str, i64);

async fn scan(pool: &SqlitePool, step: i64, files: &[File<'_>]) {
    let request = MusicLocalRefreshRequest {
        job_id: format!("job-{step}"),
        root_id: "root-1".into(),
        collection_id: "collection-1".into(),
        folder_path: TREE.into(),
        available_roots: vec![MusicAvailableRootPath {
            root_id: "root-1".into(),
            folder_path: TREE.into(),
        }],
        requested_at_ms: START_MS + step,
    };
    let tracks = files
        .iter()
        .map(|(path, modified_at_ms, title, duration_ms)| DocumentTrack {
            relative_path: (*path).into(),
            title: (*title).into(),
            artist: "Artist".into(),
            media_kind: "audio".into(),
            duration_ms: Some(*duration_ms),
            file_size_bytes: Some(10),
            modified_at_ms: Some(*modified_at_ms),
            ..DocumentTrack::default()
        })
        .collect();
    let tree = DocumentTreeScan {
        tracks,
        truncated: false,
    };
    record_scan(pool, &request, &tree).await.unwrap();
}

async fn item_at(pool: &SqlitePool, path: &str) -> Option<String> {
    sqlx::query_scalar("SELECT item_id FROM music_local_locations WHERE relative_path = ?")
        .bind(path)
        .fetch_optional(pool)
        .await
        .unwrap()
}

async fn add_to(pool: &SqlitePool, playlist_id: &str, item_id: &str) {
    sqlx::query(
        "INSERT INTO music_playlist_memberships
            (id, playlist_id, item_id, weight, order_key, created_at_ms, updated_at_ms)
         VALUES (?, ?, ?, 'normal', 'a0', 1, 1)",
    )
    .bind(identity::membership_id(playlist_id, item_id).unwrap())
    .bind(playlist_id)
    .bind(item_id)
    .execute(pool)
    .await
    .unwrap();
}

async fn playlists_of(pool: &SqlitePool, item_id: &str) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT playlist_id FROM music_playlist_memberships WHERE item_id = ? ORDER BY playlist_id",
    )
    .bind(item_id)
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn total(pool: &SqlitePool, table: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT COUNT(*) FROM {table}")))
        .fetch_one(pool)
        .await
        .unwrap()
}

fn request(item_ids: &[&str]) -> MusicAttentionRequest {
    MusicAttentionRequest {
        item_ids: item_ids.iter().map(|id| (*id).to_string()).collect(),
        requested_at_ms: START_MS + 100,
    }
}

#[test]
fn a_file_moved_to_another_folder_keeps_its_track_and_playlists() {
    block_on(async {
        let pool = library().await;
        scan(&pool, 0, &[("old/song.mp3", 5, "Song", 1_000)]).await;
        let item_id = item_at(&pool, "old/song.mp3").await.unwrap();
        add_to(&pool, "focus", &item_id).await;

        scan(&pool, 1, &[("new/song.mp3", 5, "Song", 1_000)]).await;

        assert_eq!(item_at(&pool, "new/song.mp3").await, Some(item_id.clone()));
        assert_eq!(item_at(&pool, "old/song.mp3").await, None);
        assert_eq!(playlists_of(&pool, &item_id).await, ["focus"]);
        assert_eq!(total(&pool, "music_library_items").await, 1);
        assert_eq!(total(&pool, "music_source_collection_items").await, 1);
        assert_eq!(total(&pool, "music_search_rows").await, 1);
        assert!(attention::tracks(&pool, 0, 20).await.unwrap().is_empty());
    });
}

#[test]
fn a_new_file_at_the_former_path_of_a_moved_track_is_another_track() {
    block_on(async {
        let pool = library().await;
        scan(&pool, 0, &[("a/song.mp3", 5, "Song", 1_000)]).await;
        let moved = item_at(&pool, "a/song.mp3").await.unwrap();
        scan(&pool, 1, &[("b/song.mp3", 5, "Song", 1_000)]).await;

        let files = [
            ("a/song.mp3", 9, "Other", 7_000),
            ("b/song.mp3", 5, "Song", 1_000),
        ];
        scan(&pool, 2, &files).await;

        let other = item_at(&pool, "a/song.mp3").await.unwrap();
        assert_ne!(other, moved);
        assert_eq!(item_at(&pool, "b/song.mp3").await, Some(moved.clone()));

        let edited = [
            ("a/song.mp3", 9, "Other", 7_000),
            ("b/song.mp3", 6, "Song, edited", 1_000),
        ];
        scan(&pool, 3, &edited).await;
        assert_eq!(item_at(&pool, "a/song.mp3").await, Some(other));
        assert_eq!(item_at(&pool, "b/song.mp3").await, Some(moved));
        assert_eq!(total(&pool, "music_library_items").await, 2);
    });
}

#[test]
fn a_copy_that_was_always_there_does_not_replace_a_deleted_track() {
    block_on(async {
        let pool = library().await;
        let files = [
            ("a/song.mp3", 5, "Song", 1_000),
            ("b/song.mp3", 5, "Song", 1_000),
        ];
        scan(&pool, 0, &files).await;
        scan(&pool, 1, &files[1..]).await;

        let tracks = attention::tracks(&pool, 0, 20).await.unwrap();
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].relative_path.as_deref(), Some("a/song.mp3"));
        assert_eq!(tracks[0].found_path, None);
    });
}

#[test]
fn a_file_that_only_looks_like_the_missing_track_waits_for_the_user() {
    block_on(async {
        let pool = library().await;
        scan(&pool, 0, &[("old/song.mp3", 5, "Song", 10_000)]).await;
        let item_id = item_at(&pool, "old/song.mp3").await.unwrap();
        add_to(&pool, "focus", &item_id).await;
        scan(&pool, 1, &[("new/01 song.flac", 8, "Song", 10_400)]).await;
        let found = item_at(&pool, "new/01 song.flac").await.unwrap();
        assert_ne!(found, item_id);
        add_to(&pool, "focus", &found).await;
        add_to(&pool, "rest", &found).await;

        let tracks = attention::tracks(&pool, 0, 20).await.unwrap();
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].item_id, item_id);
        assert_eq!(tracks[0].collection_name.as_deref(), Some("Phone"));
        assert_eq!(tracks[0].playlist_names, ["Focus"]);
        assert_eq!(tracks[0].found_path.as_deref(), Some("new/01 song.flac"));

        let result = attention::use_found_files(&pool, request(&[&item_id, "unknown"]))
            .await
            .unwrap();
        assert_eq!(result.changed_count, 1);
        assert_eq!(
            item_at(&pool, "new/01 song.flac").await,
            Some(item_id.clone())
        );
        assert_eq!(playlists_of(&pool, &item_id).await, ["focus", "rest"]);
        assert_eq!(total(&pool, "music_library_items").await, 1);
        assert!(attention::tracks(&pool, 0, 20).await.unwrap().is_empty());
    });
}

#[test]
fn one_file_takes_the_place_of_only_one_missing_track() {
    block_on(async {
        let pool = library().await;
        let files = [
            ("a/song.mp3", 5, "Song", 10_000),
            ("b/song.mp3", 6, "Song", 10_000),
        ];
        scan(&pool, 0, &files).await;
        scan(&pool, 1, &[("c/song.mp3", 7, "Song", 10_000)]).await;

        let tracks = attention::tracks(&pool, 0, 20).await.unwrap();
        let found: Vec<_> = tracks
            .iter()
            .map(|track| track.found_path.as_deref())
            .collect();
        assert_eq!(found, [Some("c/song.mp3"), None]);
    });
}

#[test]
fn removing_missing_tracks_drops_their_playlist_entries_and_keeps_playable_ones() {
    block_on(async {
        let pool = library().await;
        let files = [
            ("gone.mp3", 5, "Gone", 1_000),
            ("kept.mp3", 6, "Kept", 90_000),
        ];
        scan(&pool, 0, &files).await;
        let gone = item_at(&pool, "gone.mp3").await.unwrap();
        let kept = item_at(&pool, "kept.mp3").await.unwrap();
        for item_id in [&gone, &kept] {
            add_to(&pool, "focus", item_id).await;
        }
        scan(&pool, 1, &files[1..]).await;

        let result = attention::remove_tracks(&pool, request(&[&gone, &kept, &gone]))
            .await
            .unwrap();
        assert_eq!(result.changed_count, 1);
        assert!(playlists_of(&pool, &gone).await.is_empty());
        assert_eq!(playlists_of(&pool, &kept).await, ["focus"]);
        assert_eq!(total(&pool, "music_library_items").await, 1);
        assert_eq!(total(&pool, "music_search_rows").await, 1);
        assert_eq!(item_at(&pool, "gone.mp3").await, None);

        scan(&pool, 2, &files).await;
        assert!(item_at(&pool, "gone.mp3").await.is_some());
    });
}

#[test]
fn requests_name_a_bounded_number_of_tracks() {
    block_on(async {
        let pool = library().await;
        assert!(attention::remove_tracks(&pool, request(&[])).await.is_err());
        let crowded = vec!["item"; attention::MAX_ATTENTION_ITEMS + 1];
        assert!(
            attention::remove_tracks(&pool, request(&crowded))
                .await
                .is_err()
        );
    });
}
