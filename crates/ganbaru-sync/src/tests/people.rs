//! People in the authorization log: grants never exceed what the signer holds, nobody grants to
//! themselves or names the owner, readmitting a removed person needs `manage_members`, person
//! devices are certified, prove their TLS identity, and never reuse a device identity, removing
//! a person removes every device of theirs, an inheriting child mirrors its parent's people in
//! bounded passes, only the anchor ends a grant at its end date or removes a person who enrolled
//! no device by the deadline of their current admission, and a person may always leave.

use ganbaru_contacts::{PersonKeyPair, PersonPublicKey};
use ganbaru_sync_contracts::{
    AccessLevel, AdminPublicKey, AuthorizationError, Capabilities, ChildSpace, DeviceCertificate,
    DeviceKeyPair, DeviceKind, DeviceRole, Digest32, EncryptionKeyPair, Enroll, Entry,
    PersonAccess, PersonAdmit, PersonDevice, PersonDeviceRemove, PersonRemove, Proposal,
    ProposalRejection, RowKey, ScopeKind, ScopeRoot, SignedProposal, SpaceId, SpaceMembership,
    SpaceParent, device_id_for_fingerprint, sign_device_certificate, sign_device_proposal,
    sign_tls_proof, tls_fingerprint as tls_digest,
};
use std::cell::RefCell;
use std::collections::BTreeMap;

use super::authorization::view;
use super::block_on;
use super::projects::{CREATED, PROJECT, project_sql, task_sql};
use super::replica::{
    ANCHOR_DEVICE_ID, Replica, START_MS, anchor_device_key, device_id, device_key, person, quoted,
    test_charter, tls_fingerprint,
};
use super::seal_firewall::Shared;
use super::space_keys::{TestKeys, keyed_anchor, start_epochs};
use crate::{
    AuthorizationView, MAX_MIRRORED_PER_PASS, PersonAccessView, SpaceContext, UnenrolledDeadline,
};

const HOUR_MS: i64 = 3_600_000;

pub(super) fn guest(seed: u8) -> PersonKeyPair {
    PersonKeyPair::from_seed(&[seed; 32]).unwrap()
}

fn now(replica: &Replica) -> i64 {
    i64::try_from(replica.now_ms).unwrap()
}

/// `entry` for the space `space` with charter `charter`, signed by `signer` as a device signs it.
pub(super) fn signed_in(
    space: SpaceId,
    charter: Digest32,
    signer: &DeviceKeyPair,
    created_at_ms: i64,
    entry: Entry,
) -> SignedProposal {
    let proposal = Proposal {
        space,
        charter,
        author: AdminPublicKey::from_bytes(*signer.public_key().as_bytes()),
        created_at_ms,
        entry,
    };
    sign_device_proposal(&proposal, signer).unwrap()
}

/// `entry` for the replica's own space, signed by `signer`.
fn signed(replica: &Replica, signer: &DeviceKeyPair, entry: Entry) -> SignedProposal {
    let space = replica.ctx.space;
    signed_in(
        space,
        test_charter(&person(), space).hash(),
        signer,
        now(replica),
        entry,
    )
}

/// Sequences `entry` signed by `signer` on the anchor replica.
pub(super) async fn propose(
    anchor: &mut Replica,
    signer: &DeviceKeyPair,
    entry: Entry,
) -> Result<u64, ProposalRejection> {
    let proposal = signed(anchor, signer, entry);
    anchor.sequence_signed(&proposal).await.unwrap()
}

pub(super) fn admit(
    person: &PersonPublicKey,
    capabilities: Capabilities,
    expires: Option<i64>,
) -> Entry {
    Entry::PersonAdmit(PersonAdmit {
        person_key: *person,
        capabilities,
        expires_at_ms: expires,
    })
}

pub(super) fn access(person: &PersonPublicKey, capabilities: Capabilities) -> Entry {
    Entry::PersonAccess(PersonAccess {
        person_key: *person,
        capabilities,
        expires_at_ms: None,
    })
}

pub(super) fn remove_person(person: &PersonPublicKey) -> Entry {
    Entry::PersonRemove(PersonRemove {
        person_key: *person,
    })
}

/// A DER TLS certificate and its PKCS #8 private key.
pub(super) type TlsIdentity = (Vec<u8>, Vec<u8>);

/// A fresh self-signed P-256 TLS identity, as pairing creates one: the DER certificate
/// and the PKCS #8 private key.
pub(super) fn tls_identity() -> TlsIdentity {
    let key = rcgen::KeyPair::generate().unwrap();
    let params = rcgen::CertificateParams::new(vec!["ganbaru-device.local".to_owned()]).unwrap();
    let certificate = params.self_signed(&key).unwrap().der().to_vec();
    (certificate, key.serialize_der())
}

thread_local! {
    /// The TLS identities of this test thread by device label, so a test can name one twice.
    static TLS_IDENTITIES: RefCell<BTreeMap<String, TlsIdentity>> =
        const { RefCell::new(BTreeMap::new()) };
}

/// The TLS identity of the device labeled `label` on this test thread.
pub(super) fn tls_identity_of(label: &str) -> TlsIdentity {
    TLS_IDENTITIES.with(|identities| {
        identities
            .borrow_mut()
            .entry(label.to_owned())
            .or_insert_with(tls_identity)
            .clone()
    })
}

/// The device id that derives from the TLS identity `tls`.
pub(super) fn id_of(tls: &TlsIdentity) -> String {
    device_id_for_fingerprint(&tls_digest(&tls.0)).unwrap()
}

/// The id of the device labeled `label`, derived from its TLS identity.
pub(super) fn device_named(label: &str) -> String {
    id_of(&tls_identity_of(label))
}

/// `certificate` signed by `holder` and proven with the TLS identity `tls`, whose fingerprint
/// the certificate names.
pub(super) fn proven_device(
    mut certificate: DeviceCertificate,
    holder: &PersonKeyPair,
    tls: &TlsIdentity,
) -> PersonDevice {
    certificate.tls_fingerprint = tls_digest(&tls.0);
    let signed = sign_device_certificate(&certificate, holder).unwrap();
    PersonDevice::prove(signed, tls.0.clone(), &tls.1).unwrap()
}

/// The device of `holder` labeled `label`, with key `index` and the id [`device_named`] gives.
pub(super) fn person_device(holder: &PersonKeyPair, label: &str, index: usize) -> Entry {
    claiming_device(holder, &device_named(label), index, &tls_identity_of(label))
}

/// A device of `holder` that claims the id `device_id`, with key `index` and the TLS identity
/// `tls`, which it proves.
fn claiming_device(
    holder: &PersonKeyPair,
    device_id: &str,
    index: usize,
    tls: &TlsIdentity,
) -> Entry {
    let certificate = DeviceCertificate {
        person_key: holder.public_key(),
        device_id: device_id.to_owned(),
        device_key: device_key(holder, index).public_key(),
        tls_fingerprint: [0; 32],
        encryption_key: EncryptionKeyPair::generate().unwrap().public_key(),
        device_kind: DeviceKind::Desktop,
        issued_at_ms: 1,
    };
    Entry::PersonDevice(proven_device(certificate, holder, tls))
}

/// Adds the device of `holder` labeled `label`, signed by its own key.
pub(super) async fn join(
    anchor: &mut Replica,
    holder: &PersonKeyPair,
    label: &str,
    index: usize,
) -> u64 {
    let entry = person_device(holder, label, index);
    propose(anchor, &device_key(holder, index), entry)
        .await
        .unwrap()
}

/// The revision that removed the device labeled `label`, `None` while it is enrolled.
fn removed_at(view: &AuthorizationView, label: &str) -> Option<u64> {
    let device = device_named(label);
    view.devices
        .iter()
        .find(|enrolled| enrolled.device_id == device)
        .expect("the log names the device")
        .removed_revision
}

/// The person row of `person` in `space`: direct and inherited capabilities and the removal.
pub(super) async fn person_row(
    replica: &mut Replica,
    space: SpaceId,
    person: &PersonPublicKey,
) -> (Option<i64>, Option<i64>, Option<i64>) {
    sqlx::query_as(
        "SELECT direct_capabilities, inherited_capabilities, removed_revision
         FROM sync_people WHERE space_id = ? AND person_key = ?",
    )
    .bind(space.as_bytes().as_slice())
    .bind(person.as_bytes().as_slice())
    .fetch_one(&mut replica.conn)
    .await
    .unwrap()
}

/// The effective capabilities `person` last held in `space`.
async fn effective(replica: &mut Replica, space: SpaceId, person: &PersonPublicKey) -> i64 {
    sqlx::query_scalar(
        "SELECT capabilities FROM sync_person_access WHERE space_id = ? AND person_key = ?
         ORDER BY revision DESC LIMIT 1",
    )
    .bind(space.as_bytes().as_slice())
    .bind(person.as_bytes().as_slice())
    .fetch_one(&mut replica.conn)
    .await
    .unwrap()
}

#[test]
fn a_person_grants_only_what_they_hold_until_their_own_end_date() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 601).await;
        let owner = anchor_device_key(&person());
        let inviter = guest(0x61);
        let invited = guest(0x62);
        let ends = now(&anchor) + HOUR_MS;
        let edit_and_invite = AccessLevel::CanEdit
            .capabilities()
            .union(Capabilities::INVITE);
        propose(
            &mut anchor,
            &owner,
            admit(&inviter.public_key(), edit_and_invite, Some(ends)),
        )
        .await
        .unwrap();

        // A person device is signed by the key its certificate names.
        let device = person_device(&inviter, "inviter.desktop", 1);
        assert_eq!(
            propose(&mut anchor, &owner, device.clone()).await,
            Err(ProposalRejection::NotPermitted)
        );
        let joined = propose(&mut anchor, &device_key(&inviter, 1), device)
            .await
            .unwrap();
        let person_key: Vec<u8> =
            sqlx::query_scalar("SELECT person_key FROM sync_devices WHERE device_id = ?")
                .bind(device_named("inviter.desktop"))
                .fetch_one(&mut anchor.conn)
                .await
                .unwrap();
        assert_eq!(person_key, inviter.public_key().as_bytes().to_vec());
        let enrolled = view(&mut anchor).await;
        assert!(enrolled.devices.iter().any(|device| {
            device.device_id == device_named("inviter.desktop")
                && device.enrolled_revision == joined
                && device.removed_revision.is_none()
        }));

        let signer = device_key(&inviter, 1);
        let target = invited.public_key();
        let edit = AccessLevel::CanEdit.capabilities();
        let refused = [
            (
                admit(&target, Capabilities::ALL, Some(ends)),
                ProposalRejection::NotPermitted,
            ),
            (
                admit(&target, Capabilities::MANAGE_CHANNELS, Some(ends)),
                ProposalRejection::AboveOwnAccess,
            ),
            (
                admit(&target, edit, None),
                ProposalRejection::AboveOwnAccess,
            ),
            (
                admit(&target, edit, Some(ends + 1)),
                ProposalRejection::AboveOwnAccess,
            ),
            (
                admit(&person().public_key(), edit, Some(ends)),
                ProposalRejection::NamesOwner,
            ),
            (
                admit(&inviter.public_key(), edit, Some(ends)),
                ProposalRejection::NotPermitted,
            ),
        ];
        for (entry, rejection) in refused {
            assert_eq!(
                propose(&mut anchor, &signer, entry.clone()).await,
                Err(rejection),
                "{entry:?}"
            );
        }
        propose(&mut anchor, &signer, admit(&target, edit, Some(ends)))
            .await
            .unwrap();
        assert_eq!(
            propose(
                &mut anchor,
                &signer,
                admit(&target, Capabilities::COMMENT, Some(ends))
            )
            .await,
            Err(ProposalRejection::PersonAdmitted)
        );

        // Changing or removing someone needs manage members, and nobody names the owner.
        for entry in [
            access(&target, Capabilities::COMMENT),
            remove_person(&target),
        ] {
            assert_eq!(
                propose(&mut anchor, &signer, entry).await,
                Err(ProposalRejection::NotPermitted)
            );
        }
        for entry in [
            access(&person().public_key(), Capabilities::COMMENT),
            remove_person(&person().public_key()),
        ] {
            assert_eq!(
                propose(&mut anchor, &owner, entry).await,
                Err(ProposalRejection::NamesOwner)
            );
        }
        let manage_space = Capabilities::MANAGE_SPACE.union(Capabilities::COMMENT);
        assert_eq!(
            propose(&mut anchor, &owner, access(&target, manage_space)).await,
            Err(ProposalRejection::Malformed)
        );
        let manage = manage_space.union(Capabilities::MANAGE_MEMBERS);
        propose(&mut anchor, &owner, access(&target, manage))
            .await
            .unwrap();
        let space = anchor.ctx.space;
        assert_eq!(
            effective(&mut anchor, space, &target).await,
            i64::from(manage.bits())
        );

        // A follower derives the same people.
        let mut follower = Replica::new(2, 601).await;
        follower.pull(&mut anchor).await;
        assert_eq!(view(&mut follower).await, view(&mut anchor).await);
        assert_eq!(
            person_row(&mut follower, space, &target).await,
            person_row(&mut anchor, space, &target).await
        );
    });
}

#[test]
fn unknown_capability_bits_grant_nothing_and_only_the_owner_passes_them_on() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 602).await;
        let owner = anchor_device_key(&person());
        let holder = guest(0x63);
        let unknown = Capabilities::from_bits(1 << 30);
        propose(
            &mut anchor,
            &owner,
            admit(&holder.public_key(), unknown, None),
        )
        .await
        .unwrap();
        join(&mut anchor, &holder, "holder.desktop", 1).await;
        let signer = device_key(&holder, 1);
        assert_eq!(
            propose(
                &mut anchor,
                &signer,
                admit(&guest(0x64).public_key(), Capabilities::NONE, None)
            )
            .await,
            Err(ProposalRejection::NotPermitted)
        );

        // An inviter holding only known bits cannot pass on an unknown one.
        let inviter = guest(0x65);
        propose(
            &mut anchor,
            &owner,
            admit(&inviter.public_key(), Capabilities::INVITE, None),
        )
        .await
        .unwrap();
        join(&mut anchor, &inviter, "inviter.desktop", 2).await;
        assert_eq!(
            propose(
                &mut anchor,
                &device_key(&inviter, 2),
                admit(&guest(0x66).public_key(), unknown, None)
            )
            .await,
            Err(ProposalRejection::AboveOwnAccess)
        );
    });
}

#[test]
fn a_removed_device_identity_never_returns_and_owner_devices_leave_only_by_admin_removal() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 603).await;
        let owner = anchor_device_key(&person());
        let holder = guest(0x67);
        let holder_key = holder.public_key();
        propose(
            &mut anchor,
            &owner,
            admit(&holder_key, AccessLevel::CanEdit.capabilities(), None),
        )
        .await
        .unwrap();
        join(&mut anchor, &holder, "holder.desktop", 1).await;
        join(&mut anchor, &holder, "holder.laptop", 2).await;

        // A person removes a device of their own.
        let leave = Entry::PersonDeviceRemove(PersonDeviceRemove {
            person_key: holder_key,
            device_id: device_named("holder.desktop"),
        });
        let left = propose(&mut anchor, &device_key(&holder, 2), leave)
            .await
            .unwrap();
        assert_eq!(
            removed_at(&view(&mut anchor).await, "holder.desktop"),
            Some(left)
        );
        assert_eq!(view(&mut anchor).await.discovery_key, [5; 32]);

        let reuses = [
            ("same TLS identity and so id", "holder.desktop", 3),
            ("same key", "holder.phone", 1),
        ];
        for (case, label, index) in reuses {
            let entry = person_device(&holder, label, index);
            assert_eq!(
                propose(&mut anchor, &device_key(&holder, index), entry).await,
                Err(ProposalRejection::AlreadyEnrolled),
                "{case}"
            );
        }
        let enroll = Entry::Enroll(Enroll {
            device_id: device_id(200),
            device_key: device_key(&holder, 1).public_key(),
            tls_fingerprint: tls_fingerprint(200),
            label: "Extra".to_owned(),
            device_kind: DeviceKind::Desktop,
            role: DeviceRole::Member,
        });
        assert_eq!(
            anchor.sequence(enroll).await.unwrap(),
            Err(ProposalRejection::AlreadyEnrolled)
        );

        // Device-signed entries never take the owner's devices away.
        let owner_key = person().public_key();
        for (device, rejection) in [
            (device_id(1), ProposalRejection::NamesOwner),
            (ANCHOR_DEVICE_ID.to_owned(), ProposalRejection::NamesAnchor),
        ] {
            let entry = Entry::PersonDeviceRemove(PersonDeviceRemove {
                person_key: owner_key,
                device_id: device,
            });
            assert_eq!(propose(&mut anchor, &owner, entry).await, Err(rejection));
        }
        // Another person's device needs manage members.
        let other = Entry::PersonDeviceRemove(PersonDeviceRemove {
            person_key: holder_key,
            device_id: device_named("holder.laptop"),
        });
        let outsider = guest(0x68);
        propose(
            &mut anchor,
            &owner,
            admit(
                &outsider.public_key(),
                AccessLevel::CanEdit.capabilities(),
                None,
            ),
        )
        .await
        .unwrap();
        join(&mut anchor, &outsider, "outsider.desktop", 5).await;
        assert_eq!(
            propose(&mut anchor, &device_key(&outsider, 5), other).await,
            Err(ProposalRejection::NotPermitted)
        );
    });
}

/// A person who learns the id of a device before it enrolls cannot claim it: an id enrolls only
/// with the TLS identity it derives from, so the real device always enrolls.
#[test]
fn a_device_id_never_enrolls_with_a_tls_identity_it_does_not_derive_from() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 612).await;
        let owner = anchor_device_key(&person());
        let edit = AccessLevel::CanEdit.capabilities();
        let squatter = guest(0x77);
        let victim = guest(0x78);
        for holder in [&squatter, &victim] {
            propose(&mut anchor, &owner, admit(&holder.public_key(), edit, None))
                .await
                .unwrap();
        }
        let before = view(&mut anchor).await;

        // Neither another person's device nor an owner device, enrolled or not, can be claimed.
        let squatter_tls = tls_identity_of("squatter.desktop");
        let victim_laptop = device_named("victim.laptop");
        for claimed in [
            victim_laptop.as_str(),
            &device_id(1),
            ANCHOR_DEVICE_ID,
            "victim.laptop",
        ] {
            let claim = claiming_device(&squatter, claimed, 1, &squatter_tls);
            assert_eq!(
                propose(&mut anchor, &device_key(&squatter, 1), claim).await,
                Err(ProposalRejection::Malformed),
                "{claimed}"
            );
        }

        // An owner device cannot take the id either.
        let enroll = Entry::Enroll(Enroll {
            device_id: victim_laptop.clone(),
            device_key: device_key(&person(), 200).public_key(),
            tls_fingerprint: tls_fingerprint(200),
            label: "Extra".to_owned(),
            device_kind: DeviceKind::Desktop,
            role: DeviceRole::Member,
        });
        assert_eq!(
            anchor.sequence(enroll).await.unwrap(),
            Err(ProposalRejection::Malformed)
        );
        assert_eq!(view(&mut anchor).await, before);

        // The victim enrolls under its own id, and so does the claimer under theirs.
        join(&mut anchor, &victim, "victim.laptop", 2).await;
        join(&mut anchor, &squatter, "squatter.desktop", 1).await;
        let after = view(&mut anchor).await;
        let enrolled = after
            .devices
            .iter()
            .find(|device| device.device_id == victim_laptop)
            .unwrap();
        assert_eq!(enrolled.device_key, device_key(&victim, 2).public_key());
    });
}

#[test]
fn removing_a_person_removes_every_device_of_theirs_and_rotates_the_discovery_key() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 604).await;
        let mut follower = Replica::new(2, 604).await;
        let owner = anchor_device_key(&person());
        let holder = guest(0x69);
        propose(
            &mut anchor,
            &owner,
            admit(
                &holder.public_key(),
                AccessLevel::CanEdit.capabilities(),
                None,
            ),
        )
        .await
        .unwrap();
        join(&mut anchor, &holder, "holder.desktop", 1).await;
        join(&mut anchor, &holder, "holder.laptop", 2).await;
        let before = view(&mut anchor).await;
        assert_ne!(before.discovery_key, [5; 32]);

        let removed = propose(&mut anchor, &owner, remove_person(&holder.public_key()))
            .await
            .unwrap();
        let after = view(&mut anchor).await;
        assert_eq!(after.discovery_key, [5; 32]);
        for device in ["holder.desktop", "holder.laptop"] {
            assert_eq!(removed_at(&after, device), Some(removed), "{device}");
        }
        let space = anchor.ctx.space;
        assert_eq!(
            person_row(&mut anchor, space, &holder.public_key()).await,
            (None, None, Some(i64::try_from(removed).unwrap()))
        );
        // A removed person's devices sign nothing more.
        assert_eq!(
            propose(
                &mut anchor,
                &device_key(&holder, 1),
                admit(&guest(0x6a).public_key(), Capabilities::NONE, None)
            )
            .await,
            Err(ProposalRejection::DeviceRemoved)
        );

        follower.pull(&mut anchor).await;
        assert_eq!(view(&mut follower).await, after);
    });
}

/// The personal space of `anchor` with [`PROJECT`] sealed, a shared child space rooted at it
/// that inherits the personal space's people, and the child's anchor able to sign.
pub(super) async fn inheriting_child(anchor: &mut Replica, salt: u8) -> Shared {
    bound_child(anchor, salt, SpaceMembership::Inherit, ScopeKind::Project).await
}

/// SQL adding a root row of `kind` under [`PROJECT`], none for the project itself, with the
/// root's key.
fn child_root_sql(kind: ScopeKind) -> (String, &'static str) {
    let created = quoted(CREATED);
    match kind {
        ScopeKind::Project => (String::new(), PROJECT),
        ScopeKind::ChatChannel => (
            format!(
                "INSERT INTO chat_conversations
                    (id, project_id, conversation_kind, last_activity_at, created_at, updated_at)
                 VALUES ('conversation-child', '{PROJECT}', 'channel', {created}, {created},
                    {created});
                 INSERT INTO chat_channels
                    (id, project_id, conversation_id, name, created_at, updated_at)
                 VALUES ('channel-child', '{PROJECT}', 'conversation-child', 'private',
                    {created}, {created});"
            ),
            "channel-child",
        ),
        ScopeKind::NotesPage => (
            format!(
                "INSERT INTO notes_pages
                    (id, parent_type, project_id, title, created_time, last_edited_time)
                 VALUES ('page-child', 'workspace', '{PROJECT}', 'Plan', {created}, {created});"
            ),
            "page-child",
        ),
        ScopeKind::NotesFolder | ScopeKind::ChatConversation => {
            unreachable!("no test roots a child at this kind")
        }
    }
}

/// As [`inheriting_child`], with the child bound under `membership` and its charter rooted at
/// a row of `kind`.
pub(super) async fn bound_child(
    anchor: &mut Replica,
    salt: u8,
    membership: SpaceMembership,
    kind: ScopeKind,
) -> Shared {
    let (root_sql, key) = child_root_sql(kind);
    anchor
        .exec(&format!(
            "{}{}{root_sql}",
            project_sql(),
            task_sql("task-a", "Write", 1)
        ))
        .await;
    anchor.seal().await.unwrap();
    let root = ScopeRoot {
        kind,
        key: RowKey::new(key).unwrap(),
    };
    let mut child = Shared::found_root(anchor, root.clone(), salt).await;
    anchor
        .sequence(Entry::ChildSpace(ChildSpace {
            charter_digest: child.charter,
            space: child.ctx.space,
            root,
            membership,
        }))
        .await
        .unwrap()
        .unwrap();
    child.anchor.keys = Some(TestKeys::new(anchor_device_key(&person())));
    child
}

pub(super) async fn mirror(
    anchor: &mut Replica,
    child: &mut Shared,
) -> Result<Vec<u64>, ProposalRejection> {
    let ctx: SpaceContext = child.ctx.clone();
    anchor
        .engine
        .mirror_inherited(
            &mut anchor.conn,
            &ctx,
            &mut child.anchor.local(),
            anchor.now_ms,
            &mut || [7; 32],
        )
        .await
        .unwrap()
}

#[test]
fn an_inheriting_child_mirrors_the_parent_people_and_keeps_the_broadest_grant() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 605).await;
        let owner = anchor_device_key(&person());
        let mut child = inheriting_child(&mut anchor, 65).await;
        let holder = guest(0x6b);
        let holder_key = holder.public_key();
        let edit = AccessLevel::CanEdit.capabilities();
        propose(&mut anchor, &owner, admit(&holder_key, edit, None))
            .await
            .unwrap();

        // Only the child's anchor mirrors, and only with its device key.
        let ctx = child.ctx.clone();
        let refused = anchor
            .engine
            .mirror_inherited(
                &mut anchor.conn,
                &ctx,
                &mut child.writer.local(),
                anchor.now_ms,
                &mut || [7; 32],
            )
            .await
            .unwrap();
        assert_eq!(refused, Err(ProposalRejection::NotAnchor));
        let keys = child.anchor.keys.take();
        assert_eq!(
            mirror(&mut anchor, &mut child).await,
            Err(ProposalRejection::KeyUnavailable)
        );
        child.anchor.keys = keys;

        let space = child.ctx.space;
        assert_eq!(mirror(&mut anchor, &mut child).await.unwrap().len(), 1);
        assert_eq!(
            person_row(&mut anchor, space, &holder_key).await,
            (None, Some(i64::from(edit.bits())), None)
        );
        assert_eq!(mirror(&mut anchor, &mut child).await, Ok(Vec::new()));

        // A direct grant in the child joins the inherited one.
        let channels = Capabilities::COMMENT.union(Capabilities::MANAGE_CHANNELS);
        let direct = signed_in(
            space,
            child.charter,
            &owner,
            now(&anchor),
            admit(&holder_key, channels, None),
        );
        anchor
            .engine
            .sequence_proposal(
                &mut anchor.conn,
                &ctx,
                &direct,
                [7; 32],
                &mut child.anchor.local(),
                anchor.now_ms,
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            effective(&mut anchor, space, &holder_key).await,
            i64::from(edit.union(channels).bits())
        );

        // A change in the parent follows; its removal leaves the direct grant standing.
        let comment = Capabilities::COMMENT;
        propose(&mut anchor, &owner, access(&holder_key, comment))
            .await
            .unwrap();
        assert_eq!(mirror(&mut anchor, &mut child).await.unwrap().len(), 1);
        assert_eq!(
            effective(&mut anchor, space, &holder_key).await,
            i64::from(channels.bits())
        );
        propose(&mut anchor, &owner, remove_person(&holder_key))
            .await
            .unwrap();
        assert_eq!(mirror(&mut anchor, &mut child).await.unwrap().len(), 1);
        assert_eq!(
            person_row(&mut anchor, space, &holder_key).await,
            (Some(i64::from(channels.bits())), None, None)
        );
    });
}

async fn end_parent_removed(
    anchor: &mut Replica,
    child: &mut Shared,
) -> Result<Vec<u64>, ProposalRejection> {
    let ctx: SpaceContext = child.ctx.clone();
    anchor
        .engine
        .end_parent_removed(
            &mut anchor.conn,
            &ctx,
            &mut child.anchor.local(),
            anchor.now_ms,
            &mut || [8; 32],
        )
        .await
        .unwrap()
}

/// A person the parent removes loses the direct grant they hold in the child too, so admitting
/// them to the parent again gives back only what the child inherits; a guest the parent never
/// named keeps their direct grant, and only the child's anchor ends one.
#[test]
fn a_parent_removal_ends_the_direct_grant_in_the_child() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 621).await;
        let owner = anchor_device_key(&person());
        let mut child = inheriting_child(&mut anchor, 66).await;
        let space = child.ctx.space;
        let ctx = child.ctx.clone();
        let holder = guest(0x6c);
        let holder_key = holder.public_key();
        let visitor = guest(0x6d);
        let visitor_key = visitor.public_key();
        let edit = AccessLevel::CanEdit.capabilities();
        let channels = Capabilities::COMMENT.union(Capabilities::MANAGE_CHANNELS);
        propose(&mut anchor, &owner, admit(&holder_key, edit, None))
            .await
            .unwrap();
        assert_eq!(mirror(&mut anchor, &mut child).await.unwrap().len(), 1);
        for person in [&holder_key, &visitor_key] {
            let direct = signed_in(
                space,
                child.charter,
                &owner,
                now(&anchor),
                admit(person, channels, None),
            );
            anchor
                .engine
                .sequence_proposal(
                    &mut anchor.conn,
                    &ctx,
                    &direct,
                    [7; 32],
                    &mut child.anchor.local(),
                    anchor.now_ms,
                )
                .await
                .unwrap()
                .unwrap();
        }
        assert_eq!(
            end_parent_removed(&mut anchor, &mut child).await,
            Ok(Vec::new())
        );

        propose(&mut anchor, &owner, remove_person(&holder_key))
            .await
            .unwrap();
        let refused = anchor
            .engine
            .end_parent_removed(
                &mut anchor.conn,
                &ctx,
                &mut child.writer.local(),
                anchor.now_ms,
                &mut || [8; 32],
            )
            .await
            .unwrap();
        assert_eq!(refused, Err(ProposalRejection::NotAnchor));
        // The mirror takes the inherited grant first, and a later pass the direct one.
        assert_eq!(
            end_parent_removed(&mut anchor, &mut child).await,
            Ok(Vec::new())
        );
        assert_eq!(mirror(&mut anchor, &mut child).await.unwrap().len(), 1);
        anchor.now_ms += 1;
        assert_eq!(
            end_parent_removed(&mut anchor, &mut child)
                .await
                .unwrap()
                .len(),
            1
        );
        let (direct, inherited, removed) = person_row(&mut anchor, space, &holder_key).await;
        assert_eq!((direct, inherited), (None, None));
        assert!(removed.is_some(), "the person leaves the child");
        assert_eq!(
            person_row(&mut anchor, space, &visitor_key).await,
            (Some(i64::from(channels.bits())), None, None),
            "a guest the parent never named keeps their grant"
        );
        assert_eq!(
            end_parent_removed(&mut anchor, &mut child).await,
            Ok(Vec::new())
        );

        // Admitted to the parent again, the person gets only the inherited grant back.
        propose(&mut anchor, &owner, admit(&holder_key, edit, None))
            .await
            .unwrap();
        assert_eq!(
            end_parent_removed(&mut anchor, &mut child).await,
            Ok(Vec::new())
        );
        assert_eq!(mirror(&mut anchor, &mut child).await.unwrap().len(), 1);
        assert_eq!(
            person_row(&mut anchor, space, &holder_key).await,
            (None, Some(i64::from(edit.bits())), None)
        );
    });
}

async fn narrow_to_parent(
    anchor: &mut Replica,
    child: &mut Shared,
) -> Result<Vec<u64>, ProposalRejection> {
    let ctx: SpaceContext = child.ctx.clone();
    anchor.now_ms += 1;
    anchor
        .engine
        .narrow_to_parent(
            &mut anchor.conn,
            &ctx,
            &mut child.anchor.local(),
            anchor.now_ms,
            &mut || [9; 32],
        )
        .await
        .unwrap()
}

/// The end of the direct grant `person` holds in `space`.
async fn direct_end(
    replica: &mut Replica,
    space: SpaceId,
    person: &PersonPublicKey,
) -> Option<i64> {
    sqlx::query_scalar(
        "SELECT direct_expires_at_ms FROM sync_people WHERE space_id = ? AND person_key = ?",
    )
    .bind(space.as_bytes().as_slice())
    .bind(person.as_bytes().as_slice())
    .fetch_one(&mut replica.conn)
    .await
    .unwrap()
}

/// A restricted page of a project where the owner raised a person above their project access
/// keeps that grant when the project narrows the person, since the page's own grant is the
/// owner's decision and no copy of the project grant.
#[test]
fn a_parent_narrowing_keeps_a_raised_grant_in_a_restricted_page() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 623).await;
        let owner = anchor_device_key(&person());
        let mut child = bound_child(
            &mut anchor,
            68,
            SpaceMembership::Explicit,
            ScopeKind::NotesPage,
        )
        .await;
        let space = child.ctx.space;
        let ctx = child.ctx.clone();
        let holder = guest(0x70);
        let holder_key = holder.public_key();
        let edit = AccessLevel::CanEdit.capabilities();
        propose(
            &mut anchor,
            &owner,
            admit(&holder_key, Capabilities::COMMENT, None),
        )
        .await
        .unwrap();
        let raised = signed_in(
            space,
            child.charter,
            &owner,
            now(&anchor),
            admit(&holder_key, edit, None),
        );
        anchor
            .engine
            .sequence_proposal(
                &mut anchor.conn,
                &ctx,
                &raised,
                [7; 32],
                &mut child.anchor.local(),
                anchor.now_ms,
            )
            .await
            .unwrap()
            .unwrap();

        propose(&mut anchor, &owner, access(&holder_key, Capabilities::NONE))
            .await
            .unwrap();
        assert_eq!(
            narrow_to_parent(&mut anchor, &mut child).await,
            Ok(Vec::new())
        );
        assert_eq!(
            person_row(&mut anchor, space, &holder_key).await,
            (Some(i64::from(edit.bits())), None, None),
            "the page keeps the grant its owner raised"
        );
    });
}

/// A project that narrows a person's access or gives it an end narrows the direct grant they
/// hold in a private channel of the project to match, and a project that widens it again gives
/// nothing back: the child admitted them with no more than the project granted.
#[test]
fn a_parent_narrowing_narrows_the_direct_grant_in_an_explicit_child() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 622).await;
        let owner = anchor_device_key(&person());
        let mut child = bound_child(
            &mut anchor,
            67,
            SpaceMembership::Explicit,
            ScopeKind::ChatChannel,
        )
        .await;
        let space = child.ctx.space;
        let ctx = child.ctx.clone();
        let holder = guest(0x6e);
        let holder_key = holder.public_key();
        let bystander = guest(0x6f);
        let bystander_key = bystander.public_key();
        let edit = AccessLevel::CanEdit.capabilities();
        let comment = Capabilities::COMMENT;
        for person in [&holder_key, &bystander_key] {
            propose(&mut anchor, &owner, admit(person, edit, None))
                .await
                .unwrap();
            let direct = signed_in(
                space,
                child.charter,
                &owner,
                now(&anchor),
                admit(person, comment, None),
            );
            anchor
                .engine
                .sequence_proposal(
                    &mut anchor.conn,
                    &ctx,
                    &direct,
                    [7; 32],
                    &mut child.anchor.local(),
                    anchor.now_ms,
                )
                .await
                .unwrap()
                .unwrap();
        }
        assert_eq!(
            narrow_to_parent(&mut anchor, &mut child).await,
            Ok(Vec::new())
        );

        // The project takes commenting away from one person and gives the other an end.
        propose(&mut anchor, &owner, access(&holder_key, Capabilities::NONE))
            .await
            .unwrap();
        let end = now(&anchor) + 86_400_000;
        propose(
            &mut anchor,
            &owner,
            Entry::PersonAccess(PersonAccess {
                person_key: bystander_key,
                capabilities: edit,
                expires_at_ms: Some(end),
            }),
        )
        .await
        .unwrap();
        let refused = anchor
            .engine
            .narrow_to_parent(
                &mut anchor.conn,
                &ctx,
                &mut child.writer.local(),
                anchor.now_ms,
                &mut || [9; 32],
            )
            .await
            .unwrap();
        assert_eq!(refused, Err(ProposalRejection::NotAnchor));
        assert_eq!(
            narrow_to_parent(&mut anchor, &mut child)
                .await
                .unwrap()
                .len(),
            2
        );
        assert_eq!(
            person_row(&mut anchor, space, &holder_key).await,
            (Some(i64::from(Capabilities::NONE.bits())), None, None),
            "the person may no longer comment in the child"
        );
        assert_eq!(
            person_row(&mut anchor, space, &bystander_key).await,
            (Some(i64::from(comment.bits())), None, None)
        );
        assert_eq!(
            direct_end(&mut anchor, space, &bystander_key).await,
            Some(end),
            "the child access ends with the project access"
        );
        assert_eq!(
            narrow_to_parent(&mut anchor, &mut child).await,
            Ok(Vec::new())
        );

        // Widening the project again leaves the child as narrowed.
        propose(&mut anchor, &owner, access(&holder_key, edit))
            .await
            .unwrap();
        assert_eq!(
            narrow_to_parent(&mut anchor, &mut child).await,
            Ok(Vec::new())
        );
        assert_eq!(
            person_row(&mut anchor, space, &holder_key).await,
            (Some(i64::from(Capabilities::NONE.bits())), None, None)
        );
    });
}

pub(super) async fn end_expired(
    replica: &mut Replica,
    now_ms: u64,
) -> Result<Vec<u64>, ProposalRejection> {
    let ctx = replica.ctx.clone();
    replica
        .engine
        .end_expired(
            &mut replica.conn,
            &ctx,
            &mut replica.identity.local(),
            now_ms,
            &mut || [9; 32],
        )
        .await
        .unwrap()
}

#[test]
fn only_the_anchor_ends_a_grant_at_its_end_date() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 606).await;
        anchor.identity.keys = Some(TestKeys::new(anchor_device_key(&person())));
        let owner = anchor_device_key(&person());
        let holder = guest(0x6c);
        let ends = now(&anchor) + HOUR_MS;
        propose(
            &mut anchor,
            &owner,
            admit(
                &holder.public_key(),
                AccessLevel::CanEdit.capabilities(),
                Some(ends),
            ),
        )
        .await
        .unwrap();
        join(&mut anchor, &holder, "holder.desktop", 1).await;
        let mut member = Replica::new(1, 606).await;
        member.pull(&mut anchor).await;
        let joined = view(&mut anchor).await;

        assert_eq!(end_expired(&mut anchor, START_MS).await, Ok(Vec::new()));
        let late = u64::try_from(ends).unwrap() + 1;
        assert_eq!(
            end_expired(&mut member, late).await,
            Err(ProposalRejection::NotAnchor)
        );
        assert_eq!(view(&mut member).await, joined);

        let ended = end_expired(&mut anchor, u64::try_from(ends).unwrap())
            .await
            .unwrap();
        assert_eq!(ended.len(), 1);
        let after = view(&mut anchor).await;
        assert_eq!(removed_at(&after, "holder.desktop"), Some(ended[0]));
        assert_eq!(after.discovery_key, [9; 32]);
        assert_eq!(end_expired(&mut anchor, late).await, Ok(Vec::new()));
        member.pull(&mut anchor).await;
        assert_eq!(view(&mut member).await, after);
    });
}

#[test]
fn a_signer_whose_access_never_ends_may_grant_access_that_never_ends() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 607).await;
        let owner = anchor_device_key(&person());
        let inviter = guest(0x6d);
        let edit_and_invite = AccessLevel::CanEdit
            .capabilities()
            .union(Capabilities::INVITE);
        propose(
            &mut anchor,
            &owner,
            admit(&inviter.public_key(), edit_and_invite, None),
        )
        .await
        .unwrap();
        join(&mut anchor, &inviter, "inviter.desktop", 1).await;
        let signer = device_key(&inviter, 1);
        let target = guest(0x6e).public_key();
        propose(
            &mut anchor,
            &signer,
            admit(&target, Capabilities::COMMENT, None),
        )
        .await
        .unwrap();
        let space = anchor.ctx.space;
        assert_eq!(
            person_row(&mut anchor, space, &target).await,
            (Some(i64::from(Capabilities::COMMENT.bits())), None, None)
        );
    });
}

/// Sequences `entry` signed by `signer` in the inheriting `child` on its anchor.
pub(super) async fn propose_in_child(
    anchor: &mut Replica,
    child: &mut Shared,
    signer: &DeviceKeyPair,
    entry: Entry,
) -> Result<u64, ProposalRejection> {
    let ctx = child.ctx.clone();
    let proposal = signed_in(ctx.space, child.charter, signer, now(anchor), entry);
    anchor
        .engine
        .sequence_proposal(
            &mut anchor.conn,
            &ctx,
            &proposal,
            [7; 32],
            &mut child.anchor.local(),
            anchor.now_ms,
        )
        .await
        .unwrap()
}

#[test]
fn nobody_admits_themselves_or_changes_their_own_access() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 608).await;
        let owner = anchor_device_key(&person());
        let mut child = inheriting_child(&mut anchor, 66).await;

        // An inherited grant with invite never becomes a direct grant that outlasts the parent.
        let bob = guest(0x6f);
        let bob_key = bob.public_key();
        let edit_and_invite = AccessLevel::CanEdit
            .capabilities()
            .union(Capabilities::INVITE);
        propose(&mut anchor, &owner, admit(&bob_key, edit_and_invite, None))
            .await
            .unwrap();
        assert_eq!(mirror(&mut anchor, &mut child).await.unwrap().len(), 1);
        let bob_device = device_key(&bob, 1);
        propose_in_child(
            &mut anchor,
            &mut child,
            &bob_device,
            person_device(&bob, "bob.desktop", 1),
        )
        .await
        .unwrap();
        assert_eq!(
            propose_in_child(
                &mut anchor,
                &mut child,
                &bob_device,
                admit(&bob_key, AccessLevel::CanEdit.capabilities(), None)
            )
            .await,
            Err(ProposalRejection::NotPermitted)
        );
        propose(&mut anchor, &owner, remove_person(&bob_key))
            .await
            .unwrap();
        assert_eq!(mirror(&mut anchor, &mut child).await.unwrap().len(), 1);
        let space = child.ctx.space;
        assert_eq!(person_row(&mut anchor, space, &bob_key).await.1, None);

        // A member manager never drops their own end date.
        let manager = guest(0x70);
        let manager_key = manager.public_key();
        let manage = AccessLevel::CanEdit
            .capabilities()
            .union(Capabilities::INVITE)
            .union(Capabilities::MANAGE_MEMBERS);
        let ends = now(&anchor) + HOUR_MS;
        propose(&mut anchor, &owner, admit(&manager_key, manage, Some(ends)))
            .await
            .unwrap();
        join(&mut anchor, &manager, "manager.desktop", 2).await;
        let manager_device = device_key(&manager, 2);
        for entry in [
            access(&manager_key, manage),
            Entry::PersonAccess(PersonAccess {
                person_key: manager_key,
                capabilities: Capabilities::COMMENT,
                expires_at_ms: Some(ends),
            }),
        ] {
            assert_eq!(
                propose(&mut anchor, &manager_device, entry).await,
                Err(ProposalRejection::NotPermitted)
            );
        }
    });
}

#[test]
fn readmitting_a_removed_person_needs_manage_members() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 609).await;
        let owner = anchor_device_key(&person());
        let edit = AccessLevel::CanEdit.capabilities();
        let inviter = guest(0x71);
        propose(
            &mut anchor,
            &owner,
            admit(
                &inviter.public_key(),
                edit.union(Capabilities::INVITE),
                None,
            ),
        )
        .await
        .unwrap();
        join(&mut anchor, &inviter, "inviter.desktop", 1).await;
        let manager = guest(0x72);
        let manage = edit
            .union(Capabilities::INVITE)
            .union(Capabilities::MANAGE_MEMBERS);
        propose(
            &mut anchor,
            &owner,
            admit(&manager.public_key(), manage, None),
        )
        .await
        .unwrap();
        join(&mut anchor, &manager, "manager.desktop", 2).await;

        let removed = guest(0x73).public_key();
        propose(
            &mut anchor,
            &device_key(&inviter, 1),
            admit(&removed, edit, None),
        )
        .await
        .unwrap();
        propose(&mut anchor, &owner, remove_person(&removed))
            .await
            .unwrap();
        // A fresh proposal, not the replay of the first admit, which names its old revision.
        let comment = Capabilities::COMMENT;
        assert_eq!(
            propose(
                &mut anchor,
                &device_key(&inviter, 1),
                admit(&removed, comment, None)
            )
            .await,
            Err(ProposalRejection::NotPermitted)
        );
        propose(
            &mut anchor,
            &device_key(&manager, 2),
            admit(&removed, comment, None),
        )
        .await
        .unwrap();
        let space = anchor.ctx.space;
        assert_eq!(
            person_row(&mut anchor, space, &removed).await,
            (Some(i64::from(comment.bits())), None, None)
        );
    });
}

#[test]
fn a_device_never_claims_a_tls_identity_it_does_not_hold() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 610).await;
        let owner = anchor_device_key(&person());
        let edit = AccessLevel::CanEdit.capabilities();
        let squatter = guest(0x74);
        let victim = guest(0x75);
        for holder in [&squatter, &victim] {
            propose(&mut anchor, &owner, admit(&holder.public_key(), edit, None))
                .await
                .unwrap();
        }
        join(&mut anchor, &squatter, "squatter.desktop", 1).await;

        // The squatter knows the victim's TLS certificate, which is public, but not its key.
        let victim_tls = tls_identity();
        let squatter_tls = tls_identity();
        let claim = |tls_fingerprint: [u8; 32]| DeviceCertificate {
            person_key: squatter.public_key(),
            device_id: device_id_for_fingerprint(&tls_fingerprint).unwrap(),
            device_key: device_key(&squatter, 2).public_key(),
            tls_fingerprint,
            encryption_key: EncryptionKeyPair::generate().unwrap().public_key(),
            device_kind: DeviceKind::Desktop,
            issued_at_ms: 1,
        };
        let signed = sign_device_certificate(&claim(tls_digest(&victim_tls.0)), &squatter).unwrap();
        assert!(
            PersonDevice::prove(signed.clone(), victim_tls.0.clone(), &squatter_tls.1).is_err(),
            "only the certified key signs a proof"
        );
        // A proof the squatter's own key made over its own certificate, attached to the claim.
        let own = sign_device_certificate(&claim(tls_digest(&squatter_tls.0)), &squatter).unwrap();
        let forged = sign_tls_proof(&own, &squatter_tls.0, &squatter_tls.1).unwrap();
        // Such an entry cannot even be signed, and a replica that decodes one refuses it.
        for tls_certificate in [victim_tls.0.clone(), squatter_tls.0.clone()] {
            let squat = PersonDevice {
                certificate: signed.clone(),
                tls_certificate,
                tls_signature: forged.clone(),
            };
            assert!(matches!(
                squat.verify(),
                Err(AuthorizationError::TlsProof(_))
            ));
            let proposal = Proposal {
                space: anchor.ctx.space,
                charter: test_charter(&person(), anchor.ctx.space).hash(),
                author: AdminPublicKey::from_bytes(
                    *device_key(&squatter, 2).public_key().as_bytes(),
                ),
                created_at_ms: now(&anchor),
                entry: Entry::PersonDevice(squat),
            };
            assert!(matches!(
                sign_device_proposal(&proposal, &device_key(&squatter, 2)),
                Err(AuthorizationError::TlsProof(_))
            ));
        }

        // The victim's device still joins under its own TLS identity.
        let device = proven_device(
            DeviceCertificate {
                person_key: victim.public_key(),
                device_id: id_of(&victim_tls),
                device_key: device_key(&victim, 3).public_key(),
                tls_fingerprint: [0; 32],
                encryption_key: EncryptionKeyPair::generate().unwrap().public_key(),
                device_kind: DeviceKind::Desktop,
                issued_at_ms: 1,
            },
            &victim,
            &victim_tls,
        );
        let joined = propose(
            &mut anchor,
            &device_key(&victim, 3),
            Entry::PersonDevice(device),
        )
        .await
        .unwrap();
        let enrolled = view(&mut anchor).await;
        assert!(enrolled.devices.iter().any(|device| {
            device.device_id == id_of(&victim_tls)
                && device.enrolled_revision == joined
                && device.tls_fingerprint == tls_digest(&victim_tls.0)
        }));
        assert!(
            !enrolled
                .devices
                .iter()
                .any(|device| device.device_key == device_key(&squatter, 2).public_key())
        );
    });
}

#[test]
fn one_mirror_pass_sequences_a_bounded_batch_with_removals_first() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 611).await;
        let owner = anchor_device_key(&person());
        let mut child = inheriting_child(&mut anchor, 67).await;
        let people: Vec<PersonPublicKey> = (0..=MAX_MIRRORED_PER_PASS)
            .map(|index| {
                let mut seed = [0x80; 32];
                seed[0] = u8::try_from(index).unwrap();
                PersonKeyPair::from_seed(&seed).unwrap().public_key()
            })
            .collect();
        for person_key in &people {
            propose(
                &mut anchor,
                &owner,
                admit(person_key, Capabilities::COMMENT, None),
            )
            .await
            .unwrap();
        }
        assert_eq!(
            mirror(&mut anchor, &mut child).await.unwrap().len(),
            MAX_MIRRORED_PER_PASS
        );
        assert_eq!(mirror(&mut anchor, &mut child).await.unwrap().len(), 1);
        assert_eq!(mirror(&mut anchor, &mut child).await, Ok(Vec::new()));

        // With more changes than one pass holds, the removal is in the first pass.
        propose(&mut anchor, &owner, remove_person(&people[0]))
            .await
            .unwrap();
        let edit = AccessLevel::CanEdit.capabilities();
        for person_key in &people[1..] {
            propose(&mut anchor, &owner, access(person_key, edit))
                .await
                .unwrap();
        }
        assert_eq!(
            mirror(&mut anchor, &mut child).await.unwrap().len(),
            MAX_MIRRORED_PER_PASS
        );
        let space = child.ctx.space;
        assert_eq!(person_row(&mut anchor, space, &people[0]).await.1, None);
        assert_eq!(mirror(&mut anchor, &mut child).await.unwrap().len(), 1);
        assert_eq!(mirror(&mut anchor, &mut child).await, Ok(Vec::new()));
    });
}

#[test]
fn a_pending_person_removal_lists_every_device_of_the_person() {
    block_on(async {
        let owner = anchor_device_key(&person());
        let mut anchor = keyed_anchor(612, TestKeys::new(anchor_device_key(&person()))).await;
        start_epochs(&mut anchor, &EncryptionKeyPair::generate().unwrap()).await;
        let holder = guest(0x76);
        propose(
            &mut anchor,
            &owner,
            admit(
                &holder.public_key(),
                AccessLevel::CanEdit.capabilities(),
                None,
            ),
        )
        .await
        .unwrap();
        join(&mut anchor, &holder, "holder.desktop", 1).await;
        join(&mut anchor, &holder, "holder.laptop", 2).await;
        propose(&mut anchor, &owner, remove_person(&holder.public_key()))
            .await
            .unwrap();
        let ops = anchor.own_ops().await;
        let (_, prefix) = ops.split_last().unwrap();

        let mut member = Replica::new(1, 612).await;
        member.receive(prefix).await;
        member.apply_all().await.unwrap();
        let ctx = member.ctx.clone();
        let pending = member
            .engine
            .pending_removal_devices(&mut member.conn, &ctx)
            .await
            .unwrap();
        let mut devices = ["holder.desktop", "holder.laptop"].map(device_named);
        devices.sort();
        assert_eq!(pending, devices);
        // As the parent of a child, this chain no longer vouches for a device the waiting
        // removal names, though its key epoch has not sealed the removal yet.
        let selected = crate::authorization::select(&mut member.conn, ctx.space)
            .await
            .unwrap()
            .unwrap();
        let certificate = DeviceCertificate {
            person_key: holder.public_key(),
            device_id: device_named("holder.desktop"),
            device_key: device_key(&holder, 1).public_key(),
            tls_fingerprint: tls_digest(&tls_identity_of("holder.desktop").0),
            encryption_key: EncryptionKeyPair::generate().unwrap().public_key(),
            device_kind: DeviceKind::Desktop,
            issued_at_ms: 1,
        };
        assert_eq!(
            selected.state.vouches_for(&certificate),
            Err(ProposalRejection::DeviceRemoved)
        );
        let head = view(&mut member).await;
        assert_eq!(head.pending_removal.as_ref(), devices.first());
        let anchor_ctx = anchor.ctx.clone();
        assert!(
            anchor
                .engine
                .pending_removal_devices(&mut anchor.conn, &anchor_ctx)
                .await
                .unwrap()
                .is_empty()
        );
    });
}

/// A transfer moves the owner from its revision on, so the judge of an operation sealed under
/// an earlier revision still treats its writer as the owner, and of a later one does not.
#[test]
fn the_judge_reads_the_owner_as_of_the_operations_revision() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 611).await;
        let space = anchor.ctx.space;
        sqlx::query(
            "INSERT INTO sync_space_owners (space_id, revision, person_key) VALUES (?, 5, ?)",
        )
        .bind(space.as_bytes().as_slice())
        .bind(guest(0x72).public_key().as_bytes().as_slice())
        .execute(&mut anchor.conn)
        .await
        .unwrap();
        let owner = crate::authorization::OWNER_CAPABILITIES;
        for (revision, held) in [
            (0, owner),
            (4, owner),
            (5, Capabilities::NONE),
            (9, Capabilities::NONE),
        ] {
            let judge =
                crate::enforce::Judge::load(&mut anchor.conn, space, ANCHOR_DEVICE_ID, revision)
                    .await
                    .unwrap();
            assert_eq!(judge.held(), held, "revision {revision}");
        }
    });
}

/// Whether the judge of `device` at `revision` admits it as a member of `space`.
pub(super) async fn member_at(
    replica: &mut Replica,
    space: SpaceId,
    device: &str,
    revision: u64,
) -> bool {
    crate::enforce::Judge::load(&mut replica.conn, space, device, revision)
        .await
        .unwrap()
        .grants(crate::manifest::scopes::Capability::Member)
}

/// Membership at a revision comes from the access history, not from the latest admission: an
/// operation sealed during the first admission is judged a member's whether the replica projected
/// the removal and readmission before or after it, and a grant without capabilities still makes
/// a member.
#[test]
fn the_judge_reads_membership_as_of_the_operations_revision_across_a_readmission() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 612).await;
        let space = anchor.ctx.space;
        let owner = anchor_device_key(&person());
        let holder = guest(0x74);
        let key = holder.public_key();
        let admitted = propose(&mut anchor, &owner, admit(&key, Capabilities::NONE, None))
            .await
            .unwrap();
        let wrote = join(&mut anchor, &holder, "holder.desktop", 1).await;
        let device = device_named("holder.desktop");
        assert!(!member_at(&mut anchor, space, &device, admitted - 1).await);
        assert!(member_at(&mut anchor, space, &device, wrote).await);

        let removed = propose(&mut anchor, &owner, remove_person(&key))
            .await
            .unwrap();
        let readmitted = propose(
            &mut anchor,
            &owner,
            admit(&key, Capabilities::COMMENT, None),
        )
        .await
        .unwrap();
        assert!(removed > wrote && readmitted > removed);
        for (revision, member) in [
            (admitted - 1, false),
            (admitted, true),
            (wrote, true),
            (removed, false),
            (readmitted - 1, false),
            (readmitted, true),
        ] {
            assert_eq!(
                member_at(&mut anchor, space, &device, revision).await,
                member,
                "revision {revision}"
            );
        }
    });
}

pub(super) async fn stop_sharing(
    anchor: &mut Replica,
    child: &mut Shared,
) -> Result<crate::StopSharing, ProposalRejection> {
    let ctx: SpaceContext = child.ctx.clone();
    anchor
        .engine
        .stop_sharing(
            &mut anchor.conn,
            &ctx,
            &mut child.anchor.local(),
            anchor.now_ms,
            &mut || [8; 32],
        )
        .await
        .unwrap()
}

pub(super) async fn suspended(replica: &mut Replica, space: SpaceId) -> bool {
    replica
        .engine
        .space_suspended(&mut replica.conn, space)
        .await
        .unwrap()
}

/// Stop sharing removes every person the space admitted, leaves the people its parent gives it
/// to the mirror, and keeps the space open, so it seals and admits people again. A closure
/// needs `manage_space`, refuses while anyone else holds a grant, never applies to a personal
/// space, ends the log, and keeps the space from sealing.
#[test]
fn stop_sharing_removes_the_people_of_the_space_and_a_closure_ends_it() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 612).await;
        let owner = anchor_device_key(&person());
        let mut child = inheriting_child(&mut anchor, 66).await;
        let space = child.ctx.space;
        let inherited = guest(0x73).public_key();
        propose(
            &mut anchor,
            &owner,
            admit(&inherited, AccessLevel::CanEdit.capabilities(), None),
        )
        .await
        .unwrap();
        assert_eq!(mirror(&mut anchor, &mut child).await.unwrap().len(), 1);
        let holder = guest(0x74);
        let holder_key = holder.public_key();
        let members = Capabilities::COMMENT.union(Capabilities::MANAGE_MEMBERS);
        propose_in_child(
            &mut anchor,
            &mut child,
            &owner,
            admit(&holder_key, members, None),
        )
        .await
        .unwrap();
        propose_in_child(
            &mut anchor,
            &mut child,
            &device_key(&holder, 0),
            person_device(&holder, "holder-desktop", 0),
        )
        .await
        .unwrap();

        // The personal space never closes, a signer without `manage_space` never closes a
        // space, and the owner does not close one anybody else still holds.
        assert_eq!(
            propose(&mut anchor, &owner, Entry::SpaceClose).await,
            Err(ProposalRejection::NotPermitted)
        );
        assert_eq!(
            propose_in_child(
                &mut anchor,
                &mut child,
                &device_key(&holder, 0),
                Entry::SpaceClose
            )
            .await,
            Err(ProposalRejection::NotPermitted)
        );
        assert_eq!(
            propose_in_child(&mut anchor, &mut child, &owner, Entry::SpaceClose).await,
            Err(ProposalRejection::PeopleRemain)
        );
        assert!(!suspended(&mut anchor, space).await);

        // Only the child's anchor stops sharing.
        let ctx = child.ctx.clone();
        let refused = anchor
            .engine
            .stop_sharing(
                &mut anchor.conn,
                &ctx,
                &mut child.writer.local(),
                anchor.now_ms,
                &mut || [8; 32],
            )
            .await
            .unwrap();
        assert_eq!(refused, Err(ProposalRejection::NotAnchor));

        assert_eq!(
            stop_sharing(&mut anchor, &mut child).await,
            Ok(crate::StopSharing::Stopped),
            "a space without key epochs stops in one step"
        );
        assert!(
            person_row(&mut anchor, space, &holder_key)
                .await
                .2
                .is_some()
        );
        assert!(
            person_row(&mut anchor, space, &inherited).await.2.is_none(),
            "the parent still gives this person the child"
        );
        propose(&mut anchor, &owner, remove_person(&inherited))
            .await
            .unwrap();
        assert_eq!(mirror(&mut anchor, &mut child).await.unwrap().len(), 1);
        assert!(person_row(&mut anchor, space, &inherited).await.2.is_some());

        // The space stays open, so sharing it again is one admission. The clock moves on, since
        // a removal signed at the same instant as the first would be the same proposal.
        assert!(!suspended(&mut anchor, space).await);
        anchor.now_ms += 1;
        propose_in_child(
            &mut anchor,
            &mut child,
            &owner,
            admit(&holder_key, Capabilities::COMMENT, None),
        )
        .await
        .unwrap();
        assert_eq!(
            stop_sharing(&mut anchor, &mut child).await,
            Ok(crate::StopSharing::Stopped)
        );

        let closed = propose_in_child(&mut anchor, &mut child, &owner, Entry::SpaceClose)
            .await
            .unwrap();
        let view = anchor
            .engine
            .authorization(&mut anchor.conn, &ctx)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(view.closed_revision, Some(closed));
        assert!(removed_at(&view, "holder-desktop").is_some());
        assert!(suspended(&mut anchor, space).await);
        assert!(child.seal(&mut anchor).await.suspended);

        // The log ends at the closure, and neither the mirror nor another step changes it.
        anchor.now_ms += 1;
        assert_eq!(
            propose_in_child(
                &mut anchor,
                &mut child,
                &owner,
                admit(&holder_key, Capabilities::COMMENT, None)
            )
            .await,
            Err(ProposalRejection::SpaceClosed)
        );
        assert_eq!(mirror(&mut anchor, &mut child).await, Ok(Vec::new()));
        assert_eq!(
            stop_sharing(&mut anchor, &mut child).await,
            Ok(crate::StopSharing::Stopped)
        );
        let personal = anchor.ctx.space;
        assert!(!suspended(&mut anchor, personal).await);
    });
}

pub(super) fn space_parent(parent: SpaceId, membership: SpaceMembership) -> Entry {
    Entry::SpaceParent(SpaceParent { parent, membership })
}

/// A space parent entry makes a top-level space the inheriting child of another space of the
/// same owner: the parent's people arrive at once as inherited grants, and the guests the space
/// admitted itself keep their direct grants. It needs `manage_space`, a parent the anchor holds,
/// and no cycle, and a space takes one.
#[test]
fn space_parent_on_a_space_with_a_guest_keeps_the_guest() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 613).await;
        let owner = anchor_device_key(&person());
        let mut parent = Shared::found(&mut anchor, PROJECT, 67).await;
        parent.anchor.keys = Some(TestKeys::new(anchor_device_key(&person())));
        let mut child = Shared::found(&mut anchor, "project-adopted", 68).await;
        child.anchor.keys = Some(TestKeys::new(anchor_device_key(&person())));
        let holder = guest(0x75).public_key();
        let edit = AccessLevel::CanEdit.capabilities();
        propose_in_child(&mut anchor, &mut parent, &owner, admit(&holder, edit, None))
            .await
            .unwrap();
        let visitor = guest(0x76);
        let visitor_key = visitor.public_key();
        let comment = Capabilities::COMMENT;
        propose_in_child(
            &mut anchor,
            &mut child,
            &owner,
            admit(&visitor_key, comment, None),
        )
        .await
        .unwrap();
        propose_in_child(
            &mut anchor,
            &mut child,
            &device_key(&visitor, 0),
            person_device(&visitor, "visitor-desktop", 0),
        )
        .await
        .unwrap();
        let space = child.ctx.space;
        let personal = anchor.ctx.space;

        // A guest without `manage_space` moves nothing, and the parent is another shared space
        // the anchor holds, never the space itself or the personal space.
        let inherit = SpaceMembership::Inherit;
        let refusals = [
            (
                device_key(&visitor, 0),
                parent.ctx.space,
                ProposalRejection::NotPermitted,
            ),
            (
                anchor_device_key(&person()),
                space,
                ProposalRejection::Malformed,
            ),
            (
                anchor_device_key(&person()),
                personal,
                ProposalRejection::NotPermitted,
            ),
            (
                anchor_device_key(&person()),
                SpaceId::from_bytes([0x9c; 16]),
                ProposalRejection::CatchingUp,
            ),
        ];
        for (signer, named, rejection) in refusals {
            assert_eq!(
                propose_in_child(
                    &mut anchor,
                    &mut child,
                    &signer,
                    space_parent(named, inherit)
                )
                .await,
                Err(rejection)
            );
        }
        assert_eq!(
            anchor
                .engine
                .space_parent(&mut anchor.conn, &child.ctx)
                .await
                .unwrap(),
            None,
            "a refused link sets no parent"
        );

        propose_in_child(
            &mut anchor,
            &mut child,
            &owner,
            space_parent(parent.ctx.space, inherit),
        )
        .await
        .unwrap();
        assert_eq!(
            anchor
                .engine
                .space_parent(&mut anchor.conn, &child.ctx)
                .await
                .unwrap(),
            Some(SpaceParent {
                parent: parent.ctx.space,
                membership: inherit,
            })
        );
        assert_eq!(
            anchor
                .engine
                .space_parent(&mut anchor.conn, &parent.ctx)
                .await
                .unwrap(),
            None
        );
        assert_eq!(mirror(&mut anchor, &mut child).await.unwrap().len(), 1);
        assert_eq!(
            person_row(&mut anchor, space, &holder).await,
            (None, Some(i64::from(edit.bits())), None)
        );
        assert_eq!(
            person_row(&mut anchor, space, &visitor_key).await,
            (Some(i64::from(comment.bits())), None, None)
        );

        // A space takes one parent, and the parent never follows its own child.
        assert_eq!(
            propose_in_child(
                &mut anchor,
                &mut child,
                &owner,
                space_parent(parent.ctx.space, SpaceMembership::Explicit)
            )
            .await,
            Err(ProposalRejection::NotPermitted)
        );
        assert_eq!(
            propose_in_child(
                &mut anchor,
                &mut parent,
                &owner,
                space_parent(space, inherit)
            )
            .await,
            Err(ProposalRejection::NotPermitted)
        );

        // The parent's later changes follow into the child.
        propose_in_child(&mut anchor, &mut parent, &owner, remove_person(&holder))
            .await
            .unwrap();
        assert_eq!(mirror(&mut anchor, &mut child).await.unwrap().len(), 1);
        assert!(person_row(&mut anchor, space, &holder).await.2.is_some());
        assert_eq!(
            person_row(&mut anchor, space, &visitor_key).await,
            (Some(i64::from(comment.bits())), None, None)
        );
    });
}

/// Stopping the share of a parent that adopted an earlier share through a space parent entry
/// ends the grants the adopted space inherited at its next mirror pass, even though the parent
/// never bound it: the judge refuses the parent's people a write there from then on, while the
/// guest the adopted space admitted itself keeps writing.
#[test]
fn stopping_the_parent_share_ends_what_an_adopted_space_inherited() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 614).await;
        let owner = anchor_device_key(&person());
        let mut parent = Shared::found(&mut anchor, PROJECT, 69).await;
        parent.anchor.keys = Some(TestKeys::new(anchor_device_key(&person())));
        let mut child = Shared::found(&mut anchor, "project-adopted", 70).await;
        child.anchor.keys = Some(TestKeys::new(anchor_device_key(&person())));
        let space = child.ctx.space;
        let edit = AccessLevel::CanEdit.capabilities();

        // The earlier share admits its own guest, then the project share adopts it.
        let visitor = guest(0x77);
        let visitor_key = visitor.public_key();
        propose_in_child(
            &mut anchor,
            &mut child,
            &owner,
            admit(&visitor_key, edit, None),
        )
        .await
        .unwrap();
        propose_in_child(
            &mut anchor,
            &mut child,
            &device_key(&visitor, 0),
            person_device(&visitor, "visitor-laptop", 0),
        )
        .await
        .unwrap();
        let member = guest(0x78);
        let member_key = member.public_key();
        propose_in_child(
            &mut anchor,
            &mut parent,
            &owner,
            admit(&member_key, edit, None),
        )
        .await
        .unwrap();
        propose_in_child(
            &mut anchor,
            &mut child,
            &owner,
            space_parent(parent.ctx.space, SpaceMembership::Inherit),
        )
        .await
        .unwrap();
        let inherited = mirror(&mut anchor, &mut child).await.unwrap();
        assert_eq!(inherited.len(), 1);
        let enrolled = propose_in_child(
            &mut anchor,
            &mut child,
            &device_key(&member, 0),
            person_device(&member, "member-laptop", 0),
        )
        .await
        .unwrap();
        let member_laptop = device_named("member-laptop");
        let visitor_laptop = device_named("visitor-laptop");
        for device in [&member_laptop, &visitor_laptop] {
            assert!(
                crate::enforce::Judge::load(&mut anchor.conn, space, device, enrolled)
                    .await
                    .unwrap()
                    .grants(crate::manifest::scopes::Capability::EditTasks),
                "{device} writes while the project is shared"
            );
        }

        assert_eq!(
            stop_sharing(&mut anchor, &mut parent).await,
            Ok(crate::StopSharing::Stopped),
            "a parent without key epochs stops in one step"
        );
        assert_eq!(
            person_row(&mut anchor, space, &member_key).await,
            (None, Some(i64::from(edit.bits())), None),
            "the adopted space keeps the grant until its own pass"
        );

        let ended = mirror(&mut anchor, &mut child).await.unwrap();
        assert_eq!(ended.len(), 1, "one removal of the inherited grant");
        let after = *ended.last().unwrap();
        assert!(
            person_row(&mut anchor, space, &member_key)
                .await
                .2
                .is_some()
        );
        assert_eq!(
            person_row(&mut anchor, space, &visitor_key).await,
            (Some(i64::from(edit.bits())), None, None)
        );
        assert!(
            !crate::enforce::Judge::load(&mut anchor.conn, space, &member_laptop, after)
                .await
                .unwrap()
                .grants(crate::manifest::scopes::Capability::Member),
            "the project's people no longer write in the adopted space"
        );
        assert!(
            crate::enforce::Judge::load(&mut anchor.conn, space, &visitor_laptop, after)
                .await
                .unwrap()
                .grants(crate::manifest::scopes::Capability::EditTasks),
            "the adopted space's own guest keeps writing"
        );

        // Nothing comes back on later passes, and the adopted space stays shared.
        assert_eq!(mirror(&mut anchor, &mut child).await, Ok(Vec::new()));
        assert!(!suspended(&mut anchor, space).await);
    });
}

/// A guest the earlier share admitted itself who also joined the project that adopted it keeps
/// the share when the project removes them: the anchor removes none of their devices there, a
/// checkpoint still answers to the share alone, and they keep writing at their own level. A
/// member who reached the share only through the project leaves with the project's removal.
#[test]
fn a_project_removal_leaves_a_direct_guest_of_an_adopted_space_in_place() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 615).await;
        let owner = anchor_device_key(&person());
        let mut parent = Shared::found(&mut anchor, PROJECT, 71).await;
        parent.anchor.keys = Some(TestKeys::new(anchor_device_key(&person())));
        let mut child = Shared::found(&mut anchor, "project-adopted", 72).await;
        child.anchor.keys = Some(TestKeys::new(anchor_device_key(&person())));
        let space = child.ctx.space;
        let edit = AccessLevel::CanEdit.capabilities();

        let visitor = guest(0x79);
        let visitor_key = visitor.public_key();
        propose_in_child(
            &mut anchor,
            &mut child,
            &owner,
            admit(&visitor_key, edit, None),
        )
        .await
        .unwrap();
        propose_in_child(
            &mut anchor,
            &mut child,
            &device_key(&visitor, 0),
            person_device(&visitor, "visitor-laptop", 0),
        )
        .await
        .unwrap();
        let member = guest(0x7a);
        let member_key = member.public_key();
        for (holder, device) in [(&visitor, "visitor-laptop"), (&member, "member-laptop")] {
            propose_in_child(
                &mut anchor,
                &mut parent,
                &owner,
                admit(&holder.public_key(), edit, None),
            )
            .await
            .unwrap();
            propose_in_child(
                &mut anchor,
                &mut parent,
                &device_key(holder, 0),
                person_device(holder, device, 0),
            )
            .await
            .unwrap();
        }
        propose_in_child(
            &mut anchor,
            &mut child,
            &owner,
            space_parent(parent.ctx.space, SpaceMembership::Inherit),
        )
        .await
        .unwrap();
        assert_eq!(mirror(&mut anchor, &mut child).await.unwrap().len(), 2);
        propose_in_child(
            &mut anchor,
            &mut child,
            &device_key(&member, 0),
            person_device(&member, "member-laptop", 0),
        )
        .await
        .unwrap();

        for holder in [&visitor_key, &member_key] {
            propose_in_child(&mut anchor, &mut parent, &owner, remove_person(holder))
                .await
                .unwrap();
        }
        let child_ctx = child.ctx.clone();
        let visitor_laptop = device_named("visitor-laptop");
        let member_laptop = device_named("member-laptop");
        assert_eq!(
            anchor
                .engine
                .removed_in_parent(&mut anchor.conn, &child_ctx)
                .await
                .unwrap(),
            vec![member_laptop.clone()],
            "only the device that came in through the project follows its removal"
        );
        let charter_parent = anchor.ctx.space;
        assert_eq!(
            anchor
                .engine
                .parents_of_device(&mut anchor.conn, &child_ctx, &visitor_laptop)
                .await
                .unwrap(),
            vec![charter_parent],
            "the project no longer governs the direct guest's device"
        );
        assert_eq!(
            anchor
                .engine
                .parents_of_device(&mut anchor.conn, &child_ctx, &member_laptop)
                .await
                .unwrap(),
            vec![charter_parent, parent.ctx.space]
        );

        let ended = mirror(&mut anchor, &mut child).await.unwrap();
        assert!(!ended.is_empty(), "the inherited grants end");
        let after = *ended.last().unwrap();
        assert_eq!(
            person_row(&mut anchor, space, &visitor_key).await,
            (Some(i64::from(edit.bits())), None, None),
            "the direct grant stays"
        );
        let access = person_access_in(&mut anchor, &child_ctx, &visitor_key).await;
        assert!(access.member);
        assert_eq!(access.devices, vec![visitor_laptop.clone()]);
        assert!(
            crate::enforce::Judge::load(&mut anchor.conn, space, &visitor_laptop, after)
                .await
                .unwrap()
                .grants(crate::manifest::scopes::Capability::EditTasks),
            "the direct guest keeps writing at their level"
        );
        assert!(
            !person_access_in(&mut anchor, &child_ctx, &member_key)
                .await
                .member,
            "the project's own member leaves"
        );
    });
}

async fn person_access_in(
    replica: &mut Replica,
    ctx: &SpaceContext,
    person: &PersonPublicKey,
) -> PersonAccessView {
    replica
        .engine
        .person_access(&mut replica.conn, ctx, person)
        .await
        .unwrap()
        .expect("the space has a charter")
}

#[test]
fn a_person_may_always_leave_and_the_owner_never_leaves_by_removal() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 650).await;
        let owner = anchor_device_key(&person());
        let leaver = guest(0x90);
        let other = guest(0x91);
        for holder in [&leaver, &other] {
            propose(
                &mut anchor,
                &owner,
                admit(
                    &holder.public_key(),
                    AccessLevel::CanEdit.capabilities(),
                    None,
                ),
            )
            .await
            .unwrap();
        }
        join(&mut anchor, &leaver, "leaver.desktop", 1).await;
        join(&mut anchor, &other, "other.desktop", 2).await;
        let leaver_device = device_key(&leaver, 1);

        // Without manage members a person removes nobody else, and nobody removes the owner.
        assert_eq!(
            propose(
                &mut anchor,
                &leaver_device,
                remove_person(&other.public_key())
            )
            .await,
            Err(ProposalRejection::NotPermitted)
        );
        assert_eq!(
            propose(&mut anchor, &owner, remove_person(&person().public_key())).await,
            Err(ProposalRejection::NamesOwner)
        );

        let left = propose(
            &mut anchor,
            &leaver_device,
            remove_person(&leaver.public_key()),
        )
        .await
        .unwrap();
        let after = view(&mut anchor).await;
        assert_eq!(removed_at(&after, "leaver.desktop"), Some(left));
        assert_eq!(removed_at(&after, "other.desktop"), None);
        let space = anchor.ctx.space;
        assert_eq!(
            person_row(&mut anchor, space, &leaver.public_key()).await,
            (None, None, Some(i64::try_from(left).unwrap()))
        );
    });
}

async fn person_access(replica: &mut Replica, person: &PersonPublicKey) -> PersonAccessView {
    let ctx = replica.ctx.clone();
    replica
        .engine
        .person_access(&mut replica.conn, &ctx, person)
        .await
        .unwrap()
        .expect("the space has a charter")
}

async fn device_person(replica: &mut Replica, device_id: &str) -> Option<PersonPublicKey> {
    let ctx = replica.ctx.clone();
    replica
        .engine
        .device_person(&mut replica.conn, &ctx, device_id)
        .await
        .unwrap()
}

#[test]
fn the_access_of_a_person_lists_their_grant_and_enrolled_devices() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 651).await;
        let owner = anchor_device_key(&person());
        let holder = guest(0x92);
        let holder_key = holder.public_key();
        let edit = AccessLevel::CanEdit.capabilities();
        let ends = now(&anchor) + HOUR_MS;
        let outsider = PersonAccessView {
            member: false,
            capabilities: Capabilities::NONE,
            expires_at_ms: None,
            admitted_revision: None,
            devices: Vec::new(),
        };
        assert_eq!(person_access(&mut anchor, &holder_key).await, outsider);
        let owner_access = person_access(&mut anchor, &person().public_key()).await;
        assert!(owner_access.member);
        assert_eq!(owner_access.expires_at_ms, None);
        assert!(owner_access.devices.contains(&ANCHOR_DEVICE_ID.to_owned()));

        let admitted = propose(&mut anchor, &owner, admit(&holder_key, edit, Some(ends)))
            .await
            .unwrap();
        assert_eq!(
            person_access(&mut anchor, &holder_key).await,
            PersonAccessView {
                member: true,
                capabilities: edit,
                expires_at_ms: Some(ends),
                admitted_revision: Some(admitted),
                devices: Vec::new(),
            }
        );
        join(&mut anchor, &holder, "holder.desktop", 1).await;
        assert_eq!(
            person_access(&mut anchor, &holder_key).await.devices,
            vec![device_named("holder.desktop")]
        );
        let device = device_named("holder.desktop");
        assert_eq!(device_person(&mut anchor, &device).await, Some(holder_key));
        assert_eq!(
            device_person(&mut anchor, ANCHOR_DEVICE_ID).await,
            Some(person().public_key())
        );
        let stranger = device_named("stranger.desktop");
        assert_eq!(device_person(&mut anchor, &stranger).await, None);

        propose(&mut anchor, &owner, remove_person(&holder_key))
            .await
            .unwrap();
        assert_eq!(person_access(&mut anchor, &holder_key).await, outsider);
        assert_eq!(device_person(&mut anchor, &device).await, None);
    });
}

async fn end_unenrolled(
    replica: &mut Replica,
    now_ms: u64,
    deadlines: &BTreeMap<PersonPublicKey, UnenrolledDeadline>,
) -> Result<Vec<u64>, ProposalRejection> {
    let ctx = replica.ctx.clone();
    replica
        .engine
        .end_unenrolled(
            &mut replica.conn,
            &ctx,
            &mut replica.identity.local(),
            now_ms,
            deadlines,
            &mut || [9; 32],
        )
        .await
        .unwrap()
}

#[test]
fn only_the_anchor_removes_a_person_who_enrolled_no_device_by_the_deadline() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 652).await;
        anchor.identity.keys = Some(TestKeys::new(anchor_device_key(&person())));
        let owner = anchor_device_key(&person());
        let enrolled = guest(0x93);
        let absent = guest(0x94);
        let unknown = guest(0x95).public_key();
        let mut admitted = Vec::new();
        for holder in [&enrolled, &absent] {
            let revision = propose(
                &mut anchor,
                &owner,
                admit(
                    &holder.public_key(),
                    AccessLevel::CanEdit.capabilities(),
                    None,
                ),
            )
            .await
            .unwrap();
            admitted.push(revision);
        }
        join(&mut anchor, &enrolled, "enrolled.desktop", 1).await;
        let deadline = now(&anchor) + HOUR_MS;
        let at = |admitted_revision| UnenrolledDeadline {
            admitted_revision,
            deadline_ms: deadline,
        };
        let deadlines: BTreeMap<PersonPublicKey, UnenrolledDeadline> = [
            (enrolled.public_key(), at(admitted[0])),
            (absent.public_key(), at(admitted[1])),
            (unknown, at(1)),
        ]
        .into_iter()
        .collect();
        let mut member = Replica::new(1, 652).await;
        member.pull(&mut anchor).await;

        let early = u64::try_from(deadline - 1).unwrap();
        assert_eq!(
            end_unenrolled(&mut anchor, early, &deadlines).await,
            Ok(Vec::new())
        );
        let late = u64::try_from(deadline).unwrap();
        assert_eq!(
            end_unenrolled(&mut member, late, &deadlines).await,
            Err(ProposalRejection::NotAnchor)
        );

        let ended = end_unenrolled(&mut anchor, late, &deadlines).await.unwrap();
        assert_eq!(ended.len(), 1);
        assert!(
            !person_access(&mut anchor, &absent.public_key())
                .await
                .member
        );
        assert!(
            person_access(&mut anchor, &enrolled.public_key())
                .await
                .member
        );
        assert_eq!(
            end_unenrolled(&mut anchor, late, &deadlines).await,
            Ok(Vec::new())
        );
    });
}

#[test]
fn an_unenrolled_deadline_ends_only_the_admission_it_belongs_to() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 653).await;
        anchor.identity.keys = Some(TestKeys::new(anchor_device_key(&person())));
        let owner = anchor_device_key(&person());
        let edit = AccessLevel::CanEdit.capabilities();
        let departed = guest(0x96);
        let returning = guest(0x97).public_key();

        // A person who enrolled a device under the admission and later removed their only one.
        let departed_admit = propose(
            &mut anchor,
            &owner,
            admit(&departed.public_key(), edit, None),
        )
        .await
        .unwrap();
        join(&mut anchor, &departed, "departed.desktop", 1).await;
        let leave_device = Entry::PersonDeviceRemove(PersonDeviceRemove {
            person_key: departed.public_key(),
            device_id: device_named("departed.desktop"),
        });
        propose(&mut anchor, &device_key(&departed, 1), leave_device)
            .await
            .unwrap();
        assert!(
            person_access(&mut anchor, &departed.public_key())
                .await
                .devices
                .is_empty()
        );

        // A person removed and admitted again, whose first deadline is stale. The second admit
        // differs from the first, so it is a fresh proposal rather than a replay.
        let first_admit = propose(&mut anchor, &owner, admit(&returning, edit, None))
            .await
            .unwrap();
        propose(&mut anchor, &owner, remove_person(&returning))
            .await
            .unwrap();
        let second_admit = propose(
            &mut anchor,
            &owner,
            admit(&returning, Capabilities::COMMENT, None),
        )
        .await
        .unwrap();
        assert_eq!(
            person_access(&mut anchor, &returning)
                .await
                .admitted_revision,
            Some(second_admit)
        );

        let deadline = now(&anchor) + HOUR_MS;
        let late = u64::try_from(deadline).unwrap();
        let at = |admitted_revision| UnenrolledDeadline {
            admitted_revision,
            deadline_ms: deadline,
        };
        let stale: BTreeMap<PersonPublicKey, UnenrolledDeadline> = [
            (departed.public_key(), at(departed_admit)),
            (returning, at(first_admit)),
        ]
        .into_iter()
        .collect();
        assert_eq!(
            end_unenrolled(&mut anchor, late, &stale).await,
            Ok(Vec::new()),
            "neither a past enrollment nor an earlier admission's deadline removes anyone"
        );
        assert!(
            person_access(&mut anchor, &departed.public_key())
                .await
                .member
        );
        assert!(person_access(&mut anchor, &returning).await.member);

        let current: BTreeMap<PersonPublicKey, UnenrolledDeadline> =
            [(returning, at(second_admit))].into_iter().collect();
        assert_eq!(
            end_unenrolled(&mut anchor, late, &current)
                .await
                .unwrap()
                .len(),
            1
        );
        assert!(!person_access(&mut anchor, &returning).await.member);
    });
}
