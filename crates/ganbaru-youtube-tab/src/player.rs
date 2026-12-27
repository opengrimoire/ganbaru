//! The browser tab as the app sees it.
//!
//! [`TabMachine`] turns what the session wants into commands for the extension, and what the
//! extension reports into events for the session. It reads no clock and has no input or output of
//! its own. A tab that fails to start is a problem of this device and never one of the song. Each
//! music service has a machine and a tab of its own.

use crate::protocol::{
    AttentionReason, Command, ImageId, MediaId, PageText, Report, Service, TabStatus,
};
use std::{
    mem,
    time::{Duration, Instant},
};

#[cfg(test)]
mod tests;

/// Longest wait for a song to start, without the time that ads take.
pub const START_LIMIT: Duration = Duration::from_secs(25);
/// Rest after a tab failed to start.
pub const COOLDOWN: Duration = Duration::from_secs(60);
/// Longest time that an unused tab keeps its memory.
pub const RELEASE_AFTER: Duration = Duration::from_secs(10 * 60);

/// What the tab can do for the session now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabLevel {
    /// No browser is connected.
    Disconnected,
    Connected,
    /// The tab cannot start until the user acts in it.
    Attention,
    /// The tab cannot open until the user turns the service on in the extension.
    AccessNeeded,
    /// The tab failed to start and rests.
    Cooldown,
}

/// The selection that the session wants in the tab.
#[derive(Clone, Debug, PartialEq)]
pub struct Selection {
    pub session: String,
    pub media_id: MediaId,
    pub position_ms: u64,
    pub settings: Settings,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub volume: f64,
    pub muted: bool,
    pub rate: f64,
}

/// Media state of the selected song.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Observation {
    pub status: TabStatus,
    pub position_ms: u64,
    pub duration_ms: Option<u64>,
    /// An ad plays, so position and duration keep their last values.
    pub ad: bool,
}

/// What the page says about the song that it plays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SongDetails {
    pub service: Service,
    pub media_id: MediaId,
    pub title: Option<PageText>,
    pub creator: Option<PageText>,
    pub image_id: Option<ImageId>,
    pub duration_ms: Option<u64>,
}

impl SongDetails {
    /// Takes the fields that were still unknown, and returns whether there were any. Known fields
    /// stay, since the duration of a live stream grows with every report.
    fn complete(&mut self, reported: Self) -> bool {
        let before = self.clone();
        self.title = self.title.take().or(reported.title);
        self.creator = self.creator.take().or(reported.creator);
        self.image_id = self.image_id.take().or(reported.image_id);
        self.duration_ms = self.duration_ms.or(reported.duration_ms);
        *self != before
    }
}

/// What happened in the tab for the selected song.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Observed(Observation),
    /// The user paused or closed the tab.
    Paused,
    /// The user started playback in the browser.
    Resumed,
    /// The page names the song. Repeated only when it names more than before.
    Described(SongDetails),
}

/// What follows from one input. The commands go out in order.
#[derive(Debug, Default, PartialEq)]
pub struct Output {
    pub commands: Vec<Command>,
    pub events: Vec<Event>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Availability {
    Disconnected,
    Connected,
    CoolingDown { until: Instant },
}

#[derive(Debug)]
struct Wanted {
    selection: Selection,
    duration_ms: Option<u64>,
    play: bool,
}

#[derive(Debug)]
enum Tab {
    Unloaded,
    Loaded(Loaded),
}

#[derive(Debug)]
struct Loaded {
    service: Service,
    session: String,
    generation: u64,
    media_id: MediaId,
    last_sequence: Option<u64>,
    phase: Phase,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Resting {
        since: Instant,
    },
    Starting {
        deadline: Instant,
    },
    /// An ad plays, and the time left to start waits for its end.
    Advert {
        remaining: Duration,
    },
    Playing,
    NeedsUser {
        reason: AttentionReason,
        since: Instant,
    },
}

#[derive(Clone, Copy)]
enum Action {
    Play,
    Pause,
    Release,
    Show,
}

impl Loaded {
    fn command(&self, action: Action) -> Command {
        let service = self.service;
        let session = self.session.clone();
        let generation = self.generation;
        match action {
            Action::Play => Command::Play {
                service,
                session,
                generation,
            },
            Action::Pause => Command::Pause {
                service,
                session,
                generation,
            },
            Action::Release => Command::Release {
                service,
                session,
                generation,
            },
            Action::Show => Command::Show {
                service,
                session,
                generation,
            },
        }
    }

    fn matches(&self, session: &str, generation: u64) -> bool {
        self.session == session && self.generation == generation
    }

    /// Stops the tab. A tab that needs the user keeps needing them.
    fn rest(&mut self, now: Instant, output: &mut Output) {
        if !matches!(self.phase, Phase::Resting { .. }) {
            output.commands.push(self.command(Action::Pause));
        }
        if !matches!(self.phase, Phase::NeedsUser { .. }) {
            self.phase = Phase::Resting { since: now };
        }
    }
}

/// Owner of the managed tab and of every transition that it makes.
#[derive(Debug)]
pub struct TabMachine {
    service: Service,
    availability: Availability,
    wanted: Option<Wanted>,
    tab: Tab,
    /// Generation of the last `load`. It is separate from the generation of the session.
    generation: u64,
    described: Option<SongDetails>,
}

impl TabMachine {
    /// Creates the owner of the tab of one service.
    pub const fn new(service: Service) -> Self {
        Self {
            service,
            availability: Availability::Disconnected,
            wanted: None,
            tab: Tab::Unloaded,
            generation: 0,
            described: None,
        }
    }

    /// Returns what the tab can do now.
    pub fn level(&self) -> TabLevel {
        match (&self.availability, &self.tab) {
            (Availability::Disconnected, _) => TabLevel::Disconnected,
            (Availability::CoolingDown { .. }, _) => TabLevel::Cooldown,
            (
                Availability::Connected,
                Tab::Loaded(Loaded {
                    phase: Phase::NeedsUser { reason, .. },
                    ..
                }),
            ) => match reason {
                AttentionReason::Hidden | AttentionReason::Click => TabLevel::Attention,
                AttentionReason::Access => TabLevel::AccessNeeded,
            },
            (Availability::Connected, _) => TabLevel::Connected,
        }
    }

    /// Starts over with a newly connected browser, which learns the selection first.
    pub fn connect(&mut self, now: Instant) -> Output {
        self.availability = Availability::Connected;
        self.tab = Tab::Unloaded;
        let mut output = Output::default();
        self.send_load(false, now, &mut output);
        output
    }

    /// Forgets the browser. Playback does not start again by itself when it returns.
    pub fn disconnect(&mut self) {
        self.availability = Availability::Disconnected;
        self.tab = Tab::Unloaded;
        if let Some(wanted) = &mut self.wanted {
            wanted.play = false;
        }
    }

    /// Selects a song for the tab.
    pub fn load(&mut self, selection: Selection, autoplay: bool, now: Instant) -> Output {
        self.wanted = Some(Wanted {
            selection,
            duration_ms: None,
            play: false,
        });
        let mut output = Output::default();
        self.send_load(autoplay, now, &mut output);
        output
    }

    fn send_load(&mut self, autoplay: bool, now: Instant, output: &mut Output) {
        let Some(wanted) = &mut self.wanted else {
            return;
        };
        let autoplay = match self.availability {
            Availability::Disconnected => return,
            Availability::Connected => autoplay,
            Availability::CoolingDown { .. } => false,
        };
        wanted.play = autoplay;
        self.generation += 1;
        let Selection {
            session,
            media_id,
            position_ms,
            settings,
        } = &wanted.selection;
        output.commands.push(Command::Load {
            service: self.service,
            session: session.clone(),
            generation: self.generation,
            media_id: media_id.clone(),
            position_ms: *position_ms,
            autoplay,
            volume: settings.volume,
            muted: settings.muted,
            rate: settings.rate,
        });
        self.tab = Tab::Loaded(Loaded {
            service: self.service,
            session: session.clone(),
            generation: self.generation,
            media_id: media_id.clone(),
            last_sequence: None,
            phase: if autoplay {
                Phase::Starting {
                    deadline: now + START_LIMIT,
                }
            } else {
                Phase::Resting { since: now }
            },
        });
    }

    /// Plays the selected song. A released tab opens again at the kept position.
    pub fn play(&mut self, now: Instant) -> Output {
        let mut output = Output::default();
        let Some(wanted) = &mut self.wanted else {
            return output;
        };
        if self.availability != Availability::Connected {
            return output;
        }
        let Tab::Loaded(tab) = &mut self.tab else {
            self.send_load(true, now, &mut output);
            return output;
        };
        let started = wanted.play
            && matches!(
                tab.phase,
                Phase::Starting { .. } | Phase::Advert { .. } | Phase::Playing
            );
        wanted.play = true;
        if started {
            return output;
        }
        output.commands.push(tab.command(Action::Play));
        if !matches!(tab.phase, Phase::NeedsUser { .. }) {
            tab.phase = Phase::Starting {
                deadline: now + START_LIMIT,
            };
        }
        output
    }

    /// Pauses the selected song and keeps it selected.
    pub fn pause(&mut self, now: Instant) -> Output {
        let mut output = Output::default();
        if let Some(wanted) = &mut self.wanted {
            wanted.play = false;
        }
        if let Tab::Loaded(tab) = &mut self.tab {
            tab.rest(now, &mut output);
        }
        output
    }

    /// Silences the tab because the session plays elsewhere or not at all.
    pub fn leave(&mut self, now: Instant) -> Output {
        if self.wanted.is_none() {
            return Output::default();
        }
        let output = self.pause(now);
        self.wanted = None;
        output
    }

    /// Moves the selected song to a position.
    pub fn seek(&mut self, position_ms: u64) -> Output {
        let mut output = Output::default();
        let Some(wanted) = &mut self.wanted else {
            return output;
        };
        wanted.selection.position_ms = position_ms;
        if let Tab::Loaded(tab) = &self.tab {
            output.commands.push(Command::Seek {
                service: tab.service,
                session: tab.session.clone(),
                generation: tab.generation,
                position_ms,
            });
        }
        output
    }

    /// Applies volume, mute, and rate to the selected song.
    pub fn settings(&mut self, settings: Settings) -> Output {
        let mut output = Output::default();
        let Some(wanted) = &mut self.wanted else {
            return output;
        };
        wanted.selection.settings = settings;
        if let Tab::Loaded(tab) = &self.tab {
            output.commands.push(Command::Settings {
                service: tab.service,
                session: tab.session.clone(),
                generation: tab.generation,
                volume: settings.volume,
                muted: settings.muted,
                rate: settings.rate,
            });
        }
        output
    }

    /// Brings the tab to the front. Without a tab there is no command.
    pub fn show(&self) -> Output {
        let mut output = Output::default();
        if let Tab::Loaded(tab) = &self.tab {
            output.commands.push(tab.command(Action::Show));
        }
        output
    }

    /// Closes the tab. The selection and its position stay for the next play.
    pub fn release(&mut self) -> Output {
        let mut output = Output::default();
        if let Tab::Loaded(tab) = mem::replace(&mut self.tab, Tab::Unloaded) {
            output.commands.push(tab.command(Action::Release));
        }
        if let Some(wanted) = &mut self.wanted {
            wanted.play = false;
        }
        output
    }

    /// Applies one report. Reports of an earlier selection or another service change nothing, and
    /// neither do the answers to reads.
    pub fn report(&mut self, report: Report, now: Instant) -> Output {
        if report.service() != self.service {
            return Output::default();
        }
        match report {
            Report::State {
                session,
                generation,
                sequence,
                media_id,
                status,
                position_ms,
                duration_ms,
                title,
                creator,
                image_id,
                ad,
                ..
            } => {
                let Tab::Loaded(tab) = &mut self.tab else {
                    return Output::default();
                };
                if !tab.matches(&session, generation)
                    || tab.media_id != media_id
                    || tab.last_sequence.is_some_and(|last| sequence <= last)
                {
                    return Output::default();
                }
                tab.last_sequence = Some(sequence);
                let mut output = self.state(status, ad, position_ms, duration_ms, now);
                let accepted = output
                    .events
                    .iter()
                    .any(|event| matches!(event, Event::Observed(_)));
                if accepted && !ad && matches!(status, TabStatus::Playing | TabStatus::Paused) {
                    let details = SongDetails {
                        service: self.service,
                        media_id,
                        title,
                        creator,
                        image_id,
                        duration_ms,
                    };
                    output.events.extend(self.describe(details));
                }
                output
            }
            Report::Attention {
                session,
                generation,
                reason,
                ..
            } => {
                if let Some((tab, wanted)) = self.loaded(&session, generation)
                    && wanted.is_some_and(|wanted| wanted.play)
                {
                    tab.phase = Phase::NeedsUser { reason, since: now };
                }
                Output::default()
            }
            Report::Closed {
                session,
                generation,
                ..
            } => self.closed(&session, generation, now),
            Report::Resumed {
                session,
                generation,
                ..
            } => self.resumed(&session, generation, now),
            Report::ReadProgress { .. }
            | Report::Playlist { .. }
            | Report::Song { .. }
            | Report::ReadFailed { .. } => Output::default(),
        }
    }

    fn loaded(
        &mut self,
        session: &str,
        generation: u64,
    ) -> Option<(&mut Loaded, Option<&mut Wanted>)> {
        match &mut self.tab {
            Tab::Loaded(tab) if tab.matches(session, generation) => {
                Some((tab, self.wanted.as_mut()))
            }
            _ => None,
        }
    }

    /// Keeps what the page says about the song, and returns it when it says something new.
    fn describe(&mut self, details: SongDetails) -> Option<Event> {
        let changed = match &mut self.described {
            Some(known) if known.media_id == details.media_id => known.complete(details),
            known => {
                *known = Some(details);
                true
            }
        };
        changed
            .then(|| self.described.clone().map(Event::Described))
            .flatten()
    }

    fn state(
        &mut self,
        status: TabStatus,
        ad: bool,
        position_ms: u64,
        duration_ms: Option<u64>,
        now: Instant,
    ) -> Output {
        let mut output = Output::default();
        let Tab::Loaded(tab) = &mut self.tab else {
            return output;
        };
        let Some(wanted) = &mut self.wanted else {
            if matches!(status, TabStatus::Playing | TabStatus::Ready) {
                refuse(tab, status, now, &mut output);
            }
            return output;
        };
        if !wanted.play {
            match status {
                TabStatus::Playing | TabStatus::Ready => {
                    refuse(tab, status, now, &mut output);
                    return output;
                }
                TabStatus::Paused => {}
                TabStatus::Loading
                | TabStatus::Ended
                | TabStatus::Refused
                | TabStatus::Unavailable => return output,
            }
        }
        match (status, tab.phase) {
            // The answer to an earlier pause can arrive after the next play.
            (TabStatus::Paused, Phase::Starting { .. } | Phase::NeedsUser { .. })
                if wanted.play =>
            {
                return output;
            }
            (TabStatus::Ended, _) if ad => return output,
            (TabStatus::Playing | TabStatus::Loading | TabStatus::Ready, phase) => {
                tab.phase = started_phase(status, ad, phase, now);
            }
            (TabStatus::Ended | TabStatus::Refused | TabStatus::Unavailable, _) => {
                tab.phase = Phase::Resting { since: now };
            }
            (TabStatus::Paused, phase) => {
                if !matches!(phase, Phase::Resting { .. } | Phase::NeedsUser { .. }) {
                    tab.phase = Phase::Resting { since: now };
                }
            }
        }
        if !ad {
            wanted.selection.position_ms = position_ms;
            wanted.duration_ms = duration_ms.or(wanted.duration_ms);
        }
        output.events.push(Event::Observed(Observation {
            status,
            position_ms: wanted.selection.position_ms,
            duration_ms: wanted.duration_ms,
            ad,
        }));
        match status {
            TabStatus::Paused if wanted.play => {
                wanted.play = false;
                output.events.push(Event::Paused);
            }
            TabStatus::Ended | TabStatus::Refused | TabStatus::Unavailable => wanted.play = false,
            _ => {}
        }
        output
    }

    fn closed(&mut self, session: &str, generation: u64, now: Instant) -> Output {
        let mut output = Output::default();
        let Some((tab, wanted)) = self.loaded(session, generation) else {
            return output;
        };
        let needed_user = matches!(tab.phase, Phase::NeedsUser { .. });
        tab.phase = Phase::Resting { since: now };
        if let Some(wanted) = wanted
            && (mem::take(&mut wanted.play) || needed_user)
        {
            output.events.push(Event::Paused);
        }
        output
    }

    fn resumed(&mut self, session: &str, generation: u64, now: Instant) -> Output {
        let mut output = Output::default();
        let Some((tab, wanted)) = self.loaded(session, generation) else {
            return output;
        };
        let Some(wanted) = wanted else {
            refuse(tab, TabStatus::Playing, now, &mut output);
            return output;
        };
        wanted.play = true;
        tab.phase = Phase::Starting {
            deadline: now + START_LIMIT,
        };
        // A tab that the user started works, whatever failed before.
        self.availability = Availability::Connected;
        output.events.push(Event::Resumed);
        output
    }

    /// Applies the time limits. Call it often enough for limits of a few seconds.
    ///
    /// An unused tab keeps its page while the session plays, since a new Spotify tab has to come to
    /// the front once before it can play.
    pub fn tick(&mut self, now: Instant, session_plays: bool) -> Output {
        let mut output = Output::default();
        if let Availability::CoolingDown { until } = self.availability
            && now >= until
        {
            self.availability = Availability::Connected;
        }
        let Tab::Loaded(tab) = &mut self.tab else {
            return output;
        };
        match tab.phase {
            Phase::Starting { deadline } if now >= deadline => {
                tab.rest(now, &mut output);
                self.availability = Availability::CoolingDown {
                    until: now + COOLDOWN,
                };
                if let Some(wanted) = &mut self.wanted {
                    wanted.play = false;
                }
            }
            Phase::Resting { .. } if session_plays => {
                tab.phase = Phase::Resting { since: now };
            }
            Phase::Resting { since } if now.duration_since(since) >= RELEASE_AFTER => {
                output = self.release();
            }
            Phase::NeedsUser { since, .. } if now.duration_since(since) >= RELEASE_AFTER => {
                let waiting = self.wanted.as_ref().is_some_and(|wanted| wanted.play);
                output = self.release();
                if waiting {
                    output.events.push(Event::Paused);
                }
            }
            _ => {}
        }
        output
    }
}

/// Handles a tab that can play while the session does not want it to. It no longer needs the
/// user, and a tab that plays is paused.
fn refuse(tab: &mut Loaded, status: TabStatus, now: Instant, output: &mut Output) {
    if matches!(tab.phase, Phase::NeedsUser { .. }) {
        tab.phase = Phase::Resting { since: now };
        output.commands.push(tab.command(Action::Pause));
    } else if status == TabStatus::Playing {
        output.commands.push(tab.command(Action::Pause));
    }
}

/// Returns the phase after a report that the wanted song loads or plays.
fn started_phase(status: TabStatus, ad: bool, phase: Phase, now: Instant) -> Phase {
    let remaining = match phase {
        Phase::Starting { deadline } => deadline.saturating_duration_since(now),
        Phase::Advert { remaining } => remaining,
        Phase::Resting { .. } | Phase::Playing | Phase::NeedsUser { .. } => START_LIMIT,
    };
    match (status, phase) {
        _ if ad => Phase::Advert { remaining },
        (TabStatus::Playing, _) => Phase::Playing,
        (TabStatus::Loading, Phase::NeedsUser { .. }) => phase,
        // A song that already started may load more without a limit.
        (_, Phase::Starting { .. } | Phase::Playing) => phase,
        _ => Phase::Starting {
            deadline: now + remaining,
        },
    }
}
