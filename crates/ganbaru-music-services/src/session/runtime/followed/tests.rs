use super::*;
use crate::test_support::{RecordingPlayback, start};
use ganbaru_pomodoro::NoFocusPhases;
use ganbaru_vault::access::VaultAccess;
use ganbaru_vault::db::DatabaseState;
use ganbaru_vault::test_support::{TestDirectory, activate_test_vault};
use ganbaru_vault::write_fence::VaultWriteFence;
use tokio::runtime::Handle;

/// A desktop vault with one playable local track and one track whose folder is on another device.
struct Fixture {
    device: TestDirectory,
    vault: VaultAccess,
}

impl Fixture {
    async fn new() -> Self {
        let device = TestDirectory::new("music-followed");
        activate_test_vault(
            device.path(),
            &device.path().join("vault"),
            "music-vault",
            "device",
        )
        .expect("activate the test vault");
        let vault = VaultAccess::new(
            device.path(),
            DatabaseState::default(),
            VaultWriteFence::default(),
            Handle::current(),
        );
        std::fs::write(device.path().join("one.flac"), b"track").expect("write the track");
        let folder = device.path().to_string_lossy().into_owned();
        vault
            .update_app_state(|state| {
                state
                    .music_root_bindings
                    .entry("music-vault".into())
                    .or_default()
                    .insert("here".into(), folder);
                Ok(())
            })
            .expect("bind the music folder");
        let fixture = Self { device, vault };
        for statement in [
            "INSERT INTO music_local_roots(id, name, created_at_ms, updated_at_ms) VALUES
             ('here', 'Here', 1, 1), ('elsewhere', 'Elsewhere', 1, 1)",
            "INSERT INTO music_library_items(id, identity_key, source_kind, media_kind, original_title, availability, discovered_at_ms, updated_at_ms) VALUES
             ('playable', 'local:1', 'local-file', 'audio', 'Playable', 'available', 1, 1),
             ('remote', 'local:2', 'local-file', 'audio', 'Remote', 'available', 1, 1)",
            "INSERT INTO music_local_locations(id, item_id, root_id, relative_path, availability, first_seen_at_ms, updated_at_ms) VALUES
             ('l1', 'playable', 'here', 'one.flac', 'available', 1, 1),
             ('l2', 'remote', 'elsewhere', 'two.flac', 'available', 1, 1)",
            "INSERT INTO music_playlists(id, name, order_key, created_at_ms, updated_at_ms) VALUES
             ('local', 'Local', 'a0', 1, 1), ('away', 'Away', 'a1', 1, 1)",
            "INSERT INTO music_playlist_memberships(id, playlist_id, item_id, order_key, created_at_ms, updated_at_ms) VALUES
             ('m1', 'local', 'playable', 'a0', 1, 1), ('m2', 'away', 'remote', 'a0', 1, 1)",
            "INSERT INTO calendar_events(id, title, start_time, end_time, music_output_device) VALUES
             ('desktop', 'Study', '2020-10-04T10:00:00Z', '2020-10-04T11:00:00Z', 'desktop'),
             ('phone', 'Walk', '2020-10-04T10:00:00Z', '2020-10-04T11:00:00Z', 'mobile'),
             ('phone-away', 'Trip', '2020-10-04T10:00:00Z', '2020-10-04T11:00:00Z', 'mobile')",
            "INSERT INTO music_context_assignments(owner_kind, owner_id, phase, behavior, playlist_id, provenance_kind, updated_at_ms, sync_key) VALUES
             ('event-override', 'desktop', 'focus', 'play-automatically', 'local', 'explicit', 1, lower(hex(randomblob(16)))),
             ('event-override', 'phone', 'focus', 'play-automatically', 'local', 'explicit', 1, lower(hex(randomblob(16)))),
             ('event-override', 'phone-away', 'focus', 'play-automatically', 'away', 'explicit', 1, lower(hex(randomblob(16))))",
        ] {
            fixture.execute(statement).await;
        }
        fixture
    }

    async fn execute(&self, statement: &'static str) {
        let pool = self.vault.connect().await.expect("open the vault");
        sqlx::query(statement)
            .execute(&pool)
            .await
            .unwrap_or_else(|error| panic!("{statement}: {error}"));
    }

    fn start(&self, playback: &RecordingPlayback) -> MusicService {
        start(self.vault.clone(), Arc::new(NoFocusPhases), playback)
    }
}

fn focus_of(event_id: &str) -> Option<FollowedFocusPhase> {
    focus_in(event_id, FollowedFocusState::Running)
}

fn focus_in(event_id: &str, state: FollowedFocusState) -> Option<FollowedFocusPhase> {
    Some(FollowedFocusPhase {
        event_id: event_id.into(),
        phase: MusicActivityPhase::Focus,
        state,
    })
}

async fn follow(service: &MusicService, followed: Option<FollowedFocusPhase>) -> SessionProjection {
    service
        .follow_focus_phase(followed)
        .expect("follow the phase");
    service.snapshot().await.expect("read the session")
}

fn starts(playback: &RecordingPlayback) -> usize {
    playback
        .effects()
        .iter()
        .filter(|effect| {
            matches!(
                effect,
                SessionEffect::Load { autoplay: true, .. } | SessionEffect::Play { .. }
            )
        })
        .count()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_followed_phase_plays_once_on_the_device_its_event_chose() {
    let fixture = Fixture::new().await;
    let playback = RecordingPlayback::default();
    let service = fixture.start(&playback);

    let session = follow(&service, focus_of("desktop")).await;
    assert_eq!(session.playlist_id.as_deref(), Some("local"));
    assert_eq!(session.owner, SessionOwner::CalendarEvent);
    assert_eq!(session.context.expect("a context").event_title, "Study");
    assert_eq!(starts(&playback), 1);

    let repeated = follow(&service, focus_of("desktop")).await;
    assert_eq!(repeated.generation, session.generation);
    assert_eq!(starts(&playback), 1);
    service.stop().await.expect("stop Music");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_followed_phase_for_the_phone_only_selects_its_playlist_on_a_desktop() {
    let fixture = Fixture::new().await;
    let playback = RecordingPlayback::default();
    let service = fixture.start(&playback);

    let session = follow(&service, focus_of("phone")).await;
    assert_eq!(session.playlist_id.as_deref(), Some("local"));
    assert_eq!(session.current_index, Some(0));
    assert_eq!(starts(&playback), 0);

    service
        .dispatch_control(SessionIntent::Play)
        .expect("press play");
    service.snapshot().await.expect("read the session");
    assert_eq!(starts(&playback), 1, "a person can still play here");
    service.stop().await.expect("stop Music");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_playlist_without_a_playable_track_is_still_selected() {
    let fixture = Fixture::new().await;
    let playback = RecordingPlayback::default();
    let service = fixture.start(&playback);

    let session = follow(&service, focus_of("phone-away")).await;
    assert_eq!(session.playlist_id.as_deref(), Some("away"));
    assert_eq!(session.queue_name, "Away");
    assert_eq!(session.current_index, None);
    assert_eq!(session.queue.expect("a queue").len(), 1);
    assert_eq!(session.error, None);
    let context = session.context.expect("a context");
    assert_eq!(context.state, "unavailable");
    assert!(
        !playback
            .effects()
            .iter()
            .any(|effect| matches!(effect, SessionEffect::Pause { .. })),
        "a player without a source refuses a pause: {:?}",
        playback.effects()
    );
    service.stop().await.expect("stop Music");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn music_that_plays_here_is_left_alone_when_the_event_chose_another_device() {
    let fixture = Fixture::new().await;
    let playback = RecordingPlayback::default();
    let service = fixture.start(&playback);
    follow(&service, focus_of("desktop")).await;
    service
        .dispatch_control(SessionIntent::Play)
        .expect("press play");
    let before = service.snapshot().await.expect("read the session");
    assert_eq!(before.owner, SessionOwner::Manual);
    assert_eq!(before.error, None);
    let effects = playback.effects().len();

    let after = follow(&service, focus_of("phone-away")).await;
    assert_eq!(after.playlist_id.as_deref(), Some("local"));
    assert_eq!(after.generation, before.generation);
    assert_eq!(after.status, before.status);
    assert_eq!(playback.effects().len(), effects);

    let ended = follow(&service, None).await;
    assert_eq!(ended.status, before.status);
    assert_eq!(playback.effects().len(), effects);
    service.stop().await.expect("stop Music");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_saved_queue_that_is_gone_does_not_refuse_the_first_phase() {
    let fixture = Fixture::new().await;
    let first = fixture.start(&RecordingPlayback::default());
    follow(&first, focus_of("phone-away")).await;
    first.stop().await.expect("stop Music");
    fixture
        .execute("DELETE FROM music_playlists WHERE id = 'away'")
        .await;

    let playback = RecordingPlayback::default();
    let second = fixture.start(&playback);
    let session = follow(&second, focus_of("phone")).await;
    assert_eq!(session.playlist_id.as_deref(), Some("local"));
    assert_eq!(starts(&playback), 0);
    second.stop().await.expect("stop Music");
    assert!(fixture.device.path().exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn music_pauses_and_resumes_with_the_followed_phase_and_ends_with_its_run() {
    let fixture = Fixture::new().await;
    let playback = RecordingPlayback::default();
    let service = fixture.start(&playback);
    let playing = follow(&service, focus_of("desktop")).await;
    assert_ne!(playing.status, SessionStatus::Paused);

    let paused = follow(&service, focus_in("desktop", FollowedFocusState::Paused)).await;
    assert_eq!(paused.status, SessionStatus::Paused);
    let resumed = follow(&service, focus_of("desktop")).await;
    assert_ne!(resumed.status, SessionStatus::Paused);

    let waiting = follow(&service, focus_in("desktop", FollowedFocusState::Waiting)).await;
    assert_eq!(waiting.status, SessionStatus::Paused);
    follow(&service, focus_of("desktop")).await;
    let ended = follow(&service, None).await;
    assert_eq!(ended.status, SessionStatus::Paused);
    service.stop().await.expect("stop Music");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_command_of_the_listener_stays_above_the_followed_pause_and_end() {
    let fixture = Fixture::new().await;
    let playback = RecordingPlayback::default();
    let service = fixture.start(&playback);
    follow(&service, focus_of("desktop")).await;
    follow(&service, focus_in("desktop", FollowedFocusState::Paused)).await;
    service
        .dispatch_control(SessionIntent::Play)
        .expect("press play");
    let manual = service.snapshot().await.expect("read the session");
    assert_ne!(manual.status, SessionStatus::Paused);

    follow(&service, focus_of("desktop")).await;
    let paused = follow(&service, focus_in("desktop", FollowedFocusState::Paused)).await;
    assert_eq!(paused.status, manual.status);
    let ended = follow(&service, None).await;
    assert_eq!(ended.status, manual.status);
    service.stop().await.expect("stop Music");
}
