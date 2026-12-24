//! How often a relay that keeps answering with the same problem is asked again, and when that
//! problem is logged. A relay that refuses this device's protocol version gives the same answer
//! to every request until one side updates, so passes leave it alone for a long while instead of
//! asking on every pass, and every repeated problem is logged once until it changes.

use super::{RelayProblem, RelayTarget};

/// How long a relay that refused this device's protocol version is left alone. Repeating the
/// request does not change that answer; an update of either side does, which the next attempt
/// after the hold finds, and so does another relay in the settings, which ends the hold.
pub const INCOMPATIBLE_HOLD_MS: u64 = 30 * 60 * 1000;

impl RelayProblem {
    /// How long passes leave a relay alone after it reported this problem, `None` when the
    /// next pass asks again.
    pub fn hold_ms(self) -> Option<u64> {
        match self {
            Self::RelayNeedsUpdate | Self::DeviceNeedsUpdate => Some(INCOMPATIBLE_HOLD_MS),
            _ => None,
        }
    }
}

/// What a pass that asks one relay over and over keeps between attempts: the relay it leaves
/// alone for a while, and the problem the last attempt reported.
#[derive(Debug, Default)]
pub struct RelayHold {
    held: Option<HeldRelay>,
    last_problem: Option<RelayProblem>,
}

#[derive(Debug)]
struct HeldRelay {
    target: RelayTarget,
    until_ms: u64,
}

impl RelayHold {
    /// Whether an attempt against `target` at `now_ms` leaves the relay alone: the same relay
    /// reported a problem whose hold has not ended. Another target is asked at once.
    pub fn holds(&self, target: &RelayTarget, now_ms: u64) -> bool {
        self.held
            .as_ref()
            .is_some_and(|held| held.target == *target && now_ms < held.until_ms)
    }

    /// Records that an attempt against `target` ended at `at_ms` with `problem`, `None` when
    /// it worked. The relay is held when the problem asks for a hold and released otherwise.
    /// Returns whether the problem is new since the last attempt, so the caller logs it once.
    pub fn record(
        &mut self,
        target: &RelayTarget,
        problem: Option<RelayProblem>,
        at_ms: u64,
    ) -> bool {
        self.held = problem
            .and_then(RelayProblem::hold_ms)
            .map(|hold| HeldRelay {
                target: target.clone(),
                until_ms: at_ms.saturating_add(hold),
            });
        let changed = problem.is_some() && problem != self.last_problem;
        self.last_problem = problem;
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(port: u16) -> RelayTarget {
        RelayTarget {
            endpoints: vec![format!("relay.example:{port}")],
            certificate_fingerprint: [7; 32],
        }
    }

    #[test]
    fn a_version_refusal_holds_the_same_relay_until_the_hold_ends() {
        let relay = target(4433);
        let mut hold = RelayHold::default();
        hold.record(&relay, Some(RelayProblem::RelayNeedsUpdate), 1_000);
        assert!(hold.holds(&relay, 1_000));
        assert!(hold.holds(&relay, 1_000 + INCOMPATIBLE_HOLD_MS - 1));
        assert!(!hold.holds(&relay, 1_000 + INCOMPATIBLE_HOLD_MS));
    }

    #[test]
    fn another_relay_in_the_settings_is_asked_at_once() {
        let mut hold = RelayHold::default();
        hold.record(&target(4433), Some(RelayProblem::RelayNeedsUpdate), 1_000);
        assert!(!hold.holds(&target(4434), 1_001));
        let mut other_pin = target(4433);
        other_pin.certificate_fingerprint = [8; 32];
        assert!(!hold.holds(&other_pin, 1_001));
    }

    #[test]
    fn problems_a_retry_can_change_and_answered_attempts_hold_nothing() {
        let relay = target(4433);
        let mut hold = RelayHold::default();
        hold.record(&relay, Some(RelayProblem::RelayNeedsUpdate), 1_000);
        hold.record(&relay, None, 2_000);
        assert!(!hold.holds(&relay, 2_001));
        for problem in [
            RelayProblem::Unreachable,
            RelayProblem::Busy,
            RelayProblem::AccessRefused,
            RelayProblem::NotClaimed,
        ] {
            hold.record(&relay, Some(problem), 3_000);
            assert!(!hold.holds(&relay, 3_001), "{problem:?}");
        }
    }

    #[test]
    fn a_problem_is_logged_once_until_it_changes() {
        let relay = target(4433);
        let mut hold = RelayHold::default();
        assert!(hold.record(&relay, Some(RelayProblem::RelayNeedsUpdate), 1));
        assert!(!hold.record(&relay, Some(RelayProblem::RelayNeedsUpdate), 2));
        assert!(hold.record(&relay, Some(RelayProblem::Unreachable), 3));
        assert!(!hold.record(&relay, None, 4));
        assert!(hold.record(&relay, Some(RelayProblem::Unreachable), 5));
    }
}
