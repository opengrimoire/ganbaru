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

fn assert_apart(network: &Network, dials: usize) {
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
