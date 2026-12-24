//! What the server wants of its companion and how far it is, as one value that changes only
//! through [`State::step`].

use crate::companion::control::{FINGERPRINT_BYTES, FromCompanion, Refusal};
use std::time::Duration;
use tokio::time::Instant;

/// How long a companion runs without being named by the vault's log.
pub const TRIAL: Duration = Duration::from_secs(10 * 60);
/// Longest each half of a start may take: up to the confinement, and up to readiness.
pub(super) const START_LIMIT: Duration = Duration::from_secs(30);
/// The wait after the first failure. It doubles with each further one.
const FIRST_WAIT: Duration = Duration::from_secs(1);
const LONGEST_WAIT: Duration = Duration::from_secs(5 * 60);
/// A run of this length makes the next failure count as the first.
const STABLE_RUN: Duration = Duration::from_secs(10 * 60);

/// A certificate fingerprint of a companion.
pub type Fingerprint = [u8; FINGERPRINT_BYTES];

/// Why no companion runs although one was asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// The system does not enforce the confinement.
    Unsupported,
    /// Another program has the port.
    PortTaken,
    /// The disk is too full.
    NoSpace,
    /// The companion presents another certificate than the vault's log names.
    WrongIdentity,
    /// The companion ended, or did not start, for another reason. The server's log tells more.
    Failed,
}

impl Reason {
    /// Whether waiting can help. The others stay until somebody turns the companion on again.
    fn may_pass(self) -> bool {
        match self {
            Self::PortTaken | Self::NoSpace | Self::Failed => true,
            Self::Unsupported | Self::WrongIdentity => false,
        }
    }
}

/// Who wants the companion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Purpose {
    /// The vault's log names a companion with this certificate.
    Named(Fingerprint),
    /// An admin device asked for one and still checks it. `named` is what the log says meanwhile.
    Trial {
        until: Instant,
        named: Option<Fingerprint>,
    },
}

/// How far a wanted companion is. `failures` counts those since the last stable run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Phase {
    /// Started, and not confined yet.
    Confining { until: Instant, failures: u32 },
    /// Confined, and not serving yet.
    Loading { until: Instant, failures: u32 },
    Running {
        since: Instant,
        fingerprint: Fingerprint,
        failures: u32,
    },
    /// Down until the next start.
    Waiting {
        until: Instant,
        reason: Reason,
        failures: u32,
    },
    /// Down until somebody turns it on again.
    Refused(Reason),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum State {
    Off,
    On { purpose: Purpose, phase: Phase },
}

/// What happened to the companion or to who wants it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Event {
    /// The vault's log was read, and names this companion or none.
    Followed(Option<Fingerprint>),
    /// An admin device asks for a companion to check.
    TrialAsked,
    /// The process said something.
    Said(FromCompanion),
    /// The process ended, or could not be started.
    Down(Reason),
    /// The process used more disk than an honest one can, so its folder goes.
    Discarded,
    /// The time of [`State::deadline`] came.
    Due,
}

fn wait_after(failures: u32) -> Duration {
    FIRST_WAIT
        .saturating_mul(2u32.saturating_pow(failures))
        .min(LONGEST_WAIT)
}

impl Phase {
    fn start(failures: u32, now: Instant) -> Self {
        Self::Confining {
            until: now + START_LIMIT,
            failures,
        }
    }

    fn failures(self, now: Instant) -> u32 {
        match self {
            Self::Running { since, .. } if now.duration_since(since) >= STABLE_RUN => 0,
            Self::Confining { failures, .. }
            | Self::Loading { failures, .. }
            | Self::Running { failures, .. }
            | Self::Waiting { failures, .. } => failures,
            Self::Refused(_) => 0,
        }
    }

    fn has_process(self) -> bool {
        matches!(
            self,
            Self::Confining { .. } | Self::Loading { .. } | Self::Running { .. }
        )
    }

    /// The phase after the companion went down for `reason`.
    fn fall(self, purpose: Purpose, reason: Reason, now: Instant) -> Self {
        // The person who turns it on waits for the answer, so a trial that never ran ends here.
        let unanswered = matches!(purpose, Purpose::Trial { .. })
            && matches!(self, Self::Confining { .. } | Self::Loading { .. });
        if unanswered || !reason.may_pass() {
            return Self::Refused(reason);
        }
        let failures = self.failures(now);
        Self::Waiting {
            until: now + wait_after(failures),
            reason,
            failures: failures.saturating_add(1),
        }
    }
}

impl State {
    /// Whether a process belongs to this state.
    pub(super) fn has_process(self) -> bool {
        matches!(self, Self::On { phase, .. } if phase.has_process())
    }

    /// Whether the companion is confined and so may hear who can claim.
    pub(super) fn is_confined(self) -> bool {
        matches!(
            self,
            Self::On {
                phase: Phase::Loading { .. } | Phase::Running { .. },
                ..
            }
        )
    }

    /// What an admin device that asked for a companion hears, or `None` while one starts.
    pub(super) fn answer(self) -> Option<Result<Fingerprint, Reason>> {
        match self {
            Self::Off => Some(Err(Reason::Failed)),
            Self::On { phase, .. } => match phase {
                Phase::Confining { .. } | Phase::Loading { .. } => None,
                Phase::Running { fingerprint, .. } => Some(Ok(fingerprint)),
                Phase::Waiting { reason, .. } | Phase::Refused(reason) => Some(Err(reason)),
            },
        }
    }

    /// When this state changes by itself. Nothing is timed while the companion is off.
    pub(super) fn deadline(self) -> Option<Instant> {
        let Self::On { purpose, phase } = self else {
            return None;
        };
        let trial = match purpose {
            Purpose::Trial { until, .. } => Some(until),
            Purpose::Named(_) => None,
        };
        let phase = match phase {
            Phase::Confining { until, .. }
            | Phase::Loading { until, .. }
            | Phase::Waiting { until, .. } => Some(until),
            Phase::Running { .. } | Phase::Refused(_) => None,
        };
        trial.into_iter().chain(phase).min()
    }

    pub(super) fn step(self, event: Event, now: Instant) -> Self {
        match (self, event) {
            (state, Event::Followed(named)) => state.follow(named, now),
            (state, Event::TrialAsked) => state.ask(now),
            (Self::On { purpose, phase }, Event::Said(said)) => said_in(purpose, phase, said, now),
            (Self::On { purpose, phase }, Event::Down(reason)) => Self::On {
                purpose,
                phase: phase.fall(purpose, reason, now),
            },
            (Self::On { purpose, .. }, Event::Discarded) => Self::On {
                purpose,
                // Its certificate goes with the folder, so what the log names is gone.
                phase: Phase::Refused(match purpose {
                    Purpose::Named(_) => Reason::WrongIdentity,
                    Purpose::Trial { .. } => Reason::Failed,
                }),
            },
            (Self::On { purpose, phase }, Event::Due) => due(purpose, phase, now),
            (Self::Off, _) => Self::Off,
        }
    }

    fn ask(self, now: Instant) -> Self {
        let (named, phase) = match self {
            Self::Off => (None, Phase::start(0, now)),
            // It runs as the log says, so there is nothing to try.
            Self::On {
                purpose: Purpose::Named(_),
                phase: Phase::Running { .. },
            } => return self,
            Self::On { purpose, phase } => {
                let named = match purpose {
                    Purpose::Named(named) => Some(named),
                    Purpose::Trial { named, .. } => named,
                };
                let phase = match phase {
                    Phase::Waiting { .. } | Phase::Refused(_) => Phase::start(0, now),
                    phase => phase,
                };
                (named, phase)
            }
        };
        Self::On {
            purpose: Purpose::Trial {
                until: now + TRIAL,
                named,
            },
            phase,
        }
    }

    fn follow(self, named: Option<Fingerprint>, now: Instant) -> Self {
        match (self, named) {
            (Self::Off, None) => Self::Off,
            (Self::Off, Some(named)) => Self::On {
                purpose: Purpose::Named(named),
                phase: Phase::start(0, now),
            },
            (
                Self::On {
                    purpose: Purpose::Named(_),
                    ..
                },
                None,
            ) => Self::Off,
            (
                Self::On {
                    purpose: Purpose::Named(before),
                    phase,
                },
                Some(named),
            ) => {
                if before == named {
                    return self;
                }
                Self::On {
                    purpose: Purpose::Named(named),
                    phase: match phase {
                        Phase::Refused(_) => Phase::start(0, now),
                        phase => only_as(named, phase),
                    },
                }
            }
            // The log named a companion and stopped, so a trial over it has nothing left to try.
            (
                Self::On {
                    purpose: Purpose::Trial { named: Some(_), .. },
                    ..
                },
                None,
            ) => Self::Off,
            (
                Self::On {
                    purpose: Purpose::Trial { until, .. },
                    phase,
                },
                named,
            ) => {
                // The log confirms the trial by naming what runs.
                let confirmed = named.filter(|named| {
                    matches!(phase, Phase::Running { fingerprint, .. } if fingerprint == *named)
                });
                Self::On {
                    purpose: match confirmed {
                        Some(named) => Purpose::Named(named),
                        None => Purpose::Trial { until, named },
                    },
                    phase,
                }
            }
        }
    }
}

/// Refuses a running companion that is not the one the log names.
fn only_as(named: Fingerprint, phase: Phase) -> Phase {
    match phase {
        Phase::Running { fingerprint, .. } if fingerprint != named => {
            Phase::Refused(Reason::WrongIdentity)
        }
        phase => phase,
    }
}

fn said_in(purpose: Purpose, phase: Phase, said: FromCompanion, now: Instant) -> State {
    let phase = match (phase, said) {
        (Phase::Confining { failures, .. }, FromCompanion::Confined) => Phase::Loading {
            until: now + START_LIMIT,
            failures,
        },
        (Phase::Loading { failures, .. }, FromCompanion::Ready { fingerprint }) => {
            let running = Phase::Running {
                since: now,
                fingerprint,
                failures,
            };
            match purpose {
                Purpose::Named(named) => only_as(named, running),
                Purpose::Trial { .. } => running,
            }
        }
        (
            Phase::Confining { .. } | Phase::Loading { .. },
            FromCompanion::Refused(Refusal::Unsupported),
        ) => phase.fall(purpose, Reason::Unsupported, now),
        // Anything else it says ends it: a refusal, or a message out of its order.
        _ => phase.fall(purpose, Reason::Failed, now),
    };
    // A companion the log already names needs no confirmation.
    let purpose = match (purpose, phase) {
        (
            Purpose::Trial {
                named: Some(named), ..
            },
            Phase::Running { fingerprint, .. },
        ) if named == fingerprint => Purpose::Named(named),
        (purpose, _) => purpose,
    };
    State::On { purpose, phase }
}

fn due(purpose: Purpose, phase: Phase, now: Instant) -> State {
    let (purpose, phase) = match purpose {
        Purpose::Trial { until, named } if until <= now => match named {
            None => return State::Off,
            Some(named) => {
                let phase = match phase {
                    Phase::Refused(reason) if reason.may_pass() => Phase::start(0, now),
                    phase => only_as(named, phase),
                };
                (Purpose::Named(named), phase)
            }
        },
        purpose => (purpose, phase),
    };
    let phase = match phase {
        Phase::Confining { until, .. } | Phase::Loading { until, .. } if until <= now => {
            phase.fall(purpose, Reason::Failed, now)
        }
        Phase::Waiting {
            until, failures, ..
        } if until <= now => Phase::start(failures, now),
        phase => phase,
    };
    State::On { purpose, phase }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OURS: Fingerprint = [1; 32];
    const OTHER: Fingerprint = [2; 32];

    fn ready(fingerprint: Fingerprint) -> Event {
        Event::Said(FromCompanion::Ready { fingerprint })
    }

    const CONFINED: Event = Event::Said(FromCompanion::Confined);

    fn run(state: State, events: &[Event], now: Instant) -> State {
        events
            .iter()
            .fold(state, |state, event| state.step(*event, now))
    }

    fn reason(state: State) -> Option<Reason> {
        state.answer().and_then(Result::err)
    }

    /// The state after each deadline, until `steps` of them passed.
    fn wait(mut state: State, now: &mut Instant) -> State {
        *now = state.deadline().unwrap();
        state = state.step(Event::Due, *now);
        state
    }

    #[test]
    fn nothing_happens_and_nothing_is_timed_while_the_log_names_no_companion() {
        let now = Instant::now();
        for event in [
            Event::Followed(None),
            CONFINED,
            ready(OURS),
            Event::Down(Reason::Failed),
            Event::Discarded,
            Event::Due,
        ] {
            assert_eq!(State::Off.step(event, now), State::Off);
        }
        assert_eq!(State::Off.deadline(), None);
    }

    #[test]
    fn a_named_companion_runs_until_the_log_stops_naming_it() {
        let now = Instant::now();
        let starting = State::Off.step(Event::Followed(Some(OURS)), now);
        assert!(starting.has_process() && !starting.is_confined());
        assert_eq!(starting.answer(), None);
        let running = run(starting, &[CONFINED, ready(OURS)], now);
        assert!(running.has_process() && running.is_confined());
        assert_eq!(running.deadline(), None);
        assert_eq!(running.step(Event::Followed(Some(OURS)), now), running);
        assert_eq!(running.step(Event::Followed(None), now), State::Off);
    }

    #[test]
    fn another_certificate_than_the_named_one_is_never_served_or_retried() {
        let now = Instant::now();
        let named = State::Off.step(Event::Followed(Some(OURS)), now);
        for state in [
            run(named, &[CONFINED, ready(OTHER)], now),
            run(
                named,
                &[CONFINED, ready(OURS), Event::Followed(Some(OTHER))],
                now,
            ),
            run(named, &[CONFINED, ready(OURS), Event::Discarded], now),
        ] {
            assert_eq!(reason(state), Some(Reason::WrongIdentity));
            assert!(!state.has_process());
            assert_eq!(state.deadline(), None);
            // Turning it on again helps, and so does a log that names another one.
            assert!(state.step(Event::TrialAsked, now).has_process());
            assert!(
                state
                    .step(Event::Followed(Some([3; 32])), now)
                    .has_process()
            );
        }
    }

    #[test]
    fn waits_grow_to_five_minutes_and_a_stable_run_forgets_them() {
        let mut now = Instant::now();
        let mut state = State::Off.step(Event::Followed(Some(OURS)), now);
        let mut waits = Vec::new();
        for _ in 0..11 {
            state = run(
                state,
                &[CONFINED, ready(OURS), Event::Down(Reason::Failed)],
                now,
            );
            assert!(!state.has_process());
            let before = now;
            state = wait(state, &mut now);
            assert!(state.has_process());
            waits.push((now - before).as_secs());
        }
        assert_eq!(waits, [1, 2, 4, 8, 16, 32, 64, 128, 256, 300, 300]);
        state = run(state, &[CONFINED, ready(OURS)], now);
        now += STABLE_RUN;
        state = state.step(Event::Down(Reason::Failed), now);
        assert_eq!(state.deadline(), Some(now + FIRST_WAIT));
    }

    #[test]
    fn a_start_that_hangs_counts_as_a_failure() {
        let mut now = Instant::now();
        let named = State::Off.step(Event::Followed(Some(OURS)), now);
        for starting in [named, named.step(CONFINED, now)] {
            let state = wait(starting, &mut now);
            assert_eq!(reason(state), Some(Reason::Failed));
            assert!(state.deadline().is_some());
        }
    }

    #[test]
    fn a_system_without_the_confinement_is_not_asked_again_by_itself() {
        let now = Instant::now();
        let refusal = Event::Said(FromCompanion::Refused(Refusal::Unsupported));
        for start in [Event::Followed(Some(OURS)), Event::TrialAsked] {
            let state = run(State::Off, &[start, refusal], now);
            assert_eq!(reason(state), Some(Reason::Unsupported));
            assert!(!state.has_process());
        }
        let named = run(State::Off, &[Event::Followed(Some(OURS)), refusal], now);
        assert_eq!(named.deadline(), None);
    }

    #[test]
    fn a_message_out_of_its_order_ends_the_companion() {
        let now = Instant::now();
        let named = State::Off.step(Event::Followed(Some(OURS)), now);
        let refused = Event::Said(FromCompanion::Refused(Refusal::Storage));
        for events in [
            &[ready(OURS)][..],
            &[CONFINED, CONFINED],
            &[CONFINED, ready(OURS), CONFINED],
            &[CONFINED, ready(OURS), ready(OURS)],
            &[CONFINED, ready(OURS), refused],
        ] {
            assert!(!run(named, events, now).has_process(), "{events:?}");
        }
    }

    #[test]
    fn a_trial_ends_by_itself_unless_the_log_names_what_runs() {
        let mut now = Instant::now();
        let trial = run(State::Off, &[Event::TrialAsked, CONFINED, ready(OURS)], now);
        assert_eq!(trial.answer(), Some(Ok(OURS)));
        assert_eq!(trial.deadline(), Some(now + TRIAL));
        let confirmed = trial.step(Event::Followed(Some(OURS)), now);
        assert!(confirmed.has_process());
        assert_eq!(confirmed.deadline(), None);
        // A log that was read again without a change confirms nothing.
        let unconfirmed = trial.step(Event::Followed(None), now);
        assert_eq!(wait(unconfirmed, &mut now), State::Off);
    }

    #[test]
    fn a_trial_that_cannot_start_says_why_and_is_not_retried_by_itself() {
        let mut now = Instant::now();
        for why in [Reason::PortTaken, Reason::NoSpace, Reason::Failed] {
            let state = run(State::Off, &[Event::TrialAsked, Event::Down(why)], now);
            assert_eq!(reason(state), Some(why));
            assert_eq!(state.deadline(), Some(now + TRIAL));
            assert!(state.step(Event::TrialAsked, now).has_process());
            assert_eq!(wait(state, &mut now), State::Off);
        }
        // One that already answered comes back like any other.
        let state = run(
            State::Off,
            &[
                Event::TrialAsked,
                CONFINED,
                ready(OURS),
                Event::Down(Reason::Failed),
            ],
            now,
        );
        assert_eq!(state.deadline(), Some(now + FIRST_WAIT));
    }

    #[test]
    fn asking_again_answers_from_the_running_companion_and_renews_the_trial() {
        let now = Instant::now();
        let started = [CONFINED, ready(OURS)];
        let named = run(State::Off, &[Event::Followed(Some(OURS))], now);
        let named = run(named, &started, now);
        assert_eq!(named.step(Event::TrialAsked, now), named);
        let trial = run(run(State::Off, &[Event::TrialAsked], now), &started, now);
        let later = now + Duration::from_secs(60);
        let renewed = trial.step(Event::TrialAsked, later);
        assert_eq!(renewed.answer(), Some(Ok(OURS)));
        assert_eq!(renewed.deadline(), Some(later + TRIAL));
    }

    #[test]
    fn a_trial_over_a_lost_companion_waits_for_the_log_to_name_the_new_one() {
        let mut now = Instant::now();
        let lost = run(
            State::Off,
            &[Event::Followed(Some(OURS)), CONFINED, ready(OTHER)],
            now,
        );
        let trial = run(lost, &[Event::TrialAsked, CONFINED, ready(OTHER)], now);
        assert_eq!(trial.answer(), Some(Ok(OTHER)));
        let confirmed = trial.step(Event::Followed(Some(OTHER)), now);
        assert!(confirmed.has_process());
        assert_eq!(confirmed.deadline(), None);
        assert_eq!(reason(wait(trial, &mut now)), Some(Reason::WrongIdentity));
    }

    #[test]
    fn a_trial_over_a_named_companion_ends_with_the_name() {
        let now = Instant::now();
        let named = run(State::Off, &[Event::Followed(Some(OURS))], now);
        let trial = run(named, &[Event::TrialAsked, CONFINED, ready(OURS)], now);
        assert_eq!(trial.step(Event::Followed(None), now), State::Off);
    }

    #[test]
    fn a_failed_trial_over_a_named_companion_goes_back_to_the_named_one() {
        let mut now = Instant::now();
        let state = run(
            State::Off,
            &[
                Event::Followed(Some(OURS)),
                Event::Down(Reason::PortTaken),
                Event::TrialAsked,
                Event::Down(Reason::PortTaken),
            ],
            now,
        );
        assert!(!state.has_process());
        let back = wait(state, &mut now);
        assert!(back.has_process());
        let running = run(back, &[CONFINED, ready(OURS)], now);
        assert_eq!(running.deadline(), None);
    }
}
