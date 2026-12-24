//! Private conversation starts: their lifecycle, their stored rows, the merge of concurrent
//! states, failover between desktops, pruning, and the choice of the desktop named first.

use crate::{
    CollaborationError, CollaborationRecords, FINISHED_START_RETENTION_MS, MAX_START_MEMBERS,
    MAX_START_PASSED_DESKTOPS, MAX_START_STATE_RANK, PrivateStart, PrivateStartId,
    PrivateStartRequest, PrivateStartState, RecordKind, START_CLAIM_LEASE_MS, START_FAILOVER_MS,
    StartCandidate, StartFailure, StoredRecord, choose_start_actor, start_row,
};
use ganbaru_contacts::{PersonKeyPair, PersonPublicKey};

const NOW: i64 = 1_800_000_000_000;

fn person() -> PersonPublicKey {
    PersonKeyPair::generate()
        .expect("person key")
        .1
        .public_key()
}

fn direct() -> PrivateStart {
    PrivateStart::new(
        "phone-1",
        "desktop-1",
        "project-1",
        PrivateStartRequest::Direct { person: person() },
        NOW,
    )
    .expect("a direct start")
}

fn channel(members: Vec<PersonPublicKey>) -> Result<PrivateStart, CollaborationError> {
    PrivateStart::new(
        "phone-1",
        "desktop-1",
        "project-1",
        PrivateStartRequest::Channel {
            name: "Design".to_string(),
            topic: "Plans".to_string(),
            members,
        },
        NOW,
    )
}

fn reload(start: &PrivateStart) -> PrivateStart {
    let records = CollaborationRecords::from_rows([start_row(start)]);
    assert!(records.undecodable.is_empty(), "{:?}", records.undecodable);
    records
        .starts
        .get(&start.id)
        .cloned()
        .expect("the start decodes")
}

#[test]
fn a_pending_start_is_claimed_then_founded_or_failed_and_a_founding_outranks_a_discard() {
    let mut founded = direct();
    founded.claim("desktop-1", NOW).expect("claim it");
    founded.found("conversation-1").expect("found it");
    assert!(!founded.state.pending(), "a founded start is done");
    assert_eq!(
        founded.claim("desktop-2", NOW),
        Err(CollaborationError::NotPending)
    );
    assert_eq!(
        founded.fail(StartFailure::Failed),
        Err(CollaborationError::NotPending)
    );
    assert_eq!(founded.discard(), Err(CollaborationError::NotPending));
    assert_eq!(
        founded.found("conversation-2"),
        Err(CollaborationError::NotPending)
    );
    assert_eq!(
        founded.state,
        PrivateStartState::Founded {
            conversation_id: "conversation-1".to_string()
        }
    );

    let mut failed = direct();
    failed.fail(StartFailure::KeyUnavailable).expect("fail it");
    assert_eq!(
        failed.claim("desktop-1", NOW),
        Err(CollaborationError::NotPending)
    );
    failed.discard().expect("a failed start is discarded");
    assert_eq!(failed.state, PrivateStartState::Discarded);
    assert_eq!(failed.discard(), Err(CollaborationError::NotPending));
    assert_eq!(
        failed.fail(StartFailure::Failed),
        Err(CollaborationError::NotPending)
    );

    let mut claimed = direct();
    claimed.claim("desktop-1", NOW).expect("claim it");
    claimed.discard().expect("a claimed start is discarded");
    claimed
        .found("conversation-1")
        .expect("a founding that raced the discard still records its conversation");
    assert!(matches!(claimed.state, PrivateStartState::Founded { .. }));
}

#[test]
fn the_named_desktop_acts_first_and_another_after_its_silence_or_a_lapsed_claim() {
    let waiting = direct();
    assert!(waiting.due_for("desktop-1", NOW));
    assert!(!waiting.due_for("desktop-2", NOW));
    assert!(!waiting.due_for("desktop-2", NOW + START_FAILOVER_MS - 1));
    assert!(waiting.due_for("desktop-2", NOW + START_FAILOVER_MS));

    let mut claimed = direct();
    let at = NOW + START_FAILOVER_MS;
    claimed.claim("desktop-2", at).expect("desktop-2 claims it");
    assert!(claimed.due_for("desktop-2", at), "the claimer resumes");
    assert!(!claimed.due_for("desktop-1", at + START_CLAIM_LEASE_MS - 1));
    assert!(claimed.due_for("desktop-1", at + START_CLAIM_LEASE_MS));
    claimed
        .claim("desktop-1", at + START_CLAIM_LEASE_MS)
        .expect("desktop-1 takes the lapsed claim over");
    assert!(!claimed.due_for("desktop-2", at + START_CLAIM_LEASE_MS));

    let mut done = direct();
    done.found("conversation-1").expect("found it");
    assert!(!done.due_for("desktop-1", NOW));
    assert!(!done.due_for("desktop-2", NOW + START_CLAIM_LEASE_MS));
}

#[test]
fn only_a_finished_start_is_pruned() {
    let late = NOW + FINISHED_START_RETENTION_MS;
    let mut claimed = direct();
    claimed.claim("desktop-1", NOW).expect("claim it");
    for pending in [direct(), claimed] {
        assert!(
            !pending.prunable(late, true, false),
            "a pending start stays"
        );
    }

    let mut founded = direct();
    founded.found("conversation-1").expect("found it");
    assert!(!founded.prunable(late, false, true), "it has not arrived");
    assert!(founded.prunable(NOW, true, true));
    assert!(founded.prunable(NOW, false, false), "its phone was removed");

    let mut failed = direct();
    failed.fail(StartFailure::Failed).expect("fail it");
    let mut discarded = direct();
    discarded.discard().expect("discard it");
    for finished in [failed, discarded] {
        assert!(!finished.prunable(late - 1, false, true));
        assert!(finished.prunable(late, false, true));
        assert!(finished.prunable(NOW, false, false));
    }
}

#[test]
fn every_state_round_trips_through_its_row() {
    let picks = vec![person(), person()];
    let mut start = channel(picks).expect("a channel start");
    assert_eq!(reload(&start), start);
    start.claim("desktop-1", NOW).expect("claim it");
    assert_eq!(reload(&start), start);
    start.found("conversation-1").expect("found it");
    assert_eq!(reload(&start), start);

    for failure in [
        StartFailure::KeyUnavailable,
        StartFailure::NotPermitted,
        StartFailure::NotShared,
        StartFailure::Invalid,
        StartFailure::Failed,
    ] {
        let mut failed = direct();
        failed.fail(failure).expect("fail it");
        assert_eq!(reload(&failed), failed);
        failed.discard().expect("discard it");
        assert_eq!(reload(&failed), failed);
    }
    let row = start_row(&start);
    assert_eq!(row.kind, RecordKind::Start);
    assert_eq!(row.key, format!("start:{}", start.id.to_hex()));
    assert_eq!(PrivateStartId::from_hex(&start.id.to_hex()), Some(start.id));
    assert_eq!(
        PrivateStartId::from_hex(&start.id.to_hex().to_uppercase()),
        None
    );
}

#[test]
fn a_desktop_without_the_key_hands_the_start_on_until_every_live_desktop_passed_it() {
    let live = ["desktop-1", "desktop-2", "desktop-3"];
    let mut start = direct();
    assert!(!start.pass("desktop-1", &live).expect("desktop-1 passes it"));
    assert_eq!(
        start.state,
        PrivateStartState::Passed {
            by: vec!["desktop-1".to_string()]
        }
    );
    assert!(start.state.pending());
    assert_eq!(reload(&start), start);
    assert!(!start.due_for("desktop-1", NOW), "a passing desktop waits");
    assert!(
        start.due_for("desktop-2", NOW),
        "another desktop acts at once, before the failover delay"
    );
    assert!(
        !start
            .pass("desktop-1", &live)
            .expect("passing twice keeps one entry")
    );
    assert_eq!(start.state.passed_by(), ["desktop-1".to_string()]);
    assert!(!start.pass("desktop-2", &live).expect("desktop-2 passes it"));
    assert_eq!(reload(&start), start);

    let mut claimed = start.clone();
    claimed
        .claim("desktop-3", NOW)
        .expect("a desktop with the key claims it");
    assert_eq!(
        claimed.pass("desktop-3", &live),
        Err(CollaborationError::NotPending),
        "a claimed start is not passed"
    );

    assert!(
        start
            .pass("desktop-3", &live)
            .expect("the last desktop passes it")
    );
    assert_eq!(
        start.state,
        PrivateStartState::Failed(StartFailure::KeyUnavailable)
    );

    let mut alone = direct();
    assert!(
        alone.pass("desktop-1", &["desktop-1"]).expect("pass it"),
        "the only desktop fails it at once"
    );

    let mut crowded = direct();
    let many: Vec<String> = (0..=MAX_START_PASSED_DESKTOPS)
        .map(|index| format!("desktop-{index}"))
        .collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let mut failed = false;
    for desktop in &many[..MAX_START_PASSED_DESKTOPS] {
        failed = crowded.pass(desktop, &many).expect("pass it");
    }
    assert!(failed, "a start that cannot name another desktop fails");
}

#[test]
fn a_later_stage_outranks_an_earlier_one() {
    let waiting = direct();
    let mut claimed = waiting.clone();
    claimed.claim("desktop-1", NOW).expect("claim it");
    let mut failed = waiting.clone();
    failed.fail(StartFailure::Failed).expect("fail it");
    let mut discarded = waiting.clone();
    discarded.discard().expect("discard it");
    let mut founded = waiting.clone();
    founded.found("conversation-1").expect("found it");
    let mut passed = waiting.clone();
    passed
        .pass("desktop-1", &["desktop-1", "desktop-2"])
        .expect("pass it");
    let rank = |start: &PrivateStart| start_row(start).state[..2].to_string();
    assert!(rank(&waiting) < rank(&passed));
    assert!(rank(&passed) < rank(&claimed));
    assert!(rank(&claimed) < rank(&failed));
    assert!(rank(&failed) < rank(&discarded));
    assert!(rank(&discarded) < rank(&founded));
    assert_eq!(founded.state.rank(), MAX_START_STATE_RANK);
}

#[test]
fn starts_list_as_many_people_as_the_interface_offers() {
    // The interface mirrors this bound as `MAX_PRIVATE_START_MEMBERS` in its collaboration API.
    assert_eq!(MAX_START_MEMBERS, 198);
    let full = (0..MAX_START_MEMBERS).map(|_| person()).collect();
    let start = channel(full).expect("a full start");
    assert_eq!(reload(&start), start);
}

#[test]
fn starts_outside_their_bounds_are_refused_when_made_and_when_read() {
    let too_many = (0..=MAX_START_MEMBERS).map(|_| person()).collect();
    assert!(
        channel(too_many).is_err(),
        "more members than a channel lists"
    );
    let one = person();
    assert!(channel(vec![one, one]).is_err(), "a repeated member");
    assert!(
        PrivateStart::new(
            "phone 1",
            "desktop-1",
            "project-1",
            PrivateStartRequest::Direct { person: one },
            NOW
        )
        .is_err(),
        "an invalid device id"
    );
    assert!(
        PrivateStart::new(
            "phone-1",
            "desktop-1",
            "",
            PrivateStartRequest::Direct { person: one },
            NOW
        )
        .is_err(),
        "an empty project id"
    );

    let start = direct();
    let row = start_row(&start);
    let other = PrivateStartId::generate().expect("id");
    let moved = StoredRecord {
        key: format!("start:{}", other.to_hex()),
        ..row.clone()
    };
    let trailing = StoredRecord {
        record: format!("{}00", row.record),
        ..row.clone()
    };
    let wrong_rank = StoredRecord {
        state: "0101".to_string(),
        ..row.clone()
    };
    let records = CollaborationRecords::from_rows([moved, trailing, wrong_rank]);
    assert!(records.starts.is_empty());
    assert_eq!(records.undecodable.len(), 3);
}

fn candidate(device_id: &str, desktop: bool, enrolled_revision: u64, live: bool) -> StartCandidate {
    StartCandidate {
        device_id: device_id.to_string(),
        desktop,
        enrolled_revision,
        live,
    }
}

#[test]
fn the_anchor_desktop_acts_and_otherwise_the_earliest_live_desktop() {
    let devices = [
        candidate("phone", false, 0, true),
        candidate("late", true, 9, true),
        candidate("early", true, 3, true),
        candidate("removed", true, 1, false),
        candidate("anchor", true, 6, true),
    ];
    assert_eq!(choose_start_actor("anchor", &devices, &[]), Some("anchor"));
    assert_eq!(
        choose_start_actor("phone", &devices, &[]),
        Some("early"),
        "a phone anchor never acts"
    );
    assert_eq!(
        choose_start_actor("anchor", &devices, &["anchor"]),
        Some("early"),
        "a desktop without the person key is skipped"
    );
    let ties = [
        candidate("desktop-b", true, 4, true),
        candidate("desktop-a", true, 4, true),
    ];
    assert_eq!(choose_start_actor("server", &ties, &[]), Some("desktop-a"));
    let nobody = [
        candidate("phone", false, 0, true),
        candidate("removed", true, 1, false),
    ];
    assert_eq!(choose_start_actor("phone", &nobody, &[]), None);
}
