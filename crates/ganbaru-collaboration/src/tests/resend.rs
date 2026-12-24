//! The acceptance resend backoff and the regrant budget.

use crate::limits::{
    FIRST_ACCEPTANCE_RESEND_MS, MAX_ACCEPTANCE_RESEND_MS, MAX_REGRANTS, MIN_REGRANT_SPACING_MS,
};
use crate::resend::{AcceptanceResend, Regrants};

const NOW: i64 = 1_800_000_000_000;

#[test]
fn an_acceptance_is_due_at_once_and_then_backs_off_to_a_ceiling() {
    let mut resend = AcceptanceResend::new(NOW);
    assert!(resend.due(NOW));
    resend.sent(NOW);
    assert!(!resend.due(NOW + FIRST_ACCEPTANCE_RESEND_MS - 1));
    assert!(resend.due(NOW + FIRST_ACCEPTANCE_RESEND_MS));
    resend.sent(NOW);
    assert_eq!(resend.next_at_ms, NOW + 2 * FIRST_ACCEPTANCE_RESEND_MS);
    for _ in 0..64 {
        resend.sent(NOW);
    }
    assert_eq!(resend.next_at_ms, NOW + MAX_ACCEPTANCE_RESEND_MS);
    assert_eq!(resend.attempts, 66);
}

#[test]
fn regrants_are_spaced_and_bounded() {
    let mut regrants = Regrants::default();
    assert!(regrants.permits(NOW));
    regrants.record(NOW);
    assert!(!regrants.permits(NOW + MIN_REGRANT_SPACING_MS - 1));
    let mut at = NOW;
    for _ in 1..MAX_REGRANTS {
        at += MIN_REGRANT_SPACING_MS;
        assert!(regrants.permits(at));
        regrants.record(at);
    }
    assert_eq!(regrants.sent, MAX_REGRANTS);
    assert!(!regrants.permits(at + 100 * MIN_REGRANT_SPACING_MS));
}

#[test]
fn a_failed_grant_attempt_waits_the_spacing_without_spending_the_budget() {
    let mut regrants = Regrants::default();
    regrants.attempt(NOW);
    assert_eq!(regrants.sent, 0);
    assert!(!regrants.permits(NOW + MIN_REGRANT_SPACING_MS - 1));
    assert!(regrants.permits(NOW + MIN_REGRANT_SPACING_MS));
}

#[test]
fn a_clock_moved_back_does_not_open_an_early_regrant() {
    let mut regrants = Regrants::default();
    regrants.record(NOW);
    assert!(!regrants.permits(NOW - MIN_REGRANT_SPACING_MS));
}
