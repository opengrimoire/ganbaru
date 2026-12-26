//! Connects the Music owner to the browser tabs that play YouTube and Spotify.

use super::*;
use crate::music::youtube_tab::{self, Hub, Link, LinkEvent, Presence, protocol_service};
use ganbaru_music_library::{
    MusicSpotifyTrackWrite, MusicYouTubeResolutionState, MusicYouTubeVideoWrite,
};
use ganbaru_sync::manifest::vault::music;
use ganbaru_youtube_tab::{
    player::{Event, Observation, Output, Selection, Settings, SongDetails, TabLevel, TabMachine},
    protocol::{MediaId, Service, TabStatus},
};
use std::{sync::Arc, time::Instant};

#[cfg(test)]
mod tests;

const MAX_CREATOR_CHARS: usize = 300;
const VOLUMES: std::ops::RangeInclusive<f64> = 0.0..=1.0;
const RATES: std::ops::RangeInclusive<f64> = 0.25..=2.0;

/// The player state of each service, and the one connection that their commands use.
pub(super) struct TabDriver {
    /// Missing when the tab player is not installed or the app exits.
    hub: Option<Arc<Hub>>,
    link: Option<Link>,
    youtube: TabMachine,
    spotify: TabMachine,
}

/// What happened in the tab of one service.
#[derive(Debug)]
pub(super) struct TabEvent {
    service: TabService,
    event: Event,
}

/// What the library learns from a tab.
#[derive(Debug, PartialEq)]
enum MediaWrite {
    Youtube(MusicYouTubeVideoWrite),
    Spotify(MusicSpotifyTrackWrite),
}

/// What the session does about one event of the tab.
#[derive(Debug, PartialEq)]
enum Step {
    Intent(SessionIntent),
    Observe(SessionObservation),
    Save(MediaWrite),
}

const fn session_service(service: Service) -> TabService {
    match service {
        Service::Youtube => TabService::Youtube,
        Service::Spotify => TabService::Spotify,
    }
}

/// Error text that the frontend turns into a message about the song or video.
const fn unavailable_code(service: TabService) -> &'static str {
    match service {
        TabService::Youtube => "youtube-unavailable",
        TabService::Spotify => "spotify-unavailable",
    }
}

fn source_media_id(source: &SessionSource, service: TabService) -> Option<&String> {
    match service {
        TabService::Youtube => source.video_id.as_ref(),
        TabService::Spotify => source.track_id.as_ref(),
    }
}

impl TabDriver {
    pub(super) fn new(hub: Option<Arc<Hub>>) -> Self {
        Self {
            hub,
            link: None,
            youtube: TabMachine::new(Service::Youtube),
            spotify: TabMachine::new(Service::Spotify),
        }
    }

    const fn machine(&self, service: TabService) -> &TabMachine {
        match service {
            TabService::Youtube => &self.youtube,
            TabService::Spotify => &self.spotify,
        }
    }

    const fn machine_mut(&mut self, service: TabService) -> &mut TabMachine {
        match service {
            TabService::Youtube => &mut self.youtube,
            TabService::Spotify => &mut self.spotify,
        }
    }

    /// Sends the commands in order. A connection that cannot take them is given up.
    fn send(&mut self, service: TabService, output: Output) -> Vec<TabEvent> {
        for command in output.commands {
            if !self.link.as_ref().is_some_and(|link| link.send(command)) {
                self.disconnect();
                break;
            }
        }
        output
            .events
            .into_iter()
            .map(|event| TabEvent { service, event })
            .collect()
    }

    /// Runs one step of every machine and sends what each of them asks for.
    fn send_each(&mut self, mut step: impl FnMut(&mut TabMachine) -> Output) -> Vec<TabEvent> {
        let mut events = Vec::new();
        for service in TabService::ALL {
            let output = step(self.machine_mut(service));
            events.extend(self.send(service, output));
        }
        events
    }

    fn disconnect(&mut self) {
        self.link = None;
        for service in TabService::ALL {
            self.machine_mut(service).disconnect();
        }
    }

    fn receive(&mut self, event: LinkEvent, now: Instant) -> Vec<TabEvent> {
        let current = self.link.as_ref().map(Link::id);
        match event {
            LinkEvent::Connected(link) => {
                self.link = Some(link);
                self.send_each(|machine| machine.connect(now))
            }
            LinkEvent::Report { link, report } if current == Some(link) => {
                let service = session_service(report.service());
                let output = self.machine_mut(service).report(report, now);
                self.send(service, output)
            }
            LinkEvent::Disconnected { link } if current == Some(link) => {
                self.disconnect();
                Vec::new()
            }
            LinkEvent::Report { .. } | LinkEvent::Disconnected { .. } => Vec::new(),
        }
    }

    pub(super) fn tick(&mut self, now: Instant, session_plays: bool) -> Vec<TabEvent> {
        self.send_each(|machine| machine.tick(now, session_plays))
    }

    /// Returns what the session has to know about the tabs, or `None` without a tab player.
    pub(super) fn players(&self) -> Option<TabPlayers> {
        let hub = self.hub.as_ref()?;
        let mut players = TabPlayers::initial();
        for service in TabService::ALL {
            players.set(
                service,
                match self.machine(service).level() {
                    TabLevel::Connected => TabPlayer::Connected,
                    TabLevel::Attention => TabPlayer::Attention,
                    TabLevel::AccessNeeded => TabPlayer::AccessNeeded,
                    TabLevel::Cooldown => TabPlayer::Cooldown,
                    TabLevel::Disconnected if matches!(hub.presence(), Presence::Outdated) => {
                        TabPlayer::Outdated
                    }
                    TabLevel::Disconnected => TabPlayer::Waiting,
                },
            );
        }
        Some(players)
    }

    /// Applies an effect of the selected tab entry.
    pub(super) fn apply(
        &mut self,
        service: TabService,
        effect: &SessionEffect,
        now: Instant,
    ) -> Result<(), String> {
        let machine = self.machine_mut(service);
        let output = match effect {
            SessionEffect::Load {
                session_id,
                source,
                position_ms,
                autoplay,
                volume,
                muted,
                rate,
                ..
            } => {
                let media_id = source_media_id(source, service)
                    .filter(|id| protocol_service(service).accepts_media(id))
                    .and_then(|id| MediaId::try_from(id.clone()).ok())
                    .ok_or("the source has no valid ID of its service")?;
                let selection = Selection {
                    session: session_id.clone(),
                    media_id,
                    position_ms: *position_ms,
                    settings: settings(*volume, *muted, *rate),
                };
                machine.load(selection, *autoplay, now)
            }
            SessionEffect::Play { .. } => machine.play(now),
            SessionEffect::Pause { .. } => machine.pause(now),
            SessionEffect::Stop { .. } => machine.leave(now),
            SessionEffect::Seek { position_ms, .. } => machine.seek(*position_ms),
            SessionEffect::Settings {
                volume,
                muted,
                rate,
                ..
            } => machine.settings(settings(*volume, *muted, *rate)),
        };
        // An effect never makes events, since the session already knows what it wants.
        self.send(service, output);
        Ok(())
    }

    /// Silences the tab of a service because the session plays elsewhere or not at all.
    pub(super) fn leave(&mut self, service: TabService, now: Instant) {
        let output = self.machine_mut(service).leave(now);
        self.send(service, output);
    }

    /// Silences every tab.
    pub(super) fn leave_all(&mut self, now: Instant) {
        self.send_each(|machine| machine.leave(now));
    }

    /// Brings the tab of a service to the front and returns whether there is one.
    fn show(&mut self, service: TabService) -> bool {
        let output = self.machine(service).show();
        let shown = !output.commands.is_empty();
        self.send(service, output);
        shown && self.link.is_some()
    }

    /// Closes the tabs and then the connection, before the app exits.
    fn close(&mut self) {
        self.send_each(TabMachine::release);
        *self = Self::new(None);
    }
}

fn settings(volume: f64, muted: bool, rate: f64) -> Settings {
    Settings {
        volume: volume.clamp(*VOLUMES.start(), *VOLUMES.end()),
        muted,
        rate: rate.clamp(*RATES.start(), *RATES.end()),
    }
}

/// Returns what one event means for the selected entry, which has to be of the same service.
fn steps(state: &SessionPolicy, event: TabEvent, now_ms: i64) -> Vec<Step> {
    let TabEvent { service, event } = event;
    let Some(entry) = state
        .current_entry()
        .filter(|entry| entry.backend.tab_service() == Some(service))
    else {
        return Vec::new();
    };
    match event {
        Event::Paused => vec![Step::Intent(SessionIntent::Pause)],
        Event::Resumed => vec![Step::Intent(SessionIntent::Play)],
        Event::Observed(observation) => {
            let unavailable = observation.status == TabStatus::Unavailable;
            let mut steps = vec![Step::Observe(session_observation(
                state,
                entry,
                service,
                observation,
            ))];
            if unavailable {
                steps.extend(save(entry, service, None, now_ms));
            }
            steps
        }
        Event::Described(details) => save(entry, service, Some(details), now_ms)
            .into_iter()
            .collect(),
    }
}

fn session_observation(
    state: &SessionPolicy,
    entry: &SessionQueueEntry,
    service: TabService,
    observation: Observation,
) -> SessionObservation {
    let status = match observation.status {
        TabStatus::Loading => SessionStatus::Loading,
        TabStatus::Ready => SessionStatus::Ready,
        TabStatus::Playing => SessionStatus::Playing,
        TabStatus::Paused => SessionStatus::Paused,
        TabStatus::Ended => SessionStatus::Ended,
        TabStatus::Refused | TabStatus::Unavailable => SessionStatus::Error,
    };
    SessionObservation {
        session_id: state.session_id.clone(),
        generation: state.generation,
        sequence: state.last_sequence.saturating_add(1),
        source_identity: entry.source.identity.clone(),
        status,
        position_ms: observation.position_ms,
        duration_ms: observation.duration_ms,
        error: (status == SessionStatus::Error).then(|| unavailable_code(service).to_string()),
        ad: observation.ad,
    }
}

/// Returns what the library learns about the song or video, where no details mean that the page
/// cannot play it. A preview of a source that is not in the library must not add it.
fn save(
    entry: &SessionQueueEntry,
    service: TabService,
    details: Option<SongDetails>,
    now_ms: i64,
) -> Option<Step> {
    entry.item_id.as_ref()?;
    let media_id = source_media_id(&entry.source, service)?.clone();
    let resolution_state = if details.is_some() {
        MusicYouTubeResolutionState::Ready
    } else {
        MusicYouTubeResolutionState::Unavailable
    };
    let (title, creator, image_id, duration_ms) = match details {
        Some(details) if details.media_id.as_str() == media_id => (
            details.title.map(String::from).unwrap_or_default(),
            details
                .creator
                .map(|creator| creator.as_str().chars().take(MAX_CREATOR_CHARS).collect())
                .unwrap_or_default(),
            details.image_id.map(String::from),
            details
                .duration_ms
                .and_then(|duration| i64::try_from(duration).ok()),
        ),
        Some(_) => return None,
        None => (String::new(), String::new(), None, None),
    };
    Some(Step::Save(match service {
        TabService::Youtube => MediaWrite::Youtube(MusicYouTubeVideoWrite {
            video_id: media_id,
            title,
            channel: creator,
            duration_ms,
            resolution_state,
            resolved_at_ms: now_ms,
        }),
        TabService::Spotify => MediaWrite::Spotify(MusicSpotifyTrackWrite {
            track_id: media_id,
            title,
            artist: creator,
            image_id,
            duration_ms,
            resolution_state,
            resolved_at_ms: now_ms,
        }),
    }))
}

impl Owner {
    pub(super) async fn receive_tab_event(&mut self, event: LinkEvent) -> MusicLibraryResult<()> {
        let events = self.tab.receive(event, Instant::now());
        self.follow_tab(events).await
    }

    /// Brings the session up to date with the tab. A vault that changes hands learns nothing.
    pub(super) async fn follow_tab(&mut self, events: Vec<TabEvent>) -> MusicLibraryResult<()> {
        if self.frozen || self.lifecycle.is_revoked() || self.pool.is_none() {
            return Ok(());
        }
        self.sync_tab_players().await?;
        for event in events {
            for step in steps(&self.state, event, now_ms()) {
                match step {
                    Step::Intent(intent) => self.intent(intent, None).await?,
                    Step::Observe(observation) => self.observation(observation).await?,
                    Step::Save(write) => {
                        if let Err(error) = self.save_tab_media(write).await {
                            eprintln!("music session: save what the tab reports: {error}");
                        }
                    }
                }
            }
        }
        self.sync_tab_players().await
    }

    async fn sync_tab_players(&mut self) -> MusicLibraryResult<()> {
        let Some(players) = self.tab.players() else {
            return Ok(());
        };
        for service in TabService::ALL {
            let player = players.get(service);
            if player != self.state.tab_players.get(service) {
                self.intent(SessionIntent::TabPlayer { service, player }, None)
                    .await?;
            }
        }
        Ok(())
    }

    /// Saves what the tab reports. The open library and the queue then show a name that only the
    /// page knows, such as that of a video whose owner blocks embedding.
    async fn save_tab_media(&mut self, write: MediaWrite) -> MusicLibraryResult<()> {
        let (MediaWrite::Youtube(MusicYouTubeVideoWrite {
            resolution_state, ..
        })
        | MediaWrite::Spotify(MusicSpotifyTrackWrite {
            resolution_state, ..
        })) = &write;
        let described = *resolution_state == MusicYouTubeResolutionState::Ready;
        let changed = {
            let _permit = self.write_permit().await?;
            let pool = self
                .pool
                .as_ref()
                .ok_or_else(|| MusicLibraryError::conflict("Music vault is not active"))?;
            match write {
                MediaWrite::Youtube(write) => {
                    ganbaru_music_library::youtube::update_video(pool, write).await?
                }
                MediaWrite::Spotify(write) => {
                    ganbaru_music_library::spotify::update_track(pool, write).await?
                }
            }
        };
        if !changed {
            return Ok(());
        }
        crate::sync::emit_applied(&self.app, vec![music::ITEMS.name.to_string()]);
        if described {
            self.refresh(None).await?;
        }
        Ok(())
    }

    /// Listens for a browser when the queue has entries that need one.
    pub(super) async fn open_tab_for_queue(&self) {
        if self
            .state
            .queue
            .iter()
            .any(|entry| entry.backend.tab_service().is_some())
        {
            youtube_tab::open_or_log(&self.app).await;
        }
    }

    /// Listens for a browser when the library has songs or videos that only a browser plays.
    pub(super) async fn open_tab_for_library(&self) {
        let Some(pool) = &self.pool else {
            return;
        };
        let needed = match ganbaru_music_library::youtube::has_videos(pool).await {
            Ok(false) => ganbaru_music_library::spotify::has_tracks(pool).await,
            result => result,
        };
        match needed {
            Ok(true) => youtube_tab::open_or_log(&self.app).await,
            Ok(false) => {}
            Err(error) => eprintln!("music session: look for browser music: {error}"),
        }
    }

    /// Whether music sounds or is about to, in whatever player.
    pub(super) fn session_plays(&self) -> bool {
        matches!(
            self.state.status,
            SessionStatus::Playing | SessionStatus::Loading
        )
    }

    pub(super) fn show_tab(&mut self, service: TabService) -> MusicLibraryResult<()> {
        if self.tab.show(service) {
            Ok(())
        } else {
            Err(MusicLibraryError::conflict(
                "No browser tab plays this service for Music now",
            ))
        }
    }

    pub(super) fn close_tabs(&mut self) {
        self.tab.close();
    }
}

/// Installs the tab player and passes its events to the owner one at a time, so that reports
/// cannot fill the queue that the user's own requests go through.
pub(super) fn setup(app: &tauri::AppHandle, sender: mpsc::Sender<Message>) -> TabDriver {
    let mut events = match youtube_tab::setup(app) {
        Ok(events) => events,
        Err(error) => {
            eprintln!("music session: install the Music tab player: {error}");
            return TabDriver::new(None);
        }
    };
    tauri::async_runtime::spawn(async move {
        while let Some(event) = events.recv().await {
            let (reply, response) = oneshot::channel();
            let message = Message {
                request: Request::Tab(event),
                expected_vault: None,
                reply: Some(reply),
            };
            if sender.send(message).await.is_err() {
                return;
            }
            if let Ok(Err(error)) = response.await {
                eprintln!("music session: follow a browser tab: {error}");
            }
        }
    });
    TabDriver::new(youtube_tab::hub(app))
}

/// Brings the managed browser tab of a service to the front.
pub(crate) async fn show_tab(
    app: &tauri::AppHandle,
    service: TabService,
) -> MusicLibraryResult<()> {
    request(app, Request::ShowTab(service)).await.map(|_| ())
}

/// Closes the managed browser tabs because the app exits.
pub(crate) async fn release_tabs(app: &tauri::AppHandle) {
    let Some(runtime) = app.try_state::<MusicSessionState>() else {
        return;
    };
    let (reply, response) = oneshot::channel();
    let message = Message {
        request: Request::CloseTabs,
        expected_vault: None,
        reply: Some(reply),
    };
    if runtime.sender.send(message).await.is_ok() {
        // The connection reports the end, so an owner that is gone changes nothing here.
        let _ = response.await;
    }
}
