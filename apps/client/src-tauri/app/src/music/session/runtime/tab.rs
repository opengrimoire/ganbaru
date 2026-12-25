//! Connects the Music owner to the browser tab that plays YouTube.

use super::*;
use crate::music::youtube_tab::{self, Hub, Link, LinkEvent, Presence};
use ganbaru_music_library::{MusicYouTubeResolutionState, MusicYouTubeVideoWrite};
use ganbaru_sync::manifest::vault::music;
use ganbaru_youtube_tab::{
    player::{Event, Observation, Output, Selection, Settings, TabLevel, TabMachine, VideoDetails},
    protocol::{TabStatus, VideoId},
};
use std::{sync::Arc, time::Instant};

#[cfg(test)]
mod tests;

/// Error text that the frontend turns into a message about the video.
const VIDEO_UNAVAILABLE: &str = "youtube-unavailable";
const MAX_CHANNEL_CHARS: usize = 300;
const VOLUMES: std::ops::RangeInclusive<f64> = 0.0..=1.0;
const RATES: std::ops::RangeInclusive<f64> = 0.25..=2.0;

/// The player state, and the connection that its commands use.
#[derive(Default)]
pub(super) struct TabDriver {
    /// Missing when the tab player is not installed or the app exits.
    hub: Option<Arc<Hub>>,
    link: Option<Link>,
    machine: TabMachine,
}

/// What the session does about one event of the tab.
#[derive(Debug, PartialEq)]
enum Step {
    Intent(SessionIntent),
    Observe(SessionObservation),
    Save(MusicYouTubeVideoWrite),
}

impl TabDriver {
    pub(super) fn new(hub: Option<Arc<Hub>>) -> Self {
        Self {
            hub,
            ..Self::default()
        }
    }

    /// Sends the commands in order. A connection that cannot take them is given up.
    fn send(&mut self, output: Output) -> Vec<Event> {
        for command in output.commands {
            if !self.link.as_ref().is_some_and(|link| link.send(command)) {
                self.disconnect();
                break;
            }
        }
        output.events
    }

    fn disconnect(&mut self) {
        self.link = None;
        self.machine.disconnect();
    }

    fn receive(&mut self, event: LinkEvent, now: Instant) -> Vec<Event> {
        let current = self.link.as_ref().map(Link::id);
        match event {
            LinkEvent::Connected(link) => {
                self.link = Some(link);
                let output = self.machine.connect(now);
                self.send(output)
            }
            LinkEvent::Report { link, report } if current == Some(link) => {
                let output = self.machine.report(report, now);
                self.send(output)
            }
            LinkEvent::Disconnected { link } if current == Some(link) => {
                self.disconnect();
                Vec::new()
            }
            LinkEvent::Report { .. } | LinkEvent::Disconnected { .. } => Vec::new(),
        }
    }

    pub(super) fn tick(&mut self, now: Instant) -> Vec<Event> {
        let output = self.machine.tick(now);
        self.send(output)
    }

    /// Returns what the session has to know about the tab, or `None` without a tab player.
    pub(super) fn player(&self) -> Option<TabPlayer> {
        let hub = self.hub.as_ref()?;
        Some(match self.machine.level() {
            TabLevel::Connected => TabPlayer::Connected,
            TabLevel::Attention => TabPlayer::Attention,
            TabLevel::AccessNeeded => TabPlayer::AccessNeeded,
            TabLevel::Cooldown => TabPlayer::Cooldown,
            TabLevel::Disconnected if matches!(hub.presence(), Presence::Outdated) => {
                TabPlayer::Outdated
            }
            TabLevel::Disconnected => TabPlayer::Waiting,
        })
    }

    /// Applies an effect of the selected tab entry.
    pub(super) fn apply(&mut self, effect: &SessionEffect, now: Instant) -> Result<(), String> {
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
                let video_id = source
                    .video_id
                    .clone()
                    .and_then(|id| VideoId::try_from(id).ok())
                    .ok_or("the YouTube source has no valid video ID")?;
                let selection = Selection {
                    session: session_id.clone(),
                    video_id,
                    position_ms: *position_ms,
                    settings: settings(*volume, *muted, *rate),
                };
                self.machine.load(selection, *autoplay, now)
            }
            SessionEffect::Play { .. } => self.machine.play(now),
            SessionEffect::Pause { .. } => self.machine.pause(now),
            SessionEffect::Stop { .. } => self.machine.leave(now),
            SessionEffect::Seek { position_ms, .. } => self.machine.seek(*position_ms),
            SessionEffect::Settings {
                volume,
                muted,
                rate,
                ..
            } => self.machine.settings(settings(*volume, *muted, *rate)),
        };
        // An effect never makes events, since the session already knows what it wants.
        self.send(output);
        Ok(())
    }

    /// Silences the tab because the session plays elsewhere or not at all.
    pub(super) fn leave(&mut self, now: Instant) {
        let output = self.machine.leave(now);
        self.send(output);
    }

    /// Brings the tab to the front and returns whether there is one.
    fn show(&mut self) -> bool {
        let output = self.machine.show();
        let shown = !output.commands.is_empty();
        self.send(output);
        shown && self.link.is_some()
    }

    /// Closes the tab and then the connection, before the app exits.
    fn close(&mut self) {
        let output = self.machine.release();
        self.send(output);
        *self = Self::default();
    }
}

fn settings(volume: f64, muted: bool, rate: f64) -> Settings {
    Settings {
        volume: volume.clamp(*VOLUMES.start(), *VOLUMES.end()),
        muted,
        rate: rate.clamp(*RATES.start(), *RATES.end()),
    }
}

/// Returns what one event means for the selected entry, which has to be a tab entry.
fn steps(state: &SessionPolicy, event: Event, now_ms: i64) -> Vec<Step> {
    let Some(entry) = state
        .current_entry()
        .filter(|entry| entry.backend == SessionBackend::YoutubeTab)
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
                observation,
            ))];
            if unavailable {
                steps.extend(save(entry, None, now_ms));
            }
            steps
        }
        Event::Described(details) => save(entry, Some(details), now_ms).into_iter().collect(),
    }
}

fn session_observation(
    state: &SessionPolicy,
    entry: &SessionQueueEntry,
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
        error: (status == SessionStatus::Error).then(|| VIDEO_UNAVAILABLE.to_string()),
        ad: observation.ad,
    }
}

/// Returns what the library learns about the video, where no details mean that the page cannot
/// play it. A preview of a video that is not in the library must not add it.
fn save(entry: &SessionQueueEntry, details: Option<VideoDetails>, now_ms: i64) -> Option<Step> {
    entry.item_id.as_ref()?;
    let video_id = entry.source.video_id.clone()?;
    let write = match details {
        Some(details) if details.video_id.as_str() == video_id => MusicYouTubeVideoWrite {
            video_id,
            title: details.title.map(String::from).unwrap_or_default(),
            channel: details
                .channel
                .map(|channel| channel.as_str().chars().take(MAX_CHANNEL_CHARS).collect())
                .unwrap_or_default(),
            duration_ms: details
                .duration_ms
                .and_then(|duration| i64::try_from(duration).ok()),
            resolution_state: MusicYouTubeResolutionState::Ready,
            resolved_at_ms: now_ms,
        },
        Some(_) => return None,
        None => MusicYouTubeVideoWrite {
            video_id,
            title: String::new(),
            channel: String::new(),
            duration_ms: None,
            resolution_state: MusicYouTubeResolutionState::Unavailable,
            resolved_at_ms: now_ms,
        },
    };
    Some(Step::Save(write))
}

impl Owner {
    pub(super) async fn receive_tab_event(&mut self, event: LinkEvent) -> MusicLibraryResult<()> {
        let events = self.tab.receive(event, Instant::now());
        self.follow_tab(events).await
    }

    /// Brings the session up to date with the tab. A vault that changes hands learns nothing.
    pub(super) async fn follow_tab(&mut self, events: Vec<Event>) -> MusicLibraryResult<()> {
        if self.frozen || self.lifecycle.is_revoked() || self.pool.is_none() {
            return Ok(());
        }
        self.sync_tab_player().await?;
        for event in events {
            for step in steps(&self.state, event, now_ms()) {
                match step {
                    Step::Intent(intent) => self.intent(intent, None).await?,
                    Step::Observe(observation) => self.observation(observation).await?,
                    Step::Save(write) => {
                        if let Err(error) = self.save_tab_video(write).await {
                            eprintln!("music session: save what the YouTube tab reports: {error}");
                        }
                    }
                }
            }
        }
        self.sync_tab_player().await
    }

    async fn sync_tab_player(&mut self) -> MusicLibraryResult<()> {
        match self.tab.player() {
            Some(player) if player != self.state.tab_player => {
                self.intent(SessionIntent::TabPlayer { player }, None).await
            }
            _ => Ok(()),
        }
    }

    /// Saves what the tab reports. The open library and the queue then show a name that only the
    /// page knows, such as that of a video whose owner blocks embedding.
    async fn save_tab_video(&mut self, write: MusicYouTubeVideoWrite) -> MusicLibraryResult<()> {
        let described = write.resolution_state == MusicYouTubeResolutionState::Ready;
        let changed = {
            let _permit = self.write_permit().await?;
            let pool = self
                .pool
                .as_ref()
                .ok_or_else(|| MusicLibraryError::conflict("Music vault is not active"))?;
            ganbaru_music_library::youtube::update_video(pool, write).await?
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
            .any(|entry| entry.backend == SessionBackend::YoutubeTab)
        {
            youtube_tab::open_or_log(&self.app).await;
        }
    }

    /// Listens for a browser when the library has YouTube videos.
    pub(super) async fn open_tab_for_library(&self) {
        let Some(pool) = &self.pool else {
            return;
        };
        match ganbaru_music_library::youtube::has_videos(pool).await {
            Ok(true) => youtube_tab::open_or_log(&self.app).await,
            Ok(false) => {}
            Err(error) => eprintln!("music session: look for YouTube videos: {error}"),
        }
    }

    pub(super) fn show_tab(&mut self) -> MusicLibraryResult<()> {
        if self.tab.show() {
            Ok(())
        } else {
            Err(MusicLibraryError::conflict(
                "No browser tab plays YouTube for Music now",
            ))
        }
    }

    pub(super) fn close_tab(&mut self) {
        self.tab.close();
    }
}

/// Installs the tab player and passes its events to the owner one at a time, so that reports
/// cannot fill the queue that the user's own requests go through.
pub(super) fn setup(app: &tauri::AppHandle, sender: mpsc::Sender<Message>) -> TabDriver {
    let mut events = match youtube_tab::setup(app) {
        Ok(events) => events,
        Err(error) => {
            eprintln!("music session: install the YouTube tab player: {error}");
            return TabDriver::default();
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
                eprintln!("music session: follow the YouTube tab: {error}");
            }
        }
    });
    TabDriver::new(youtube_tab::hub(app))
}

/// Brings the managed browser tab to the front.
pub(crate) async fn show_youtube_tab(app: &tauri::AppHandle) -> MusicLibraryResult<()> {
    request(app, Request::ShowTab).await.map(|_| ())
}

/// Closes the managed browser tab because the app exits.
pub(crate) async fn release_youtube_tab(app: &tauri::AppHandle) {
    let Some(runtime) = app.try_state::<MusicSessionState>() else {
        return;
    };
    let (reply, response) = oneshot::channel();
    let message = Message {
        request: Request::CloseTab,
        expected_vault: None,
        reply: Some(reply),
    };
    if runtime.sender.send(message).await.is_ok() {
        // The connection reports the end, so an owner that is gone changes nothing here.
        let _ = response.await;
    }
}
