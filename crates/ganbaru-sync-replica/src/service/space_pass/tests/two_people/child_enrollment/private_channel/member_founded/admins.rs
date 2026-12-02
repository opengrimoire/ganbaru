//! Admins of a member's private channel: Bob founds it, lists Carol, and makes her an admin,
//! her desktop offers its admin key, and once Bob leaves the project her desktop takes the
//! channel's anchor, ends Bob's grant with a key rotation, and removes Alice, whom Bob listed. Alice,
//! the project's owner, never anchors the channel and never takes it.

use super::*;
use ganbaru_sync::ChannelAdmins;
use ganbaru_sync_contracts::PersonAccess;

/// What a channel admin holds.
fn channel_admin() -> Capabilities {
    Capabilities::COMMENT.union(Capabilities::CHANNEL_ADMIN)
}

/// The admins of `space` as `person`'s device sees them.
async fn admins_on(person: &Person, space: SpaceId) -> ChannelAdmins {
    let mut conn = acquire(&person.device.pool).await.expect("connection");
    Engine::vault()
        .channel_admins(&mut conn, &person.ctx(space))
        .await
        .expect("channel admins")
        .expect("a channel space")
}

/// Runs passes on every device until `done` holds.
async fn settle_all<F, Fut>(devices: [&Person; 3], what: &str, mut done: F)
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    for _ in 0..SETTLE_ROUNDS * 2 {
        if done().await {
            return;
        }
        for person in devices {
            person.device.pass().await;
        }
    }
    assert!(done().await, "never settled: {what}");
}

#[test]
fn an_admin_takes_a_private_channel_once_its_founder_leaves_the_project() {
    block_on(|| async {
        let Founded {
            relay,
            network: _network,
            mut inviter,
            mut bob,
            mut carol,
            rows,
            target,
        } = a_member_founds(Held::Channel, true).await;
        let channel = target.0;
        bob_admits(&relay, &mut bob, &mut carol, target, &rows).await;
        bob_admits(&relay, &mut bob, &mut inviter.alice, target, &rows).await;
        let carol_key = carol.key().public_key();
        let bob_key = bob.key().public_key();
        let alice_key = inviter.alice.key().public_key();

        // Carol, a member without the grant, makes nobody an admin.
        let refused = bob
            .device
            .runtime
            .request_proposal(
                direct(CAROL),
                alice_signs(
                    &carol,
                    target,
                    Entry::PersonAccess(PersonAccess {
                        person_key: carol_key,
                        capabilities: channel_admin(),
                        expires_at_ms: None,
                    }),
                ),
            )
            .expect("queue proposal");
        bob.device.pass().await;
        assert!(
            !matches!(refused.await, Ok(Ok(Ok(_)))),
            "a member grants herself nothing"
        );

        // Bob makes Carol an admin, and her desktop offers its admin key of the channel.
        bob.sequence(alice_signs(
            &bob,
            target,
            Entry::PersonAccess(PersonAccess {
                person_key: carol_key,
                capabilities: channel_admin(),
                expires_at_ms: None,
            }),
        ))
        .await;
        settle_all(
            [&inviter.alice, &bob, &carol],
            "Carol's offer reaching Bob's anchor",
            || async {
                let admins = admins_on(&bob, channel).await;
                admins.candidates == vec![carol_key]
                    && admins
                        .offered
                        .get(carol.id())
                        .is_some_and(|offer| offer.person == carol_key)
            },
        )
        .await;
        assert_eq!(bob.view(channel).await.anchor_device_id, bob.id());

        // Bob leaves the project; Carol's desktop takes the channel, which no longer names him.
        let project = inviter.space();
        let charter = inviter.alice.view(project).await.charter;
        inviter
            .alice
            .sequence(alice_signs(
                &bob,
                (project, charter),
                Entry::PersonRemove(PersonRemove {
                    person_key: bob_key,
                }),
            ))
            .await;
        let epoch = carol.view(channel).await.key_epoch;
        settle_all(
            [&inviter.alice, &bob, &carol],
            "Carol taking the channel and ending Bob's grant",
            || async {
                let view = carol.view(channel).await;
                view.anchor_device_id == carol.id()
                    && view.owner == carol_key
                    && view.key_epoch > epoch
                    && !carol.access(channel, &bob_key).await.member
            },
        )
        .await;
        for _ in 0..SETTLE_ROUNDS {
            if !holds(&bob, channel).await {
                break;
            }
            for person in [&inviter.alice, &bob, &carol] {
                person.device.pass().await;
            }
        }
        assert!(
            !holds(&bob, channel).await,
            "Bob purged the channel: {:?}",
            bob.device.runtime.space_statuses()
        );

        // Carol, now its anchor, removes Alice with a key rotation; the project's owner, a
        // member without the grant, never anchors the channel.
        assert_ne!(
            inviter.alice.view(channel).await.anchor_device_id,
            inviter.alice.id()
        );
        let epoch = carol.view(channel).await.key_epoch;
        carol
            .sequence(alice_signs(
                &carol,
                target,
                Entry::PersonRemove(PersonRemove {
                    person_key: alice_key,
                }),
            ))
            .await;
        settle_all(
            [&inviter.alice, &bob, &carol],
            "Alice's removal rotating the channel key",
            || async {
                let view = carol.view(channel).await;
                view.pending_removal.is_none()
                    && view.key_epoch > epoch
                    && !carol.access(channel, &alice_key).await.member
            },
        )
        .await;
        assert_eq!(carol.view(channel).await.owner, carol_key);
    });
}
