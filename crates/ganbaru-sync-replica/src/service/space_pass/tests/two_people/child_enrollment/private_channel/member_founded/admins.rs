//! Admins of a member's private channel: Bob founds it, lists Carol, and makes her an admin,
//! her desktop offers its admin key, and once Bob leaves the project her desktop takes the
//! channel's anchor, ends Bob's grant with a key rotation, and points the project's log at
//! itself. Dave, who joins the project later, reaches the channel through Carol's desktop once
//! she lists him, and Alice, whom Bob listed and Carol removes, deletes her copy. Alice, the
//! project's owner, never anchors the channel and never takes it.

use super::*;
use ganbaru_sync::ChannelAdmins;
use ganbaru_sync_contracts::PersonAccess;

/// Dave, who joins the project after Bob left it.
const DAVE: &str = "device-dave";
const DAVE_VAULT: &str = "vault-dave";
const DAVE_SEED: [u8; 32] = [24; 32];

/// Where Carol's member listener answers once her desktop anchors the channel.
const CAROL_ENDPOINT: &str = "192.168.50.4:43821";

/// The device the project's log on `alice`'s anchor points the child `child` at, `None` while
/// it points at the founding device.
async fn pointed_at(alice: &Person, project: SpaceId, child: SpaceId) -> Option<String> {
    sqlx::query_scalar(
        "SELECT anchor_device_id FROM sync_binds WHERE space_id = ? AND child_space_id = ?",
    )
    .bind(project.as_bytes().as_slice())
    .bind(child.as_bytes().as_slice())
    .fetch_one(&alice.device.pool)
    .await
    .expect("read the bind on Alice's anchor")
}

/// Hands `anchor`'s desktop a child anchor claim `signer`'s desktop signs in `project` under
/// `charter` with `proof`, and returns the rejection, `None` when it was sequenced.
async fn repoint(
    anchor: &Person,
    signer: &Person,
    project: SpaceId,
    charter: Digest32,
    proof: ganbaru_sync::ChildAnchorProof,
) -> Option<ProposalRejection> {
    let claim = crate::service::space_pass::channel_admins::claim(
        &signer.device_key(),
        project,
        charter,
        proof,
    )
    .expect("sign the claim");
    propose_from(anchor, direct(signer.id()), claim).await.err()
}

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
            network,
            mut inviter,
            mut bob,
            mut carol,
            rows,
            target,
        } = a_member_founds(Held::Channel, true).await;
        let channel = target.0;
        bob_admits(&mut bob, &mut carol, target, &rows).await;
        bob_admits(&mut bob, &mut inviter.alice, target, &rows).await;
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

        // Carol's desktop points the project's log at itself, with proof from the channel's log,
        // and names where its member listener answers in the project's hellos.
        *carol
            .device
            .host
            .0
            .listening
            .lock()
            .expect("listening lock") = vec![CAROL_ENDPOINT.to_string()];
        settle_all(
            [&inviter.alice, &bob, &carol],
            "the project's log pointing the channel at Carol's desktop",
            || async {
                pointed_at(&inviter.alice, project, channel)
                    .await
                    .as_deref()
                    == Some(carol.id())
            },
        )
        .await;

        // Dave joins the project and Carol lists him: his desktop asks Carol's, never Bob's.
        let mut dave = Person::new(&network, &relay, DAVE, DAVE_SEED, DAVE_VAULT).await;
        join(&inviter, &mut dave, &relay, Capabilities::COMMENT).await;

        // The project's anchor refuses every other repoint: Carol's again at the same epoch, a
        // proof whose handover does not match the pointer, and the owner's or a project
        // member's desktop, which the channel's log never handed the anchor to.
        let proof = {
            let mut conn = acquire(&carol.device.pool).await.expect("connection");
            Engine::vault()
                .child_anchor_proof(&mut conn, &carol.ctx(channel))
                .await
                .expect("the channel's proof")
                .expect("Carol anchors the channel after a take")
        };
        let stale = repoint(&inviter.alice, &carol, project, charter, proof.clone()).await;
        assert_eq!(stale, Some(ProposalRejection::HandoverConflict));
        let mut forged = proof.clone();
        forged.pointer.epoch += 1;
        let forged = repoint(&inviter.alice, &carol, project, charter, forged).await;
        assert_eq!(forged, Some(ProposalRejection::NotPermitted));
        for outsider in [&inviter.alice, &dave] {
            let mut own = proof.clone();
            own.pointer.device_id = outsider.id().to_string();
            own.pointer.epoch += 1;
            let refusal = repoint(&inviter.alice, outsider, project, charter, own).await;
            assert_eq!(refusal, Some(ProposalRejection::NotPermitted));
            let refusal = repoint(&inviter.alice, outsider, project, charter, proof.clone()).await;
            assert_eq!(refusal, Some(ProposalRejection::NotOwnDevice));
        }
        assert_eq!(
            pointed_at(&inviter.alice, project, channel)
                .await
                .as_deref(),
            Some(carol.id())
        );

        bob_admits(&mut carol, &mut dave, target, &rows).await;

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

        // Alice's own desktop, which the rotation left without a relay credential, reaches
        // Carol's at the endpoint its hub heard in the project's hellos, learns of the removal,
        // and deletes its copy of the channel.
        let from = network.dials().len();
        settle_all(
            [&inviter.alice, &carol, &dave],
            "Alice purging the channel",
            || async { !holds(&inviter.alice, channel).await },
        )
        .await;
        let carol_fingerprint = fingerprint_of(&carol.device);
        assert!(
            network
                .dials_by(&inviter.alice.device, from)
                .iter()
                .any(|dial| dial.reached(&carol_fingerprint, CAROL_ENDPOINT)),
            "Alice dials Carol's desktop at the endpoint her hub heard"
        );
        assert_eq!(
            inviter
                .alice
                .device
                .count("chat_conversation_items", &rows.item)
                .await,
            0,
            "the channel's rows leave Alice's vault"
        );
    });
}

/// Bob makes Carol an admin of the channel `target` he anchors, and her desktop's offer of its
/// admin key reaches his.
async fn carol_becomes_admin(
    alice: &Person,
    bob: &Person,
    carol: &Person,
    target: (SpaceId, Digest32),
) {
    let carol_key = carol.key().public_key();
    bob.sequence(alice_signs(
        bob,
        target,
        Entry::PersonAccess(PersonAccess {
            person_key: carol_key,
            capabilities: channel_admin(),
            expires_at_ms: None,
        }),
    ))
    .await;
    settle_all(
        [alice, bob, carol],
        "Carol's offer reaching Bob's anchor",
        || async {
            admins_on(bob, target.0)
                .await
                .offered
                .contains_key(carol.id())
        },
    )
    .await;
}

/// The proof that the channel's log, as `person`'s device holds it, hands over its anchor.
async fn proof_on(person: &Person, channel: SpaceId) -> ganbaru_sync::ChildAnchorProof {
    let mut conn = acquire(&person.device.pool).await.expect("connection");
    Engine::vault()
        .child_anchor_proof(&mut conn, &person.ctx(channel))
        .await
        .expect("the channel's proof")
        .expect("the channel changed its anchor")
}

/// Bob steps down in favor of Carol and stays in the project. The project's log follows once
/// Bob's own desktop says so: Carol's claim alone waits. His leave of the channel comes after,
/// and Dave, who joins later, then reaches the channel through Carol's desktop.
#[test]
fn a_step_down_moves_the_pointer_from_the_previous_admins_desktop() {
    block_on(|| async {
        let Founded {
            relay,
            network,
            inviter,
            mut bob,
            mut carol,
            rows,
            target,
        } = a_member_founds_listening(Held::Channel, true, &[BOB_ENDPOINT]).await;
        let channel = target.0;
        let project = inviter.space();
        let charter = inviter.alice.view(project).await.charter;
        bob_admits(&mut bob, &mut carol, target, &rows).await;
        carol_becomes_admin(&inviter.alice, &bob, &carol, target).await;

        crate::service::sync_files(&bob.device.host, BOB_VAULT)
            .expect("sync files")
            .space(&channel)
            .write_step_down(&carol.key().public_key())
            .expect("ask for the step-down");
        for _ in 0..SETTLE_ROUNDS * 2 {
            if carol.view(channel).await.anchor_device_id == carol.id() {
                break;
            }
            bob.device.pass().await;
            inviter.alice.device.pass().await;
            carol.device.pass().await;
        }
        assert_eq!(carol.view(channel).await.anchor_device_id, carol.id());
        assert_eq!(pointed_at(&inviter.alice, project, channel).await, None);
        let early = repoint(
            &inviter.alice,
            &carol,
            project,
            charter,
            proof_on(&carol, channel).await,
        )
        .await;
        assert_eq!(early, Some(ProposalRejection::HandoverConflict));
        assert!(
            !crate::outbox::is_final(ProposalRejection::HandoverConflict),
            "a claim that comes too early stays queued"
        );

        settle_all(
            [&inviter.alice, &bob, &carol],
            "the project's log following Bob's step-down",
            || async {
                pointed_at(&inviter.alice, project, channel)
                    .await
                    .as_deref()
                    == Some(carol.id())
            },
        )
        .await;
        // The project's hub takes the endpoint of a channel's anchor once its log names it.
        *carol
            .device
            .host
            .0
            .listening
            .lock()
            .expect("listening lock") = vec![CAROL_ENDPOINT.to_string()];
        let bob_key = bob.key().public_key();
        assert!(bob.access(project, &bob_key).await.member);

        let mut dave = Person::new(&network, &relay, DAVE, DAVE_SEED, DAVE_VAULT).await;
        join(&inviter, &mut dave, &relay, Capabilities::COMMENT).await;
        bob_admits(&mut carol, &mut dave, target, &rows).await;

        // The exchange that brings Dave's entries also tells Bob where Carol's desktop listens.
        settle_all(
            [&inviter.alice, &bob, &carol],
            "Bob leaving the channel",
            || async { !holds(&bob, channel).await },
        )
        .await;
    });
}

/// Bob leaves the project, Carol's desktop takes the channel, and Bob is admitted again before
/// the project's log follows. His return does not hold the pointer back.
#[test]
fn a_returned_founder_does_not_keep_the_pointer_of_a_taken_channel() {
    block_on(|| async {
        let Founded {
            relay: _relay,
            network,
            inviter,
            mut bob,
            mut carol,
            rows,
            target,
        } = a_member_founds(Held::Channel, true).await;
        let channel = target.0;
        let project = inviter.space();
        let charter = inviter.alice.view(project).await.charter;
        let bob_key = bob.key().public_key();
        bob_admits(&mut bob, &mut carol, target, &rows).await;
        carol_becomes_admin(&inviter.alice, &bob, &carol, target).await;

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
        // Carol hears of the departure from the relay, so her claim waits there for Alice.
        inviter.alice.device.pass().await;
        network.set_offline(inviter.alice.id(), true);
        for _ in 0..SETTLE_ROUNDS * 2 {
            if carol.view(channel).await.anchor_device_id == carol.id() {
                break;
            }
            bob.device.pass().await;
            carol.device.pass().await;
        }
        assert_eq!(carol.view(channel).await.anchor_device_id, carol.id());
        assert_eq!(pointed_at(&inviter.alice, project, channel).await, None);
        inviter
            .alice
            .sequence(alice_signs(
                &inviter.alice,
                (project, charter),
                Entry::PersonAdmit(PersonAdmit {
                    person_key: bob_key,
                    capabilities: Capabilities::COMMENT,
                    expires_at_ms: None,
                }),
            ))
            .await;
        assert!(inviter.alice.access(project, &bob_key).await.member);
        network.set_offline(inviter.alice.id(), false);

        settle_all(
            [&inviter.alice, &bob, &carol],
            "the project's log pointing the channel at Carol's desktop",
            || async {
                pointed_at(&inviter.alice, project, channel)
                    .await
                    .as_deref()
                    == Some(carol.id())
            },
        )
        .await;
    });
}
