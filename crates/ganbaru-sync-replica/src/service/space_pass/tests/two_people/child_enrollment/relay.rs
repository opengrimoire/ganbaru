//! Child enrollment over the relay: Bob reaches Alice's anchor only through the relay both the
//! parent and the child name. His pass queues a sealed request for Alice's mailbox, her sync
//! service runs it through the gate a request over the parent's channel meets and answers with
//! a one-time checkpoint grant, and his pass imports the checkpoint through the parent's relay.
//! The import waits for the anchor to confirm it, here with a head it signs and leaves at the
//! relay.

use super::*;
use crate::quarantine::Quarantine;
use crate::service::{ChildEnrollAnswer, OutgoingChildEnroll};
use ganbaru_collaboration::{
    ChildEnrollRequest, child_checkpoint_grant_message, child_enroll_refusal_message,
    child_enroll_request_message, read_child_enroll_request,
};
use ganbaru_sync_contracts::mailbox::MailboxMessageKind;

/// How many passes of Alice's device serve one relay request: the gate, the sequencer, and the
/// upload each wait for a pass.
const SERVING_PASSES: usize = 6;
/// How long a test lets the serving passes answer one request.
const SERVING_WAIT: std::time::Duration = std::time::Duration::from_secs(600);

/// Alice and Bob as [`joined_with_folder`] leaves them, with the parent naming the relay on
/// both devices and Alice's listener answering no dial from then on.
pub(super) async fn joined_over_relay(
    network: &Network,
    relay: &TestRelay,
) -> (Inviter, Person, Issued) {
    let (inviter, bob, issued) = joined_with_folder(network, relay).await;
    let alice = &inviter.alice;
    let parent = inviter.space();
    name_relay_on(&alice.device, relay).await;
    settle_until(alice, &bob, "the parent's relay reaching Bob", || async {
        crate::relay::RelayTarget::of(&bob.view(parent).await).is_some()
    })
    .await;
    network.set_offline(inviter.alice.id(), true);
    (inviter, bob, issued)
}

/// Alice founds a child as [`found_child`] does, and her next pass names the relay on it.
async fn found_relay_child(
    inviter: &Inviter,
    relay: &TestRelay,
    membership: SpaceMembership,
) -> (SpaceId, Digest32) {
    let found = found_child(inviter, membership).await;
    let alice = &inviter.alice;
    alice.device.pass().await;
    assert_eq!(alice.view(found.0).await.server, Some(relay_server(relay)));
    found
}

/// Runs passes of both devices until Bob's sync service queues a relay request for `child`, and
/// returns it.
pub(super) async fn bob_asks(alice: &Person, bob: &Person, child: SpaceId) -> OutgoingChildEnroll {
    for _ in 0..SETTLE_ROUNDS {
        bob.device.pass().await;
        let queued = bob.device.runtime.take_child_enroll_requests();
        if let Some(outgoing) = queued
            .into_iter()
            .find(|outgoing| outgoing.request.proposal.proposal.space == child)
        {
            assert_eq!(
                outgoing.anchor,
                alice.key().public_key(),
                "the request goes to the person whose device anchors the parent"
            );
            return outgoing;
        }
        alice.device.pass().await;
    }
    panic!("Bob's pass never asked for the child over the relay");
}

/// Has Alice's sync service serve `request` while her device runs its passes.
pub(super) async fn alice_serves(
    alice: &Person,
    request: ChildEnrollRequest,
) -> Option<ChildEnrollAnswer> {
    let (served, ()) = tokio::join!(
        alice
            .device
            .runtime
            .serve_child_enrollments(vec![request], SERVING_WAIT),
        async {
            for _ in 0..SERVING_PASSES {
                alice.device.pass().await;
            }
        }
    );
    served
        .into_iter()
        .next()
        .expect("one answer per request")
        .expect("the anchor serves the request")
}

/// Carries `request` from Bob's mailbox key to Alice's mailbox and back as the collaboration
/// passes do: Alice opens it, her sync service serves it, and her answer reaches Bob's mailbox
/// and his sync service. Returns the answer Alice sent, `None` when she sent nothing.
pub(super) async fn through_mailboxes(
    alice: &mut Person,
    bob: &mut Person,
    request: &ChildEnrollRequest,
) -> Option<ChildEnrollAnswer> {
    let message = child_enroll_request_message(request, now_ms()).expect("request message");
    alice.mailbox.deliver(&bob.key(), &message).await;
    let mut answered = None;
    for delivered in alice.mailbox.collect().await {
        let Ok(opened) = read_child_enroll_request(&delivered, now_ms()) else {
            continue;
        };
        if let Some(answer) = alice_serves(alice, opened).await {
            let sender = alice.key().public_key();
            let message = match &answer {
                ChildEnrollAnswer::Grant(grant) => {
                    child_checkpoint_grant_message(grant, sender, now_ms())
                }
                ChildEnrollAnswer::NotListed(refusal) => {
                    child_enroll_refusal_message(refusal, sender, now_ms())
                }
            }
            .expect("answer message");
            bob.mailbox.deliver(&alice.key(), &message).await;
            answered = Some(answer);
        }
    }
    let runtime = &bob.device.runtime;
    for delivered in bob.mailbox.collect().await {
        match delivered.kind {
            MailboxMessageKind::ChildEnrollRefusal => {
                runtime.deliver_child_enroll_refusal(delivered)
            }
            _ => runtime.deliver_child_checkpoint_grant(delivered),
        }
        .expect("deliver the answer");
    }
    answered
}

/// Whether `answer` grants the child's checkpoint.
pub(super) fn grants(answer: Option<&ChildEnrollAnswer>) -> bool {
    matches!(answer, Some(ChildEnrollAnswer::Grant(_)))
}

/// Bob enrolls in an inheriting child through the relay alone and imports its content, a fetch
/// cut short after it spent its grant resumes through a new request, a replayed request gets no
/// second grant or enrollment, and the import confirms from the head Alice's anchor signs.
#[test]
fn a_parent_member_enrolls_in_a_child_through_the_relay_and_resumes_a_cut_grant() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let (mut inviter, mut bob, _) = joined_over_relay(&network, &relay).await;
        let (child, _) = found_relay_child(&inviter, &relay, SpaceMembership::Inherit).await;
        add_page(&inviter.alice, "page-before").await;

        let first = bob_asks(&inviter.alice, &bob, child).await;
        assert!(!holds(&bob, child).await, "a request imports nothing");
        cut::AFTER_RELAY_FETCH
            .lock()
            .expect("cut lock")
            .insert(child);
        let grant = through_mailboxes(&mut inviter.alice, &mut bob, &first.request).await;
        assert!(grants(grant.as_ref()), "a parent member gets a grant");
        assert!(child_enrolls(&inviter.alice, child, bob.id()).await);
        bob.device.pass().await;
        assert!(!holds(&bob, child).await, "the cut left no import");
        cut::AFTER_RELAY_FETCH
            .lock()
            .expect("cut lock")
            .remove(&child);

        // The spent grant is gone, so the next pass asks again and Alice answers the newer
        // request with the revision that already enrolls the device.
        let enrolled = inviter.alice.view(child).await.devices.len();
        let again = bob_asks(&inviter.alice, &bob, child).await;
        assert!(
            again.request.proposal.proposal.created_at_ms
                > first.request.proposal.proposal.created_at_ms
        );
        let regrant = through_mailboxes(&mut inviter.alice, &mut bob, &again.request).await;
        assert!(
            grants(regrant.as_ref()),
            "a resumed enrollment gets a new grant"
        );
        bob.device.pass().await;
        assert!(holds(&bob, child).await, "the relay checkpoint is imported");
        assert!(
            joining(&bob, child).await,
            "the import waits for the anchor"
        );
        assert_eq!(bob.device.count("notes_pages", "page-before").await, 1);

        let replayed = through_mailboxes(&mut inviter.alice, &mut bob, &again.request).await;
        assert!(
            replayed.is_none(),
            "a replayed request gets no second grant"
        );
        assert_eq!(
            inviter.alice.view(child).await.devices.len(),
            enrolled,
            "a replay enrolls nothing new"
        );

        // Alice's listener stays silent: her signed head confirms the import.
        let alice = &inviter.alice;
        add_page(alice, "page-after").await;
        settle_until(alice, &bob, "the confirmed child reaching Bob", || async {
            !joining(&bob, child).await && bob.device.count("notes_pages", "page-after").await == 1
        })
        .await;
    });
}

/// A child with its own member list tells Bob over the relay only that it does not list him, and
/// enrolls his device once Alice lists him.
#[test]
fn a_restricted_child_grants_over_the_relay_only_a_listed_member() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let (mut inviter, mut bob, _) = joined_over_relay(&network, &relay).await;
        let target = found_relay_child(&inviter, &relay, SpaceMembership::Explicit).await;
        let child = target.0;
        add_page(&inviter.alice, "page-private").await;

        let unlisted = bob_asks(&inviter.alice, &bob, child).await;
        let refused = through_mailboxes(&mut inviter.alice, &mut bob, &unlisted.request).await;
        let Some(ChildEnrollAnswer::NotListed(refusal)) = refused else {
            panic!("an unlisted member is told so: {refused:?}");
        };
        assert_eq!(
            (refusal.parent, refusal.child, refusal.device_key),
            (inviter.space(), child, bob.device_key().public_key())
        );
        for _ in 0..2 {
            bob.device.pass().await;
        }
        assert!(!holds(&bob, child).await);
        assert!(!stores(&bob, child), "Bob keeps no files of the child");
        assert!(!child_enrolls(&inviter.alice, child, bob.id()).await);

        let editing = capabilities(&[Capabilities::EDIT_NOTES, Capabilities::COMMENT]);
        admit_bob(&inviter.alice, &bob, target, editing).await;
        let listed = bob_asks(&inviter.alice, &bob, child).await;
        let grant = through_mailboxes(&mut inviter.alice, &mut bob, &listed.request).await;
        assert!(grants(grant.as_ref()), "a listed member gets a grant");
        bob.device.pass().await;
        assert!(holds(&bob, child).await);
        assert_eq!(bob.device.count("notes_pages", "page-private").await, 1);
    });
}

/// Marks Bob's device held for data in `space` on Alice's device, as a frozen contest leaves it,
/// or clears the mark.
async fn set_held(alice: &Person, bob: &Person, space: SpaceId, held: bool) {
    let mut conn = acquire(&alice.device.pool).await.expect("connection");
    sqlx::query("UPDATE sync_devices SET held = ? WHERE space_id = ? AND device_id = ?")
        .bind(i64::from(held))
        .bind(space.as_bytes().as_slice())
        .bind(bob.id())
        .execute(&mut *conn)
        .await
        .expect("mark the device held");
}

/// Whether Bob's device is marked held in `space` on Alice's device.
async fn is_held(alice: &Person, bob: &Person, space: SpaceId) -> bool {
    let mut conn = acquire(&alice.device.pool).await.expect("connection");
    let held: i64 =
        sqlx::query_scalar("SELECT held FROM sync_devices WHERE space_id = ? AND device_id = ?")
            .bind(space.as_bytes().as_slice())
            .bind(bob.id())
            .fetch_one(&mut *conn)
            .await
            .expect("read the held mark");
    held != 0
}

/// Whether the collaboration pass on Alice's device lets `request` through to her sync service.
async fn vouched(alice: &Person, request: &ChildEnrollRequest) -> bool {
    crate::service::anchors_parent_member(&alice.device.pool, alice.id(), request)
        .await
        .expect("check the request")
}

/// `proposal` signed again by `author` with a creation time `shift_ms` later.
fn shifted(proposal: &SignedProposal, author: &DeviceKeyPair, shift_ms: i64) -> SignedProposal {
    sign_device_proposal(
        &Proposal {
            created_at_ms: proposal.proposal.created_at_ms + shift_ms,
            ..proposal.proposal.clone()
        },
        author,
    )
    .expect("sign the proposal")
}

/// The anchor spaces the requests it serves for one child and device by its own clock, so a
/// device that dates a second request later gets no second checkpoint upload, and a request
/// dated outside the mailbox window gets nothing.
#[test]
fn the_anchor_spaces_relay_child_requests_by_its_own_clock() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let (mut inviter, mut bob, _) = joined_over_relay(&network, &relay).await;
        let parent = inviter.space();
        let target = found_relay_child(&inviter, &relay, SpaceMembership::Inherit).await;
        let person = bob.key();
        let device = bob.device_key();
        let request = |proposal| ChildEnrollRequest { parent, proposal };

        let future = enrollment(&bob, &bob.device, &person, &device, target);
        let future = shifted(&future, &device, 30 * 24 * 60 * 60 * 1000);
        assert!(
            through_mailboxes(&mut inviter.alice, &mut bob, &request(future))
                .await
                .is_none(),
            "a request dated past the mailbox window"
        );
        assert!(!child_enrolls(&inviter.alice, target.0, bob.id()).await);

        inviter
            .alice
            .device
            .runtime
            .set_child_request_spacing(std::time::Duration::from_secs(60));
        let first = enrollment(&bob, &bob.device, &person, &device, target);
        let later = shifted(&first, &device, 120_000);
        let served = through_mailboxes(&mut inviter.alice, &mut bob, &request(first)).await;
        assert!(grants(served.as_ref()), "the first request is served");
        assert!(
            through_mailboxes(&mut inviter.alice, &mut bob, &request(later))
                .await
                .is_none(),
            "a request spaced only by its creation time is not served again"
        );
    });
}

/// The anchor answers nothing over the relay to a request the parent's log does not vouch for
/// or that it must not serve: a forged person signature, an author other than the certified
/// device, a quarantined device, a device held in a contest, a parent Alice holds no log of,
/// and any request once Alice removed Bob from the parent, which her collaboration pass also
/// drops before serving.
#[test]
fn the_anchor_refuses_relay_child_enrollments_the_parent_does_not_vouch_for() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let (mut inviter, mut bob, issued) = joined_over_relay(&network, &relay).await;
        let parent = inviter.space();
        let target = found_relay_child(&inviter, &relay, SpaceMembership::Inherit).await;
        let person = bob.key();
        let device = bob.device_key();
        let request = |proposal| ChildEnrollRequest { parent, proposal };

        let mut forged = enrollment(&bob, &bob.device, &person, &device, target);
        let Entry::PersonDevice(entry) = &mut forged.proposal.entry else {
            unreachable!("a person device entry");
        };
        entry.certificate.certificate.issued_at_ms += 1;
        let encoded = forged.encode();
        let unsigned = &encoded[..encoded.len() - forged.signature.len()];
        forged.signature = device.sign(DEVICE_PROPOSAL_DOMAIN, unsigned);
        assert!(
            through_mailboxes(&mut inviter.alice, &mut bob, &request(forged))
                .await
                .is_none(),
            "a forged person signature"
        );

        let wrong_author = enrollment(
            &bob,
            &bob.device,
            &person,
            &bob.device_key_of(&bob.laptop),
            target,
        );
        assert!(
            through_mailboxes(&mut inviter.alice, &mut bob, &request(wrong_author))
                .await
                .is_none(),
            "an author other than the certified device"
        );
        assert!(!child_enrolls(&inviter.alice, target.0, bob.id()).await);

        let quarantine = crate::service::sync_files(&inviter.alice.device.host, ALICE_VAULT)
            .expect("sync files")
            .quarantine_path();
        let mut quarantined = Quarantine::load(&quarantine).expect("Alice's quarantine");
        quarantined.add(bob.id()).expect("quarantine Bob's device");
        let held = enrollment(&bob, &bob.device, &person, &device, target);
        assert!(
            through_mailboxes(&mut inviter.alice, &mut bob, &request(held))
                .await
                .is_none(),
            "a quarantined device"
        );
        quarantined.lift(bob.id()).expect("lift the quarantine");
        assert!(
            !Quarantine::load(&quarantine)
                .expect("Alice's quarantine")
                .contains(bob.id()),
            "the quarantine is lifted"
        );

        set_held(&inviter.alice, &bob, parent, true).await;
        let contested = enrollment(&bob, &bob.device, &person, &device, target);
        assert!(
            through_mailboxes(&mut inviter.alice, &mut bob, &request(contested))
                .await
                .is_none(),
            "a device held in a contest"
        );
        set_held(&inviter.alice, &bob, parent, false).await;
        assert!(
            !is_held(&inviter.alice, &bob, parent).await,
            "the hold is lifted"
        );

        // Bob's personal space is a parent Alice holds no log of.
        let elsewhere = ChildEnrollRequest {
            parent: SpaceId::personal(BOB_VAULT),
            proposal: enrollment(&bob, &bob.device, &person, &device, target),
        };
        assert!(!vouched(&inviter.alice, &elsewhere).await);
        assert!(
            through_mailboxes(&mut inviter.alice, &mut bob, &elsewhere)
                .await
                .is_none(),
            "a parent Alice holds no log of"
        );
        assert!(!child_enrolls(&inviter.alice, target.0, bob.id()).await);

        let member = request(enrollment(&bob, &bob.device, &person, &device, target));
        assert!(
            vouched(&inviter.alice, &member).await,
            "the collaboration pass lets a parent member's request through"
        );
        let charter = issued.invitation.invitation.charter_digest();
        remove_bob(&inviter.alice, &bob, (parent, charter)).await;
        let removed = enrollment(&bob, &bob.device, &person, &device, target);
        assert!(
            !vouched(&inviter.alice, &request(removed.clone())).await,
            "the collaboration pass drops a request once Bob is no parent member"
        );
        assert!(
            through_mailboxes(&mut inviter.alice, &mut bob, &request(removed))
                .await
                .is_none(),
            "a device the parent removed"
        );
        assert!(!child_enrolls(&inviter.alice, target.0, bob.id()).await);
        for _ in 0..2 {
            bob.device.pass().await;
        }
        assert!(!holds(&bob, target.0).await);
    });
}
