//! Private conversation starts: their lifecycle, their stored rows, the merge of concurrent
//! states, and the choice of the one desktop that acts.

use crate::{
    CollaborationError, CollaborationRecords, MAX_PRIVATE_CHANNEL_MEMBERS, PrivateStart,
    PrivateStartId, PrivateStartRequest, PrivateStartState, RecordKind, StartCandidate,
    StartFailure, StoredRecord, choose_start_actor, start_row,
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
fn a_start_moves_from_waiting_to_founded_or_failed_and_only_then_discards_when_failed() {
    let mut founded = direct();
    assert!(founded.acts_here("desktop-1"));
    assert!(!founded.acts_here("desktop-2"));
    founded.found("conversation-1").expect("found it");
    assert!(!founded.acts_here("desktop-1"), "a founded start is done");
    assert_eq!(
        founded.fail(StartFailure::Failed),
        Err(CollaborationError::NotPending)
    );
    assert_eq!(founded.discard(), Err(CollaborationError::NotPending));
    assert_eq!(
        founded.state,
        PrivateStartState::Founded {
            conversation_id: "conversation-1".to_string()
        }
    );

    let mut failed = direct();
    failed.fail(StartFailure::KeyUnavailable).expect("fail it");
    assert_eq!(
        failed.found("conversation-1"),
        Err(CollaborationError::NotPending)
    );
    failed.discard().expect("a failed start is discarded");
    assert_eq!(failed.state, PrivateStartState::Discarded);
    assert_eq!(failed.discard(), Err(CollaborationError::NotPending));

    let mut waiting = direct();
    waiting.discard().expect("a waiting start is discarded");
    assert_eq!(
        waiting.found("conversation-1"),
        Err(CollaborationError::NotPending)
    );
}

#[test]
fn every_state_round_trips_through_its_row() {
    let picks = vec![person(), person()];
    let mut start = channel(picks).expect("a channel start");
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
fn a_later_stage_outranks_an_earlier_one() {
    let waiting = direct();
    let mut founded = waiting.clone();
    founded.found("conversation-1").expect("found it");
    let mut discarded = waiting.clone();
    discarded.discard().expect("discard it");
    let rank = |start: &PrivateStart| start_row(start).state[..2].to_string();
    assert!(rank(&waiting) < rank(&founded));
    assert!(rank(&founded) < rank(&discarded));
}

#[test]
fn starts_outside_their_bounds_are_refused_when_made_and_when_read() {
    let too_many = (0..=MAX_PRIVATE_CHANNEL_MEMBERS)
        .map(|_| person())
        .collect();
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
