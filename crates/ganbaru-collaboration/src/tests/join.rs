//! The join state machine: enrollment, import, the confirming exchange, and its ends.

use super::fixtures::{DAY, NOW, World};
use crate::join::{Join, JoinEnd, JoinError, JoinPhase, JoinStatus, LogAnchor};
use ganbaru_sync_contracts::SpaceId;

fn anchor(id: &str, fingerprint: u8) -> LogAnchor {
    LogAnchor {
        device_id: id.to_string(),
        tls_fingerprint: [fingerprint; 32],
    }
}

fn accepted() -> Join {
    let mut world = World::new();
    let issued = world.issue();
    Join::accepted(&issued.invitation, "guest-desktop")
}

/// A join whose import of the invited space committed, waiting for the confirming exchange.
fn confirming(log_anchor: &LogAnchor) -> (Join, u32) {
    let mut join = accepted();
    let attempt = join.enrollment_seen().unwrap();
    join.imported(attempt, join.space(), join.charter(), log_anchor.clone())
        .unwrap();
    let JoinPhase::Confirming { attempt, .. } = join.phase() else {
        panic!("not confirming");
    };
    let attempt = *attempt;
    (join, attempt)
}

#[test]
fn a_join_is_usable_only_after_an_exchange_with_the_anchor_of_the_imported_log() {
    let log_anchor = anchor("owner-desktop", 1);
    let mut join = accepted();
    assert!(!join.is_usable());
    let attempt = join.enrollment_seen().unwrap();
    join.imported(attempt, join.space(), join.charter(), log_anchor.clone())
        .unwrap();
    assert!(
        !join.is_usable(),
        "an imported checkpoint is not yet usable"
    );
    let JoinPhase::Confirming { attempt, .. } = *join.phase() else {
        panic!("not confirming");
    };
    join.exchanged(attempt, &log_anchor).unwrap();
    assert!(join.is_usable());
    assert!(!join.needs_purge());
}

#[test]
fn an_exchange_with_another_device_than_the_logged_anchor_does_not_confirm() {
    let log_anchor = anchor("owner-desktop", 1);
    let (mut join, attempt) = confirming(&log_anchor);
    // The invitation's anchor address, or a stale manager, is not the anchor the log names.
    assert_eq!(
        join.exchanged(attempt, &anchor("stale-manager", 1)),
        Err(JoinError::WrongAnchor)
    );
    assert_eq!(
        join.exchanged(attempt, &anchor("owner-desktop", 2)),
        Err(JoinError::WrongAnchor),
        "the same id behind another certificate is not the anchor"
    );
    assert!(!join.is_usable());
    join.exchanged(attempt, &log_anchor).unwrap();
    assert!(join.is_usable());
}

#[test]
fn an_import_of_another_space_or_charter_is_refused() {
    let mut join = accepted();
    let attempt = join.enrollment_seen().unwrap();
    let other = SpaceId::personal("another-vault");
    assert_eq!(
        join.imported(attempt, other, join.charter(), anchor("a", 1)),
        Err(JoinError::WrongSpace)
    );
    assert_eq!(
        join.imported(attempt, join.space(), [9; 32], anchor("a", 1)),
        Err(JoinError::WrongSpace)
    );
    assert_eq!(*join.phase(), JoinPhase::Importing { attempt });
}

#[test]
fn a_result_of_an_earlier_attempt_cannot_move_a_retry() {
    let mut join = accepted();
    let first = join.enrollment_seen().unwrap();
    let retry = join.failed(first, true).unwrap().unwrap();
    assert_ne!(first, retry);
    assert_eq!(
        join.imported(first, join.space(), join.charter(), anchor("a", 1)),
        Err(JoinError::Stale)
    );
    assert_eq!(join.failed(first, false), Err(JoinError::Stale));
    join.imported(retry, join.space(), join.charter(), anchor("a", 1))
        .unwrap();
    let log_anchor = anchor("a", 1);
    let JoinPhase::Confirming { attempt, .. } = *join.phase() else {
        panic!("not confirming");
    };
    let moved = join.anchor_moved(anchor("b", 2)).unwrap();
    assert_eq!(
        join.exchanged(attempt, &log_anchor),
        Err(JoinError::Stale),
        "an exchange with the anchor before a handover no longer confirms"
    );
    join.exchanged(moved, &anchor("b", 2)).unwrap();
    assert!(join.is_usable());
}

#[test]
fn events_out_of_their_phase_are_refused() {
    let mut join = accepted();
    assert_eq!(
        join.exchanged(0, &anchor("a", 1)),
        Err(JoinError::OutOfOrder)
    );
    assert_eq!(
        join.anchor_moved(anchor("a", 1)),
        Err(JoinError::OutOfOrder)
    );
    assert_eq!(join.failed(0, true), Err(JoinError::OutOfOrder));
    join.enrollment_seen().unwrap();
    assert_eq!(join.enrollment_seen(), Err(JoinError::OutOfOrder));
}

#[test]
fn an_enrollment_unseen_by_the_invitations_expiry_lapses() {
    let mut join = accepted();
    assert!(!join.lapse(NOW + DAY));
    assert!(join.lapse(NOW + 8 * DAY));
    assert_eq!(*join.phase(), JoinPhase::Ended(JoinEnd::Lapsed));
    assert!(!join.needs_purge(), "a lapsed join imported nothing");
    assert_eq!(join.enrollment_seen(), Err(JoinError::OutOfOrder));
    let mut importing = accepted();
    importing.enrollment_seen().unwrap();
    assert!(
        !importing.lapse(NOW + 8 * DAY),
        "a sequenced enrollment is not undone by the invitation's expiry"
    );
}

#[test]
fn a_final_failure_removal_or_leave_ends_the_join_and_asks_for_a_purge() {
    let log_anchor = anchor("owner-desktop", 1);
    let (mut refused, attempt) = confirming(&log_anchor);
    assert_eq!(refused.failed(attempt, false), Ok(None));
    assert_eq!(*refused.phase(), JoinPhase::Ended(JoinEnd::Refused));
    assert!(refused.needs_purge());

    let (mut joined, attempt) = confirming(&log_anchor);
    joined.exchanged(attempt, &log_anchor).unwrap();
    joined.removed();
    assert_eq!(*joined.phase(), JoinPhase::Ended(JoinEnd::Removed));
    assert!(joined.needs_purge() && !joined.is_usable());
    assert_eq!(joined.left(), Err(JoinError::OutOfOrder));

    let (mut leaving, attempt) = confirming(&log_anchor);
    leaving.exchanged(attempt, &log_anchor).unwrap();
    leaving.left().unwrap();
    assert_eq!(*leaving.phase(), JoinPhase::Ended(JoinEnd::Left));
    assert!(leaving.needs_purge());
    leaving.removed();
    assert_eq!(
        *leaving.phase(),
        JoinPhase::Ended(JoinEnd::Left),
        "an ended join keeps its end"
    );
}

#[test]
fn a_restart_after_the_import_committed_resumes_confirming_with_the_held_logs_anchor() {
    let checkpoint_anchor = anchor("owner-desktop", 1);
    let (join, _) = confirming(&checkpoint_anchor);
    let record = join.record();
    // The anchor moved while the device was down; the caller reads it from the held log.
    let held_anchor = anchor("owner-laptop", 2);
    let mut resumed = Join::resume(&record, "guest-desktop", Some(&held_anchor)).unwrap();
    let JoinPhase::Confirming { attempt, anchor } = resumed.phase().clone() else {
        panic!("a held space resumes confirming, not importing again");
    };
    assert_eq!(anchor, held_anchor);
    assert_eq!(
        resumed.enrollment_seen(),
        Err(JoinError::OutOfOrder),
        "the held space is never imported again"
    );
    assert!(
        !resumed.lapse(NOW + 8 * DAY),
        "a held space does not lapse with the invitation"
    );
    assert_eq!(
        resumed.exchanged(attempt, &checkpoint_anchor),
        Err(JoinError::WrongAnchor)
    );
    resumed.exchanged(attempt, &held_anchor).unwrap();
    assert!(resumed.is_usable());
    assert_eq!(resumed.anchor(), Some(&held_anchor));

    let mut refused = Join::resume(&record, "guest-desktop", Some(&held_anchor)).unwrap();
    let JoinPhase::Confirming { attempt, .. } = *refused.phase() else {
        panic!("not confirming");
    };
    assert_eq!(refused.failed(attempt, true), Ok(Some(attempt + 1)));
    assert_eq!(refused.failed(attempt + 1, false), Ok(None));
    assert!(refused.needs_purge());

    // A removal pending when the device restarts still reaches the held space.
    let mut removed = Join::resume(&record, "guest-desktop", Some(&held_anchor)).unwrap();
    removed.removed();
    assert_eq!(*removed.phase(), JoinPhase::Ended(JoinEnd::Removed));
    assert!(removed.needs_purge());
}

#[test]
fn a_join_over_an_earlier_copy_lapses_only_where_the_caller_saw_no_enrollment() {
    let held = anchor("owner-desktop", 1);
    let record = accepted().record();
    let mut join = Join::resume(&record, "guest-desktop", Some(&held)).unwrap();
    assert!(!join.lapse_unenrolled(NOW + DAY), "the invitation is open");
    assert!(
        !join.lapse(NOW + 8 * DAY),
        "the expiry alone never takes a held copy away"
    );
    assert!(join.lapse_unenrolled(NOW + 8 * DAY));
    assert_eq!(*join.phase(), JoinPhase::Ended(JoinEnd::Lapsed));
    assert!(join.needs_purge());

    let (mut joined, attempt) = confirming(&held);
    joined.exchanged(attempt, &held).unwrap();
    assert!(!joined.lapse_unenrolled(NOW + 8 * DAY));
    assert!(joined.is_usable());
    let mut waiting = accepted();
    assert!(!waiting.lapse_unenrolled(NOW + 8 * DAY));
    assert_eq!(*waiting.phase(), JoinPhase::AwaitingEnrollment);
}

#[test]
fn a_joined_space_whose_person_was_admitted_again_waits_to_import_again() {
    let first_anchor = anchor("owner-desktop", 1);
    let (mut join, attempt) = confirming(&first_anchor);
    assert_eq!(join.readmitted(), Err(JoinError::OutOfOrder));
    join.exchanged(attempt, &first_anchor).unwrap();
    join.readmitted().unwrap();
    assert_eq!(*join.phase(), JoinPhase::AwaitingEnrollment);
    assert!(!join.is_usable() && join.anchor().is_none());
    assert_eq!(join.record().status, JoinStatus::Waiting);
    let mut lapsed = join.clone();
    assert!(lapsed.lapse(NOW + 8 * DAY));
    assert!(!lapsed.needs_purge(), "the copy left before the wait");

    let next = join.enrollment_seen().unwrap();
    assert!(next > attempt, "a late result of the first join is stale");
    let second_anchor = anchor("owner-laptop", 2);
    join.imported(next, join.space(), join.charter(), second_anchor.clone())
        .unwrap();
    let JoinPhase::Confirming { attempt, .. } = *join.phase() else {
        panic!("not confirming");
    };
    join.exchanged(attempt, &second_anchor).unwrap();
    assert!(join.is_usable());

    join.removed();
    assert_eq!(join.readmitted(), Err(JoinError::OutOfOrder));
}

#[test]
fn a_lapsed_join_asks_for_a_purge_only_when_the_space_is_held() {
    let mut join = accepted();
    assert!(join.lapse(NOW + 8 * DAY));
    let record = join.record();
    let not_held = Join::resume(&record, "guest-desktop", None).unwrap();
    assert_eq!(*not_held.phase(), JoinPhase::Ended(JoinEnd::Lapsed));
    assert!(!not_held.needs_purge());
    let held = Join::resume(&record, "guest-desktop", Some(&anchor("owner-desktop", 1))).unwrap();
    assert_eq!(*held.phase(), JoinPhase::Ended(JoinEnd::Lapsed));
    assert!(
        held.needs_purge(),
        "a lapsed join must not leave a held space behind"
    );
}
