use super::*;
use ganbaru_collaboration::{InvitationId, JoinEnd, JoinStatus};
use std::cell::RefCell;
use std::collections::VecDeque;

const DEVICE: &str = "guest-desktop";
const ENROLL_BY_MS: i64 = 10_000;

fn space() -> SpaceId {
    SpaceId::personal("shared-stand-in")
}

fn anchor(name: &str, pin: u8) -> LogAnchor {
    LogAnchor {
        device_id: name.to_string(),
        tls_fingerprint: [pin; 32],
    }
}

fn head(revision: u64) -> ReportedHead {
    ReportedHead::Direct(SelectedHead {
        revision,
        entry_hash: [u8::try_from(revision).unwrap(); 32],
    })
}

fn waiting() -> JoinRecord {
    JoinRecord {
        invitation: InvitationId::generate().unwrap(),
        device: DEVICE.to_string(),
        space: space(),
        charter: [0x42; 32],
        scope: None,
        enroll_by_ms: ENROLL_BY_MS,
        status: JoinStatus::Waiting,
    }
}

fn fresh() -> Join {
    Join::resume(&waiting(), DEVICE, None).unwrap()
}

/// Join steps that answer from scripted queues and record what the join asked for.
#[derive(Default)]
struct Scripted {
    now_ms: i64,
    fetches: RefCell<VecDeque<Result<Vec<u8>, FetchFailure>>>,
    imports: RefCell<VecDeque<Result<SpaceId, StepFailure>>>,
    /// The anchor the held log names, `None` while no log is held.
    log_anchor: RefCell<Option<LogAnchor>>,
    /// The anchor the log names after the next exchange, as records of a handover bring it.
    anchor_after_exchange: RefCell<Option<LogAnchor>>,
    /// What the held log says about the device, `None` while it removes nothing.
    access: RefCell<Option<HeldAccess>>,
    /// What the log says after the next exchange.
    access_after_exchange: RefCell<Option<HeldAccess>>,
    /// Whether the held copy is the one an earlier join of the space brought.
    over_earlier_copy: bool,
    exchanges: RefCell<VecDeque<Result<ReportedHead, StepFailure>>>,
    /// The confirmation the engine gives a reported head.
    confirms: RefCell<VecDeque<JoinConfirmation>>,
    exchanged_with: RefCell<Vec<LogAnchor>>,
    confirmed: RefCell<Vec<(ReportedHead, JoinRecord)>>,
    saved: RefCell<Vec<JoinRecord>>,
    /// Whether the device holds the space through its parent.
    through_parent: bool,
    purged: RefCell<Vec<SpaceId>>,
}

impl JoinSteps for Scripted {
    fn now_ms(&self) -> i64 {
        self.now_ms
    }

    async fn fetch(&self, _join: &Join) -> Result<Vec<u8>, FetchFailure> {
        self.fetches
            .borrow_mut()
            .pop_front()
            .unwrap_or_else(|| Err(FetchFailure::Unreachable("refused".to_string())))
    }

    async fn import(&self, _join: &Join, _bytes: &[u8]) -> Result<SpaceId, StepFailure> {
        let imported = self.imports.borrow_mut().pop_front().unwrap_or(Ok(space()));
        if imported.is_ok() && self.log_anchor.borrow().is_none() {
            *self.log_anchor.borrow_mut() = Some(anchor("anchor", 1));
        }
        imported
    }

    async fn log_anchor(&self, _space: SpaceId) -> Result<Option<LogAnchor>, String> {
        Ok(self.log_anchor.borrow().clone())
    }

    async fn access(&self, _space: SpaceId) -> Result<HeldAccess, String> {
        Ok(self.access.borrow().unwrap_or(HeldAccess::Live))
    }

    async fn sole_import(&self, _join: &Join) -> Result<bool, String> {
        Ok(!self.over_earlier_copy)
    }

    async fn exchange(
        &self,
        _space: SpaceId,
        anchor: &LogAnchor,
    ) -> Result<ReportedHead, StepFailure> {
        self.exchanged_with.borrow_mut().push(anchor.clone());
        if let Some(moved) = self.anchor_after_exchange.borrow_mut().take() {
            *self.log_anchor.borrow_mut() = Some(moved);
        }
        if let Some(access) = self.access_after_exchange.borrow_mut().take() {
            *self.access.borrow_mut() = Some(access);
        }
        self.exchanges
            .borrow_mut()
            .pop_front()
            .unwrap_or(Ok(head(3)))
    }

    async fn confirm(
        &self,
        _space: SpaceId,
        reported: &ReportedHead,
        record: &JoinRecord,
    ) -> Result<JoinConfirmation, String> {
        let confirmation = self
            .confirms
            .borrow_mut()
            .pop_front()
            .unwrap_or(JoinConfirmation::Confirmed);
        if confirmation == JoinConfirmation::Confirmed {
            self.confirmed
                .borrow_mut()
                .push((reported.clone(), record.clone()));
        }
        Ok(confirmation)
    }

    async fn save(&self, record: &JoinRecord) -> Result<(), String> {
        self.saved.borrow_mut().push(record.clone());
        Ok(())
    }

    async fn held_through_parent(&self, _space: SpaceId) -> Result<bool, String> {
        Ok(self.through_parent)
    }

    async fn purge(&self, space: SpaceId) -> Result<(), String> {
        self.purged.borrow_mut().push(space);
        *self.log_anchor.borrow_mut() = None;
        *self.access.borrow_mut() = None;
        Ok(())
    }
}

fn run<S: JoinSteps>(join: &mut Join, steps: &S) -> JoinProgress {
    block_on(advance(join, steps)).unwrap()
}

fn block_on<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(future)
}

#[test]
fn a_join_waits_while_the_anchor_refuses_and_lapses_once_the_invitation_expires() {
    let mut join = fresh();
    let steps = Scripted {
        now_ms: ENROLL_BY_MS,
        ..Scripted::default()
    };
    assert_eq!(run(&mut join, &steps), JoinProgress::Waiting);
    assert!(steps.saved.borrow().is_empty());
    let expired = Scripted {
        now_ms: ENROLL_BY_MS + 1,
        ..Scripted::default()
    };
    assert_eq!(run(&mut join, &expired), JoinProgress::Ended);
    assert_eq!(join.phase(), &JoinPhase::Ended(JoinEnd::Lapsed));
    assert!(
        expired
            .saved
            .borrow()
            .iter()
            .all(|record| record.status == JoinStatus::Ended(JoinEnd::Lapsed))
    );
    // Nothing was imported, so nothing is purged.
    assert!(expired.purged.borrow().is_empty());
}

#[test]
fn an_enrolled_join_imports_takes_the_anchor_from_the_log_and_confirms_with_it() {
    let mut join = fresh();
    let steps = Scripted::default();
    steps
        .fetches
        .borrow_mut()
        .push_back(Ok(b"checkpoint".to_vec()));
    assert_eq!(run(&mut join, &steps), JoinProgress::Joined);
    assert_eq!(*steps.exchanged_with.borrow(), vec![anchor("anchor", 1)]);
    let confirmed = steps.confirmed.borrow();
    assert_eq!(confirmed.len(), 1);
    assert_eq!(confirmed[0].0, head(3));
    assert_eq!(
        confirmed[0].1.status,
        JoinStatus::Joined {
            anchor: anchor("anchor", 1)
        }
    );
    // The import recorded the join as still waiting before the confirmation.
    assert_eq!(steps.saved.borrow()[0].status, JoinStatus::Waiting);
    assert!(join.is_usable());
}

#[test]
fn a_head_that_does_not_extend_the_import_or_a_silent_anchor_leaves_the_join_confirming() {
    let mut join = fresh();
    let steps = Scripted::default();
    steps
        .fetches
        .borrow_mut()
        .push_back(Ok(b"checkpoint".to_vec()));
    steps
        .confirms
        .borrow_mut()
        .push_back(JoinConfirmation::NotExtended);
    assert_eq!(run(&mut join, &steps), JoinProgress::Confirming);
    assert!(steps.confirmed.borrow().is_empty());
    steps
        .exchanges
        .borrow_mut()
        .push_back(Err(StepFailure::Transient("timed out".to_string())));
    assert_eq!(run(&mut join, &steps), JoinProgress::Confirming);
    assert!(!join.is_usable());
    assert!(steps.purged.borrow().is_empty());
    // A later answer that extends the import confirms it.
    assert_eq!(run(&mut join, &steps), JoinProgress::Joined);
}

#[test]
fn a_handover_the_exchanged_records_bring_moves_the_confirmation_to_the_new_anchor() {
    let mut join = fresh();
    let steps = Scripted::default();
    steps
        .fetches
        .borrow_mut()
        .push_back(Ok(b"checkpoint".to_vec()));
    *steps.anchor_after_exchange.borrow_mut() = Some(anchor("next-anchor", 2));
    // The head the old anchor reported confirms nothing once the log moved on.
    assert_eq!(run(&mut join, &steps), JoinProgress::Confirming);
    assert!(steps.confirmed.borrow().is_empty());
    assert_eq!(run(&mut join, &steps), JoinProgress::Joined);
    assert_eq!(
        *steps.exchanged_with.borrow(),
        vec![anchor("anchor", 1), anchor("next-anchor", 2)]
    );
    assert_eq!(
        steps.confirmed.borrow()[0].1.status,
        JoinStatus::Joined {
            anchor: anchor("next-anchor", 2)
        }
    );
}

#[test]
fn a_restart_after_the_import_resumes_confirming_with_the_held_anchor() {
    let record = waiting();
    let held = anchor("anchor", 1);
    let mut join = Join::resume(&record, DEVICE, Some(&held)).unwrap();
    let steps = Scripted::default();
    *steps.log_anchor.borrow_mut() = Some(held.clone());
    assert_eq!(run(&mut join, &steps), JoinProgress::Joined);
    // No second import over the held space.
    assert!(steps.fetches.borrow().is_empty());
    assert_eq!(*steps.exchanged_with.borrow(), vec![held]);
}

#[test]
fn a_refused_import_ends_the_join_and_purges_what_it_may_have_left() {
    let mut join = fresh();
    let steps = Scripted::default();
    steps.fetches.borrow_mut().push_back(Ok(b"forged".to_vec()));
    steps
        .imports
        .borrow_mut()
        .push_back(Err(StepFailure::Final("forged".to_string())));
    assert_eq!(run(&mut join, &steps), JoinProgress::Ended);
    assert_eq!(join.phase(), &JoinPhase::Ended(JoinEnd::Refused));
    assert_eq!(*steps.purged.borrow(), vec![space()]);
}

#[test]
fn a_transient_import_failure_retries_without_ending_the_join() {
    let mut join = fresh();
    let steps = Scripted::default();
    steps
        .fetches
        .borrow_mut()
        .push_back(Ok(b"checkpoint".to_vec()));
    steps
        .imports
        .borrow_mut()
        .push_back(Err(StepFailure::Transient("busy".to_string())));
    assert_eq!(run(&mut join, &steps), JoinProgress::Waiting);
    assert!(matches!(join.phase(), JoinPhase::Importing { .. }));
    // A refusal now, after the enrollment was seen, is a transient failure, not a lapse.
    let later = Scripted {
        now_ms: ENROLL_BY_MS + 1,
        ..Scripted::default()
    };
    assert_eq!(run(&mut join, &later), JoinProgress::Waiting);
    later
        .fetches
        .borrow_mut()
        .push_back(Ok(b"checkpoint".to_vec()));
    assert_eq!(run(&mut join, &later), JoinProgress::Joined);
}

#[test]
fn a_removal_the_confirming_exchange_brings_ends_the_join_and_purges_the_space() {
    let mut join = fresh();
    let steps = Scripted::default();
    steps
        .fetches
        .borrow_mut()
        .push_back(Ok(b"checkpoint".to_vec()));
    *steps.access_after_exchange.borrow_mut() = Some(HeldAccess::Removed);
    assert_eq!(run(&mut join, &steps), JoinProgress::Ended);
    assert_eq!(join.phase(), &JoinPhase::Ended(JoinEnd::Removed));
    assert!(steps.confirmed.borrow().is_empty());
    assert_eq!(*steps.purged.borrow(), vec![space()]);
}

#[test]
fn a_removal_that_ended_an_earlier_join_leaves_the_next_one_waiting_for_its_enrollment() {
    let held = anchor("anchor", 1);
    let mut join = Join::resume(&waiting(), DEVICE, Some(&held)).unwrap();
    let steps = Scripted {
        now_ms: ENROLL_BY_MS,
        over_earlier_copy: true,
        ..Scripted::default()
    };
    *steps.log_anchor.borrow_mut() = Some(held.clone());
    *steps.access_after_exchange.borrow_mut() = Some(HeldAccess::Removed);
    assert_eq!(run(&mut join, &steps), JoinProgress::Confirming);
    assert_eq!(run(&mut join, &steps), JoinProgress::Confirming);
    // A head of a log that does not enroll the device confirms nothing.
    assert!(steps.confirmed.borrow().is_empty());
    assert!(steps.purged.borrow().is_empty());
    *steps.access_after_exchange.borrow_mut() = Some(HeldAccess::Live);
    assert_eq!(run(&mut join, &steps), JoinProgress::Joined);
    assert!(steps.purged.borrow().is_empty());
}

#[test]
fn a_join_over_an_earlier_copy_lapses_only_while_the_log_leaves_the_device_out() {
    let expired = |access: HeldAccess| {
        let held = anchor("anchor", 1);
        let mut join = Join::resume(&waiting(), DEVICE, Some(&held)).unwrap();
        let steps = Scripted {
            now_ms: ENROLL_BY_MS + 1,
            over_earlier_copy: true,
            ..Scripted::default()
        };
        *steps.log_anchor.borrow_mut() = Some(held);
        *steps.access.borrow_mut() = Some(access);
        steps
            .exchanges
            .borrow_mut()
            .push_back(Err(StepFailure::Transient("timed out".to_string())));
        run(&mut join, &steps);
        join.phase().clone()
    };
    assert_eq!(
        expired(HeldAccess::Removed),
        JoinPhase::Ended(JoinEnd::Lapsed)
    );
    assert!(matches!(
        expired(HeldAccess::Live),
        JoinPhase::Confirming { .. }
    ));
}

#[test]
fn a_device_whose_person_joined_again_elsewhere_drops_its_copy_and_imports_again() {
    let mut join = fresh();
    let steps = Scripted::default();
    let checkpoint = || Ok(b"checkpoint".to_vec());
    steps.fetches.borrow_mut().push_back(checkpoint());
    assert_eq!(run(&mut join, &steps), JoinProgress::Joined);
    *steps.access.borrow_mut() = Some(HeldAccess::Returning);
    // The anchor has not sequenced the new enrollment of this device yet.
    assert_eq!(run(&mut join, &steps), JoinProgress::Waiting);
    assert_eq!(*steps.purged.borrow(), vec![space()]);
    steps.fetches.borrow_mut().push_back(checkpoint());
    assert_eq!(run(&mut join, &steps), JoinProgress::Joined);
    assert_eq!(*steps.purged.borrow(), vec![space()]);
}

#[test]
fn leaving_a_joined_space_records_the_end_and_drops_the_space() {
    let mut join = fresh();
    let steps = Scripted::default();
    steps
        .fetches
        .borrow_mut()
        .push_back(Ok(b"checkpoint".to_vec()));
    assert_eq!(run(&mut join, &steps), JoinProgress::Joined);
    block_on(leave(&mut join, &steps)).unwrap();
    assert_eq!(join.phase(), &JoinPhase::Ended(JoinEnd::Left));
    assert_eq!(
        steps.saved.borrow().last().unwrap().status,
        JoinStatus::Ended(JoinEnd::Left)
    );
    assert_eq!(*steps.purged.borrow(), vec![space()]);
    assert!(block_on(leave(&mut join, &steps)).is_err());
}

#[test]
fn a_log_head_answer_is_bounded_before_it_is_trusted() {
    assert_eq!(
        reported_head(ControlMessage::SyncLogHeadIs {
            revision: 4,
            entry_hash: "ab".repeat(32),
        }),
        Ok(SelectedHead {
            revision: 4,
            entry_hash: [0xab; 32],
        })
    );
    for answer in [
        ControlMessage::SyncLogHeadIs {
            revision: 0,
            entry_hash: "ab".repeat(32),
        },
        ControlMessage::SyncLogHeadIs {
            revision: 4,
            entry_hash: "AB".repeat(32),
        },
        ControlMessage::SyncLogHeadIs {
            revision: 4,
            entry_hash: "ab".repeat(33),
        },
        ControlMessage::SyncForwarded {
            proposals: Vec::new(),
        },
    ] {
        assert!(reported_head(answer).is_err());
    }
}

#[test]
fn only_endpoints_a_lan_dial_may_target_are_kept() {
    let kept = dialable(&[
        "192.168.1.20:4500".to_string(),
        "not an address".to_string(),
        "8.8.8.8:4500".to_string(),
        "192.168.1.20:0".to_string(),
    ]);
    assert_eq!(kept, vec!["192.168.1.20:4500".to_string()]);
}

#[test]
fn a_space_is_ended_only_when_no_open_join_names_it() {
    let other = SpaceId::personal("another-shared-stand-in");
    let reopened = SpaceId::personal("reopened-on-a-sibling");
    let record = |space: SpaceId, device: &str, status: JoinStatus| JoinRecord {
        space,
        device: device.to_string(),
        status,
        ..waiting()
    };
    let mut stored = CollaborationRecords::default();
    for join in [
        record(space(), DEVICE, JoinStatus::Ended(JoinEnd::Refused)),
        record(other, DEVICE, JoinStatus::Ended(JoinEnd::Left)),
        record(other, DEVICE, JoinStatus::Waiting),
        record(reopened, DEVICE, JoinStatus::Ended(JoinEnd::Removed)),
        record(reopened, "guest-phone", JoinStatus::Waiting),
    ] {
        stored.joins.insert(join.invitation, join);
    }
    assert_eq!(ended_without_logs(&stored), BTreeSet::from([space()]));
}

/// The spaces whose join ended on [`DEVICE`] while it holds none of them.
fn ended_without_logs(stored: &CollaborationRecords) -> BTreeSet<SpaceId> {
    let lost = lost_spaces(stored);
    let failed = ended_by_failure(failed_spaces(stored, DEVICE), &BTreeMap::new(), &lost);
    EndedSpaces { lost, failed }.all()
}

/// The confirmed spaces a device holds, each with whether its log names the device and its
/// parent.
fn held(spaces: &[(SpaceId, bool, Option<SpaceId>)]) -> BTreeMap<SpaceId, HeldSpace> {
    spaces
        .iter()
        .map(|(space, live, parent)| {
            (
                *space,
                HeldSpace {
                    live: *live,
                    vouched: true,
                    parent: *parent,
                },
            )
        })
        .collect()
}

#[test]
fn a_failed_join_ends_a_space_only_without_access_through_its_parent() {
    let personal = SpaceId::personal("own-vault");
    let project = SpaceId::personal("project-stand-in");
    let child = space();
    let failed = || BTreeSet::from([child]);
    let none = BTreeSet::new();
    let through_project = held(&[
        (personal, true, None),
        (project, true, Some(personal)),
        (child, true, Some(project)),
    ]);
    assert!(ended_by_failure(failed(), &through_project, &none).is_empty());
    // The space is not held, or its log never admitted this device.
    let project_only = held(&[(personal, true, None), (project, true, Some(personal))]);
    assert_eq!(ended_by_failure(failed(), &project_only, &none), failed());
    let not_admitted = held(&[
        (personal, true, None),
        (project, true, Some(personal)),
        (child, false, Some(project)),
    ]);
    assert_eq!(ended_by_failure(failed(), &not_admitted, &none), failed());
    // The copy waits for its confirmation and the project does not bind it.
    let mut unconfirmed = through_project.clone();
    unconfirmed.get_mut(&child).unwrap().vouched = false;
    assert_eq!(ended_by_failure(failed(), &unconfirmed, &none), failed());
    // The space is held, but not its parent.
    let alone = held(&[(personal, true, None), (child, true, Some(project))]);
    assert_eq!(ended_by_failure(failed(), &alone, &none), failed());
    // The person left the project.
    assert_eq!(
        ended_by_failure(failed(), &through_project, &BTreeSet::from([project])),
        failed()
    );
}

#[test]
fn a_failed_join_of_a_parent_ends_the_spaces_that_follow_it_alone() {
    let project = SpaceId::personal("project-stand-in");
    let elsewhere = SpaceId::personal("parent-of-the-project");
    let child = space();
    let both = BTreeSet::from([project, child]);
    let orphaned = held(&[
        (project, true, Some(elsewhere)),
        (child, true, Some(project)),
    ]);
    assert_eq!(
        ended_by_failure(both.clone(), &orphaned, &BTreeSet::new()),
        both
    );
}

#[test]
fn a_removed_or_left_join_ends_a_space_whatever_its_parent_gives() {
    for end in [JoinEnd::Removed, JoinEnd::Left] {
        let record = JoinRecord {
            status: JoinStatus::Ended(end),
            ..waiting()
        };
        let mut stored = CollaborationRecords::default();
        stored.joins.insert(record.invitation, record);
        assert_eq!(lost_spaces(&stored), BTreeSet::from([space()]));
        assert!(failed_spaces(&stored, DEVICE).is_empty());
    }
}

#[test]
fn a_refused_join_purges_no_space_held_through_its_parent() {
    let refused = |through_parent: bool| {
        let mut join = fresh();
        let steps = Scripted {
            through_parent,
            ..Scripted::default()
        };
        steps.fetches.borrow_mut().push_back(Ok(b"forged".to_vec()));
        steps
            .imports
            .borrow_mut()
            .push_back(Err(StepFailure::Final("forged".to_string())));
        assert_eq!(run(&mut join, &steps), JoinProgress::Ended);
        steps.purged.into_inner()
    };
    assert!(refused(true).is_empty());
    assert_eq!(refused(false), vec![space()]);
}

#[test]
fn leaving_or_a_removal_purges_a_space_held_through_its_parent() {
    let steps = Scripted {
        through_parent: true,
        ..Scripted::default()
    };
    steps
        .fetches
        .borrow_mut()
        .push_back(Ok(b"checkpoint".to_vec()));
    let mut join = fresh();
    assert_eq!(run(&mut join, &steps), JoinProgress::Joined);
    let mut left = join.clone();
    block_on(leave(&mut left, &steps)).unwrap();
    assert_eq!(*steps.purged.borrow(), vec![space()]);
    *steps.access.borrow_mut() = Some(HeldAccess::Removed);
    assert_eq!(run(&mut join, &steps), JoinProgress::Ended);
    assert_eq!(*steps.purged.borrow(), vec![space(), space()]);
}

/// The record names whichever device last drove the join: a sibling's removal or leave ends
/// the person's access on this device too, while a sibling's refusal or lapse concerns only
/// the sibling and leaves the space this device holds alone.
#[test]
fn a_sibling_ends_the_join_here_only_when_the_person_lost_access() {
    let ended_by_sibling = |end: JoinEnd| {
        let record = JoinRecord {
            status: JoinStatus::Ended(end),
            device: "guest-laptop".to_string(),
            ..waiting()
        };
        let mut stored = CollaborationRecords::default();
        stored.joins.insert(record.invitation, record);
        ended_without_logs(&stored)
    };
    assert_eq!(
        ended_by_sibling(JoinEnd::Removed),
        BTreeSet::from([space()])
    );
    assert_eq!(ended_by_sibling(JoinEnd::Left), BTreeSet::from([space()]));
    assert!(ended_by_sibling(JoinEnd::Refused).is_empty());
    assert!(ended_by_sibling(JoinEnd::Lapsed).is_empty());
}

#[test]
fn a_purge_refusal_names_what_holds_the_space() {
    assert_eq!(
        purge_refusal_message(PurgeRefusal::ReferencedFrom("notes_pages")),
        "a row of notes_pages outside the space references a row of it"
    );
    assert_eq!(
        purge_refusal_message(PurgeRefusal::Anchor),
        "this device anchors the space"
    );
}

#[test]
fn a_failed_or_silent_relay_only_delays_a_join() {
    assert_eq!(
        relayed_head("offline".to_string(), Err("refused")),
        Err(StepFailure::Transient(
            "offline; relay log head: refused".to_string()
        ))
    );
    assert_eq!(
        relayed_head::<String>("offline".to_string(), Ok(None)),
        Err(StepFailure::Transient("offline".to_string()))
    );
}

#[test]
fn a_device_without_the_space_ends_a_join_only_when_no_sibling_recorded_it_joined() {
    assert!(ends_person_join(None));
    assert!(ends_person_join(Some(&waiting())));
    assert!(ends_person_join(Some(&JoinRecord {
        status: JoinStatus::Ended(JoinEnd::Lapsed),
        ..waiting()
    })));
    assert!(!ends_person_join(Some(&JoinRecord {
        status: JoinStatus::Joined {
            anchor: anchor("owner-desktop", 7),
        },
        ..waiting()
    })));
}
