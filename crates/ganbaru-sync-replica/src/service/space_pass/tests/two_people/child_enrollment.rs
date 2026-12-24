//! A parent member's device enrolling in the child spaces the parent binds: Bob, joined to
//! Alice's shared project, asks her anchor over the project's channel to enroll his device in a
//! child space rooted at a notes folder of the project, fetches the child's checkpoint without
//! an invitation, imports it, and confirms. The anchor's gate refuses whatever the parent's log
//! does not vouch for, and a child with its own member list gives a person it does not list
//! nothing.

use super::*;
use crate::service::space_pass::child_enrollment::cut;
use crate::wire::proposed_from_wire;
use ganbaru_collaboration::{InvitationId, JoinRecord};
use ganbaru_sync_contracts::ids::ID_BYTES;
use ganbaru_sync_contracts::signing::DEVICE_PROPOSAL_DOMAIN;
use ganbaru_sync_contracts::{
    DeviceKeyPair, Digest32, PersonAdmit, PersonDevice, ScopeRoot, SpaceMembership, tls_fingerprint,
};
use ganbaru_sync_network::protocol::encode_sync_proposal;

mod adopted;
#[cfg(desktop)]
mod companion;
#[cfg(desktop)]
mod private_channel;
mod relay;

const FOLDER: &str = "folder-child";

/// Alice and Bob, with Bob joined to Alice's shared project and a notes folder of the project
/// on both devices.
async fn joined_with_folder(network: &Network, relay: &TestRelay) -> (Inviter, Person, Issued) {
    let inviter = Inviter::new(network, relay).await;
    let mut bob = Person::new(network, relay, BOB, BOB_SEED, BOB_VAULT).await;
    let issued = join_with_folder(&inviter, &mut bob, relay).await;
    (inviter, bob, issued)
}

/// Bob joins Alice's shared project, and a notes folder of the project reaches his device.
async fn join_with_folder(inviter: &Inviter, bob: &mut Person, relay: &TestRelay) -> Issued {
    let editing = capabilities(&[Capabilities::EDIT_NOTES, Capabilities::COMMENT]);
    let issued = join(inviter, bob, relay, editing).await;
    sqlx::query(
        "INSERT INTO notes_folders (id, project_id, name, created_time, last_edited_time)
         VALUES (?1, 'shared', ?1, ?2, ?2)",
    )
    .bind(FOLDER)
    .bind(TIMESTAMP)
    .execute(&inviter.alice.device.pool)
    .await
    .expect("insert a notes folder");
    settle_until(&inviter.alice, bob, "the folder reaching Bob", || async {
        bob.device.count("notes_folders", FOLDER).await == 1
    })
    .await;
    issued
}

/// Alice founds a child of her shared project rooted at [`FOLDER`] with `membership` and
/// returns the child and the digest of its charter.
async fn found_child(inviter: &Inviter, membership: SpaceMembership) -> (SpaceId, Digest32) {
    let alice = &inviter.alice;
    let answer = alice
        .device
        .runtime
        .request_child_space(
            ScopeRoot {
                kind: ScopeKind::NotesFolder,
                key: ganbaru_sync_contracts::RowKey::new(FOLDER).expect("row key"),
            },
            inviter.space(),
            membership,
            ChildSpaces::released(),
        )
        .expect("request a child space");
    alice.device.pass().await;
    let charter = answer
        .await
        .expect("founding answered")
        .expect("found the child space");
    (charter.charter.space, charter.hash())
}

/// A notes page in [`FOLDER`] on Alice's device.
async fn add_page(alice: &Person, id: &str) {
    sqlx::query(
        "INSERT INTO notes_pages (id, parent_type, title, folder_id, created_time, last_edited_time)
         VALUES (?1, 'workspace', ?1, ?2, ?3, ?3)",
    )
    .bind(id)
    .bind(FOLDER)
    .bind(TIMESTAMP)
    .execute(&alice.device.pool)
    .await
    .expect("insert a notes page");
}

/// A `PersonDevice` proposal for `child` certifying `holder`, one of Bob's devices, under the
/// person key `person`, with Bob's TLS proof of `holder` and signed by `author`.
fn enrollment(
    bob: &Person,
    holder: &Device,
    person: &PersonKeyPair,
    author: &DeviceKeyPair,
    (child, charter): (SpaceId, Digest32),
) -> SignedProposal {
    let device = bob.device_key_of(holder);
    let keys = holder.host.key_store().expect("key store");
    let encryption = ensure_encryption_key(keys.as_ref(), bob.vault_id).expect("encryption key");
    let (_, tls) = holder.host.pairing().identity().expect("TLS identity");
    let certificate = sign_device_certificate(
        &DeviceCertificate {
            person_key: person.public_key(),
            device_id: holder.host.0.device_id.clone(),
            device_key: device.public_key(),
            tls_fingerprint: tls_fingerprint(tls.certificate.as_ref()),
            encryption_key: encryption.public_key(),
            device_kind: DeviceKind::Desktop,
            issued_at_ms: now_ms(),
        },
        person,
    )
    .expect("sign the certificate");
    let entry = PersonDevice::prove(
        certificate,
        tls.certificate.to_vec(),
        tls.private_key.secret_der(),
    )
    .expect("prove the certificate");
    sign_device_proposal(
        &Proposal {
            space: child,
            charter,
            author: AdminPublicKey::from_bytes(*author.public_key().as_bytes()),
            created_at_ms: now_ms(),
            entry: Entry::PersonDevice(entry),
        },
        author,
    )
    .expect("sign the proposal")
}

/// Sends `message` from `from` to the member listener of `to` and returns the answer.
async fn ask(
    network: &Network,
    from: &Device,
    to: &Device,
    message: ControlMessage,
) -> ControlMessage {
    network
        .dialer()
        .member(&from.host.pairing(), &[], &fingerprint_of(to), message)
        .await
        .expect("the listener answers")
}

/// Sends the child enrollment `proposal` from `from` over the parent `parent` to Alice's
/// listener. A refused request is `Err` with its code.
async fn ask_enroll(
    network: &Network,
    from: &Device,
    alice: &Person,
    parent: SpaceId,
    proposal: &SignedProposal,
) -> Result<Result<u64, ProposalRejection>, String> {
    let answer = ask(
        network,
        from,
        &alice.device,
        ControlMessage::SyncChildEnroll {
            protocol_version: protocol::PROTOCOL_VERSION,
            space_id: parent.to_hex(),
            device_id: from.host.0.device_id.clone(),
            proposal: encode_sync_proposal(proposal),
        },
    )
    .await;
    match answer {
        ControlMessage::SyncProposed {
            revision,
            rejection,
        } => Ok(proposed_from_wire(revision, rejection).expect("one outcome")),
        ControlMessage::Error { code, .. } => Err(code),
        other => panic!("unexpected answer to a child enrollment: {other:?}"),
    }
}

/// Whether Alice's selected log of `child` enrolls `device_id`.
async fn child_enrolls(alice: &Person, child: SpaceId, device_id: &str) -> bool {
    alice
        .view(child)
        .await
        .devices
        .iter()
        .any(|device| device.device_id == device_id && device.removed_revision.is_none())
}

/// Runs passes of Alice until her log of the inheriting `child` lists Bob.
async fn inherit_bob(alice: &Person, bob: &Person, child: SpaceId) {
    let person = bob.key().public_key();
    for _ in 0..SETTLE_ROUNDS {
        if alice.access(child, &person).await.member {
            return;
        }
        alice.device.pass().await;
    }
    panic!(
        "the child never listed Bob: {:?}",
        alice.device.runtime.space_statuses()
    );
}

/// Whether Bob's import of `child` still waits for its confirmation.
async fn joining(bob: &Person, child: SpaceId) -> bool {
    let mut conn = acquire(&bob.device.pool).await.expect("connection");
    Engine::vault()
        .joining_head(&mut conn, child)
        .await
        .expect("joining head")
        .is_some()
}

/// Whether Bob's vault files keep anything of `child`.
fn stores(bob: &Person, child: SpaceId) -> bool {
    bob.device
        .host
        .sync_files(BOB_VAULT)
        .expect("sync files")
        .stored_spaces()
        .expect("stored spaces")
        .contains(&child)
}

/// Bob's pass enrolls his device in an inheriting child, fetches the checkpoint, imports it,
/// and confirms, with a cut after the enrollment and one after the import each resuming on a
/// later pass from what the vault holds. A replayed enrollment answers with the revision that
/// enrolled the device, and once Alice removes Bob from the parent his device gets no child
/// checkpoint.
#[test]
fn a_parent_member_enrolls_in_an_inherit_child_and_resumes_each_cut() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let (inviter, bob, issued) = joined_with_folder(&network, &relay).await;
        let alice = &inviter.alice;
        let parent = inviter.space();
        let (child, charter) = found_child(&inviter, SpaceMembership::Inherit).await;
        add_page(alice, "page-before").await;

        cut::AFTER_ENROLL.lock().expect("cut lock").insert(child);
        settle_until(
            alice,
            &bob,
            "Bob's device enrolling in the child",
            || async { child_enrolls(alice, child, bob.id()).await },
        )
        .await;
        for _ in 0..2 {
            bob.device.pass().await;
            alice.device.pass().await;
        }
        assert!(!holds(&bob, child).await, "the cut left no import");
        cut::AFTER_ENROLL.lock().expect("cut lock").remove(&child);

        cut::DURING_FETCH.lock().expect("cut lock").insert(child);
        bob.device.pass().await;
        assert!(
            !cut::DURING_FETCH.lock().expect("cut lock").contains(&child),
            "the fetch reached the anchor and was cut"
        );
        assert!(!holds(&bob, child).await, "a cut fetch imports nothing");

        cut::AFTER_IMPORT.lock().expect("cut lock").insert(child);
        settle_until(alice, &bob, "Bob importing the child", || async {
            holds(&bob, child).await
        })
        .await;
        assert!(
            joining(&bob, child).await,
            "the cut left the join unconfirmed"
        );
        cut::AFTER_IMPORT.lock().expect("cut lock").remove(&child);

        add_page(alice, "page-after").await;
        settle_until(alice, &bob, "the child's pages reaching Bob", || async {
            !joining(&bob, child).await
                && bob.device.count("notes_pages", "page-before").await == 1
                && bob.device.count("notes_pages", "page-after").await == 1
        })
        .await;

        let revision = alice
            .view(child)
            .await
            .devices
            .iter()
            .find(|device| device.device_id == bob.id())
            .expect("the child enrolls Bob")
            .enrolled_revision;
        let enrolled = alice.view(child).await.devices.len();
        let replay = enrollment(
            &bob,
            &bob.device,
            &bob.key(),
            &bob.device_key(),
            (child, charter),
        );
        for _ in 0..2 {
            assert_eq!(
                ask_enroll(&network, &bob.device, alice, parent, &replay).await,
                Ok(Ok(revision)),
                "a replay answers with the enrolling revision"
            );
        }
        assert_eq!(
            alice.view(child).await.devices.len(),
            enrolled,
            "a replay enrolls nothing new"
        );

        let device = alice.device_key();
        let remove = sign_device_proposal(
            &Proposal {
                space: parent,
                charter: issued.invitation.invitation.charter_digest(),
                author: AdminPublicKey::from_bytes(*device.public_key().as_bytes()),
                created_at_ms: now_ms(),
                entry: Entry::PersonRemove(PersonRemove {
                    person_key: bob.key().public_key(),
                }),
            },
            &device,
        )
        .expect("sign person removal");
        alice.sequence(remove).await;
        let answer = ask(
            &network,
            &bob.device,
            &alice.device,
            ControlMessage::SyncCheckpointGet {
                protocol_version: protocol::PROTOCOL_VERSION,
                space_id: child.to_hex(),
                device_id: bob.id().to_string(),
                offset: 0,
            },
        )
        .await;
        assert!(
            matches!(&answer, ControlMessage::Error { code, .. } if code == "member_removed"),
            "a device the parent removed gets no child checkpoint: {answer:?}"
        );
        let refused = ask_enroll(&network, &bob.device, alice, parent, &replay).await;
        assert_eq!(
            refused,
            Err("member_removed".to_string()),
            "a removed person's device is refused over the parent"
        );
    });
}

/// Stores a lapsed invitation of Bob's device to `child`.
async fn lapse_invitation(bob: &Person, (child, charter): (SpaceId, Digest32)) {
    let record = JoinRecord {
        invitation: InvitationId::generate().expect("invitation id"),
        device: bob.id().to_string(),
        space: child,
        charter,
        scope: None,
        enroll_by_ms: 0,
        status: JoinStatus::Ended(JoinEnd::Lapsed),
    };
    let mut records = bob.records().await;
    records.joins.insert(record.invitation, record);
    bob.save(&records).await;
}

/// Sets the charter that the binds of `child` on Bob's device name.
async fn name_bound_charter(bob: &Person, child: SpaceId, charter: Option<Digest32>) {
    let updated = sqlx::query("UPDATE sync_binds SET charter_digest = ? WHERE child_space_id = ?")
        .bind(charter.map(|digest| digest.to_vec()))
        .bind(child.as_bytes().as_slice())
        .execute(&bob.device.pool)
        .await
        .expect("update the bind");
    assert_eq!(updated.rows_affected(), 1);
}

/// Whether Bob's device treats its join of `child` as ended.
async fn join_ended(bob: &Person, child: SpaceId) -> bool {
    crate::service::join::load_ended_spaces(
        &bob.device.pool,
        &Engine::vault(),
        bob.vault_id,
        bob.id(),
    )
    .await
    .expect("ended spaces")
    .contains(&child)
}

/// A lapsed direct invitation to a child says nothing about the access the parent gives: Bob's
/// device still enrolls through the project, keeps the child, and receives its pages.
#[test]
fn a_lapsed_invitation_does_not_stop_an_enrollment_through_the_project() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let (inviter, bob, _) = joined_with_folder(&network, &relay).await;
        let alice = &inviter.alice;
        let target = found_child(&inviter, SpaceMembership::Inherit).await;
        let child = target.0;
        lapse_invitation(&bob, target).await;
        assert!(join_ended(&bob, child).await, "the child is not held yet");

        cut::AFTER_IMPORT.lock().expect("cut lock").insert(child);
        settle_until(alice, &bob, "Bob importing the child", || async {
            holds(&bob, child).await
        })
        .await;
        cut::AFTER_IMPORT.lock().expect("cut lock").remove(&child);
        assert!(joining(&bob, child).await);
        assert!(!join_ended(&bob, child).await);
        // Without the project's bind, the unconfirmed copy stays ended until it is purged.
        name_bound_charter(&bob, child, None).await;
        assert!(join_ended(&bob, child).await);
        name_bound_charter(&bob, child, Some(target.1)).await;
        assert!(!join_ended(&bob, child).await);

        add_page(alice, "page-through-project").await;
        settle_until(alice, &bob, "the child's page reaching Bob", || async {
            !joining(&bob, child).await
                && bob
                    .device
                    .count("notes_pages", "page-through-project")
                    .await
                    == 1
        })
        .await;
        // The invitation that lapses while the child is held changes nothing either.
        lapse_invitation(&bob, target).await;
        add_page(alice, "page-after-the-lapse").await;
        settle_until(alice, &bob, "a later page reaching Bob", || async {
            bob.device
                .count("notes_pages", "page-after-the-lapse")
                .await
                == 1
        })
        .await;
        assert!(holds(&bob, child).await);
        assert_eq!(
            bob.device
                .count("notes_pages", "page-through-project")
                .await,
            1
        );
    });
}

/// A child with its own member list that does not list Bob gives him nothing: the anchor
/// refuses his enrollment as not listed, and his device holds no charter, rows, or key of the
/// child however many passes run.
#[test]
fn a_restricted_child_gives_a_member_it_does_not_list_nothing() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let (inviter, bob, _) = joined_with_folder(&network, &relay).await;
        let alice = &inviter.alice;
        let (child, charter) = found_child(&inviter, SpaceMembership::Explicit).await;
        add_page(alice, "page-private").await;
        for _ in 0..SETTLE_ROUNDS {
            bob.device.pass().await;
            alice.device.pass().await;
        }
        assert!(!holds(&bob, child).await);
        assert!(!stores(&bob, child), "Bob keeps no files of the child");
        assert_eq!(bob.device.count("notes_pages", "page-private").await, 0);
        assert!(!child_enrolls(alice, child, bob.id()).await);
        let proposal = enrollment(
            &bob,
            &bob.device,
            &bob.key(),
            &bob.device_key(),
            (child, charter),
        );
        assert_eq!(
            ask_enroll(&network, &bob.device, alice, inviter.space(), &proposal).await,
            Ok(Err(ProposalRejection::NotListed))
        );
        assert!(!child_enrolls(alice, child, bob.id()).await);
    });
}

/// The anchor refuses a child enrollment the parent's log does not vouch for, each with its
/// own answer, and sequences none of them: a person the parent does not hold, a device the
/// parent does not enroll, a forged person signature, a certificate for another device, an
/// author other than the certified device, and a child the parent's log does not bind.
#[test]
fn the_anchor_refuses_child_enrollments_the_parent_does_not_vouch_for() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let (inviter, bob, _) = joined_with_folder(&network, &relay).await;
        let alice = &inviter.alice;
        let parent = inviter.space();
        let target = found_child(&inviter, SpaceMembership::Inherit).await;
        inherit_bob(alice, &bob, target.0).await;
        // No pass of Bob runs, so the gate is driven by hand alone.
        let person = bob.key();
        let device = bob.device_key();

        let stranger = PersonKeyPair::from_seed(&[99; 32]).expect("stranger seed");
        let theirs = enrollment(&bob, &bob.device, &stranger, &device, target);
        assert_eq!(
            ask_enroll(&network, &bob.device, alice, parent, &theirs).await,
            Ok(Err(ProposalRejection::NotParentMember)),
            "a person the parent does not hold"
        );

        let laptop = enrollment(
            &bob,
            &bob.laptop,
            &person,
            &bob.device_key_of(&bob.laptop),
            target,
        );
        assert_eq!(
            ask_enroll(&network, &bob.device, alice, parent, &laptop).await,
            Ok(Err(ProposalRejection::NotOwnDevice)),
            "a certificate for another device"
        );
        assert_eq!(
            ask_enroll(&network, &bob.laptop, alice, parent, &laptop).await,
            Err("member_unknown".to_string()),
            "a device the parent does not enroll"
        );

        let wrong_author = enrollment(
            &bob,
            &bob.device,
            &person,
            &bob.device_key_of(&bob.laptop),
            target,
        );
        assert_eq!(
            ask_enroll(&network, &bob.device, alice, parent, &wrong_author).await,
            Ok(Err(ProposalRejection::AuthorNotDevice)),
            "an author other than the certified device"
        );

        let mut forged = enrollment(&bob, &bob.device, &person, &device, target);
        let Entry::PersonDevice(entry) = &mut forged.proposal.entry else {
            unreachable!("a person device entry");
        };
        entry.certificate.certificate.issued_at_ms += 1;
        // The device key signs the altered proposal, so only the person signature is forged.
        let encoded = forged.encode();
        let unsigned = &encoded[..encoded.len() - forged.signature.len()];
        forged.signature = device.sign(DEVICE_PROPOSAL_DOMAIN, unsigned);
        let refused = ask_enroll(&network, &bob.device, alice, parent, &forged).await;
        assert_eq!(
            refused,
            Err("invalid_sync_request".to_string()),
            "a forged person signature"
        );

        let unbound = SpaceId::from_slice(&[7; ID_BYTES]).expect("space id");
        for space in [unbound, parent] {
            let proposal = enrollment(&bob, &bob.device, &person, &device, (space, target.1));
            assert_eq!(
                ask_enroll(&network, &bob.device, alice, parent, &proposal).await,
                Ok(Err(ProposalRejection::ChildNotBound)),
                "a child the parent's log does not bind"
            );
        }
        assert!(!child_enrolls(alice, target.0, bob.id()).await);
        assert!(!child_enrolls(alice, target.0, bob.laptop.id()).await);

        // The same manual device signature over an unaltered proposal is accepted, so the
        // forged case above fails on the person signature alone.
        let mut resigned = enrollment(&bob, &bob.device, &person, &device, target);
        let encoded = resigned.encode();
        let unsigned = &encoded[..encoded.len() - resigned.signature.len()];
        resigned.signature = device.sign(DEVICE_PROPOSAL_DOMAIN, unsigned);
        let accepted = ask_enroll(&network, &bob.device, alice, parent, &resigned).await;
        assert!(
            matches!(accepted, Ok(Ok(_))),
            "an unaltered proposal under the manual signature: {accepted:?}"
        );
        assert!(child_enrolls(alice, target.0, bob.id()).await);
    });
}

/// `entry` for `space` under the charter `charter`, signed with Alice's device key.
fn alice_signs(
    alice: &Person,
    (space, charter): (SpaceId, Digest32),
    entry: Entry,
) -> SignedProposal {
    let device = alice.device_key();
    sign_device_proposal(
        &Proposal {
            space,
            charter,
            author: AdminPublicKey::from_bytes(*device.public_key().as_bytes()),
            created_at_ms: now_ms(),
            entry,
        },
        &device,
    )
    .expect("sign the proposal")
}

/// Alice removes Bob from the parent `parent` under the charter `charter`.
async fn remove_bob(alice: &Person, bob: &Person, parent: (SpaceId, Digest32)) {
    let entry = Entry::PersonRemove(PersonRemove {
        person_key: bob.key().public_key(),
    });
    alice.sequence(alice_signs(alice, parent, entry)).await;
}

/// Alice grants Bob `capabilities` directly in `space`.
async fn admit_bob(
    alice: &Person,
    bob: &Person,
    space: (SpaceId, Digest32),
    capabilities: Capabilities,
) {
    let entry = Entry::PersonAdmit(PersonAdmit {
        person_key: bob.key().public_key(),
        capabilities,
        expires_at_ms: None,
    });
    alice.sequence(alice_signs(alice, space, entry)).await;
}

/// Whether Alice's selected log of `child` removed `device_id`.
async fn child_removed(alice: &Person, child: SpaceId, device_id: &str) -> bool {
    alice
        .view(child)
        .await
        .devices
        .iter()
        .any(|device| device.device_id == device_id && device.removed_revision.is_some())
}

/// Once Alice removes Bob from the parent, his device leaves the log of the inheriting child it
/// enrolled in, the child's key rotates past the removal, and a page added later never reaches
/// him.
#[test]
fn a_parent_removal_takes_the_device_out_of_the_child_and_rotates_its_key() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let (inviter, bob, issued) = joined_with_folder(&network, &relay).await;
        let alice = &inviter.alice;
        let parent = (
            inviter.space(),
            issued.invitation.invitation.charter_digest(),
        );
        let (child, _) = found_child(&inviter, SpaceMembership::Inherit).await;
        add_page(alice, "page-shared").await;
        settle_until(alice, &bob, "the child's page reaching Bob", || async {
            child_enrolls(alice, child, bob.id()).await
                && !joining(&bob, child).await
                && bob.device.count("notes_pages", "page-shared").await == 1
        })
        .await;
        let epoch = alice.view(child).await.key_epoch;

        remove_bob(alice, &bob, parent).await;
        settle_until(alice, &bob, "the child rotating past Bob", || async {
            let view = alice.view(child).await;
            child_removed(alice, child, bob.id()).await
                && view.pending_removal.is_none()
                && view.key_epoch > epoch
        })
        .await;
        assert!(!alice.access(child, &bob.key().public_key()).await.member);

        add_page(alice, "page-late").await;
        for _ in 0..SETTLE_ROUNDS {
            bob.device.pass().await;
            alice.device.pass().await;
        }
        assert_eq!(
            bob.device.count("notes_pages", "page-late").await,
            0,
            "a page after the removal never reaches Bob"
        );
    });
}

/// A child with its own member list that lists Bob enrolls his device and delivers its pages,
/// and once Alice removes Bob from the parent his grant in the child ends too, so admitting him
/// to the parent again gives him nothing of the child.
#[test]
fn a_listed_member_enrolls_in_a_restricted_child_until_the_parent_removes_them() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let (inviter, bob, issued) = joined_with_folder(&network, &relay).await;
        let alice = &inviter.alice;
        let parent = (
            inviter.space(),
            issued.invitation.invitation.charter_digest(),
        );
        let target = found_child(&inviter, SpaceMembership::Explicit).await;
        let child = target.0;
        let editing = capabilities(&[Capabilities::EDIT_NOTES, Capabilities::COMMENT]);
        admit_bob(alice, &bob, target, editing).await;
        add_page(alice, "page-listed").await;
        settle_until(
            alice,
            &bob,
            "the restricted child's page reaching Bob",
            || async {
                child_enrolls(alice, child, bob.id()).await
                    && !joining(&bob, child).await
                    && bob.device.count("notes_pages", "page-listed").await == 1
            },
        )
        .await;
        let bob_key = bob.key().public_key();
        assert!(alice.access(child, &bob_key).await.member);

        remove_bob(alice, &bob, parent).await;
        settle_until(alice, &bob, "the child ending Bob's grant", || async {
            !alice.access(child, &bob_key).await.member
                && child_removed(alice, child, bob.id()).await
                && alice.view(child).await.pending_removal.is_none()
        })
        .await;

        admit_bob(alice, &bob, parent, editing).await;
        for _ in 0..SETTLE_ROUNDS {
            bob.device.pass().await;
            alice.device.pass().await;
        }
        assert!(alice.access(parent.0, &bob_key).await.member);
        assert!(
            !alice.access(child, &bob_key).await.member,
            "a new parent grant does not restore the private child"
        );
    });
}

/// Once Alice narrows Bob in the parent, the anchor's passes leave his direct grant in a
/// restricted folder as she set it there, since a folder may raise a person above the parent.
#[test]
fn a_parent_narrowing_keeps_a_listed_member_of_a_restricted_folder() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let (inviter, bob, issued) = joined_with_folder(&network, &relay).await;
        let alice = &inviter.alice;
        let parent = (
            inviter.space(),
            issued.invitation.invitation.charter_digest(),
        );
        let target = found_child(&inviter, SpaceMembership::Explicit).await;
        let child = target.0;
        let editing = capabilities(&[Capabilities::EDIT_NOTES, Capabilities::COMMENT]);
        admit_bob(alice, &bob, target, editing).await;
        settle_until(
            alice,
            &bob,
            "Bob enrolled in the restricted child",
            || async { child_enrolls(alice, child, bob.id()).await && !joining(&bob, child).await },
        )
        .await;
        let bob_key = bob.key().public_key();
        assert_eq!(alice.access(child, &bob_key).await.capabilities, editing);

        let entry = Entry::PersonAccess(ganbaru_sync_contracts::PersonAccess {
            person_key: bob_key,
            capabilities: Capabilities::COMMENT,
            expires_at_ms: None,
        });
        alice.sequence(alice_signs(alice, parent, entry)).await;
        settle_until(alice, &bob, "the parent narrowing Bob's grant", || async {
            alice.access(parent.0, &bob_key).await.capabilities == Capabilities::COMMENT
        })
        .await;
        for _ in 0..SETTLE_ROUNDS {
            alice.device.pass().await;
            bob.device.pass().await;
        }
        let kept = alice.access(child, &bob_key).await;
        assert!(kept.member);
        assert_eq!(kept.capabilities, editing, "the folder keeps Bob's grant");
    });
}

/// A child of a child enrolls Bob's device through the child it sits in, and delivers its rows.
#[test]
fn a_member_enrolls_in_a_child_nested_two_levels_down() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let (inviter, bob, _) = joined_with_folder(&network, &relay).await;
        let alice = &inviter.alice;
        let (child, _) = found_child(&inviter, SpaceMembership::Inherit).await;
        add_page(alice, "page-root").await;
        settle_until(alice, &bob, "Bob holding the child", || async {
            child_enrolls(alice, child, bob.id()).await && !joining(&bob, child).await
        })
        .await;

        let answer = alice
            .device
            .runtime
            .request_child_space(
                ScopeRoot {
                    kind: ScopeKind::NotesPage,
                    key: ganbaru_sync_contracts::RowKey::new("page-root").expect("row key"),
                },
                child,
                SpaceMembership::Inherit,
                ChildSpaces::released(),
            )
            .expect("request a grandchild space");
        alice.device.pass().await;
        let grandchild = answer
            .await
            .expect("founding answered")
            .expect("found the grandchild space")
            .charter
            .space;
        settle_until(alice, &bob, "Bob holding the grandchild", || async {
            child_enrolls(alice, grandchild, bob.id()).await
                && holds(&bob, grandchild).await
                && !joining(&bob, grandchild).await
        })
        .await;
        assert_eq!(bob.device.count("notes_pages", "page-root").await, 1);
    });
}
