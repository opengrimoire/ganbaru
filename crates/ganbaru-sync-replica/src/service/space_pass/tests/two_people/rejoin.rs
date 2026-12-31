//! A person who lost their access is invited again and joins on the device they used before.

use super::*;

/// Alice's desktop removes Bob from the shared space.
pub(super) async fn remove_bob(inviter: &Inviter, bob: &Person) {
    let alice = &inviter.alice;
    let device = alice.device_key();
    let bob_key = bob.key().public_key();
    let remove = sign_device_proposal(
        &Proposal {
            space: inviter.space(),
            charter: inviter.charter.hash(),
            author: AdminPublicKey::from_bytes(*device.public_key().as_bytes()),
            created_at_ms: now_ms(),
            entry: Entry::PersonRemove(PersonRemove {
                person_key: bob_key,
            }),
        },
        &device,
    )
    .expect("sign person removal");
    alice.sequence(remove).await;
    assert!(!alice.access(inviter.space(), &bob_key).await.member);
}

/// Edits of the shared project reach the other person in both directions.
async fn edits_move_both_ways(inviter: &Inviter, bob: &Person, round: &str, position: u32) {
    let alice = &inviter.alice;
    let (from_alice, from_bob) = (format!("alice-{round}"), format!("bob-{round}"));
    alice.device.add_task("shared", &from_alice, position).await;
    settle_until(alice, bob, "Alice's task reaching Bob", || async {
        bob.device.count("project_tasks", &from_alice).await == 1
    })
    .await;
    bob.device.add_task("shared", &from_bob, position + 1).await;
    settle_until(alice, bob, "Bob's task reaching Alice", || async {
        alice.device.count("project_tasks", &from_bob).await == 1
    })
    .await;
}

#[test]
fn a_removed_person_invited_again_joins_on_the_same_device() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let inviter = Inviter::new(&network, &relay).await;
        let mut bob = Person::new(&network, &relay, BOB, BOB_SEED, BOB_VAULT).await;
        let editing = capabilities(&[Capabilities::EDIT_TASKS, Capabilities::COMMENT]);
        let first = join(&inviter, &mut bob, &relay, editing).await;
        edits_move_both_ways(&inviter, &bob, "before", 0).await;

        remove_bob(&inviter, &bob).await;
        let alice = &inviter.alice;
        alice.device.add_task("shared", "task-while-out", 2).await;
        let id = first.invitation.invitation.id;
        purge_without_new_operations(
            &network,
            alice,
            &bob,
            (inviter.space(), &id),
            "task-while-out",
        )
        .await;

        // The new invitation gives him the whole project again, what he missed included.
        join(&inviter, &mut bob, &relay, editing).await;
        for task in ["alice-before", "bob-before", "task-while-out"] {
            assert_eq!(bob.device.count("project_tasks", task).await, 1, "{task}");
        }
        edits_move_both_ways(&inviter, &bob, "after", 3).await;
        assert_eq!(
            join_status(&bob, &id).await,
            JoinStatus::Ended(JoinEnd::Removed)
        );
    });
}

#[test]
fn a_person_removed_and_invited_again_while_offline_joins_on_the_same_device() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let inviter = Inviter::new(&network, &relay).await;
        let mut bob = Person::new(&network, &relay, BOB, BOB_SEED, BOB_VAULT).await;
        let editing = capabilities(&[Capabilities::EDIT_TASKS, Capabilities::COMMENT]);
        join(&inviter, &mut bob, &relay, editing).await;
        edits_move_both_ways(&inviter, &bob, "before", 0).await;

        // No pass of Bob's runs between the removal and the new invitation, so he still holds
        // the project with the log and the writer of his first join.
        remove_bob(&inviter, &bob).await;
        inviter
            .alice
            .device
            .add_task("shared", "task-while-out", 2)
            .await;
        inviter.alice.device.pass().await;
        assert!(holds(&bob, inviter.space()).await);

        let again = enroll(&inviter, &mut bob, &relay, editing).await;
        let id = again.invitation.invitation.id;
        settle_until(&inviter.alice, &bob, "the second join", || async {
            matches!(join_status(&bob, &id).await, JoinStatus::Joined { .. })
                && bob.device.count("project_tasks", "task-while-out").await == 1
        })
        .await;
        edits_move_both_ways(&inviter, &bob, "after", 3).await;
    });
}
