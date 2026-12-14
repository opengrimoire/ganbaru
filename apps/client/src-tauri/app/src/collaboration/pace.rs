//! How long the mailbox pass waits between polls.
//!
//! A person who just invited, accepted, or received something is likely waiting for the other
//! side, so the pass polls often for a while and then returns to its resting interval.

use std::time::Duration;
use tokio::time::Instant;

/// Wait between polls while nothing is expected.
pub(crate) const RESTING_INTERVAL: Duration = Duration::from_secs(60);
/// Wait between polls while an answer is likely on its way. A relay refills one mailbox request
/// per source every two seconds, so this leaves room for the messages a pass sends.
const EAGER_INTERVAL: Duration = Duration::from_secs(10);
/// How long the pass stays eager after the last activity.
const EAGER_SPAN: Duration = Duration::from_secs(10 * 60);

/// The pace of the mailbox pass.
#[derive(Debug, Default)]
pub(super) struct PassPace {
    eager_until: Option<Instant>,
}

impl PassPace {
    /// Notes activity at `now`: a command woke the pass, or a pass changed something.
    pub(super) fn note_activity(&mut self, now: Instant) {
        self.eager_until = Some(now + EAGER_SPAN);
    }

    /// Whether an answer is likely on its way at `now`.
    pub(super) fn is_eager(&self, now: Instant) -> bool {
        self.eager_until.is_some_and(|until| now < until)
    }

    /// When the pass that ended at `now` runs again.
    pub(super) fn next_poll(&self, now: Instant) -> Instant {
        now + if self.is_eager(now) {
            EAGER_INTERVAL
        } else {
            RESTING_INTERVAL
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pass_without_activity_polls_at_the_resting_interval() {
        let now = Instant::now();
        let pace = PassPace::default();
        assert!(!pace.is_eager(now));
        assert_eq!(pace.next_poll(now), now + RESTING_INTERVAL);
    }

    #[test]
    fn activity_makes_the_pass_eager_until_the_span_ends() {
        let now = Instant::now();
        let mut pace = PassPace::default();
        pace.note_activity(now);
        assert_eq!(pace.next_poll(now), now + EAGER_INTERVAL);
        let last = now + EAGER_SPAN - Duration::from_millis(1);
        assert_eq!(pace.next_poll(last), last + EAGER_INTERVAL);
        let after = now + EAGER_SPAN;
        assert!(!pace.is_eager(after));
        assert_eq!(pace.next_poll(after), after + RESTING_INTERVAL);
    }

    #[test]
    fn later_activity_extends_the_span() {
        let now = Instant::now();
        let mut pace = PassPace::default();
        pace.note_activity(now);
        let later = now + EAGER_SPAN / 2;
        pace.note_activity(later);
        assert!(pace.is_eager(now + EAGER_SPAN));
        assert!(!pace.is_eager(later + EAGER_SPAN));
    }
}
