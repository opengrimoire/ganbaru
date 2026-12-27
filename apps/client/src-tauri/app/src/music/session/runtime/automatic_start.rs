//! Bounded recovery of playback that a phase or Calendar event started and whose delivery was
//! interrupted, for example by an audio device that was not ready or by Focus authority that
//! changed while the media loaded.
//!
//! Nobody pressed play for these starts, so nobody is there to press it again. A manual start is
//! never retried, and neither is output lost in the middle of a track.

use super::*;
use ganbaru_pomodoro::FocusMode;
use std::time::Instant;

/// Waits between attempts. Together they cover a Bluetooth output that reconnects.
const RETRY_DELAYS: [Duration; 5] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(15),
    Duration::from_secs(30),
];

/// The exact interrupted selection. Any newer decision about playback changes one of these.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct StartTarget {
    session_id: String,
    generation: u64,
    manual_revision: u64,
    owner: SessionOwner,
    activation_key: String,
    context_state: String,
}

impl StartTarget {
    /// Reads the target from a session whose backend was just interrupted. Only playback that
    /// automation owns has one.
    pub(super) fn of(state: &SessionPolicy) -> Option<Self> {
        let context = state.context.as_ref()?;
        let automatic = matches!(
            state.owner,
            SessionOwner::Pomodoro | SessionOwner::CalendarEvent
        );
        (automatic
            && state.status == SessionStatus::Paused
            && state.issue == Some(SessionIssue::Interrupted))
        .then(|| Self {
            session_id: state.session_id.clone(),
            generation: state.generation,
            manual_revision: state.manual_revision,
            owner: state.owner,
            activation_key: context.activation_key.clone(),
            context_state: context.state.clone(),
        })
    }
}

/// Lifecycle of one interrupted automatic start.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) enum AutomaticStart {
    /// Nothing waits for another attempt.
    #[default]
    Settled,
    /// The attempt at `RETRY_DELAYS[retry]` runs at `at`.
    Waiting {
        target: StartTarget,
        retry: usize,
        at: Instant,
    },
    /// The attempt is being delivered.
    Retrying { retry: usize },
}

impl AutomaticStart {
    /// Records an interrupted delivery and returns whether another attempt follows. A failed
    /// attempt counts towards the limit, and a newer start begins its own count.
    pub(super) fn interrupted(&mut self, target: Option<StartTarget>, now: Instant) -> bool {
        let retry = match self {
            Self::Retrying { retry } => *retry + 1,
            Self::Settled | Self::Waiting { .. } => 0,
        };
        *self = match (target, RETRY_DELAYS.get(retry)) {
            (Some(target), Some(delay)) => Self::Waiting {
                target,
                retry,
                at: now + *delay,
            },
            _ => Self::Settled,
        };
        matches!(self, Self::Waiting { .. })
    }

    /// Returns whether an attempt is due, and settles a start that `state` superseded.
    fn due(&mut self, state: &SessionPolicy, now: Instant) -> bool {
        let Self::Waiting { target, at, .. } = self else {
            return false;
        };
        if StartTarget::of(state).as_ref() != Some(target) {
            *self = Self::Settled;
            return false;
        }
        now >= *at
    }

    fn begin(&mut self) {
        if let Self::Waiting { retry, .. } = self {
            *self = Self::Retrying { retry: *retry };
        }
    }

    /// Ends an attempt that was delivered. An interrupted one already waits for the next.
    fn finish(&mut self) {
        if matches!(self, Self::Retrying { .. }) {
            *self = Self::Settled;
        }
    }
}

/// What the current Focus execution says about an interrupted start of its phase.
#[derive(Debug, PartialEq, Eq)]
enum FocusAdmission {
    Start,
    Wait,
    Cancel,
}

fn focus_admission(mode: FocusMode, same_phase: bool) -> FocusAdmission {
    match mode {
        _ if !same_phase => FocusAdmission::Cancel,
        FocusMode::Running => FocusAdmission::Start,
        FocusMode::ManualPause
        | FocusMode::IdlePause
        | FocusMode::IdleFailed
        | FocusMode::Suspended => FocusAdmission::Wait,
        FocusMode::Stopped | FocusMode::ReturnWait | FocusMode::Expired => FocusAdmission::Cancel,
    }
}

/// Loads the interrupted selection again and plays it. The playback stays automatic, so the next
/// phase still replaces it and a failed attempt can be retried.
fn start_again(state: &SessionPolicy, now_ms: i64) -> (SessionPolicy, Transition) {
    let mut next = state.clone();
    let mut transition = next.reconnect_backend();
    let play = next.apply(SessionIntent::Play, now_ms);
    transition.changed |= play.changed;
    transition.effects.extend(play.effects);
    transition.listening.extend(play.listening);
    (next, transition)
}

impl Owner {
    /// Starts an interrupted automatic selection again under the authority of this moment.
    pub(super) async fn retry_automatic_start(&mut self) -> MusicLibraryResult<()> {
        if !self.automatic_start.due(&self.state, Instant::now()) {
            return Ok(());
        }
        if self.state.owner == SessionOwner::Pomodoro {
            let app = self.app.clone();
            let effect = tauri::async_runtime::spawn_blocking(move || {
                crate::pomodoro::native_runtime::current_effect(&app, now_ms())
            })
            .await
            .map_err(|error| MusicLibraryError::runtime("read automatic start authority", error))?
            .map_err(|error| {
                MusicLibraryError::runtime("check automatic start authority", error)
            })?;
            // Authority is briefly unreadable while a newer revision commits.
            let Some(effect) = effect else {
                return Ok(());
            };
            let same_phase =
                self.state.context.as_ref().is_some_and(|context| {
                    context.activation_key == focus::activation_key(&effect)
                });
            match focus_admission(effect.mode, same_phase) {
                FocusAdmission::Start => {}
                FocusAdmission::Wait => return Ok(()),
                FocusAdmission::Cancel => {
                    self.automatic_start = AutomaticStart::Settled;
                    return Ok(());
                }
            }
        }
        self.automatic_start.begin();
        let (next, transition) = start_again(&self.state, now_ms());
        let result = self.commit(next, transition, None, true).await;
        self.automatic_start.finish();
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ganbaru_music::assignments::{MusicActivityPhase, MusicAssignmentBehavior};
    use ganbaru_music_library::{MusicItemAvailability, MusicWeight};

    fn interrupted_break() -> SessionPolicy {
        let mut state = SessionPolicy::new("music".into(), 1);
        state.owner = SessionOwner::Pomodoro;
        state.context = Some(SessionContext {
            activation_key: "run:break:event".into(),
            event_id: "event".into(),
            event_title: "Event".into(),
            phase: MusicActivityPhase::ShortBreak,
            behavior: MusicAssignmentBehavior::PlayAutomatically,
            assignment_source: "event-override".into(),
            playlist_id: Some("breaks".into()),
            state: "playing".into(),
            issue: None,
        });
        state.interrupt_backend();
        state
    }

    fn local_entry(id: &str) -> SessionQueueEntry {
        SessionQueueEntry {
            item_id: Some(id.into()),
            membership_id: None,
            source: SessionSource {
                kind: SourceKind::LocalFile,
                identity: format!("source:{id}"),
                original_input: String::new(),
                title: id.into(),
                artist: None,
                album: None,
                path: Some(format!("/music/{id}.flac")),
                artwork_path: None,
                video_id: None,
                track_id: None,
                image_id: None,
                start_ms: None,
                end_ms: None,
            },
            backend: SessionBackend::NativeAudio,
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

    #[test]
    fn a_retried_start_plays_the_same_item_and_stays_automatic() {
        let mut state = interrupted_break();
        state.queue = vec![local_entry("first"), local_entry("second")].into();
        state.current = Some(1);

        let (mut next, transition) = start_again(&state, 500);

        assert!(matches!(
            transition.effects.as_slice(),
            [
                SessionEffect::Load { generation: load, source, .. },
                SessionEffect::Play { generation: play },
            ] if source.identity == "source:second"
                && *load == next.generation
                && *play == next.generation
        ));
        assert_eq!(next.current, Some(1));
        assert_eq!(next.status, SessionStatus::Playing);
        assert_eq!(next.issue, None);
        assert_eq!(next.owner, SessionOwner::Pomodoro);
        assert_eq!(next.manual_revision, state.manual_revision);

        next.interrupt_backend();
        assert!(
            StartTarget::of(&next).is_some(),
            "a failed attempt can be retried"
        );
    }

    #[test]
    fn an_interrupted_break_start_is_due_after_its_delay_and_settles_once_delivered() {
        let state = interrupted_break();
        let now = Instant::now();
        let mut start = AutomaticStart::default();
        assert!(start.interrupted(StartTarget::of(&state), now));
        assert!(!start.due(&state, now));
        assert!(start.due(&state, now + RETRY_DELAYS[0]));
        start.begin();
        start.finish();
        assert_eq!(start, AutomaticStart::Settled);
    }

    #[test]
    fn repeated_interruptions_wait_longer_and_then_give_up() {
        let state = interrupted_break();
        let now = Instant::now();
        let mut start = AutomaticStart::default();
        assert!(start.interrupted(StartTarget::of(&state), now));
        for delay in &RETRY_DELAYS[1..] {
            start.begin();
            assert!(start.interrupted(StartTarget::of(&state), now));
            start.finish();
            assert!(!start.due(&state, now + *delay - Duration::from_millis(1)));
            assert!(start.due(&state, now + *delay));
        }
        start.begin();
        assert!(!start.interrupted(StartTarget::of(&state), now));
        assert_eq!(start, AutomaticStart::Settled);
    }

    #[test]
    fn a_newer_start_does_not_inherit_the_attempts_of_the_one_it_replaced() {
        let state = interrupted_break();
        let now = Instant::now();
        let mut start = AutomaticStart::Waiting {
            target: StartTarget::of(&state).unwrap(),
            retry: RETRY_DELAYS.len() - 1,
            at: now,
        };
        assert!(start.interrupted(StartTarget::of(&state), now));
        assert!(start.due(&state, now + RETRY_DELAYS[0]));
    }

    #[test]
    fn any_newer_decision_about_playback_cancels_the_attempt() {
        let state = interrupted_break();
        let now = Instant::now();
        for change in [
            "manual",
            "generation",
            "session",
            "owner",
            "phase",
            "paused by focus",
            "released",
            "playing",
            "other issue",
        ] {
            let mut start = AutomaticStart::default();
            assert!(start.interrupted(StartTarget::of(&state), now));
            let mut newer = state.clone();
            let context = newer.context.as_mut().unwrap();
            match change {
                "manual" => newer.manual_revision += 1,
                "generation" => newer.generation += 1,
                "session" => newer.session_id = "another".into(),
                "owner" => newer.owner = SessionOwner::Manual,
                "phase" => context.activation_key = "run:focus:event".into(),
                "paused by focus" => context.state = "paused".into(),
                "released" => newer.context = None,
                "playing" => newer.status = SessionStatus::Playing,
                _ => newer.issue = Some(SessionIssue::PersistenceFailure),
            }
            assert!(!start.due(&newer, now + RETRY_DELAYS[0]), "{change}");
            assert_eq!(start, AutomaticStart::Settled, "{change}");
        }
    }

    #[test]
    fn playback_that_the_listener_started_is_never_retried() {
        let mut state = interrupted_break();
        state.owner = SessionOwner::Manual;
        let mut start = AutomaticStart::default();
        assert!(!start.interrupted(StartTarget::of(&state), Instant::now()));
        assert_eq!(start, AutomaticStart::Settled);
    }

    #[test]
    fn a_paused_phase_keeps_the_start_waiting_and_an_ended_one_cancels_it() {
        assert_eq!(
            focus_admission(FocusMode::Running, true),
            FocusAdmission::Start
        );
        for mode in [
            FocusMode::ManualPause,
            FocusMode::IdlePause,
            FocusMode::IdleFailed,
            FocusMode::Suspended,
        ] {
            assert_eq!(focus_admission(mode, true), FocusAdmission::Wait);
        }
        for mode in [
            FocusMode::Stopped,
            FocusMode::ReturnWait,
            FocusMode::Expired,
        ] {
            assert_eq!(focus_admission(mode, true), FocusAdmission::Cancel);
        }
        assert_eq!(
            focus_admission(FocusMode::Running, false),
            FocusAdmission::Cancel
        );
    }
}
