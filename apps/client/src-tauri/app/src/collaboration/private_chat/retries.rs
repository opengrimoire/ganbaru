//! When the collaboration pass tries an unfinished private conversation setup again.
//!
//! A setup that stops short, because the project's anchor or the child's own pass was out of
//! reach, is tried on a later pass after a wait that doubles with each failure up to a cap, so a
//! setup always settles on its own once the anchor is reachable again without signing the same
//! admission on every pass. A setup refused for good, because this person may no longer start
//! one in the project, is left for Finish setting up.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use super::super::CollaborationError;

/// The wait after the first failed retry.
const FIRST_WAIT: Duration = Duration::from_secs(30);

/// The longest wait between two retries of one setup.
const MAX_WAIT: Duration = Duration::from_secs(60 * 60);

/// Where the retries of one setup stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Retry {
    /// The next retry waits until `at`; a failure then waits twice `wait`.
    Waiting { at: Instant, wait: Duration },
    /// The setup was refused for good, and only Finish setting up tries it again.
    Refused,
}

/// The retry schedule of every unfinished setup this run has tried.
#[derive(Debug, Default)]
pub(crate) struct SetupRetries {
    setups: HashMap<String, Retry>,
}

/// How one retry of a setup ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RetryOutcome {
    /// Founded with nobody waiting, or nothing left to try.
    Settled,
    /// Something is left that a later retry may finish.
    Unfinished,
    /// This person may no longer finish it.
    Refused,
}

impl RetryOutcome {
    /// The outcome of a finish that failed with `error`: refused for good when the error says
    /// this person may no longer start a private conversation in the project, otherwise left
    /// for a later retry, as an unreachable anchor or a stalled pass answers.
    pub(super) fn of_error(error: &CollaborationError) -> Self {
        match error {
            CollaborationError::NotShared(_)
            | CollaborationError::NotShareable(_)
            | CollaborationError::NotPermitted(_)
            | CollaborationError::NotChildSpace(_)
            | CollaborationError::ChildSpacesClosed(_)
            | CollaborationError::HoldsOthersRows(_)
            | CollaborationError::InvalidRequest(_)
            | CollaborationError::KeyUnavailable(_)
            | CollaborationError::DesktopOnly(_) => Self::Refused,
            _ => Self::Unfinished,
        }
    }
}

impl SetupRetries {
    /// Whether the setup of `conversation_id` is due for a retry at `now`.
    pub(super) fn due(&self, conversation_id: &str, now: Instant) -> bool {
        match self.setups.get(conversation_id) {
            None => true,
            Some(Retry::Waiting { at, .. }) => *at <= now,
            Some(Retry::Refused) => false,
        }
    }

    /// Records how the retry of `conversation_id` at `now` ended.
    pub(super) fn record(&mut self, conversation_id: &str, outcome: RetryOutcome, now: Instant) {
        let next = match outcome {
            RetryOutcome::Settled => {
                self.setups.remove(conversation_id);
                return;
            }
            RetryOutcome::Refused => Retry::Refused,
            RetryOutcome::Unfinished => {
                let wait = match self.setups.get(conversation_id) {
                    Some(Retry::Waiting { wait, .. }) => wait.saturating_mul(2).min(MAX_WAIT),
                    _ => FIRST_WAIT,
                };
                Retry::Waiting {
                    at: now + wait,
                    wait,
                }
            }
        };
        self.setups.insert(conversation_id.to_string(), next);
    }

    /// Forgets every setup outside `unfinished`, the ones still waiting, so a setup Finish
    /// setting up completed, or one discarded, does not keep a schedule.
    pub(super) fn retain(&mut self, unfinished: &HashSet<String>) {
        self.setups.retain(|id, _| unfinished.contains(id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_setup_is_due_at_once() {
        let retries = SetupRetries::default();
        assert!(retries.due("conversation", Instant::now()));
    }

    #[test]
    fn each_failure_doubles_the_wait_up_to_the_cap() {
        let mut retries = SetupRetries::default();
        let mut now = Instant::now();
        let mut expected = FIRST_WAIT;
        for _ in 0..12 {
            retries.record("conversation", RetryOutcome::Unfinished, now);
            assert!(!retries.due("conversation", now + expected - Duration::from_secs(1)));
            assert!(retries.due("conversation", now + expected));
            now += expected;
            expected = expected.saturating_mul(2).min(MAX_WAIT);
        }
        assert_eq!(expected, MAX_WAIT);
    }

    #[test]
    fn a_settled_setup_starts_over_and_a_refused_one_stops() {
        let mut retries = SetupRetries::default();
        let now = Instant::now();
        retries.record("settled", RetryOutcome::Unfinished, now);
        retries.record("settled", RetryOutcome::Settled, now);
        assert!(retries.due("settled", now));
        retries.record("settled", RetryOutcome::Unfinished, now);
        assert!(retries.due("settled", now + FIRST_WAIT));

        retries.record("refused", RetryOutcome::Refused, now);
        assert!(!retries.due("refused", now + MAX_WAIT * 4));
    }

    #[test]
    fn a_setup_no_longer_waiting_loses_its_schedule() {
        let mut retries = SetupRetries::default();
        let now = Instant::now();
        retries.record("gone", RetryOutcome::Refused, now);
        retries.record("kept", RetryOutcome::Refused, now);
        retries.retain(&HashSet::from(["kept".to_string()]));
        assert!(retries.due("gone", now));
        assert!(!retries.due("kept", now));
    }

    #[test]
    fn only_a_standing_refusal_stops_the_retries() {
        let refused = CollaborationError::NotPermitted("no channel management".to_string());
        assert_eq!(RetryOutcome::of_error(&refused), RetryOutcome::Refused);
        let unreachable = CollaborationError::Refused("anchor unreachable".to_string());
        assert_eq!(
            RetryOutcome::of_error(&unreachable),
            RetryOutcome::Unfinished
        );
        let stalled = CollaborationError::Failed("did not answer in time".to_string());
        assert_eq!(RetryOutcome::of_error(&stalled), RetryOutcome::Unfinished);
    }
}
