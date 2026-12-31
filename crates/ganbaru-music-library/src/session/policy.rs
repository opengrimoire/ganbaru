//! Deterministic queue, membership-boundary, and observation policy.

use super::models::*;
use crate::{
    MusicItemAvailability, MusicListeningOutcome, MusicListeningUpdate, MusicRepeatMode,
    MusicSelectionKind, MusicWeight,
};
use ganbaru_sync::domains::music::is_spotify_id;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// End of a skip range that runs to the end of its track, whatever the length of the track is.
pub const SKIP_TO_END_MS: u64 = 86_400_000;
/// How close to the end of a track a skip counts as its end, since shown durations are rounded to a second.
const SKIP_END_TOLERANCE_MS: u64 = 1_000;
/// How much of a kept part plays before its end when a seek lands on that end.
const KEPT_END_CUE_MS: u64 = 1_000;

/// Returns where to play from to hear the end of a kept part.
fn end_cue(part: &SessionSkipRange) -> u64 {
    part.end_ms
        .saturating_sub(KEPT_END_CUE_MS)
        .max(part.start_ms)
}

impl SessionQueueEntry {
    /// Returns where playback continues when `position_ms` is inside a skipped part.
    fn skip_target(&self, position_ms: u64) -> Option<u64> {
        let mut target = position_ms;
        while let Some(range) = self
            .skip_ranges
            .iter()
            .find(|range| target >= range.start_ms && target < range.end_ms)
        {
            target = range.end_ms;
        }
        (target != position_ms).then_some(target)
    }
}

/// Activation failures remain visible without pausing unrelated accepted playback.
#[cfg(not(target_os = "ios"))]
#[derive(Clone, Debug)]
pub enum ContextFailure {
    Calendar(String),
    Soundscape(String),
}

#[derive(Clone, Debug, Default)]
pub struct Transition {
    pub effects: Vec<SessionEffect>,
    pub listening: Vec<MusicListeningUpdate>,
    pub changed: bool,
}

#[derive(Clone, Debug)]
pub struct SessionPolicy {
    pub session_id: String,
    pub revision: u64,
    pub generation: u64,
    pub queue_revision: u64,
    pub queue: Arc<Vec<SessionQueueEntry>>,
    pub definition: Option<SessionQueueIntent>,
    pub current: Option<usize>,
    pub playlist_id: Option<String>,
    pub queue_name: String,
    pub owner: SessionOwner,
    pub context: Option<SessionContext>,
    pub status: SessionStatus,
    pub position_ms: u64,
    pub duration_ms: Option<u64>,
    pub volume: f64,
    pub muted: bool,
    pub rate: f64,
    selection_volume: Option<f64>,
    selection_rate: Option<f64>,
    pub order: PlaybackOrder,
    pub repeat_mode: MusicRepeatMode,
    pub online: bool,
    pub browser_host: bool,
    pub tab_players: TabPlayers,
    /// Whether the last observation came from an advertisement instead of the selected source.
    pub ad: bool,
    pub issue: Option<SessionIssue>,
    pub error: Option<String>,
    #[cfg(not(target_os = "ios"))]
    pub context_error: Option<ContextFailure>,
    pub history: Vec<usize>,
    pub recent: Vec<String>,
    pub shuffle: Vec<usize>,
    /// When each library item of the queue last started, on any device. An item that never did is
    /// absent.
    pub heard: Arc<HashMap<String, i64>>,
    pub failed: HashSet<usize>,
    pub random_state: u64,
    pub last_sequence: u64,
    pub manual_revision: u64,
    pub soundscape_version: Option<i64>,
    pub autoplay_requested: bool,
    pub suspended: Option<Box<SessionPolicy>>,
    pub review_checkpoint_id: Option<String>,
    selection_open: bool,
    selection_finished: bool,
    selection_kind: MusicSelectionKind,
    last_skip_target: Option<u64>,
}

impl SessionPolicy {
    fn project_error(&self) -> Option<String> {
        #[cfg(not(target_os = "ios"))]
        if self.error.is_none()
            && let Some(error) = &self.context_error
        {
            return Some(match error {
                ContextFailure::Calendar(message) | ContextFailure::Soundscape(message) => {
                    message.clone()
                }
            });
        }
        self.error.clone()
    }
    pub fn new(session_id: String, seed: u64) -> Self {
        Self {
            session_id,
            revision: 0,
            generation: 0,
            queue_revision: 0,
            queue: Arc::new(Vec::new()),
            definition: None,
            current: None,
            playlist_id: None,
            queue_name: String::new(),
            owner: SessionOwner::Manual,
            context: None,
            status: SessionStatus::Idle,
            position_ms: 0,
            duration_ms: None,
            volume: 0.8,
            muted: false,
            rate: 1.0,
            selection_volume: None,
            selection_rate: None,
            order: PlaybackOrder::Shuffle,
            repeat_mode: MusicRepeatMode::Off,
            online: true,
            browser_host: false,
            tab_players: TabPlayers::initial(),
            ad: false,
            issue: None,
            error: None,
            #[cfg(not(target_os = "ios"))]
            context_error: None,
            history: Vec::new(),
            recent: Vec::new(),
            shuffle: Vec::new(),
            heard: Arc::new(HashMap::new()),
            failed: HashSet::new(),
            random_state: seed.max(1),
            last_sequence: 0,
            manual_revision: 0,
            soundscape_version: None,
            autoplay_requested: false,
            suspended: None,
            review_checkpoint_id: None,
            selection_open: false,
            selection_finished: false,
            selection_kind: MusicSelectionKind::Manual,
            last_skip_target: None,
        }
    }

    pub fn current_entry(&self) -> Option<&SessionQueueEntry> {
        self.current.and_then(|index| self.queue.get(index))
    }

    pub fn skip_reason(&self, index: usize, explicit: bool, now_ms: i64) -> Option<SkipReason> {
        let Some(entry) = self.queue.get(index) else {
            return Some(SkipReason::InvalidSource);
        };
        if !entry.enabled {
            return Some(SkipReason::Disabled);
        }
        if !entry.phase_allowed {
            return Some(SkipReason::PhaseConstraint);
        }
        if !explicit
            && (entry.snoozed_indefinitely
                || entry.snoozed_until.is_some_and(|until| until > now_ms))
        {
            return Some(SkipReason::Snoozed);
        }
        if !entry.bound {
            return Some(SkipReason::UnboundRoot);
        }
        let playable = match entry.backend.tab_service() {
            None => true,
            Some(TabService::Youtube) => entry.source.video_id.as_deref().is_some_and(is_video_id),
            Some(TabService::Spotify) => {
                entry.source.track_id.as_deref().is_some_and(is_spotify_id)
            }
        };
        if !playable {
            return Some(SkipReason::InvalidSource);
        }
        if entry.source.kind != SourceKind::LocalFile && !self.online {
            return Some(SkipReason::Offline);
        }
        if entry.availability != MusicItemAvailability::Available || self.failed.contains(&index) {
            return Some(SkipReason::Unavailable);
        }
        // Checked last, so this reason alone means that a connected browser would play the entry.
        match entry.backend.tab_service() {
            Some(service) if self.tab_players.get(service) != TabPlayer::Connected => {
                Some(match service {
                    TabService::Youtube => SkipReason::YoutubePlayerUnavailable,
                    TabService::Spotify => SkipReason::SpotifyPlayerUnavailable,
                })
            }
            _ => None,
        }
    }

    pub fn eligible(&self, now_ms: i64) -> Vec<usize> {
        (0..self.queue.len())
            .filter(|index| self.skip_reason(*index, false, now_ms).is_none())
            .collect()
    }

    pub fn projection(&self, include_queue: bool, now_ms: i64) -> SessionProjection {
        let eligible = self.eligible(now_ms);
        let eligible_set: HashSet<_> = eligible.iter().copied().collect();
        let can_next = match self.order {
            PlaybackOrder::Mix => !eligible.is_empty(),
            PlaybackOrder::Shuffle => {
                self.shuffle
                    .iter()
                    .any(|index| eligible_set.contains(index))
                    || (self.repeat_mode != MusicRepeatMode::Off && !eligible.is_empty())
            }
            PlaybackOrder::InOrder => {
                eligible
                    .iter()
                    .any(|index| self.current.is_none_or(|current| *index > current))
                    || (self.repeat_mode != MusicRepeatMode::Off && !eligible.is_empty())
            }
        };
        SessionProjection {
            soundscape_version: self.soundscape_version,
            session_id: self.session_id.clone(),
            revision: self.revision,
            generation: self.generation,
            queue_revision: self.queue_revision,
            current_index: self.current,
            current_source: self.current_entry().map(|entry| entry.source.clone()),
            backend: self.current_entry().map(|entry| entry.backend),
            status: self.status,
            position_ms: self.position_ms,
            duration_ms: self.duration_ms,
            ad: self.ad,
            tab_players: self.tab_players,
            volume: self.selection_volume.unwrap_or(self.volume),
            muted: self.muted,
            rate: self.effective_rate(),
            order: self.order,
            repeat_mode: self.repeat_mode,
            owner: self.owner,
            context: self.context.clone(),
            playlist_id: self.playlist_id.clone(),
            queue_name: self.queue_name.clone(),
            can_previous: self
                .history
                .iter()
                .any(|index| eligible_set.contains(index))
                || self
                    .current
                    .is_some_and(|current| eligible.iter().any(|index| *index < current))
                || (self.repeat_mode != MusicRepeatMode::Off && !eligible.is_empty()),
            can_next,
            issue: self.issue,
            error: self.project_error(),
            review_checkpoint_id: self.review_checkpoint_id.clone(),
            queue: include_queue.then(|| self.queue.as_ref().clone()),
        }
    }

    fn draw(&mut self) -> f64 {
        self.random_state ^= self.random_state << 13;
        self.random_state ^= self.random_state >> 7;
        self.random_state ^= self.random_state << 17;
        (self.random_state >> 11) as f64 / ((1_u64 << 53) as f64)
    }

    /// Returns whether an entry has its turn in a shuffle pass. Entries that only wait for the tab
    /// player keep their place, so they play once a browser connects.
    fn in_shuffle_pass(&self, index: usize, now_ms: i64) -> bool {
        matches!(
            self.skip_reason(index, false, now_ms),
            None | Some(
                SkipReason::YoutubePlayerUnavailable | SkipReason::SpotifyPlayerUnavailable
            )
        )
    }

    /// Starts a shuffle pass. The half of the tracks not heard for longest comes first, so a queue
    /// that starts over often, such as at each Focus phase, still reaches all of its tracks.
    fn rebuild_shuffle(&mut self, avoid: Option<usize>, now_ms: i64) {
        let mut pass: Vec<usize> = (0..self.queue.len())
            .filter(|index| Some(*index) != avoid && self.in_shuffle_pass(*index, now_ms))
            .collect();
        // The sort is stable, so this decides which of the tracks heard equally long ago lead.
        self.shuffle_entries(&mut pass);
        pass.sort_by_key(|index| self.last_heard(*index));
        let half = pass.len().div_ceil(2);
        let (oldest, newest) = pass.split_at_mut(half);
        self.shuffle_entries(oldest);
        self.shuffle_entries(newest);
        self.shuffle = pass;
    }

    fn shuffle_entries(&mut self, entries: &mut [usize]) {
        for index in (1..entries.len()).rev() {
            let other = (self.draw() * (index + 1) as f64).floor() as usize;
            entries.swap(index, other);
        }
    }

    /// Returns when an entry last started. An entry that never did gives `None`, which sorts first.
    fn last_heard(&self, index: usize) -> Option<i64> {
        let item_id = self.queue.get(index)?.item_id.as_ref()?;
        self.heard.get(item_id).copied()
    }

    fn next_in_shuffle(&self, eligible: &[usize]) -> Option<usize> {
        self.shuffle
            .iter()
            .copied()
            .find(|index| eligible.binary_search(index).is_ok())
    }

    fn explicit_index(&self, item: &str) -> Option<usize> {
        self.queue
            .iter()
            .position(|entry| entry.item_id.as_deref().unwrap_or(&entry.source.identity) == item)
    }

    /// Returns what a queue that went through [`Self::initial`] waits for when it cannot start as
    /// asked, only because its browser tab cannot play.
    pub fn start_waits_for_tab_player(
        &self,
        explicit_item: Option<&str>,
        now_ms: i64,
    ) -> Option<SessionIssue> {
        explicit_item
            .and_then(|id| self.explicit_index(id))
            .and_then(|index| self.tab_player_issue(index, true, now_ms))
            .or_else(|| {
                self.issue
                    .filter(|issue| self.current.is_none() && issue.is_tab_player())
            })
    }

    /// Keeps the current playback and names what the refused start needs.
    pub fn refuse_start(&mut self, issue: SessionIssue) -> Transition {
        self.issue = Some(issue);
        self.finish(Transition {
            changed: true,
            ..Transition::default()
        })
    }

    pub fn initial(
        &mut self,
        explicit_item: Option<&str>,
        avoid_item: Option<&str>,
        autoplay: bool,
        now_ms: i64,
    ) -> Transition {
        self.autoplay_requested = autoplay;
        let explicit = explicit_item.and_then(|id| self.explicit_index(id));
        let eligible = self.eligible(now_ms);
        let avoid = avoid_item.and_then(|id| {
            self.queue
                .iter()
                .position(|entry| entry.item_id.as_deref() == Some(id))
        });
        let selected = if let Some(index) =
            explicit.filter(|index| self.skip_reason(*index, true, now_ms).is_none())
        {
            Some(index)
        } else if self.order == PlaybackOrder::Mix {
            if let Some(index) = avoid {
                self.remember(index);
            }
            let draw = self.draw();
            select_mix(&self.queue, &eligible, &self.recent, draw)
        } else if self.order == PlaybackOrder::Shuffle {
            self.rebuild_shuffle(avoid, now_ms);
            self.next_in_shuffle(&eligible)
                .or_else(|| eligible.first().copied())
        } else {
            eligible
                .iter()
                .copied()
                .find(|index| avoid.is_none_or(|avoid| *index > avoid))
                .or_else(|| eligible.iter().copied().find(|index| Some(*index) != avoid))
                .or_else(|| eligible.first().copied())
        };
        let mut transition = Transition::default();
        if let Some(index) = selected {
            if self.order == PlaybackOrder::Shuffle && explicit.is_some() {
                self.rebuild_shuffle(Some(index), now_ms);
            }
            self.select(
                index,
                autoplay,
                false,
                explicit.is_some(),
                now_ms,
                &mut transition,
            );
        } else {
            self.no_eligible(now_ms, &mut transition);
        }
        self.finish(transition)
    }

    fn remember(&mut self, index: usize) {
        let identity = &self.queue[index].source.identity;
        self.recent.retain(|prior| prior != identity);
        self.recent.insert(0, identity.clone());
        self.recent.truncate(MAX_RECENT);
    }

    fn select(
        &mut self,
        index: usize,
        autoplay: bool,
        remember_current: bool,
        explicit: bool,
        now_ms: i64,
        transition: &mut Transition,
    ) {
        if self.skip_reason(index, explicit, now_ms).is_some() {
            return;
        }
        if remember_current && let Some(current) = self.current.filter(|current| *current != index)
        {
            self.history.push(current);
            if self.history.len() > MAX_HISTORY {
                self.history.remove(0);
            }
        }
        self.current = Some(index);
        self.selection_volume = self.queue[index].volume;
        self.selection_rate = self.queue[index].rate;
        self.generation += 1;
        self.last_sequence = 0;
        let start = self.queue[index].source.start_ms.unwrap_or(0);
        self.duration_ms = None;
        // A part skipped at the start is never heard, unless the skip leaves nothing to play.
        self.position_ms = self.queue[index]
            .skip_target(start)
            .filter(|target| !self.skip_reaches_end(*target))
            .unwrap_or(start);
        self.last_skip_target = None;
        self.selection_open = false;
        self.selection_finished = false;
        self.selection_kind = if explicit {
            MusicSelectionKind::Manual
        } else {
            MusicSelectionKind::Automatic
        };
        self.error = None;
        self.issue = None;
        self.shuffle.retain(|candidate| *candidate != index);
        self.remember(index);
        self.load_effect(autoplay, transition);
    }

    /// Returns the speed of the current entry. Spotify plays music only at its own speed.
    fn effective_rate(&self) -> f64 {
        if self
            .current_entry()
            .is_some_and(|entry| entry.backend == SessionBackend::SpotifyTab)
        {
            1.0
        } else {
            self.selection_rate.unwrap_or(self.rate)
        }
    }

    fn load_effect(&mut self, autoplay: bool, transition: &mut Transition) {
        let Some(entry) = self.current_entry() else {
            return;
        };
        let source = entry.source.clone();
        let backend = entry.backend;
        let volume = self.selection_volume.unwrap_or(self.volume);
        let rate = self.effective_rate();
        let blocked = match backend {
            SessionBackend::NativeAudio => None,
            SessionBackend::Browser => {
                (!self.browser_host).then_some(SessionIssue::BrowserHostUnavailable)
            }
            SessionBackend::YoutubeTab | SessionBackend::SpotifyTab => backend
                .tab_service()
                .and_then(|service| self.tab_players.issue(service)),
        };
        let autoplay = autoplay && blocked.is_none();
        self.autoplay_requested = autoplay;
        self.ad = false;
        if blocked.is_some() {
            self.status = SessionStatus::Paused;
            self.issue = blocked;
        } else {
            if self.issue.is_some_and(SessionIssue::is_tab_player) {
                self.issue = None;
            }
            self.status = if autoplay {
                SessionStatus::Loading
            } else {
                SessionStatus::Ready
            };
        }
        transition.effects.push(SessionEffect::Load {
            session_id: self.session_id.clone(),
            generation: self.generation,
            source: Box::new(source),
            backend,
            position_ms: self.position_ms,
            autoplay,
            volume,
            muted: self.muted,
            rate,
        });
        transition.changed = true;
    }

    /// Names why nothing in the queue can play. An entry that only waits for the tab player makes
    /// that player the reason, since the user can bring it back.
    fn nothing_to_play(&self, now_ms: i64) -> SessionIssue {
        (0..self.queue.len())
            .find_map(|index| self.tab_player_issue(index, false, now_ms))
            .unwrap_or(SessionIssue::NoEligibleItems)
    }

    /// Returns what the browser tab of the entry needs, when that is all the entry waits for.
    pub fn tab_player_issue(
        &self,
        index: usize,
        explicit: bool,
        now_ms: i64,
    ) -> Option<SessionIssue> {
        let service = match self.skip_reason(index, explicit, now_ms)? {
            SkipReason::YoutubePlayerUnavailable => TabService::Youtube,
            SkipReason::SpotifyPlayerUnavailable => TabService::Spotify,
            _ => return None,
        };
        self.tab_players.issue(service)
    }

    fn no_eligible(&mut self, now_ms: i64, transition: &mut Transition) {
        self.status = SessionStatus::Paused;
        self.issue = Some(self.nothing_to_play(now_ms));
        // The player may hold no source of this generation, and it refuses a Pause without one.
        transition.effects.push(SessionEffect::Stop {
            generation: self.generation,
        });
        transition.changed = true;
    }

    fn outcome(
        &mut self,
        outcome: MusicListeningOutcome,
        now_ms: i64,
        transition: &mut Transition,
    ) {
        if !self.selection_open {
            return;
        }
        if let Some(item_id) = self.current_entry().and_then(|entry| entry.item_id.clone()) {
            if outcome == MusicListeningOutcome::Started {
                Arc::make_mut(&mut self.heard).insert(item_id.clone(), now_ms);
            }
            transition.listening.push(MusicListeningUpdate {
                playlist_id: self.playlist_id.clone(),
                item_id,
                selection_kind: self.selection_kind,
                outcome,
                occurred_at: now_ms,
            });
        }
        if outcome != MusicListeningOutcome::Started {
            self.selection_open = false;
        }
    }

    /// Moves a restored selection to the item after it without starting playback, so a new
    /// launch continues the queue on a fresh track. A finished pass starts over.
    pub fn advance_restored(&mut self, now_ms: i64) -> Transition {
        let mut transition = Transition::default();
        let eligible = self.eligible(now_ms);
        let next = self.next_index(false, &eligible, now_ms).or_else(|| {
            if self.order == PlaybackOrder::Shuffle {
                self.rebuild_shuffle(self.current, now_ms);
                self.next_in_shuffle(&eligible)
            } else {
                eligible
                    .iter()
                    .copied()
                    .find(|index| Some(*index) != self.current)
            }
            .or_else(|| eligible.first().copied())
        });
        match next {
            Some(index) => self.select(index, false, true, false, now_ms, &mut transition),
            None => self.no_eligible(now_ms, &mut transition),
        }
        self.finish(transition)
    }

    fn next_index(&mut self, automatic: bool, eligible: &[usize], now_ms: i64) -> Option<usize> {
        if automatic
            && self.repeat_mode == MusicRepeatMode::One
            && self.order != PlaybackOrder::Mix
            && self
                .current
                .is_some_and(|current| eligible.contains(&current))
        {
            self.current
        } else {
            match self.order {
                PlaybackOrder::Mix => {
                    let draw = self.draw();
                    select_mix(&self.queue, eligible, &self.recent, draw)
                }
                PlaybackOrder::Shuffle => {
                    let mut remaining = std::mem::take(&mut self.shuffle);
                    remaining.retain(|index| {
                        Some(*index) != self.current && self.in_shuffle_pass(*index, now_ms)
                    });
                    self.shuffle = remaining;
                    if self.next_in_shuffle(eligible).is_none()
                        && (self.current.is_none() || self.repeat_mode != MusicRepeatMode::Off)
                    {
                        self.rebuild_shuffle(self.current, now_ms);
                    }
                    self.next_in_shuffle(eligible).or_else(|| {
                        (self.repeat_mode != MusicRepeatMode::Off)
                            .then_some(self.current)
                            .flatten()
                            .filter(|index| eligible.contains(index))
                    })
                }
                PlaybackOrder::InOrder => eligible
                    .iter()
                    .copied()
                    .find(|index| self.current.is_none_or(|current| *index > current))
                    .or_else(|| {
                        (self.repeat_mode != MusicRepeatMode::Off)
                            .then(|| eligible.first().copied())
                            .flatten()
                    }),
            }
        }
    }

    fn advance(&mut self, automatic: bool, now_ms: i64, transition: &mut Transition) {
        let eligible = self.eligible(now_ms);
        if let Some(index) = self.next_index(automatic, &eligible, now_ms) {
            // Decoder completion/failure cannot reverse a later Pause or a
            // silently prepared assignment. Explicit navigation still plays.
            let autoplay = !automatic || self.autoplay_requested;
            self.select(index, autoplay, true, false, now_ms, transition);
        } else {
            self.status = if automatic {
                SessionStatus::Ended
            } else {
                SessionStatus::Paused
            };
            if eligible.is_empty() {
                self.issue = Some(self.nothing_to_play(now_ms));
            } else if let Some(issue) = self.passed_over_tab_issue(now_ms) {
                self.issue = Some(issue);
            }
            let generation = self.generation;
            transition.effects.push(if self.current.is_some() {
                SessionEffect::Pause { generation }
            } else {
                SessionEffect::Stop { generation }
            });
            transition.changed = true;
        }
    }

    /// Returns what the first entry ahead needs when the queue stops here only because of it.
    fn passed_over_tab_issue(&self, now_ms: i64) -> Option<SessionIssue> {
        let issue = |index| self.tab_player_issue(index, false, now_ms);
        match self.order {
            PlaybackOrder::Mix => None,
            PlaybackOrder::Shuffle => self.shuffle.iter().copied().find_map(issue),
            PlaybackOrder::InOrder => {
                (self.current.map_or(0, |current| current + 1)..self.queue.len()).find_map(issue)
            }
        }
    }

    /// Records what the tab player of a service can do. A tab entry that was playing gives way to the next
    /// entry that can play, and a paused one stays selected and shows the reason.
    fn set_tab_player(
        &mut self,
        service: TabService,
        player: TabPlayer,
        now_ms: i64,
        transition: &mut Transition,
    ) {
        let explains_issue = self
            .issue
            .is_some_and(|issue| issue.tab_service() == Some(service));
        if self.tab_players.get(service) == player {
            return;
        }
        self.tab_players.set(service, player);
        transition.changed = true;
        let Some(issue) = player.issue(service) else {
            if explains_issue {
                self.issue = None;
            }
            return;
        };
        if self
            .current_entry()
            .is_none_or(|entry| entry.backend.tab_service() != Some(service))
        {
            if explains_issue {
                self.issue = Some(issue);
            }
            return;
        }
        let playing = self.autoplay_requested
            && matches!(
                self.status,
                SessionStatus::Loading | SessionStatus::Ready | SessionStatus::Playing
            );
        if playing {
            let eligible = self.eligible(now_ms);
            if let Some(index) = self.next_index(true, &eligible, now_ms) {
                // The user did not skip the entry, so it leaves no listening outcome.
                self.select(index, true, true, false, now_ms, transition);
                return;
            }
        }
        if player.waits_for_user() {
            // The tab keeps the request to play, so what the user does in the browser is enough.
            if playing {
                self.status = SessionStatus::Paused;
            }
        } else if playing {
            self.pause(transition);
        } else {
            self.autoplay_requested = false;
        }
        if self.issue != Some(SessionIssue::Interrupted) {
            self.issue = Some(issue);
        }
    }

    fn observation(
        &mut self,
        observation: SessionObservation,
        now_ms: i64,
        transition: &mut Transition,
    ) {
        if observation.session_id != self.session_id
            || observation.generation != self.generation
            || observation.sequence <= self.last_sequence
            || self.selection_finished
            || self
                .current_entry()
                .is_none_or(|entry| entry.source.identity != observation.source_identity)
        {
            return;
        }
        self.last_sequence = observation.sequence;
        self.position_ms = observation.position_ms;
        self.duration_ms = observation.duration_ms;
        self.ad = observation.ad;
        if observation.status == SessionStatus::Playing && !self.autoplay_requested {
            self.status = SessionStatus::Paused;
            transition.effects.push(SessionEffect::Pause {
                generation: self.generation,
            });
            transition.changed = true;
            return;
        }
        self.status = observation.status;
        self.error = observation.error;
        transition.changed = true;
        if self.status == SessionStatus::Playing && !self.selection_open {
            self.selection_open = true;
            self.outcome(MusicListeningOutcome::Started, now_ms, transition);
        }
        if self.status == SessionStatus::Error {
            self.selection_finished = true;
            self.outcome(MusicListeningOutcome::Skipped, now_ms, transition);
            if let Some(index) = self.current {
                self.failed.insert(index);
            }
            self.issue = Some(SessionIssue::SourceFailure);
            self.advance(true, now_ms, transition);
            return;
        }
        if self.ad {
            return;
        }
        let Some(entry) = self.current_entry() else {
            return;
        };
        let end = entry.source.end_ms;
        let skip = entry.skip_target(self.position_ms);
        if self.status == SessionStatus::Ended
            || (self.status == SessionStatus::Playing
                && end.is_some_and(|end| self.position_ms >= end))
        {
            self.selection_finished = true;
            self.outcome(MusicListeningOutcome::Completed, now_ms, transition);
            self.advance(true, now_ms, transition);
        } else if self.status == SessionStatus::Playing
            && let Some(target) = skip.filter(|target| Some(*target) != self.last_skip_target)
        {
            if self.skip_reaches_end(target) {
                self.selection_finished = true;
                self.outcome(MusicListeningOutcome::Completed, now_ms, transition);
                self.advance(true, now_ms, transition);
            } else {
                self.last_skip_target = Some(target);
                transition.effects.push(SessionEffect::Seek {
                    generation: self.generation,
                    position_ms: target,
                });
            }
        } else if skip.is_none() {
            self.last_skip_target = None;
        }
    }

    /// Whether nothing of the selected source is left to play once a skip lands on `target`.
    fn skip_reaches_end(&self, target: u64) -> bool {
        let end = self
            .current_entry()
            .and_then(|entry| entry.source.end_ms)
            .or_else(|| {
                self.duration_ms
                    .map(|duration| duration.saturating_sub(SKIP_END_TOLERANCE_MS))
            })
            .unwrap_or(SKIP_TO_END_MS);
        target >= end.min(SKIP_TO_END_MS)
    }

    pub fn apply(&mut self, intent: SessionIntent, now_ms: i64) -> Transition {
        let mut transition = Transition::default();
        match intent {
            SessionIntent::Observe { observation } => {
                self.observation(observation, now_ms, &mut transition)
            }
            SessionIntent::Next => {
                self.outcome(MusicListeningOutcome::Skipped, now_ms, &mut transition);
                self.advance(false, now_ms, &mut transition);
            }
            SessionIntent::Select { index } => {
                if self.skip_reason(index, true, now_ms).is_none() {
                    self.outcome(MusicListeningOutcome::Skipped, now_ms, &mut transition);
                    self.select(index, true, true, true, now_ms, &mut transition);
                } else if let Some(issue) = self.tab_player_issue(index, true, now_ms) {
                    self.issue = Some(issue);
                    transition.changed = true;
                }
            }
            SessionIntent::Previous => {
                let eligible = self.eligible(now_ms);
                let previous = loop {
                    match self.history.pop() {
                        Some(index) if eligible.contains(&index) => break Some(index),
                        Some(_) => continue,
                        None => break None,
                    }
                }
                .or_else(|| {
                    eligible
                        .iter()
                        .rev()
                        .copied()
                        .find(|index| self.current.is_some_and(|current| *index < current))
                })
                .or_else(|| {
                    (self.repeat_mode != MusicRepeatMode::Off)
                        .then(|| eligible.last().copied())
                        .flatten()
                });
                if let Some(index) = previous {
                    self.outcome(MusicListeningOutcome::Skipped, now_ms, &mut transition);
                    self.select(index, true, false, true, now_ms, &mut transition);
                }
            }
            SessionIntent::Play => self.play(now_ms, &mut transition),
            SessionIntent::Toggle => {
                if matches!(self.status, SessionStatus::Playing | SessionStatus::Loading) {
                    self.pause(&mut transition);
                } else {
                    self.play(now_ms, &mut transition);
                }
            }
            SessionIntent::Pause => self.pause(&mut transition),
            SessionIntent::Stop => {
                self.outcome(MusicListeningOutcome::Skipped, now_ms, &mut transition);
                self.generation += 1;
                self.status = SessionStatus::Idle;
                self.position_ms = 0;
                self.current = None;
                self.ad = false;
                self.autoplay_requested = false;
                self.issue = None;
                self.error = None;
                transition.effects.push(SessionEffect::Stop {
                    generation: self.generation,
                });
                transition.changed = true;
            }
            SessionIntent::Seek { position_ms } => self.seek(position_ms, &mut transition),
            SessionIntent::SeekBy { delta_ms } => {
                self.seek(self.moved_position(delta_ms), &mut transition)
            }
            SessionIntent::Volume { volume } => {
                if volume.is_finite() {
                    self.volume = volume.clamp(0.0, 1.0);
                    self.selection_volume = None;
                    self.settings(&mut transition);
                }
            }
            SessionIntent::Muted { muted } => {
                self.muted = muted;
                self.settings(&mut transition);
            }
            SessionIntent::Rate { rate } => {
                if rate.is_finite() {
                    self.rate = rate.clamp(0.25, 2.0);
                    self.selection_rate = None;
                    self.settings(&mut transition);
                }
            }
            SessionIntent::Order { order } => {
                self.order = order;
                self.rebuild_shuffle(self.current, now_ms);
                transition.changed = true;
            }
            SessionIntent::Online { online } => {
                self.online = online;
                transition.changed = true;
            }
            SessionIntent::BrowserHost { available } => {
                self.browser_host = available;
                if self
                    .current_entry()
                    .is_some_and(|entry| entry.backend == SessionBackend::Browser)
                {
                    if !available {
                        self.pause(&mut transition);
                        self.issue = Some(SessionIssue::BrowserHostUnavailable);
                    } else if matches!(
                        self.issue,
                        Some(SessionIssue::BrowserHostUnavailable | SessionIssue::Restored)
                    ) {
                        // A restored browser selection was loaded before any host could receive it.
                        self.issue = None;
                        self.generation += 1;
                        self.last_sequence = 0;
                        self.load_effect(false, &mut transition);
                    }
                }
                transition.changed = true;
            }
            SessionIntent::TabPlayer { service, player } => {
                self.set_tab_player(service, player, now_ms, &mut transition);
            }
            SessionIntent::SuspendReview => {
                if self.owner != SessionOwner::Review {
                    let checkpoint_id = format!("{}:{}", self.session_id, self.revision);
                    self.suspended = Some(Box::new(self.clone()));
                    self.review_checkpoint_id = Some(checkpoint_id);
                    self.owner = SessionOwner::Review;
                    self.pause(&mut transition);
                }
            }
            SessionIntent::RestoreReview { checkpoint_id } => {
                if self.owner == SessionOwner::Review
                    && self.review_checkpoint_id.as_deref() == Some(&checkpoint_id)
                    && let Some(prior) = self.suspended.take()
                {
                    let generation = self.generation + 1;
                    let revision = self.revision;
                    let manual_revision = self.manual_revision;
                    let browser_host = self.browser_host;
                    let tab_players = self.tab_players;
                    let online = self.online;
                    // Subscribers tell queues apart by revision, and the review queue used some.
                    let queue_revision = self.queue_revision + 1;
                    let autoplay = prior.status == SessionStatus::Playing;
                    *self = *prior;
                    self.generation = generation;
                    self.revision = revision;
                    self.manual_revision = manual_revision;
                    self.browser_host = browser_host;
                    self.tab_players = tab_players;
                    self.online = online;
                    self.last_sequence = 0;
                    self.queue_revision = queue_revision;
                    self.review_checkpoint_id = None;
                    self.load_effect(autoplay, &mut transition);
                }
            }
            SessionIntent::Refresh | SessionIntent::RetryContext => {
                transition.changed = true;
            }
        }
        self.finish(transition)
    }

    /// Whether the queue, or the queue that review set aside, holds the track.
    pub fn holds_item(&self, item_id: &str) -> bool {
        self.queue
            .iter()
            .any(|entry| entry.item_id.as_deref() == Some(item_id))
            || self
                .suspended
                .as_ref()
                .is_some_and(|suspended| suspended.holds_item(item_id))
    }

    /// Gives the queued entries of a track its saved skip ranges and keeps the playback position.
    ///
    /// The next observation performs a skip that covers the position. The interface performs the
    /// skips of Review, where they can change while the track plays, so the queue of Review stays as
    /// it is and only the queue that it set aside changes.
    pub fn set_item_skip_ranges(
        &mut self,
        item_id: &str,
        ranges: &[SessionSkipRange],
    ) -> Transition {
        let mut transition = Transition::default();
        if let Some(suspended) = &mut self.suspended {
            suspended.replace_skip_ranges(item_id, ranges);
        }
        if self.owner != SessionOwner::Review && self.replace_skip_ranges(item_id, ranges) {
            self.queue_revision += 1;
            transition.changed = true;
        }
        self.finish(transition)
    }

    fn replace_skip_ranges(&mut self, item_id: &str, ranges: &[SessionSkipRange]) -> bool {
        let stale = |entry: &SessionQueueEntry| {
            entry.item_id.as_deref() == Some(item_id) && entry.skip_ranges != ranges
        };
        if !self.queue.iter().any(stale) {
            return false;
        }
        if self.current_entry().is_some_and(stale) {
            self.last_skip_target = None;
        }
        for entry in Arc::make_mut(&mut self.queue) {
            if stale(entry) {
                entry.skip_ranges = ranges.to_vec();
            }
        }
        true
    }

    fn finish(&mut self, transition: Transition) -> Transition {
        if transition.changed {
            self.revision += 1;
        }
        transition
    }

    /// Retains the selected queue and position while revoking observations from a lost decoder.
    #[cfg(any(not(target_os = "ios"), test))]
    pub fn interrupt_backend(&mut self) -> Transition {
        self.generation += 1;
        self.last_sequence = 0;
        self.autoplay_requested = false;
        self.status = SessionStatus::Paused;
        self.issue = Some(SessionIssue::Interrupted);
        self.error = Some("Native media backend stopped".into());
        self.finish(Transition {
            changed: true,
            ..Transition::default()
        })
    }

    /// Reloads the same selection paused before a separately accepted explicit Play.
    #[cfg(any(not(target_os = "ios"), test))]
    pub fn reconnect_backend(&mut self) -> Transition {
        self.generation += 1;
        self.last_sequence = 0;
        self.error = None;
        self.issue = None;
        let mut transition = Transition::default();
        self.load_effect(false, &mut transition);
        self.finish(transition)
    }

    /// Reconciles canonical rows by durable identity, retaining history across reordering.
    pub fn reconcile_queue(&mut self, prior: &SessionPolicy, now_ms: i64) -> Transition {
        fn key(entry: &SessionQueueEntry) -> &str {
            entry
                .membership_id
                .as_deref()
                .or(entry.item_id.as_deref())
                .unwrap_or(&entry.source.identity)
        }
        let by_id: std::collections::HashMap<_, _> = self
            .queue
            .iter()
            .enumerate()
            .map(|(index, entry)| (key(entry), index))
            .collect();
        let remap = |index: &usize| {
            prior
                .queue
                .get(*index)
                .and_then(|entry| by_id.get(key(entry)))
                .copied()
        };
        self.current = prior.current.as_ref().and_then(remap);
        self.history = prior.history.iter().filter_map(remap).collect();
        self.shuffle = prior.shuffle.iter().filter_map(remap).collect();
        self.failed = prior.failed.iter().filter_map(remap).collect();
        let newly_blocked = self
            .current
            .is_some_and(|index| self.skip_reason(index, false, now_ms).is_some())
            && prior
                .current
                .is_none_or(|index| prior.skip_reason(index, false, now_ms).is_none());
        let mut transition = Transition {
            changed: true,
            ..Transition::default()
        };
        if prior.current.is_some() && (self.current.is_none() || newly_blocked) {
            let mut outgoing = prior.clone();
            outgoing.outcome(MusicListeningOutcome::Skipped, now_ms, &mut transition);
            self.advance(false, now_ms, &mut transition);
            if !prior.autoplay_requested {
                self.pause(&mut transition);
            }
        } else if let (Some(current), Some(previous)) =
            (self.current_entry(), prior.current_entry())
        {
            let changed_path =
                current.source.path != previous.source.path || current.backend != previous.backend;
            if current.volume != previous.volume {
                self.selection_volume = current.volume;
            }
            if self
                .current_entry()
                .is_some_and(|entry| entry.rate != previous.rate)
            {
                self.selection_rate = self.current_entry().and_then(|entry| entry.rate);
            }
            if changed_path {
                self.generation += 1;
                self.last_sequence = 0;
                self.load_effect(prior.autoplay_requested, &mut transition);
            } else {
                let current = &self.queue[self.current.expect("a selection was matched")];
                // A seek to the same place is audible in a browser tab.
                if current.backend.tab_service().is_none()
                    || self.position_in_source(self.position_ms) != Some(self.position_ms)
                {
                    self.seek(self.position_ms, &mut transition);
                }
                self.settings(&mut transition);
            }
        }
        self.finish(transition)
    }

    fn pause(&mut self, transition: &mut Transition) {
        self.autoplay_requested = false;
        if self.current.is_none() {
            return;
        }
        self.status = SessionStatus::Paused;
        transition.effects.push(SessionEffect::Pause {
            generation: self.generation,
        });
        transition.changed = true;
    }

    fn play(&mut self, now_ms: i64, transition: &mut Transition) {
        self.autoplay_requested = true;
        if let Some(service) = self
            .current_entry()
            .and_then(|entry| entry.backend.tab_service())
            && let Some(issue) = self.tab_players.issue(service)
        {
            if self.tab_players.get(service).waits_for_user() {
                // The tab tries again. The entry counts as playing once the tab says so.
                transition.effects.push(SessionEffect::Play {
                    generation: self.generation,
                });
                transition.changed = true;
            } else {
                self.pause(transition);
            }
            self.issue = Some(issue);
            return;
        }
        if self
            .current_entry()
            .is_some_and(|entry| entry.backend == SessionBackend::Browser)
            && !self.browser_host
        {
            self.issue = Some(SessionIssue::BrowserHostUnavailable);
            self.pause(transition);
            return;
        }
        self.issue = None;
        if matches!(self.status, SessionStatus::Ended | SessionStatus::Error)
            && let Some(index) = self.current
        {
            self.failed.remove(&index);
            self.select(index, true, false, true, now_ms, transition);
            return;
        }
        if self.current.is_some() {
            self.status = SessionStatus::Playing;
            transition.effects.push(SessionEffect::Play {
                generation: self.generation,
            });
            transition.changed = true;
        } else {
            self.advance(false, now_ms, transition);
        }
    }

    /// Keeps a position inside the part of the selected source that plays.
    fn position_in_source(&self, target: u64) -> Option<u64> {
        let entry = self.current_entry()?;
        let minimum = entry.source.start_ms.unwrap_or(0);
        let maximum = entry.source.end_ms.or(self.duration_ms).unwrap_or(u64::MAX);
        Some(target.max(minimum).min(maximum.max(minimum)))
    }

    /// The parts of the selected source that play, in order. Without a skipped part it is all of it.
    fn kept_parts(&self) -> Vec<SessionSkipRange> {
        let Some(entry) = self.current_entry() else {
            return Vec::new();
        };
        let minimum = entry.source.start_ms.unwrap_or(0);
        let maximum = entry
            .source
            .end_ms
            .or(self.duration_ms)
            .unwrap_or(SKIP_TO_END_MS);
        let mut kept = Vec::with_capacity(entry.skip_ranges.len() + 1);
        let mut start_ms = minimum;
        for range in &entry.skip_ranges {
            let end_ms = range.start_ms.min(maximum);
            if end_ms > start_ms {
                kept.push(SessionSkipRange { start_ms, end_ms });
            }
            start_ms = start_ms.max(range.end_ms);
        }
        if start_ms < maximum && (start_ms == minimum || !self.skip_reaches_end(start_ms)) {
            kept.push(SessionSkipRange {
                start_ms,
                end_ms: maximum,
            });
        }
        kept
    }

    /// Moves a target in a skipped part to the nearest edge that plays, and keeps every other target.
    fn nearest_kept_position(&self, target: u64) -> u64 {
        if self
            .current_entry()
            .is_none_or(|entry| entry.skip_target(target).is_none())
        {
            return target;
        }
        self.kept_parts()
            .iter()
            .map(|part| {
                if target < part.start_ms {
                    (part.start_ms - target, part.start_ms)
                } else {
                    (target.saturating_sub(part.end_ms), end_cue(part))
                }
            })
            .min_by_key(|(distance, _)| *distance)
            .map_or(target, |(_, position)| position)
    }

    /// Moves the position by an amount of time that plays, as if skipped parts were not in the track.
    fn moved_position(&self, delta_ms: i64) -> u64 {
        let target = self.position_ms.saturating_add_signed(delta_ms);
        if self
            .current_entry()
            .is_none_or(|entry| entry.skip_ranges.is_empty())
        {
            return target;
        }
        let kept = self.kept_parts();
        let from = self.nearest_kept_position(self.position_ms);
        let played: u64 = kept
            .iter()
            .map(|part| from.clamp(part.start_ms, part.end_ms) - part.start_ms)
            .sum();
        let mut left = played.saturating_add_signed(delta_ms);
        for part in &kept {
            let length = part.end_ms - part.start_ms;
            if left < length {
                return part.start_ms + left;
            }
            left -= length;
        }
        kept.last().map_or(target, |part| from.max(end_cue(part)))
    }

    fn seek(&mut self, target: u64, transition: &mut Transition) {
        let Some(position_ms) = self.position_in_source(self.nearest_kept_position(target)) else {
            return;
        };
        self.position_ms = position_ms;
        self.last_skip_target = None;
        transition.effects.push(SessionEffect::Seek {
            generation: self.generation,
            position_ms,
        });
        transition.changed = true;
    }

    fn settings(&mut self, transition: &mut Transition) {
        transition.effects.push(self.settings_effect());
        transition.changed = true;
    }

    /// Returns current effective gain and rate without mutating persisted user settings.
    pub fn settings_effect(&self) -> SessionEffect {
        SessionEffect::Settings {
            generation: self.generation,
            volume: self.selection_volume.unwrap_or(self.volume),
            muted: self.muted,
            rate: self.effective_rate(),
        }
    }
}

/// Returns whether text has the form of a YouTube video identifier.
fn is_video_id(value: &str) -> bool {
    const LENGTH: usize = 11;
    value.len() == LENGTH
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte))
}

/// Selects from fixed user weights with a soft penalty for five distinct recent tracks.
pub fn select_mix(
    queue: &[SessionQueueEntry],
    eligible: &[usize],
    recent: &[String],
    draw: f64,
) -> Option<usize> {
    const RECENT_MULTIPLIERS: [f64; MAX_RECENT] = [0.05, 0.2, 0.4, 0.65, 0.85];
    let candidates: Vec<_> = eligible
        .iter()
        .filter_map(|index| {
            let entry = queue.get(*index)?;
            let weight = match entry.weight {
                MusicWeight::Rarely => 0.5,
                MusicWeight::LessOften => 0.75,
                MusicWeight::Normal => 1.0,
                MusicWeight::MoreOften => 1.5,
                MusicWeight::MuchMoreOften => 2.0,
            };
            let recent_weight = recent
                .iter()
                .position(|identity| identity == &entry.source.identity)
                .and_then(|rank| RECENT_MULTIPLIERS.get(rank))
                .copied()
                .unwrap_or(1.0);
            Some((*index, weight * recent_weight))
        })
        .collect();
    let mut remainder = draw.clamp(0.0, 1.0 - f64::EPSILON)
        * candidates.iter().map(|(_, weight)| weight).sum::<f64>();
    for (index, weight) in &candidates {
        if remainder < *weight {
            return Some(*index);
        }
        remainder -= weight;
    }
    candidates.last().map(|(index, _)| *index)
}
