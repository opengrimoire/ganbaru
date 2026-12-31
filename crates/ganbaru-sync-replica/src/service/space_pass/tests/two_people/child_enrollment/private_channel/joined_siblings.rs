//! The other devices of a person who joined another person's shared space: Bob accepts Alice's
//! invitation on his desktop, and a second computer of his, enrolled before or after the join,
//! enrolls in the project through his personal enrollment rows and reaches a direct
//! conversation under it that Alice lists him in. A device his personal log removed never
//! enrolls.

use super::*;
use crate::service::space_pass::tests::two_people::rejoin::remove_bob;

/// The name a second computer of Bob's runs under.
const SIBLING: &str = "bob-tower";

/// A second computer of Bob enrolled with his desktop, opening the person key when
/// `holds_person_key`, as a server would not. It dials Bob's desktop as its coordinator and the
/// member listeners of the network, Alice's anchor among them.
async fn link_sibling(network: &Network, bob: &Person, holds_person_key: bool) -> Device {
    let dialer = Arc::new(OwnDialer {
        coordinator: Link::new().dialer(&bob.device),
        member: network.dialer(),
    });
    let sibling = Device::of_person(SIBLING, dialer, holds_person_key, BOB_SEED, BOB_VAULT).await;
    network.attach(&sibling);
    link_to(&bob.device, &sibling, "Tower").await;
    sibling
}

/// Runs passes on Alice's desktop, Bob's desktop, and `sibling` until `done` holds, and returns
/// whether it did.
async fn settle_sibling<F, Fut>(alice: &Person, bob: &Person, sibling: &Device, done: F) -> bool
where
    F: Fn() -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    for _ in 0..4 * SETTLE_ROUNDS {
        bob.device.pass().await;
        sibling.pass().await;
        alice.device.pass().await;
        if done().await {
            return true;
        }
    }
    false
}

/// Whether Alice's log of `space` holds `device_id` live.
async fn alice_holds_live(alice: &Person, space: SpaceId, device_id: &str) -> bool {
    alice
        .view(space)
        .await
        .devices
        .iter()
        .any(|device| device.device_id == device_id && device.removed_revision.is_none())
}

/// Bob's second computer reaches the project he joined and a direct conversation under it
/// that Alice lists him in, whether it was enrolled before or after the join and conversation,
/// and with or without the person key on it, and writes back to Alice's anchor.
async fn reaches_every_device_of_a_joiner(enrolled_before: bool, holds_person_key: bool) {
    let relay = start_relay().await;
    let network = Network::default();
    let (inviter, bob, _) = joined_with_folder(&network, &relay).await;
    let alice = &inviter.alice;
    let project = inviter.space();
    let early = if enrolled_before {
        let sibling = link_sibling(&network, &bob, holds_person_key).await;
        let joined = settle_sibling(alice, &bob, &sibling, || async {
            writes_in(&sibling, project).await && sibling.count("projects", "shared").await == 1
        })
        .await;
        assert!(
            joined,
            "the sibling joins the project: spaces {:?}",
            sibling.runtime.space_statuses(),
        );
        Some(sibling)
    } else {
        None
    };

    let rows = PrivateRows::of(alice, Held::Direct);
    create_held(alice, &rows).await;
    let target = found_private(&inviter, &rows).await;
    let child = target.0;
    admit_bob(alice, &bob, target, Capabilities::COMMENT).await;
    settle_until(alice, &bob, "the conversation reaching Bob", || async {
        bob.device
            .count("chat_conversation_items", &rows.item)
            .await
            == 1
    })
    .await;

    let sibling = match early {
        Some(sibling) => sibling,
        None => link_sibling(&network, &bob, holds_person_key).await,
    };
    let reached = settle_sibling(alice, &bob, &sibling, || async {
        writes_in(&sibling, project).await
            && writes_in(&sibling, child).await
            && sibling.count("projects", "shared").await == 1
            && sibling.count("notes_folders", FOLDER).await == 1
            && sibling
                .count("chat_conversations", &rows.conversation)
                .await
                == 1
            && sibling.count("chat_conversation_items", &rows.item).await == 1
    })
    .await;
    assert!(
        reached,
        "the project and conversation reach the sibling: spaces {:?}",
        sibling.runtime.space_statuses(),
    );
    assert!(alice_holds_live(alice, project, sibling.id()).await);
    assert!(alice_holds_live(alice, child, sibling.id()).await);
    assert!(all_in(&sibling, child, &rows.keys()).await);
    assert!(!rows_in(&sibling, project, &rows.keys()).await);

    sqlx::query("UPDATE notes_folders SET name = 'from the tower' WHERE id = ?")
        .bind(FOLDER)
        .execute(&sibling.pool)
        .await
        .expect("rename the folder on the sibling");
    let written = settle_sibling(alice, &bob, &sibling, || async {
        let name: String = sqlx::query_scalar("SELECT name FROM notes_folders WHERE id = ?")
            .bind(FOLDER)
            .fetch_one(&alice.device.pool)
            .await
            .expect("read the folder");
        name == "from the tower"
    })
    .await;
    assert!(written, "the sibling's edit reaches Alice's anchor");

    // Only devices of Alice's and Bob's personal logs ever enroll.
    let mut own = alice.view(SpaceId::personal(ALICE_VAULT)).await.devices;
    own.extend(bob.view(SpaceId::personal(BOB_VAULT)).await.devices);
    for device in alice.view(project).await.devices {
        assert!(
            own.iter().any(|known| known.device_id == device.device_id),
            "the project names only the two people's devices"
        );
    }
}

#[test]
fn a_joined_project_and_conversation_reach_a_computer_enrolled_before() {
    block_on(|| reaches_every_device_of_a_joiner(true, true));
}

#[test]
fn a_joined_project_and_conversation_reach_a_device_enrolled_later_without_the_person_key() {
    block_on(|| reaches_every_device_of_a_joiner(false, false));
}

/// Alice removes Bob from the project and invites him again, and he accepts on his desktop.
/// His second computer comes back with him, whether it ran while he was out, when it drops its
/// copy, or was offline throughout and still holds the copy of the first join.
async fn returns_with_its_person(offline: bool) {
    let relay = start_relay().await;
    let network = Network::default();
    let (inviter, mut bob, _) = joined_with_folder(&network, &relay).await;
    let alice = &inviter.alice;
    let project = inviter.space();
    let sibling = link_sibling(&network, &bob, false).await;
    let joined = settle_sibling(alice, &bob, &sibling, || async {
        writes_in(&sibling, project).await && sibling.count("projects", "shared").await == 1
    })
    .await;
    assert!(joined, "the sibling joins the project");

    remove_bob(&inviter, &bob).await;
    if offline {
        settle_until(
            alice,
            &bob,
            "Bob's desktop dropping the project",
            || async { bob.device.count("projects", "shared").await == 0 },
        )
        .await;
        assert_eq!(sibling.count("projects", "shared").await, 1);
    } else {
        let dropped = settle_sibling(alice, &bob, &sibling, || async {
            sibling.count("projects", "shared").await == 0
                && bob.device.count("projects", "shared").await == 0
        })
        .await;
        assert!(dropped, "both computers drop the project");
    }
    alice.device.add_task("shared", "task-while-out", 0).await;
    join(&inviter, &mut bob, &relay, Capabilities::ALL).await;

    let returned = settle_sibling(alice, &bob, &sibling, || async {
        alice_holds_live(alice, project, sibling.id()).await
            && writes_in(&sibling, project).await
            && sibling.count("project_tasks", "task-while-out").await == 1
    })
    .await;
    assert!(
        returned,
        "the sibling returns: spaces {:?}",
        sibling.runtime.space_statuses(),
    );
    sibling.add_task("shared", "task-from-tower", 1).await;
    let written = settle_sibling(alice, &bob, &sibling, || async {
        alice.device.count("project_tasks", "task-from-tower").await == 1
            && bob.device.count("project_tasks", "task-from-tower").await == 1
    })
    .await;
    assert!(written, "the returned sibling's task reaches both people");
}

#[test]
fn a_computer_that_dropped_the_project_returns_with_its_person() {
    block_on(|| returns_with_its_person(false));
}

#[test]
fn a_computer_that_was_offline_for_the_removal_returns_with_its_person() {
    block_on(|| returns_with_its_person(true));
}

/// A computer Bob removes from his personal log before it enrolls never enters the project he
/// joined: no request names it, Alice's log never names it, and none of the project's rows
/// reach it.
#[test]
fn a_device_the_joiner_removed_never_enters_the_joined_space() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let (inviter, bob, _) = joined_with_folder(&network, &relay).await;
        let alice = &inviter.alice;
        let project = inviter.space();
        let sibling = link_sibling(&network, &bob, false).await;
        let removed = bob
            .device
            .runtime
            .request_authority(crate::service::AuthorityAction::Remove(
                sibling.id().to_string(),
            ))
            .expect("queue the personal removal");
        bob.device.pass().await;
        removed
            .await
            .expect("the pass answered")
            .expect("the personal log removes the sibling");

        let entered = settle_sibling(alice, &bob, &sibling, || async {
            alice
                .view(project)
                .await
                .devices
                .iter()
                .any(|device| device.device_id == sibling.id())
                || sibling.count("projects", "shared").await > 0
        })
        .await;
        assert!(!entered, "the removed sibling never enters the project");
        assert_eq!(sibling.count("notes_folders", FOLDER).await, 0);
        assert!(!writes_in(&sibling, project).await);
    });
}

/// A computer Bob links after Alice transferred the project to him still enrolls: his desktop now
/// anchors the space and sequences the enrollment against his personal log, since it holds no
/// replica of Alice's, and the computer imports the project from the desktop its joined record
/// named, Alice's, which keeps full access as a member.
#[test]
fn a_device_enrolled_after_a_handover_still_enters_the_joined_space() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let inviter = Inviter::new(&network, &relay).await;
        let mut bob = Person::new(&network, &relay, BOB, BOB_SEED, BOB_VAULT).await;
        join(&inviter, &mut bob, &relay, Capabilities::ALL).await;
        let alice = &inviter.alice;
        let project = inviter.space();
        let admin_key = taking_key(&bob, project).await;
        let expires_at_ms = now_ms() + DAY_MS;
        alice
            .device
            .runtime
            .request_transfer(project, offer_to(&bob, admin_key, expires_at_ms))
            .expect("request the offer");
        bob.device
            .runtime
            .request_transfer(project, TransferRequest::Take { expires_at_ms })
            .expect("request the take");
        let bob_key = bob.key().public_key();
        settle_until(alice, &bob, "Bob anchoring the project", || async {
            alice.view(project).await.owner == bob_key
        })
        .await;

        let sibling = link_sibling(&network, &bob, false).await;
        let reached = settle_sibling(alice, &bob, &sibling, || async {
            writes_in(&sibling, project).await && sibling.count("projects", "shared").await == 1
        })
        .await;
        assert!(
            reached,
            "the project reaches the sibling: spaces {:?}",
            sibling.runtime.space_statuses(),
        );
        assert_eq!(bob.view(project).await.anchor_device_id, bob.id());
        assert!(alice_holds_live(alice, project, sibling.id()).await);
    });
}
