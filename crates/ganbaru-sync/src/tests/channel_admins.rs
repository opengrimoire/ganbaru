//! Admins of a private Chat channel: a current admin grants and takes away
//! [`Capabilities::CHANNEL_ADMIN`] in an explicit entry, every desktop of the channel may offer
//! an admin key, and only an admin takes the anchor with the key their desktop offered. Nobody
//! else gains anything: a member without the grant neither grants it nor takes the anchor, a
//! phone never offers a key, and a space other than a channel admits no offer at all.

use ganbaru_contacts::PersonKeyPair;
use ganbaru_sync_contracts::{
    AdminKeyPair, AdminPublicKey, Capabilities, DeviceCertificate, DeviceKey, DeviceKind,
    EncryptionKeyPair, Entry, Handover, Proposal, ProposalRejection, ScopeKind, SignedProposal,
    SpaceMembership, sign_proposal,
};

use super::block_on;
use super::people::{
    access, admit, bound_child, device_named, guest, person_device, propose, propose_in_child,
    proven_device, tls_identity_of,
};
use super::replica::{
    ANCHOR_DEVICE_ID, Identity, Replica, anchor_device_key, device_admin, device_key, person,
};
use super::seal_firewall::Shared;

/// The key index and label of the first admin's desktop.
const CAROL: usize = 11;
const CAROL_DESKTOP: &str = "carol.desktop";
/// The key index and label of the member's desktop.
const DAVE: usize = 12;
const DAVE_DESKTOP: &str = "dave.desktop";
/// The key index and label of the first admin's phone.
const CAROL_PHONE_INDEX: usize = 13;
const CAROL_PHONE: &str = "carol.phone";

/// What a channel member holds before anyone grants them admin.
fn member() -> Capabilities {
    Capabilities::COMMENT
}

/// What a channel admin holds.
fn admin() -> Capabilities {
    Capabilities::COMMENT.union(Capabilities::CHANNEL_ADMIN)
}

/// Admits `holder` to the project with edit access and to the channel as a commenting member,
/// and enrolls their desktop labeled `label` with key `index` in the channel.
async fn member_of(
    anchor: &mut Replica,
    channel: &mut Shared,
    holder: &PersonKeyPair,
    label: &str,
    index: usize,
) {
    let owner = anchor_device_key(&person());
    let key = holder.public_key();
    propose(
        anchor,
        &owner,
        admit(&key, Capabilities::EDIT_TASKS.union(member()), None),
    )
    .await
    .unwrap();
    propose_in_child(anchor, channel, &owner, admit(&key, member(), None))
        .await
        .unwrap();
    propose_in_child(
        anchor,
        channel,
        &device_key(holder, index),
        person_device(holder, label, index),
    )
    .await
    .unwrap();
}

/// The device key entry of the desktop labeled `label`, with key `index`, offering `offered`.
async fn offer(
    anchor: &mut Replica,
    channel: &mut Shared,
    holder: &PersonKeyPair,
    label: &str,
    index: usize,
    offered: AdminPublicKey,
) -> Result<u64, ProposalRejection> {
    propose_in_child(
        anchor,
        channel,
        &device_key(holder, index),
        Entry::DeviceKey(DeviceKey {
            device_id: device_named(label),
            encryption_key: EncryptionKeyPair::generate().unwrap().public_key(),
            admin_key: Some(offered),
        }),
    )
    .await
}

/// The take of `channel`'s anchor by the desktop labeled `label`, signed by `admin`.
async fn take(
    anchor: &mut Replica,
    channel: &mut Shared,
    holder: &PersonKeyPair,
    label: &str,
    index: usize,
    admin: &AdminKeyPair,
) -> Result<u64, ProposalRejection> {
    let ctx = channel.ctx.clone();
    let target = device_named(label);
    let point = anchor
        .engine
        .handover_point(&mut anchor.conn, &ctx, &admin.public_key(), &target)
        .await
        .unwrap()
        .unwrap();
    let signed: SignedProposal = sign_proposal(
        &Proposal {
            space: ctx.space,
            charter: channel.charter,
            author: admin.public_key(),
            created_at_ms: i64::try_from(anchor.now_ms).unwrap(),
            entry: Entry::Handover(Handover {
                new_anchor_device_id: target.clone(),
                epoch: point.epoch + 1,
                continues_from_revision: point.revision,
                continues_from_hash: point.entry_hash,
            }),
        },
        admin,
    )
    .unwrap();
    let mut taker = Identity::new([0x6a; 32], &device_key(holder, index), &target, None);
    anchor
        .engine
        .seal_handover(
            &mut anchor.conn,
            &ctx,
            &signed,
            None,
            &mut taker.local(),
            anchor.now_ms,
        )
        .await
        .unwrap()
}

#[test]
fn a_channel_admin_grants_admin_and_a_member_without_it_grants_nothing() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 680).await;
        let owner = anchor_device_key(&person());
        let mut channel = bound_child(
            &mut anchor,
            90,
            SpaceMembership::Explicit,
            ScopeKind::ChatChannel,
        )
        .await;
        let ctx = channel.ctx.clone();
        let carol = guest(0x91);
        let dave = guest(0x92);
        member_of(&mut anchor, &mut channel, &carol, CAROL_DESKTOP, CAROL).await;
        member_of(&mut anchor, &mut channel, &dave, DAVE_DESKTOP, DAVE).await;

        // A member grants nobody admin, least of all themselves.
        for target in [carol.public_key(), dave.public_key()] {
            assert!(
                propose_in_child(
                    &mut anchor,
                    &mut channel,
                    &device_key(&dave, DAVE),
                    access(&target, admin()),
                )
                .await
                .is_err()
            );
        }

        // The founder grants Carol admin, and Carol, an admin, grants Dave and takes it back.
        propose_in_child(
            &mut anchor,
            &mut channel,
            &owner,
            access(&carol.public_key(), admin()),
        )
        .await
        .unwrap();
        propose_in_child(
            &mut anchor,
            &mut channel,
            &device_key(&carol, CAROL),
            access(&dave.public_key(), admin()),
        )
        .await
        .unwrap();
        let admins = anchor
            .engine
            .channel_admins(&mut anchor.conn, &ctx)
            .await
            .unwrap()
            .unwrap();
        let mut expected = vec![person().public_key(), carol.public_key(), dave.public_key()];
        expected.sort();
        assert_eq!(admins.admins, expected);
        assert!(!admins.candidates.contains(&person().public_key()));
        assert!(!admins.orphaned, "the founder still holds the project");
        propose_in_child(
            &mut anchor,
            &mut channel,
            &device_key(&carol, CAROL),
            access(&dave.public_key(), member()),
        )
        .await
        .unwrap();
        let admins = anchor
            .engine
            .channel_admins(&mut anchor.conn, &ctx)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(admins.candidates, vec![carol.public_key()]);

        // The project's narrowing never takes the channel's admin grant away.
        let narrowed = anchor
            .engine
            .narrow_to_parent(
                &mut anchor.conn,
                &ctx,
                &mut channel.anchor.local(),
                anchor.now_ms,
                &mut || [9; 32],
            )
            .await
            .unwrap();
        assert_eq!(narrowed, Ok(Vec::new()));

        // Only the channel admits an offer, and only from a desktop.
        let personal_offer = propose(
            &mut anchor,
            &owner,
            Entry::DeviceKey(DeviceKey {
                device_id: ANCHOR_DEVICE_ID.to_owned(),
                encryption_key: EncryptionKeyPair::generate().unwrap().public_key(),
                admin_key: Some(device_admin(30).public_key()),
            }),
        )
        .await;
        assert_eq!(personal_offer, Err(ProposalRejection::NotPermitted));
        let phone = DeviceCertificate {
            person_key: carol.public_key(),
            device_id: device_named(CAROL_PHONE),
            device_key: device_key(&carol, CAROL_PHONE_INDEX).public_key(),
            tls_fingerprint: [0; 32],
            encryption_key: EncryptionKeyPair::generate().unwrap().public_key(),
            device_kind: DeviceKind::Mobile,
            issued_at_ms: 1,
        };
        propose_in_child(
            &mut anchor,
            &mut channel,
            &device_key(&carol, CAROL_PHONE_INDEX),
            Entry::PersonDevice(proven_device(phone, &carol, &tls_identity_of(CAROL_PHONE))),
        )
        .await
        .unwrap();
        assert_eq!(
            offer(
                &mut anchor,
                &mut channel,
                &carol,
                CAROL_PHONE,
                CAROL_PHONE_INDEX,
                device_admin(31).public_key(),
            )
            .await,
            Err(ProposalRejection::AdminNotDesktop)
        );
    });
}

#[test]
fn only_an_admin_takes_the_channel_anchor_with_the_key_their_desktop_offered() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 681).await;
        let owner = anchor_device_key(&person());
        let mut channel = bound_child(
            &mut anchor,
            91,
            SpaceMembership::Explicit,
            ScopeKind::ChatChannel,
        )
        .await;
        let ctx = channel.ctx.clone();
        let carol = guest(0x93);
        let dave = guest(0x94);
        member_of(&mut anchor, &mut channel, &carol, CAROL_DESKTOP, CAROL).await;
        member_of(&mut anchor, &mut channel, &dave, DAVE_DESKTOP, DAVE).await;
        propose_in_child(
            &mut anchor,
            &mut channel,
            &owner,
            access(&carol.public_key(), admin()),
        )
        .await
        .unwrap();
        let carol_admin = device_admin(CAROL);
        let dave_admin = device_admin(DAVE);
        offer(
            &mut anchor,
            &mut channel,
            &carol,
            CAROL_DESKTOP,
            CAROL,
            carol_admin.public_key(),
        )
        .await
        .unwrap();
        offer(
            &mut anchor,
            &mut channel,
            &dave,
            DAVE_DESKTOP,
            DAVE,
            dave_admin.public_key(),
        )
        .await
        .unwrap();
        // A key another desktop offered is never offered again.
        assert_eq!(
            offer(
                &mut anchor,
                &mut channel,
                &dave,
                DAVE_DESKTOP,
                DAVE,
                carol_admin.public_key(),
            )
            .await,
            Err(ProposalRejection::NotPermitted)
        );
        let admins = anchor
            .engine
            .channel_admins(&mut anchor.conn, &ctx)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            admins
                .offered
                .get(&device_named(CAROL_DESKTOP))
                .map(|offer| (offer.person, offer.key)),
            Some((carol.public_key(), carol_admin.public_key()))
        );
        assert_eq!(
            admins.successor,
            Some(device_named(CAROL_DESKTOP)),
            "the successor is an admin's desktop, never a member's"
        );

        // Dave offered a key but holds no admin grant, so no device of his takes the anchor,
        // with his key or with Carol's.
        assert!(
            take(
                &mut anchor,
                &mut channel,
                &dave,
                DAVE_DESKTOP,
                DAVE,
                &dave_admin
            )
            .await
            .is_err()
        );
        assert!(
            take(
                &mut anchor,
                &mut channel,
                &dave,
                DAVE_DESKTOP,
                DAVE,
                &carol_admin
            )
            .await
            .is_err()
        );
        let view = anchor
            .engine
            .authorization(&mut anchor.conn, &ctx)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(view.owner, person().public_key());

        // Carol, an admin, takes with the key her desktop offered and owns the channel.
        take(
            &mut anchor,
            &mut channel,
            &carol,
            CAROL_DESKTOP,
            CAROL,
            &carol_admin,
        )
        .await
        .unwrap();
        let view = anchor
            .engine
            .authorization(&mut anchor.conn, &ctx)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(view.owner, carol.public_key());
        assert_eq!(view.anchor_device_id, device_named(CAROL_DESKTOP));
    });
}
