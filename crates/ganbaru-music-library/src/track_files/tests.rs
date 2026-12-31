use super::*;
use crate::media::MEDIA_EXTENSIONS;

/// Three songs, a video, and an online track in two playlists that share `one`.
const LIBRARY: &str = "
    INSERT INTO music_library_items (id, identity_key, source_kind, original_title, availability,
        review_state, discovered_at_ms, updated_at_ms)
    VALUES ('one', 'portable:one', 'local-file', 'One', 'available', 'unreviewed', 1, 1),
           ('two', 'portable:two', 'local-file', 'Two', 'available', 'unreviewed', 1, 1),
           ('huge', 'portable:huge', 'local-file', 'Huge', 'available', 'unreviewed', 1, 1),
           ('clip', 'portable:clip', 'local-file', 'Clip', 'available', 'unreviewed', 1, 1);
    INSERT INTO music_local_roots (id, name, created_at_ms, updated_at_ms)
    VALUES ('root', 'Music', 1, 1);
    INSERT INTO music_local_locations (id, item_id, root_id, relative_path, file_size_bytes,
        availability, first_seen_at_ms, updated_at_ms)
    VALUES ('l1', 'one', 'root', 'Álbum/one.mp3', 100, 'available', 1, 1),
           ('l2', 'two', 'root', 'two.flac', 30, 'missing', 1, 1),
           ('l3', 'huge', 'root', 'huge.wav', 70000000, 'available', 1, 1),
           ('l4', 'clip', 'root', 'clip.mp4', 10, 'available', 1, 1);
    INSERT INTO music_playlists (id, name, order_key, created_at_ms, updated_at_ms)
    VALUES ('x', 'X', 'a0', 1, 1), ('y', 'Y', 'a1', 1, 1);
    INSERT INTO music_playlist_memberships (id, playlist_id, item_id, order_key, created_at_ms,
        updated_at_ms)
    VALUES ('x1', 'x', 'one', 'a0', 1, 1), ('x2', 'x', 'two', 'a1', 1, 1),
           ('x3', 'x', 'huge', 'a2', 1, 1), ('x4', 'x', 'clip', 'a3', 1, 1),
           ('y1', 'y', 'one', 'a0', 1, 1);";

async fn library() -> SqlitePool {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    ganbaru_db::test_support::apply_migrated_template(&pool)
        .await
        .unwrap();
    sqlx::raw_sql(LIBRARY).execute(&pool).await.unwrap();
    pool
}

fn write(playlist_id: &str, sync_files: bool, expected_version: i64) -> MusicPlaylistFileSyncWrite {
    MusicPlaylistFileSyncWrite {
        playlist_id: playlist_id.to_string(),
        sync_files,
        expected_version,
        updated_at_ms: 10,
    }
}

fn copy(seed: char) -> TrackCopy {
    TrackCopy {
        sha256: seed.to_string().repeat(64),
        content_type: "audio/mpeg".to_string(),
        byte_size: 100,
    }
}

async fn availability(pool: &SqlitePool, item: &str) -> String {
    sqlx::query_scalar("SELECT availability FROM music_library_items WHERE id = ?")
        .bind(item)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_track_in_two_synced_playlists_is_one_synced_track() {
    let pool = library().await;
    assert!(synced_tracks(&pool).await.unwrap().is_empty());
    set_playlist_file_sync(&pool, write("x", true, 1))
        .await
        .unwrap();
    set_playlist_file_sync(&pool, write("y", true, 1))
        .await
        .unwrap();
    let tracks = synced_tracks(&pool).await.unwrap();
    let ids: Vec<&str> = tracks.iter().map(|track| track.item_id.as_str()).collect();
    assert_eq!(ids, ["clip", "huge", "one", "two"]);
    let one = &tracks[2];
    assert!(one.wanted && one.copy.is_none() && !one.received);
    assert_eq!(
        one.locations,
        [TrackLocation {
            root_id: "root".to_string(),
            relative_path: "Álbum/one.mp3".to_string(),
            available: true,
        }]
    );
}

#[tokio::test]
async fn a_track_stays_wanted_until_the_last_synced_playlist_lets_it_go() {
    let pool = library().await;
    set_playlist_file_sync(&pool, write("x", true, 1))
        .await
        .unwrap();
    set_playlist_file_sync(&pool, write("y", true, 1))
        .await
        .unwrap();
    assert!(
        set_copy(&pool, "one", None, Some(&copy('a')))
            .await
            .unwrap()
    );
    let wanted = async || {
        let tracks = synced_tracks(&pool).await.unwrap();
        tracks
            .into_iter()
            .find(|track| track.item_id == "one")
            .map(|track| track.wanted)
    };
    set_playlist_file_sync(&pool, write("x", false, 2))
        .await
        .unwrap();
    assert_eq!(wanted().await, Some(true));
    set_playlist_file_sync(&pool, write("y", false, 2))
        .await
        .unwrap();
    assert_eq!(
        wanted().await,
        Some(false),
        "the named copy still has to go"
    );
    let digest = copy('a').sha256;
    assert!(set_copy(&pool, "one", Some(&digest), None).await.unwrap());
    assert_eq!(wanted().await, None);
}

#[tokio::test]
async fn the_size_counts_shared_tracks_apart_and_leaves_out_what_does_not_sync() {
    let pool = library().await;
    let measure = async || playlist_file_sync_size(&pool, "x").await.unwrap();
    let expected = MusicPlaylistFileSyncSize {
        track_count: 2,
        total_bytes: 130,
        shared_bytes: 0,
        unknown_size_count: 0,
        excluded_count: 2,
    };
    assert_eq!(measure().await, expected);

    set_playlist_file_sync(&pool, write("y", true, 1))
        .await
        .unwrap();
    sqlx::raw_sql("UPDATE music_local_locations SET file_size_bytes = NULL WHERE id = 'l2'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        measure().await,
        MusicPlaylistFileSyncSize {
            total_bytes: 100,
            shared_bytes: 100,
            unknown_size_count: 1,
            ..expected
        }
    );
}

#[tokio::test]
async fn the_choice_refuses_a_stale_or_absent_playlist_and_keeps_the_version_without_a_change() {
    let pool = library().await;
    let changed = set_playlist_file_sync(&pool, write("x", true, 1))
        .await
        .unwrap();
    assert_eq!(changed.version, 2);
    let same = set_playlist_file_sync(&pool, write("x", true, 2))
        .await
        .unwrap();
    assert_eq!(same.version, 2);
    let stale = set_playlist_file_sync(&pool, write("x", false, 1))
        .await
        .unwrap_err();
    assert_eq!(
        stale.code,
        MusicLibraryError::stale("music playlist", "x").code
    );
    let absent = set_playlist_file_sync(&pool, write("z", true, 1))
        .await
        .unwrap_err();
    assert_eq!(
        absent.code,
        MusicLibraryError::not_found("music playlist", "z").code
    );
}

#[tokio::test]
async fn a_name_that_changed_meanwhile_is_not_replaced() {
    let pool = library().await;
    assert!(
        set_copy(&pool, "one", None, Some(&copy('a')))
            .await
            .unwrap()
    );
    assert!(
        !set_copy(&pool, "one", None, Some(&copy('b')))
            .await
            .unwrap()
    );
    let digest = copy('a').sha256;
    assert!(
        set_copy(&pool, "one", Some(&digest), Some(&copy('b')))
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn a_received_copy_makes_a_track_available_and_its_loss_shows_the_own_file_again() {
    let pool = library().await;
    let record = async |item: &str, received: bool| {
        record_received(&pool, &BTreeMap::from([(item.to_string(), received)]))
            .await
            .unwrap();
        availability(&pool, item).await
    };
    assert_eq!(record("two", true).await, "available");
    assert_eq!(record("two", false).await, "missing");
    assert_eq!(record("one", true).await, "available");
    assert_eq!(record("one", false).await, "available");
}

#[test]
fn every_audio_file_that_the_library_reads_can_sync() {
    for extension in MEDIA_EXTENSIONS {
        let audio = content_type_of(&format!("song.{extension}")).is_some();
        let video = [
            "avi", "flv", "m4v", "mkv", "mov", "mp4", "mpeg", "mpg", "ogv", "webm", "wmv",
        ]
        .contains(extension);
        assert!(audio != video, "{extension}: audio {audio}, video {video}");
    }
    assert_eq!(content_type_of("Folder.mp3/no extension"), None);
}
