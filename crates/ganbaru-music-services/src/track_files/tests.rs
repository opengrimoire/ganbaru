use super::*;
use crate::test_support::{RecordingPlayback, start};
use ganbaru_pomodoro::NoFocusPhases;
use ganbaru_vault::db::DatabaseState;
use ganbaru_vault::db::resolved_vault::resolved_vault;
use ganbaru_vault::test_support::{TestDirectory, activate_test_vault};
use ganbaru_vault::write_fence::VaultWriteFence;
use sqlx::SqlitePool;
use std::sync::Arc;
use tokio::runtime::Handle;

const VAULT: &str = "music-vault";

/// A desktop with one song, `song`, in the synced playlist `x`.
struct Desk {
    device: TestDirectory,
    vault: VaultAccess,
    service: MusicService,
    pool: SqlitePool,
}

impl Desk {
    async fn new() -> Self {
        let device = TestDirectory::new("music-track-files");
        activate_test_vault(device.path(), &device.path().join("vault"), VAULT, "device")
            .expect("activate the test vault");
        let vault = VaultAccess::new(
            device.path(),
            DatabaseState::default(),
            VaultWriteFence::default(),
            Handle::current(),
        );
        let service = start(
            vault.clone(),
            Arc::new(NoFocusPhases),
            &RecordingPlayback::default(),
        );
        let pool = vault.connect_active().await.expect("open the vault").pool;
        sqlx::raw_sql(
            "INSERT INTO music_library_items (id, identity_key, source_kind, original_title,
                 availability, review_state, discovered_at_ms, updated_at_ms)
             VALUES ('song', 'portable:song', 'local-file', 'Song', 'unknown', 'unreviewed', 1, 1);
             INSERT INTO music_local_roots (id, name, created_at_ms, updated_at_ms)
             VALUES ('root', 'Music', 1, 1);
             INSERT INTO music_local_locations (id, item_id, root_id, relative_path, availability,
                 first_seen_at_ms, updated_at_ms)
             VALUES ('location', 'song', 'root', 'song.mp3', 'unknown', 1, 1);
             INSERT INTO music_playlists (id, name, order_key, sync_files, created_at_ms,
                 updated_at_ms)
             VALUES ('x', 'X', 'a0', 1, 1, 1);
             INSERT INTO music_playlist_memberships (id, playlist_id, item_id, order_key,
                 created_at_ms, updated_at_ms)
             VALUES ('x1', 'x', 'song', 'a0', 1, 1);",
        )
        .execute(&pool)
        .await
        .expect("seed the library");
        Self {
            device,
            vault,
            service,
            pool,
        }
    }

    /// Binds the library root to a folder that holds the song with `bytes`.
    fn keep_song(&self, bytes: &[u8]) -> PathBuf {
        let folder = self.device.path().join("music");
        std::fs::create_dir_all(&folder).expect("create the music folder");
        let song = folder.join("song.mp3");
        std::fs::write(&song, bytes).expect("write the song");
        self.vault
            .update_app_state(|state| {
                state
                    .music_root_bindings
                    .entry(VAULT.to_string())
                    .or_default()
                    .insert("root".to_string(), folder.to_string_lossy().into_owned());
                Ok(())
            })
            .expect("bind the music folder");
        song
    }

    async fn run(&self, change: TrackChange) -> (Option<String>, bool, String) {
        reconcile(&self.service, change)
            .await
            .expect("run the pass");
        sqlx::query_as(
            "SELECT file_sha256, file_received, availability FROM music_library_items
             WHERE id = 'song'",
        )
        .fetch_one(&self.pool)
        .await
        .expect("read the song")
    }

    fn originals(&self) -> AssetOriginals {
        AssetOriginals::load(self.device.path(), VAULT).expect("read the originals")
    }

    async fn stop_syncing(&self) {
        sqlx::query("UPDATE music_playlists SET sync_files = 0")
            .execute(&self.pool)
            .await
            .expect("stop syncing");
    }

    async fn name_copy(&self, bytes: &[u8]) -> PathBuf {
        let sha256 = sha256(bytes);
        sqlx::query(
            "UPDATE music_library_items SET file_sha256 = ?, file_content_type = 'audio/mpeg',
                 file_byte_size = ? WHERE id = 'song'",
        )
        .bind(&sha256)
        .bind(i64::try_from(bytes.len()).expect("size"))
        .execute(&self.pool)
        .await
        .expect("name the copy of another device");
        copy_path(
            &self.vault.vault_path().expect("vault path"),
            &sha256,
            "audio/mpeg",
        )
        .expect("copy path")
    }
}

fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_own_file_is_shared_in_place_and_follows_its_changes() {
    let desk = Desk::new().await;
    let song = desk.keep_song(b"first");
    let (named, received, _) = desk.run(TrackChange::Arriving).await;
    assert_eq!((named, received), (Some(sha256(b"first")), false));
    assert_eq!(
        desk.originals().get("song").map(|original| &original.path),
        Some(&song)
    );
    assert!(
        !TRACKS_FOLDER
            .iter()
            .fold(desk.vault.vault_path().unwrap(), |path, part| path
                .join(part))
            .exists(),
        "the vault holds no second copy"
    );

    std::fs::write(&song, b"second version").expect("change the song");
    let (named, _, _) = desk.run(TrackChange::Arriving).await;
    assert_eq!(named, Some(sha256(b"second version")));
}

const TRACKS_FOLDER: [&str; 3] = ["assets", "music", "tracks"];

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_different_file_of_another_device_keeps_its_name() {
    let desk = Desk::new().await;
    desk.keep_song(b"mine");
    desk.name_copy(b"theirs").await;
    let (named, _, _) = desk.run(TrackChange::Settled).await;
    assert_eq!(named, Some(sha256(b"theirs")));
    let (named, _, _) = desk.run(TrackChange::Settled).await;
    assert_eq!(
        named,
        Some(sha256(b"theirs")),
        "the devices never take turns"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_arrived_copy_makes_the_song_available_until_it_is_gone() {
    let desk = Desk::new().await;
    let copy = desk.name_copy(b"theirs").await;
    assert_eq!(
        desk.run(TrackChange::Arriving).await,
        (Some(sha256(b"theirs")), false, "unknown".to_string())
    );
    std::fs::create_dir_all(copy.parent().expect("folder")).expect("create the folder");
    std::fs::write(&copy, b"theirs").expect("receive the copy");
    let (_, received, availability) = desk.run(TrackChange::Arriving).await;
    assert_eq!((received, availability.as_str()), (true, "available"));
    std::fs::remove_file(&copy).expect("remove the copy");
    let (_, received, availability) = desk.run(TrackChange::Arriving).await;
    assert_eq!((received, availability.as_str()), (false, "unknown"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_track_that_no_playlist_syncs_loses_its_copy_and_never_the_own_file() {
    let desk = Desk::new().await;
    let song = desk.keep_song(b"mine");
    desk.run(TrackChange::Settled).await;
    desk.stop_syncing().await;
    let (named, _, _) = desk.run(TrackChange::Arriving).await;
    assert_eq!(
        named, None,
        "the device that shares the file clears the name"
    );
    assert!(desk.originals().get("song").is_none());
    assert!(song.is_file());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_a_complete_library_clears_the_name_of_another_device() {
    let desk = Desk::new().await;
    desk.name_copy(b"theirs").await;
    desk.stop_syncing().await;
    let (named, _, _) = desk.run(TrackChange::Arriving).await;
    assert_eq!(named, Some(sha256(b"theirs")));
    let (named, _, _) = desk.run(TrackChange::Settled).await;
    assert_eq!(named, None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_pass_goes_on_only_while_its_vault_stays_active() {
    let desk = Desk::new().await;
    let active = desk.vault.connect_active().await.expect("open the vault");
    resolved_vault().invalidate();
    assert!(!active.is_current());
    assert_eq!(still_active(&desk.vault, &active), Ok(true));

    activate_test_vault(
        desk.device.path(),
        &desk.device.path().join("other"),
        "other-vault",
        "device",
    )
    .expect("activate another vault");
    assert_eq!(still_active(&desk.vault, &active), Ok(false));

    let other = desk
        .vault
        .connect_active()
        .await
        .expect("open the other vault");
    resolved_vault().invalidate();
    other.pool.close().await;
    assert_eq!(still_active(&desk.vault, &other), Ok(false));
}

#[test]
fn a_burst_runs_once_and_keeps_that_the_library_was_complete() {
    let scheduler = TrackFileScheduler::default();
    let first = scheduler.add(TrackChange::Settled).unwrap();
    let last = scheduler.add(TrackChange::Arriving).unwrap();
    assert_eq!(scheduler.take_if_current(first), None);
    assert_eq!(scheduler.take_if_current(last), Some(TrackChange::Settled));
    let next = scheduler.add(TrackChange::Arriving).unwrap();
    assert_eq!(scheduler.take_if_current(next), Some(TrackChange::Arriving));
}
