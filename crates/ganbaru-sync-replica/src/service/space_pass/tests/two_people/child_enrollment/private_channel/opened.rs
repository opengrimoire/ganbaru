//! A private channel opened to its project: everyone in the project receives the whole channel,
//! closing it again takes it from everyone its own list does not name, and a person whose device
//! deleted it then can still get it back, unless they left the project.

use super::converted::{reads_exactly, reads_nothing, write_message};
use super::*;

/// Alice's entry that opens the private channel `target`, or makes it private again.
async fn follow_project(alice: &Person, target: (SpaceId, Digest32), membership: SpaceMembership) {
    alice
        .sequence(alice_signs(
            alice,
            target,
            Entry::SpaceMembership(membership),
        ))
        .await;
}

#[test]
fn an_opened_channel_reaches_the_whole_project_until_it_is_private_again() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let (inviter, bob, issued) = joined_with_folder(&network, &relay).await;
        let project = (
            inviter.space(),
            issued.invitation.invitation.charter_digest(),
        );
        let mut carol = Person::new(&network, &relay, CAROL, CAROL_SEED, CAROL_VAULT).await;
        join(&inviter, &mut carol, &relay, Capabilities::COMMENT).await;
        let alice = &inviter.alice;
        let rows = PrivateRows::of(alice, Held::Channel);
        create_held(alice, &rows).await;
        let target = found_private(&inviter, &rows).await;
        let child = target.0;
        admit_bob(alice, &bob, target, Capabilities::COMMENT).await;
        settle_until(alice, &bob, "the private channel reaching Bob", || {
            reads_exactly(&bob, &rows, &[&rows.item])
        })
        .await;
        let private = write_message(alice, &rows, "while-private").await;
        for _ in 0..SETTLE_ROUNDS {
            carol.device.pass().await;
            alice.device.pass().await;
        }
        assert_learns_nothing_of(&carol, CAROL_VAULT, child, &rows).await;

        // Opening brings Carol the whole history, and lets her write.
        follow_project(alice, target, SpaceMembership::Inherit).await;
        let history = [rows.item.as_str(), &private];
        settle_until(alice, &carol, "the opened channel reaching Carol", || {
            reads_exactly(&carol, &rows, &history)
        })
        .await;
        let from_carol = write_message(&carol, &rows, "from-carol").await;
        let open = [rows.item.as_str(), &private, &from_carol];
        settle_until(alice, &carol, "Carol's message reaching Alice", || {
            reads_exactly(alice, &rows, &open)
        })
        .await;
        settle_until(alice, &bob, "Carol's message reaching Bob", || {
            reads_exactly(&bob, &rows, &open)
        })
        .await;

        // Private again, Carol's device deletes the channel and reads nothing written later,
        // while Bob, whom the channel lists itself, keeps it.
        follow_project(alice, target, SpaceMembership::Explicit).await;
        settle_until(alice, &carol, "the channel leaving Carol", || async {
            reads_nothing(&carol, &rows).await && !holds(&carol, child).await
        })
        .await;
        let hidden = write_message(alice, &rows, "private-again").await;
        let closed = [rows.item.as_str(), &private, &from_carol, &hidden];
        settle_until(alice, &bob, "the later message reaching Bob", || {
            reads_exactly(&bob, &rows, &closed)
        })
        .await;
        for _ in 0..SETTLE_ROUNDS {
            carol.device.pass().await;
            alice.device.pass().await;
        }
        assert!(reads_nothing(&carol, &rows).await);
        assert_eq!(
            columns_holding(&carol.device, &hidden).await,
            Vec::<String>::new(),
            "nothing written after the change reaches a person it left out"
        );

        // Opened once more, the device the channel's log removed comes back.
        follow_project(alice, target, SpaceMembership::Inherit).await;
        settle_until(alice, &carol, "the channel coming back to Carol", || {
            reads_exactly(&carol, &rows, &closed)
        })
        .await;

        // Whoever leaves the project leaves an opened channel, also when it is opened again.
        remove_bob(alice, &carol, project).await;
        settle_until(alice, &carol, "the channel ending for Carol", || async {
            child_removed(alice, child, carol.id()).await
        })
        .await;
        let after = write_message(alice, &rows, "after-carol").await;
        follow_project(alice, target, SpaceMembership::Explicit).await;
        follow_project(alice, target, SpaceMembership::Inherit).await;
        let last = [rows.item.as_str(), &private, &from_carol, &hidden, &after];
        settle_until(alice, &bob, "the last message reaching Bob", || {
            reads_exactly(&bob, &rows, &last)
        })
        .await;
        for _ in 0..SETTLE_ROUNDS {
            carol.device.pass().await;
            alice.device.pass().await;
        }
        assert!(!child_enrolls(alice, child, carol.id()).await);
        assert_eq!(
            columns_holding(&carol.device, &after).await,
            Vec::<String>::new(),
            "an opened channel gives nothing to a person removed from the project"
        );
    });
}
