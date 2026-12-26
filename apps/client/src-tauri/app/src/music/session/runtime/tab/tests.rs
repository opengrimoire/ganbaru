use super::*;
use crate::music::youtube_tab::tests::{FakeBrowser, TestEndpoint};
use ganbaru_music_library::{MusicItemAvailability, MusicWeight};
use ganbaru_youtube_tab::{
    player::{COOLDOWN, START_LIMIT},
    protocol::{Command, ImageId, PageText, Report},
};

const NOW_MS: i64 = 1_000;
const FIRST: &str = "aaaaaaaaaaa";
const SECOND: &str = "bbbbbbbbbbb";
const TRACK: &str = "4PTG3Z6ehGkBFwjybzWkR8";
const COVER: &str = "ab67616d00004851255e131abc1410833be95673";

fn entry(id: &str, video_id: Option<&str>) -> SessionQueueEntry {
    SessionQueueEntry {
        item_id: Some(id.to_string()),
        membership_id: None,
        source: SessionSource {
            kind: if video_id.is_some() {
                SourceKind::YoutubeVideo
            } else {
                SourceKind::LocalFile
            },
            identity: format!("source:{id}"),
            original_input: String::new(),
            title: id.to_string(),
            artist: None,
            album: None,
            path: video_id.is_none().then(|| format!("/music/{id}.flac")),
            artwork_path: None,
            video_id: video_id.map(str::to_string),
            track_id: None,
            image_id: None,
            start_ms: None,
            end_ms: None,
        },
        backend: if video_id.is_some() {
            SessionBackend::YoutubeTab
        } else {
            SessionBackend::NativeAudio
        },
        availability: MusicItemAvailability::Available,
        enabled: true,
        weight: MusicWeight::Normal,
        snoozed_until: None,
        snoozed_indefinitely: false,
        bound: true,
        phase_allowed: true,
        skip_ranges: Vec::new(),
        volume: None,
        rate: None,
    }
}

fn spotify_entry(id: &str) -> SessionQueueEntry {
    let mut entry = entry(id, None);
    entry.source.kind = SourceKind::SpotifyTrack;
    entry.source.path = None;
    entry.source.track_id = Some(TRACK.to_string());
    entry.backend = SessionBackend::SpotifyTab;
    entry
}

/// The session policy and the driver, wired the way the owner does it.
struct Player {
    state: SessionPolicy,
    driver: TabDriver,
    endpoint: TestEndpoint,
    saved: Vec<MediaWrite>,
    now: Instant,
}

impl Player {
    fn new(queue: Vec<SessionQueueEntry>) -> Self {
        let endpoint = TestEndpoint::open();
        let mut state = SessionPolicy::new("session".to_string(), 17);
        state.queue = Arc::new(queue);
        state.order = PlaybackOrder::InOrder;
        Self {
            driver: TabDriver::new(Some(endpoint.hub())),
            state,
            endpoint,
            saved: Vec::new(),
            now: Instant::now(),
        }
    }

    async fn connected(queue: Vec<SessionQueueEntry>) -> (Self, FakeBrowser) {
        let mut player = Self::new(queue);
        let browser = player.endpoint.connect().await;
        player.event().await;
        assert_eq!(player.state.tab_players.youtube, TabPlayer::Connected);
        (player, browser)
    }

    fn deliver(&mut self, transition: ganbaru_music_library::session::policy::Transition) {
        let target = self
            .state
            .current_entry()
            .and_then(|entry| entry.backend.tab_service());
        for effect in transition.effects {
            for service in TabService::ALL {
                if target == Some(service) {
                    self.driver.apply(service, &effect, self.now).unwrap();
                } else if matches!(
                    effect,
                    SessionEffect::Load { .. } | SessionEffect::Stop { .. }
                ) {
                    self.driver.leave(service, self.now);
                }
            }
        }
    }

    fn intent(&mut self, intent: SessionIntent) {
        let transition = self.state.apply(intent, NOW_MS);
        self.deliver(transition);
    }

    fn sync(&mut self) {
        let players = self.driver.players().unwrap();
        for service in TabService::ALL {
            let player = players.get(service);
            if player != self.state.tab_players.get(service) {
                self.intent(SessionIntent::TabPlayer { service, player });
            }
        }
    }

    fn follow(&mut self, events: Vec<TabEvent>) {
        self.sync();
        for event in events {
            for step in steps(&self.state, event, NOW_MS) {
                match step {
                    Step::Intent(intent) => self.intent(intent),
                    Step::Observe(observation) => {
                        self.intent(SessionIntent::Observe { observation });
                    }
                    Step::Save(write) => self.saved.push(write),
                }
            }
        }
        self.sync();
    }

    async fn event(&mut self) {
        let event = self.endpoint.event().await;
        let events = self.driver.receive(event, self.now);
        self.follow(events);
    }

    fn tick(&mut self, now: Instant) {
        self.now = now;
        let events = self.driver.tick(now, false);
        self.follow(events);
    }

    fn start(&mut self, item: &str) {
        let transition = self.state.initial(Some(item), None, true, NOW_MS);
        self.deliver(transition);
    }
}

struct Loaded {
    service: Service,
    session: String,
    generation: u64,
    media_id: MediaId,
    sequence: u64,
}

impl Loaded {
    async fn next(browser: &mut FakeBrowser, expected_autoplay: bool) -> Self {
        let Some(Command::Load {
            service,
            session,
            generation,
            media_id,
            autoplay,
            ..
        }) = browser.command().await
        else {
            panic!("the tab has to load a video");
        };
        assert_eq!(autoplay, expected_autoplay);
        Self {
            service,
            session,
            generation,
            media_id,
            sequence: 0,
        }
    }

    fn state(&mut self, status: TabStatus, position_ms: u64, ad: bool) -> Report {
        self.sequence += 1;
        Report::State {
            service: self.service,
            session: self.session.clone(),
            generation: self.generation,
            sequence: self.sequence,
            media_id: self.media_id.clone(),
            status,
            position_ms,
            duration_ms: Some(200_000),
            title: Some(PageText::try_from("Title".to_string()).unwrap()),
            creator: Some(PageText::try_from("Creator".to_string()).unwrap()),
            image_id: (self.service == Service::Spotify)
                .then(|| ImageId::try_from(COVER.to_string()).unwrap()),
            ad,
        }
    }
}

#[tokio::test]
async fn a_tab_entry_plays_through_an_ad_and_describes_its_video_once() {
    let (mut player, mut browser) = Player::connected(vec![entry("one", Some(FIRST))]).await;
    player.start("one");
    let mut loaded = Loaded::next(&mut browser, true).await;
    assert_eq!(loaded.media_id.as_str(), FIRST);

    browser
        .report(loaded.state(TabStatus::Playing, 4_000, true))
        .await;
    player.event().await;
    assert!(player.state.projection(false, NOW_MS).ad);
    assert_eq!(player.state.position_ms, 0);
    assert!(player.saved.is_empty());

    for position in [1_000, 2_000] {
        browser
            .report(loaded.state(TabStatus::Playing, position, false))
            .await;
        player.event().await;
    }
    assert_eq!(player.state.status, SessionStatus::Playing);
    assert_eq!(player.state.position_ms, 2_000);
    assert!(!player.state.projection(false, NOW_MS).ad);
    assert_eq!(
        player.saved,
        [MediaWrite::Youtube(MusicYouTubeVideoWrite {
            video_id: FIRST.to_string(),
            title: "Title".to_string(),
            channel: "Creator".to_string(),
            duration_ms: Some(200_000),
            resolution_state: MusicYouTubeResolutionState::Ready,
            resolved_at_ms: NOW_MS,
        })]
    );

    player.intent(SessionIntent::Pause);
    assert!(matches!(
        browser.command().await,
        Some(Command::Pause { generation, .. }) if generation == loaded.generation
    ));
}

#[tokio::test]
async fn an_unavailable_video_is_saved_and_the_next_one_loads() {
    let queue = vec![entry("one", Some(FIRST)), entry("two", Some(SECOND))];
    let (mut player, mut browser) = Player::connected(queue).await;
    player.start("one");
    let mut first = Loaded::next(&mut browser, true).await;
    browser
        .report(first.state(TabStatus::Unavailable, 0, false))
        .await;
    player.event().await;
    let second = Loaded::next(&mut browser, true).await;
    assert_eq!(second.media_id.as_str(), SECOND);
    assert!(second.generation > first.generation);
    let [MediaWrite::Youtube(write)] = player.saved.as_slice() else {
        panic!("one video is saved");
    };
    assert_eq!(write.video_id, FIRST);
    assert_eq!(
        write.resolution_state,
        MusicYouTubeResolutionState::Unavailable
    );
    assert!(write.title.is_empty() && write.channel.is_empty());

    // A late report of the first video changes nothing.
    browser
        .report(first.state(TabStatus::Playing, 9_000, false))
        .await;
    player.event().await;
    assert_eq!(player.state.current, Some(1));
    assert_eq!(player.saved.len(), 1);
}

#[tokio::test]
async fn a_video_that_wants_a_sign_in_is_skipped_but_not_saved() {
    let queue = vec![entry("one", Some(FIRST)), entry("two", Some(SECOND))];
    let (mut player, mut browser) = Player::connected(queue).await;
    player.start("one");
    let mut first = Loaded::next(&mut browser, true).await;
    browser
        .report(first.state(TabStatus::Refused, 0, false))
        .await;
    player.event().await;
    let second = Loaded::next(&mut browser, true).await;
    assert_eq!(second.media_id.as_str(), SECOND);
    assert!(player.saved.is_empty());
}

#[tokio::test]
async fn the_only_video_that_is_unavailable_leaves_its_error_code() {
    let (mut player, mut browser) = Player::connected(vec![entry("one", Some(FIRST))]).await;
    player.start("one");
    let mut loaded = Loaded::next(&mut browser, true).await;
    browser
        .report(loaded.state(TabStatus::Unavailable, 0, false))
        .await;
    player.event().await;
    assert_eq!(player.state.error.as_deref(), Some("youtube-unavailable"));
}

#[tokio::test]
async fn a_preview_of_a_video_outside_the_library_is_not_saved() {
    let mut preview = entry("one", Some(FIRST));
    preview.item_id = None;
    let (mut player, mut browser) = Player::connected(vec![preview]).await;
    player.start("source:one");
    let mut loaded = Loaded::next(&mut browser, true).await;
    for status in [TabStatus::Playing, TabStatus::Unavailable] {
        browser.report(loaded.state(status, 1_000, false)).await;
        player.event().await;
    }
    assert!(player.saved.is_empty());
}

#[tokio::test]
async fn the_user_pauses_and_resumes_in_the_browser() {
    let (mut player, mut browser) = Player::connected(vec![entry("one", Some(FIRST))]).await;
    player.start("one");
    let mut loaded = Loaded::next(&mut browser, true).await;
    for (status, expected) in [
        (TabStatus::Playing, SessionStatus::Playing),
        (TabStatus::Paused, SessionStatus::Paused),
    ] {
        browser.report(loaded.state(status, 5_000, false)).await;
        player.event().await;
        assert_eq!(player.state.status, expected);
    }
    browser
        .report(Report::Resumed {
            service: Service::Youtube,
            session: loaded.session.clone(),
            generation: loaded.generation,
        })
        .await;
    player.event().await;
    browser
        .report(loaded.state(TabStatus::Playing, 5_000, false))
        .await;
    player.event().await;
    assert_eq!(player.state.status, SessionStatus::Playing);
}

#[tokio::test]
async fn a_lost_browser_hands_over_to_local_music_and_a_new_one_stays_silent() {
    let queue = vec![entry("one", Some(FIRST)), entry("two", None)];
    let (mut player, mut browser) = Player::connected(queue).await;
    player.start("one");
    let mut loaded = Loaded::next(&mut browser, true).await;
    browser
        .report(loaded.state(TabStatus::Playing, 5_000, false))
        .await;
    player.event().await;
    drop(browser);
    player.event().await;
    assert_eq!(player.state.tab_players.youtube, TabPlayer::Waiting);
    assert_eq!(player.state.current, Some(1));

    let mut browser = player.endpoint.connect().await;
    player.event().await;
    assert_eq!(player.state.current, Some(1));
    player.start("one");
    Loaded::next(&mut browser, true).await;
}

#[tokio::test]
async fn a_returning_browser_gets_the_selection_paused_before_anything_else() {
    let (mut player, mut browser) = Player::connected(vec![entry("one", Some(FIRST))]).await;
    player.start("one");
    let mut loaded = Loaded::next(&mut browser, true).await;
    browser
        .report(loaded.state(TabStatus::Playing, 5_000, false))
        .await;
    player.event().await;
    drop(browser);
    player.event().await;
    assert_eq!(
        player.state.issue,
        Some(SessionIssue::YoutubePlayerUnavailable)
    );
    let mut browser = player.endpoint.connect().await;
    player.event().await;
    let again = Loaded::next(&mut browser, false).await;
    assert_eq!(again.media_id.as_str(), FIRST);
    assert!(again.generation > loaded.generation);
    assert_ne!(player.state.status, SessionStatus::Playing);
}

#[tokio::test]
async fn moving_to_local_music_pauses_the_tab() {
    let queue = vec![entry("one", Some(FIRST)), entry("two", None)];
    let (mut player, mut browser) = Player::connected(queue).await;
    player.start("one");
    let mut loaded = Loaded::next(&mut browser, true).await;
    browser
        .report(loaded.state(TabStatus::Playing, 5_000, false))
        .await;
    player.event().await;
    player.start("two");
    assert!(matches!(
        browser.command().await,
        Some(Command::Pause { .. })
    ));
    browser
        .report(loaded.state(TabStatus::Playing, 6_000, false))
        .await;
    player.event().await;
    assert_eq!(player.state.current, Some(1));
    assert!(matches!(
        browser.command().await,
        Some(Command::Pause { .. })
    ));
}

#[tokio::test]
async fn a_tab_that_never_starts_rests_and_then_plays_again() {
    let (mut player, mut browser) = Player::connected(vec![entry("one", Some(FIRST))]).await;
    player.start("one");
    Loaded::next(&mut browser, true).await;
    let failed = player.now + START_LIMIT;
    player.tick(failed);
    assert_eq!(player.state.tab_players.youtube, TabPlayer::Cooldown);
    assert_eq!(
        player.state.issue,
        Some(SessionIssue::YoutubePlayerUnresponsive)
    );
    assert!(player.saved.is_empty());
    player.tick(failed + COOLDOWN);
    assert_eq!(player.state.tab_players.youtube, TabPlayer::Connected);
    assert_eq!(player.state.issue, None);
}

#[tokio::test]
async fn an_outdated_extension_has_its_own_state() {
    let mut player = Player::new(vec![entry("one", Some(FIRST))]);
    player.endpoint.hub().mark_outdated();
    player.sync();
    assert_eq!(player.state.tab_players.youtube, TabPlayer::Outdated);
}

#[tokio::test]
async fn closing_the_player_releases_the_tab_before_the_connection_ends() {
    let (mut player, mut browser) = Player::connected(vec![entry("one", Some(FIRST))]).await;
    assert!(!player.driver.show(TabService::Youtube));
    player.start("one");
    Loaded::next(&mut browser, true).await;
    assert!(player.driver.show(TabService::Youtube));
    assert!(matches!(
        browser.command().await,
        Some(Command::Show { .. })
    ));
    player.driver.close();
    assert!(matches!(
        browser.command().await,
        Some(Command::Release { .. })
    ));
    assert_eq!(browser.command().await, None);
}

#[tokio::test]
async fn a_spotify_song_plays_in_its_own_tab_and_silences_the_other_one() {
    let queue = vec![entry("one", Some(FIRST)), spotify_entry("two")];
    let (mut player, mut browser) = Player::connected(queue).await;
    player.start("one");
    let mut video = Loaded::next(&mut browser, true).await;
    browser
        .report(video.state(TabStatus::Playing, 5_000, false))
        .await;
    player.event().await;

    player.start("two");
    assert!(matches!(
        browser.command().await,
        Some(Command::Pause {
            service: Service::Youtube,
            ..
        })
    ));
    let mut song = Loaded::next(&mut browser, true).await;
    assert_eq!(song.service, Service::Spotify);
    assert_eq!(song.media_id.as_str(), TRACK);
    player.saved.clear();
    browser
        .report(song.state(TabStatus::Playing, 1_000, false))
        .await;
    player.event().await;
    assert_eq!(player.state.status, SessionStatus::Playing);
    assert_eq!(player.state.position_ms, 1_000);
    assert_eq!(
        player.saved,
        [MediaWrite::Spotify(MusicSpotifyTrackWrite {
            track_id: TRACK.to_string(),
            title: "Title".to_string(),
            artist: "Creator".to_string(),
            image_id: Some(COVER.to_string()),
            duration_ms: Some(200_000),
            resolution_state: MusicYouTubeResolutionState::Ready,
            resolved_at_ms: NOW_MS,
        })]
    );
    assert!(player.driver.show(TabService::Spotify));
}

#[tokio::test]
async fn an_event_of_the_other_service_does_not_touch_the_session() {
    let (mut player, _browser) = Player::connected(vec![spotify_entry("one")]).await;
    player.start("one");
    let event = |service| TabEvent {
        service,
        event: Event::Paused,
    };
    assert!(steps(&player.state, event(TabService::Youtube), NOW_MS).is_empty());
    assert_eq!(
        steps(&player.state, event(TabService::Spotify), NOW_MS),
        [Step::Intent(SessionIntent::Pause)]
    );
}

#[tokio::test]
async fn the_only_song_that_is_unavailable_leaves_the_error_code_of_its_service() {
    let (mut player, mut browser) = Player::connected(vec![spotify_entry("one")]).await;
    player.start("one");
    let mut loaded = Loaded::next(&mut browser, true).await;
    browser
        .report(loaded.state(TabStatus::Unavailable, 0, false))
        .await;
    player.event().await;
    assert_eq!(player.state.error.as_deref(), Some("spotify-unavailable"));
}
