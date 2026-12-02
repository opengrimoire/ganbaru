//! Private conversations a project member founds: Bob, who joined Alice's shared project,
//! creates a private channel or a direct conversation and founds its child space himself. His
//! desktop anchors the child, Alice's anchor only sequences the bind in the project's log, and
//! neither Alice nor Carol, another member, receives anything of it unless Bob lists them.

use super::super::relay::through_mailboxes;
use super::*;
use crate::service::OutgoingChildEnroll;

/// Bob joins Alice's project with the capabilities a private channel needs, and Carol joins
/// with comments only.
async fn three_members(network: &Network, relay: &TestRelay) -> (Inviter, Person, Person) {
    let inviter = Inviter::new(network, relay).await;
    let mut bob = Person::new(network, relay, BOB, BOB_SEED, BOB_VAULT).await;
    join(
        &inviter,
        &mut bob,
        relay,
        capabilities(&[Capabilities::MANAGE_CHANNELS, Capabilities::COMMENT]),
    )
    .await;
    let mut carol = Person::new(network, relay, CAROL, CAROL_SEED, CAROL_VAULT).await;
    join(&inviter, &mut carol, relay, Capabilities::COMMENT).await;
    (inviter, bob, carol)
}

/// Bob founds the child of Alice's project rooted at his held root through the founding path
/// the app takes, and returns it once his desktop finished founding it.
async fn bob_founds(inviter: &Inviter, bob: &Person, rows: &PrivateRows) -> (SpaceId, Digest32) {
    let answer = bob
        .device
        .runtime
        .request_child_space(
            rows.root(),
            inviter.space(),
            SpaceMembership::Explicit,
            ChildSpaces::released(),
        )
        .expect("request a private space");
    bob.device.pass().await;
    let charter = answer
        .await
        .expect("founding answered")
        .expect("place the bind of the private space");
    let child = charter.charter.space;
    assert_eq!(
        charter.charter.anchor_device_id,
        bob.id(),
        "Bob's desktop anchors the child"
    );
    settle_until(&inviter.alice, bob, "Bob's founding finishing", || async {
        holds(bob, child).await && all_in(&bob.device, child, &rows.keys()).await
    })
    .await;
    (child, charter.hash())
}

/// Alice, Bob, and Carol once Bob founded a private conversation of Alice's project.
struct Founded {
    relay: TestRelay,
    network: Network,
    inviter: Inviter,
    bob: Person,
    carol: Person,
    rows: PrivateRows,
    target: (SpaceId, Digest32),
}

/// The bind of a member's private conversation is sequenced by the project's anchor and names
/// the member as its founder, the rows land in the child Bob anchors, and Alice, the project's
/// owner, and Carol receive nothing of it. With `over_relay`, Alice's and Bob's personal spaces
/// name the test relay first, so the project and the child name it too.
async fn a_member_founds(held: Held, over_relay: bool) -> Founded {
    a_member_founds_listening(held, over_relay, &[]).await
}

/// [`a_member_founds`] with Bob's member listener answering at `listening`.
async fn a_member_founds_listening(held: Held, over_relay: bool, listening: &[&str]) -> Founded {
    let relay = start_relay().await;
    let network = Network::default();
    let (inviter, bob, carol) = three_members(&network, &relay).await;
    *bob.device.host.0.listening.lock().expect("listening lock") =
        listening.iter().map(ToString::to_string).collect();
    if over_relay {
        name_relay_on(&inviter.alice.device, &relay).await;
        name_relay_on(&bob.device, &relay).await;
        settle_until(
            &inviter.alice,
            &carol,
            "the project's relay reaching Carol",
            || async {
                crate::relay::RelayTarget::of(&carol.view(inviter.space()).await).is_some()
            },
        )
        .await;
    }
    let rows = PrivateRows::of(&bob, held);
    create_held(&bob, &rows).await;
    for _ in 0..2 {
        bob.device.pass().await;
        inviter.alice.device.pass().await;
    }
    assert!(!rows_in(&bob.device, inviter.space(), &rows.keys()).await);

    let target = bob_founds(&inviter, &bob, &rows).await;
    let child = target.0;
    {
        let mut conn = acquire(&bob.device.pool).await.expect("connection");
        let engine = Engine::vault();
        assert_eq!(
            engine
                .root_home(&mut conn, &rows.root())
                .await
                .expect("root home"),
            Some(child)
        );
        assert!(
            !engine
                .root_held(&mut conn, &rows.root())
                .await
                .expect("root held")
        );
    }
    assert!(!rows_in(&bob.device, inviter.space(), &rows.keys()).await);
    let founder: Option<String> = sqlx::query_scalar(
        "SELECT founder_device_id FROM sync_binds WHERE space_id = ? AND child_space_id = ?",
    )
    .bind(inviter.space().as_bytes().as_slice())
    .bind(child.as_bytes().as_slice())
    .fetch_one(&inviter.alice.device.pool)
    .await
    .expect("read the bind on Alice's anchor");
    assert_eq!(founder.as_deref(), Some(bob.id()));
    if over_relay {
        bob.device.pass().await;
        assert_eq!(bob.view(child).await.server, Some(relay_server(&relay)));
    }

    for _ in 0..SETTLE_ROUNDS {
        bob.device.pass().await;
        inviter.alice.device.pass().await;
        carol.device.pass().await;
    }
    let alice = &inviter.alice;
    assert!(
        !holds(alice, child).await,
        "the project's anchor holds nothing of the child"
    );
    assert_parent_log_hides_the_people(alice, inviter.space(), child, &rows, &[&carol]).await;
    assert_learns_nothing_of(alice, ALICE_VAULT, child, &rows).await;
    assert!(!holds(&carol, child).await);
    assert_learns_nothing_of(&carol, CAROL_VAULT, child, &rows).await;
    Founded {
        relay,
        network,
        inviter,
        bob,
        carol,
        rows,
        target,
    }
}

/// Runs passes until `person`'s sync service queues a relay request for the child of
/// `founded`, addressed to Bob, whose desktop anchors it, and returns it.
async fn asks_bob(bob: &Person, person: &Person, child: SpaceId) -> OutgoingChildEnroll {
    for _ in 0..SETTLE_ROUNDS {
        person.device.pass().await;
        let queued = person.device.runtime.take_child_enroll_requests();
        if let Some(outgoing) = queued
            .into_iter()
            .find(|outgoing| outgoing.request.proposal.proposal.space == child)
        {
            assert_eq!(
                outgoing.anchor,
                bob.key().public_key(),
                "the request goes to the member whose desktop anchors the child"
            );
            return outgoing;
        }
        bob.device.pass().await;
    }
    panic!("the pass never asked for the child over the relay");
}

/// Bob lists `person` in the child he anchors; the person's device asks Bob's mailbox for the
/// child, Bob's collaboration pass vouches for the request and his sync service answers with a
/// grant, and the private rows reach the person.
async fn bob_admits(
    relay: &TestRelay,
    bob: &mut Person,
    person: &mut Person,
    target: (SpaceId, Digest32),
    rows: &PrivateRows,
) {
    let entry = Entry::PersonAdmit(PersonAdmit {
        person_key: person.key().public_key(),
        capabilities: Capabilities::COMMENT,
        expires_at_ms: None,
    });
    bob.sequence(alice_signs(bob, target, entry)).await;
    let asked = asks_bob(bob, person, target.0).await;
    assert!(
        crate::service::anchors_parent_member(&bob.device.pool, bob.id(), &asked.request)
            .await
            .expect("check the request"),
        "Bob's collaboration pass lets the request through"
    );
    let grant = through_mailboxes(relay, bob, person, &asked.request).await;
    assert!(grant.is_some(), "a listed member gets a grant");
    let channels = i64::from(rows.held == Held::Channel);
    settle_until(
        bob,
        person,
        "the private rows reaching the listed person",
        || async {
            holds(person, target.0).await
                && !joining(person, target.0).await
                && person.device.count("chat_channels", &rows.channel).await == channels
                && person
                    .device
                    .count("chat_conversation_items", &rows.item)
                    .await
                    == 1
        },
    )
    .await;
}

/// Without a relay, a member still founds a private conversation through the project's anchor,
/// and nobody else receives it.
#[test]
fn a_member_founds_a_direct_conversation_without_a_relay() {
    block_on(|| async {
        a_member_founds(Held::Direct, false).await;
    });
}

/// A member's private channel reaches a member it lists through the relay, from the member's
/// desktop that anchors it, and never the project's owner.
#[test]
fn a_member_founds_a_private_channel_that_reaches_only_its_members() {
    block_on(|| async {
        let Founded {
            relay,
            network: _network,
            inviter,
            mut bob,
            mut carol,
            rows,
            target,
        } = a_member_founds(Held::Channel, true).await;
        bob_admits(&relay, &mut bob, &mut carol, target, &rows).await;
        for _ in 0..SETTLE_ROUNDS {
            inviter.alice.device.pass().await;
            bob.device.pass().await;
        }
        assert!(!holds(&inviter.alice, target.0).await);
        assert_learns_nothing_of(&inviter.alice, ALICE_VAULT, target.0, &rows).await;
    });
}

/// A member's direct conversation with the project's owner reaches the owner once listed, and
/// Carol, whom it does not list, still learns nothing.
#[test]
fn a_member_founds_a_direct_conversation_that_reaches_the_listed_owner() {
    block_on(|| async {
        let Founded {
            relay,
            network: _network,
            mut inviter,
            mut bob,
            carol,
            rows,
            target,
        } = a_member_founds(Held::Direct, true).await;
        bob_admits(&relay, &mut bob, &mut inviter.alice, target, &rows).await;
        for _ in 0..SETTLE_ROUNDS {
            carol.device.pass().await;
            bob.device.pass().await;
        }
        assert!(!holds(&carol, target.0).await);
        assert_learns_nothing_of(&carol, CAROL_VAULT, target.0, &rows).await;
    });
}

/// With no relay anywhere, Bob's desktop names where it listens in the project's hellos, Alice's
/// anchor reports it to the project's members, and Carol, once Bob lists her, enrolls in the
/// private channel and receives its rows by dialing Bob's desktop at that endpoint, pinned to
/// the certificate the project's log enrolled for it. Alice, never listed, still learns nothing.
#[test]
fn a_member_founded_private_channel_reaches_a_listed_member_on_the_lan_alone() {
    block_on(|| async {
        let Founded {
            relay: _relay,
            network,
            inviter,
            bob,
            carol,
            rows,
            target,
        } = a_member_founds_listening(Held::Channel, false, &[BOB_ENDPOINT]).await;
        let entry = Entry::PersonAdmit(PersonAdmit {
            person_key: carol.key().public_key(),
            capabilities: Capabilities::COMMENT,
            expires_at_ms: None,
        });
        bob.sequence(alice_signs(&bob, target, entry)).await;
        let from = network.dials().len();
        let channels = i64::from(rows.held == Held::Channel);
        for _ in 0..SETTLE_ROUNDS {
            bob.device.pass().await;
            inviter.alice.device.pass().await;
            carol.device.pass().await;
            if holds(&carol, target.0).await
                && !joining(&carol, target.0).await
                && carol.device.count("chat_channels", &rows.channel).await == channels
                && carol
                    .device
                    .count("chat_conversation_items", &rows.item)
                    .await
                    == 1
            {
                break;
            }
        }
        assert!(holds(&carol, target.0).await, "Carol enrolls in the child");
        assert!(
            !joining(&carol, target.0).await,
            "Carol's join is confirmed"
        );
        assert_eq!(
            carol.device.count("chat_channels", &rows.channel).await,
            channels
        );
        assert_eq!(
            carol
                .device
                .count("chat_conversation_items", &rows.item)
                .await,
            1
        );
        let bob_fingerprint = fingerprint_of(&bob.device);
        assert!(
            network
                .dials_by(&carol.device, from)
                .iter()
                .any(|dial| dial.reached(&bob_fingerprint, BOB_ENDPOINT)),
            "Carol dials Bob's desktop at the endpoint the project's anchor reported"
        );
        assert!(!holds(&inviter.alice, target.0).await);
        assert_learns_nothing_of(&inviter.alice, ALICE_VAULT, target.0, &rows).await;
    });
}

mod admins;
