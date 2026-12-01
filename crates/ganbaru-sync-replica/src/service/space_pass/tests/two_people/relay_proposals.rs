//! Proposals between two people whose desktops never reach each other: the relay is the only
//! path, for the proposal and for the entry the anchor seals.

use super::*;

/// A space Alice anchors and Bob joined with `capabilities`, with both desktops out of each
/// other's reach from then on and a relay the space names. Returns Bob's invitation too, and the
/// number of dials made before they went apart.
async fn apart(
    network: &Network,
    relay: &TestRelay,
    capabilities: Capabilities,
) -> (Inviter, Person, Issued, usize) {
    let inviter = Inviter::new(network, relay).await;
    name_relay_on(&inviter.alice.device, relay).await;
    let mut bob = Person::new(network, relay, BOB, BOB_SEED, BOB_VAULT).await;
    let issued = join(&inviter, &mut bob, relay, capabilities).await;
    let space = inviter.space();
    settle_until(&inviter.alice, &bob, "Bob naming the relay", || async {
        bob.view(space).await.server.is_some()
            && bob.view(space).await == inviter.alice.view(space).await
            && outbox_of(&bob, space).pending().is_empty()
            && lane(relay).await == 0
    })
    .await;
    network.set_offline(inviter.alice.id(), true);
    network.set_offline(bob.id(), true);
    let dials = network.dials().len();
    (inviter, bob, issued, dials)
}

fn outbox_of(person: &Person, space: SpaceId) -> crate::outbox::Outbox {
    let path = crate::service::sync_files(&person.device.host, person.vault_id)
        .expect("sync files")
        .space(&space)
        .outbox_path();
    crate::outbox::Outbox::load(&path).expect("outbox")
}

/// The proposals the lane of any space on `relay` holds.
async fn lane(relay: &TestRelay) -> i64 {
    let path = relay.root.join("relay.sqlite");
    let pool = sqlx::SqlitePool::connect(&format!("sqlite://{}", path.display()))
        .await
        .expect("open relay database");
    let count = sqlx::query_scalar("SELECT COUNT(*) FROM relay_proposals")
        .fetch_one(&pool)
        .await
        .expect("count proposals");
    pool.close().await;
    count
}

pub(super) fn assert_apart(network: &Network, dials: usize) {
    assert!(
        network
            .dials()
            .iter()
            .skip(dials)
            .all(|dial| dial.answer.is_none()),
        "no direct dial was answered"
    );
}

/// Bob, who manages members, admits Carol with no direct link: the proposal reaches Alice's
/// anchor over the relay, she sequences it, and the entry returns over the relay and settles it.
#[test]
fn a_manager_admits_a_person_through_the_relay_alone() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let (inviter, bob, _, dials) = apart(&network, &relay, Capabilities::ALL).await;
        let alice = &inviter.alice;
        let space = inviter.space();
        let carol = PersonKeyPair::from_seed(&[23; 32])
            .expect("person seed")
            .public_key();
        let admit = {
            let mut records = bob.records().await;
            inviter
                .issue(&bob, &mut records.ledger, &carol, Capabilities::COMMENT)
                .await
                .expect("Bob invites Carol")
                .admit
        };
        bob.device
            .runtime
            .request_space_proposal(space, SpaceProposal::Signed(admit.clone()))
            .expect("queue the admission");
        // The first pass places the admission in the outbox and the next one deposits it.
        bob.device.pass().await;
        bob.device.pass().await;
        // Only deposited: the proposal waits at Bob, and it holds no authority at the relay.
        assert_eq!(lane(&relay).await, 1);
        assert_eq!(outbox_of(&bob, space).pending(), vec![admit]);
        assert!(!bob.access(space, &carol).await.member);
        assert!(!alice.access(space, &carol).await.member);

        settle_until(alice, &bob, "Carol at both desktops", || async {
            alice.access(space, &carol).await.member
                && bob.access(space, &carol).await.member
                && outbox_of(&bob, space).pending().is_empty()
                && lane(&relay).await == 0
        })
        .await;
        assert_eq!(
            bob.access(space, &carol).await.capabilities,
            Capabilities::COMMENT
        );
        assert_apart(&network, dials);
    });
}

/// Invariant 7: the anchor checks a relayed proposal as it checks a direct one, so one its author
/// may not make changes nothing. It still leaves the lane, and its author's outbox keeps it.
#[test]
fn invariant_7_a_relayed_proposal_its_author_may_not_make_changes_nothing() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let editing = capabilities(&[Capabilities::EDIT_TASKS, Capabilities::COMMENT]);
        let (inviter, bob, issued, dials) = apart(&network, &relay, editing).await;
        let alice = &inviter.alice;
        let space = inviter.space();
        let before = alice.view(space).await;
        let raise = bob_proposal(
            &bob,
            &issued,
            Entry::PersonAccess(ganbaru_sync_contracts::PersonAccess {
                person_key: bob.key().public_key(),
                capabilities: Capabilities::ALL,
                expires_at_ms: None,
            }),
        );
        assert_eq!(
            propose_to(alice, raise.clone()).await,
            Err(ProposalRejection::NotPermitted),
            "the direct answer"
        );
        assert!(outbox_of(&bob, space).add(raise.clone()).expect("queue"));
        bob.device.pass().await;
        assert_eq!(lane(&relay).await, 1);
        for _ in 0..2 {
            alice.device.pass().await;
        }
        assert_eq!(lane(&relay).await, 0);
        bob.device.pass().await;
        assert_eq!(alice.view(space).await, before);
        assert_eq!(bob.view(space).await, before);
        assert_eq!(outbox_of(&bob, space).pending(), vec![raise]);
        assert_apart(&network, dials);
    });
}

fn leave_entry(bob: &Person) -> Entry {
    Entry::PersonRemove(PersonRemove {
        person_key: bob.key().public_key(),
    })
}

/// Invariant 7: a device the anchor quarantined, which a direct link refuses, changes nothing
/// over the relay either, and its proposal leaves the lane.
#[test]
fn invariant_7_a_quarantined_device_proposes_nothing_over_the_relay() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let editing = capabilities(&[Capabilities::EDIT_TASKS, Capabilities::COMMENT]);
        let (inviter, bob, issued, dials) = apart(&network, &relay, editing).await;
        let alice = &inviter.alice;
        let space = inviter.space();
        let leave = bob_proposal(&bob, &issued, leave_entry(&bob));
        assert!(outbox_of(&bob, space).add(leave.clone()).expect("queue"));
        bob.device.pass().await;
        assert_eq!(lane(&relay).await, 1);
        // After the deposit, so only the state at sequencing can refuse it.
        let path = crate::service::sync_files(&alice.device.host, alice.vault_id)
            .expect("sync files")
            .quarantine_path();
        let mut quarantine = crate::quarantine::Quarantine::load(&path).expect("quarantine");
        assert!(quarantine.add(bob.id()).expect("quarantine Bob's device"));
        for _ in 0..3 {
            alice.device.pass().await;
        }
        assert_eq!(lane(&relay).await, 0);
        assert!(alice.access(space, &bob.key().public_key()).await.member);
        assert_eq!(outbox_of(&bob, space).pending(), vec![leave]);

        // The quarantined device's key may have certified the person's next device.
        let tls = bob.laptop.host.pairing().identity().expect("laptop TLS").1;
        let proven = ganbaru_sync_contracts::PersonDevice::prove(
            bob.certificate_of(&bob.laptop),
            tls.certificate.to_vec(),
            tls.private_key.secret_der(),
        )
        .expect("prove the laptop certificate");
        let key = bob.device_key_of(&bob.laptop);
        let enroll = sign_device_proposal(
            &Proposal {
                space,
                charter: issued.invitation.invitation.charter_digest(),
                author: AdminPublicKey::from_bytes(*key.public_key().as_bytes()),
                created_at_ms: now_ms(),
                entry: Entry::PersonDevice(proven),
            },
            &key,
        )
        .expect("sign the laptop enrollment");
        assert_eq!(
            propose_from(alice, ProposalOrigin::Relayed, enroll.clone()).await,
            Err(ProposalRejection::DeviceQuarantined)
        );
        assert!(quarantine.lift(bob.id()).expect("lift the quarantine"));
        assert!(
            propose_from(alice, ProposalOrigin::Relayed, enroll)
                .await
                .is_ok()
        );
        assert_apart(&network, dials);
    });
}

/// A step after the proposal lane that fails takes nothing from the proposals the pass read.
#[test]
fn a_relay_pass_that_fails_after_the_lane_still_sequences_what_it_read() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let editing = capabilities(&[Capabilities::EDIT_TASKS, Capabilities::COMMENT]);
        let (inviter, bob, issued, _) = apart(&network, &relay, editing).await;
        let alice = &inviter.alice;
        let space = inviter.space();
        let leave = bob_proposal(&bob, &issued, leave_entry(&bob));
        assert!(outbox_of(&bob, space).add(leave).expect("queue"));
        bob.device.pass().await;
        assert_eq!(lane(&relay).await, 1);
        let path = relay.root.join("relay.sqlite");
        let pool = sqlx::SqlitePool::connect(&format!("sqlite://{}", path.display()))
            .await
            .expect("open relay database");
        for statement in [
            "DELETE FROM relay_authorization",
            "CREATE TRIGGER refuse_records BEFORE INSERT ON relay_authorization \
             BEGIN SELECT RAISE(ABORT, 'refused'); END",
        ] {
            sqlx::query(statement)
                .execute(&pool)
                .await
                .expect("refuse authorization records");
        }
        pool.close().await;
        alice.device.pass().await;
        assert!(
            alice
                .device
                .runtime
                .space_statuses()
                .into_iter()
                .filter(|status| status.space == space)
                .any(|status| status.relay.is_some_and(|relay| relay.problem.is_some())),
            "the relay pass failed"
        );
        let key = bob.key().public_key();
        assert!(!alice.access(space, &key).await.member);
    });
}

/// The anchor takes a relayed proposal only inside the bounded age, so one that waited for
/// months, or was signed for the future, never applies.
#[test]
fn the_anchor_refuses_a_relayed_proposal_outside_its_age() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let editing = capabilities(&[Capabilities::EDIT_TASKS, Capabilities::COMMENT]);
        let (inviter, bob, issued, _) = apart(&network, &relay, editing).await;
        let alice = &inviter.alice;
        let age = crate::relay::MAX_RELAYED_PROPOSAL_AGE_MS;
        for created_at_ms in [now_ms() - age - 60_000, now_ms() + age] {
            let leave = bob_proposal_at(&bob, &issued, leave_entry(&bob), created_at_ms);
            assert_eq!(
                propose_from(alice, ProposalOrigin::Relayed, leave).await,
                Err(ProposalRejection::NotPermitted)
            );
        }
        let leave = bob_proposal(&bob, &issued, leave_entry(&bob));
        assert!(
            propose_from(alice, ProposalOrigin::Relayed, leave)
                .await
                .is_ok()
        );
    });
}

/// A proposal its anchor did not answer in time lapses, so it is not sent again and the person
/// learns that the change was not made.
#[test]
fn an_unanswered_proposal_lapses_and_is_reported() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let editing = capabilities(&[Capabilities::EDIT_TASKS, Capabilities::COMMENT]);
        let (inviter, bob, issued, dials) = apart(&network, &relay, editing).await;
        let space = inviter.space();
        let signed = now_ms() - crate::relay::MAX_RELAYED_PROPOSAL_AGE_MS - 60_000;
        let leave = bob_proposal_at(&bob, &issued, leave_entry(&bob), signed);
        assert!(outbox_of(&bob, space).add(leave).expect("queue"));
        bob.device.pass().await;
        assert_eq!(lane(&relay).await, 0);
        let outbox = outbox_of(&bob, space);
        assert!(outbox.pending().is_empty());
        assert!(
            outbox
                .entries()
                .iter()
                .any(|entry| entry.state == crate::outbox::OutboxState::Lapsed)
        );
        assert!(
            space_problem(&bob, space).is_some_and(|problem| problem.contains("expired")),
            "{:?}",
            space_problem(&bob, space)
        );
        assert_apart(&network, dials);
    });
}

fn space_problem(person: &Person, space: SpaceId) -> Option<String> {
    person
        .device
        .runtime
        .space_statuses()
        .into_iter()
        .find(|status| status.space == space)
        .and_then(|status| status.problem)
}

/// An outbox this device cannot read stops its own proposals alone.
#[test]
fn records_move_over_the_relay_while_the_outbox_cannot_be_read() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let editing = capabilities(&[Capabilities::EDIT_TASKS, Capabilities::COMMENT]);
        let (inviter, bob, _, dials) = apart(&network, &relay, editing).await;
        let space = inviter.space();
        let path = crate::service::sync_files(&bob.device.host, bob.vault_id)
            .expect("sync files")
            .space(&space)
            .outbox_path();
        std::fs::write(&path, b"not an outbox").expect("damage the outbox");
        inviter
            .alice
            .device
            .add_task("shared", "task-over-relay", 0)
            .await;
        inviter.alice.device.pass().await;
        bob.device.pass().await;
        assert_eq!(
            bob.device.count("project_tasks", "task-over-relay").await,
            1,
            "{:?}",
            space_problem(&bob, space)
        );
        assert!(space_problem(&bob, space).is_some_and(|problem| problem.contains("outbox")));
        assert_apart(&network, dials);
    });
}

/// A device that does not anchor the space puts a proposal it was served back where it was, and
/// never in its own outbox, so nothing is sequenced or passed on.
#[test]
fn invariant_7_the_anchors_pass_alone_takes_relayed_proposals() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let editing = capabilities(&[Capabilities::EDIT_TASKS, Capabilities::COMMENT]);
        let (inviter, bob, issued, _) = apart(&network, &relay, editing).await;
        let space = inviter.space();
        let leave = bob_proposal(
            &bob,
            &issued,
            Entry::PersonRemove(PersonRemove {
                person_key: bob.key().public_key(),
            }),
        );
        assert!(outbox_of(&bob, space).add(leave).expect("queue"));
        bob.device.pass().await;
        // Bob's own pass never reads the lane back.
        bob.device.pass().await;
        assert_eq!(lane(&relay).await, 1);
        assert!(bob.access(space, &bob.key().public_key()).await.member);
        // Alice's pass takes it, and the removal reaches the relay with its key epoch.
        for _ in 0..SETTLE_ROUNDS {
            inviter.alice.device.pass().await;
        }
        let view = inviter.alice.view(space).await;
        assert!(view.pending_removal.is_none());
        assert_eq!(view.key_epoch, 2);
        assert!(
            !inviter
                .alice
                .access(space, &bob.key().public_key())
                .await
                .member
        );
        assert_eq!(lane(&relay).await, 0);
    });
}
