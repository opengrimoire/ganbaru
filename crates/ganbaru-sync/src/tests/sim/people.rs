//! Hostile and racing scenarios over people, inherited membership, transfer, and closure:
//! every one ends with the narrowest access the log supports, the same on every replica.

use ganbaru_contacts::PersonKeyPair;
use ganbaru_sync_contracts::{
    AccessLevel, AdminKeyPair, Capabilities, DeviceRole, Entry, Handover, Proposal, SetRole,
    SignedProposal, SpaceMembership, sign_proposal,
};

use super::super::block_on;
use super::super::people::{
    admit, device_named, guest, member_at, mirror, person_device, person_row, propose_in_child,
    space_parent,
};
use super::super::replica::{
    Identity, Replica, anchor_admin, anchor_device_key, device_admin, device_key, person,
};
use super::super::seal_firewall::Shared;
use super::super::space_keys::TestKeys;
use crate::authorization::OWNER_CAPABILITIES;

/// The device a transfer candidate takes a shared space with.
const CANDIDATE_LABEL: &str = "candidate.desktop";
/// The key index of [`CANDIDATE_LABEL`] and of the admin key offered to it.
const CANDIDATE: usize = 7;

/// `entry` in `space`, signed by the admin key `admin`.
fn admin_signed(space: &Shared, admin: &AdminKeyPair, now_ms: u64, entry: Entry) -> SignedProposal {
    sign_proposal(
        &Proposal {
            space: space.ctx.space,
            charter: space.charter,
            author: admin.public_key(),
            created_at_ms: i64::try_from(now_ms).unwrap(),
            entry,
        },
        admin,
    )
    .unwrap()
}

/// A shared space founded on `anchor` whose anchor can sign.
async fn keyed_space(anchor: &mut Replica, root: &str, salt: u8) -> Shared {
    let mut space = Shared::found(anchor, root, salt).await;
    space.anchor.keys = Some(TestKeys::new(anchor_device_key(&person())));
    space
}

/// Moves `space` to `candidate`: full access that never ends, their desktop enrolled, the
/// owner's offer of an admin key to it, and the candidate's take as the new anchor.
async fn transfer(anchor: &mut Replica, space: &mut Shared, candidate: &PersonKeyPair) {
    let owner = anchor_device_key(&person());
    propose_in_child(
        anchor,
        space,
        &owner,
        admit(&candidate.public_key(), Capabilities::ALL, None),
    )
    .await
    .unwrap();
    propose_in_child(
        anchor,
        space,
        &device_key(candidate, CANDIDATE),
        person_device(candidate, CANDIDATE_LABEL, CANDIDATE),
    )
    .await
    .unwrap();
    let candidate_device = device_named(CANDIDATE_LABEL);
    let offer = Entry::SetRole(SetRole::Device {
        device_id: candidate_device.clone(),
        role: DeviceRole::Admin(device_admin(CANDIDATE).public_key()),
    });
    let offered = admin_signed(space, &anchor_admin(&person()), anchor.now_ms, offer);
    let ctx = space.ctx.clone();
    anchor
        .engine
        .sequence_proposal(
            &mut anchor.conn,
            &ctx,
            &offered,
            [7; 32],
            &mut space.anchor.local(),
            anchor.now_ms,
        )
        .await
        .unwrap()
        .unwrap();
    let taker = device_admin(CANDIDATE);
    let point = anchor
        .engine
        .handover_point(
            &mut anchor.conn,
            &ctx,
            &taker.public_key(),
            &candidate_device,
        )
        .await
        .unwrap()
        .unwrap();
    let take = Entry::Handover(Handover {
        new_anchor_device_id: candidate_device.clone(),
        epoch: point.epoch + 1,
        continues_from_revision: point.revision,
        continues_from_hash: point.entry_hash,
    });
    let signed = admin_signed(space, &taker, anchor.now_ms, take);
    let mut new_anchor = Identity::new(
        [0x5c; 32],
        &device_key(candidate, CANDIDATE),
        &candidate_device,
        None,
    );
    anchor
        .engine
        .seal_handover(
            &mut anchor.conn,
            &ctx,
            &signed,
            None,
            &mut new_anchor.local(),
            anchor.now_ms,
        )
        .await
        .unwrap()
        .unwrap();
    let view = anchor
        .engine
        .authorization(&mut anchor.conn, &ctx)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(view.anchor_device_id, candidate_device);
}

/// A space parent entry passes the anchor's checks once, and followers cannot check the parent
/// at all, so the child's anchor checks the parent again on every mirror: once the parent has
/// changed hands, the child mirrors nobody from it, least of all its new owner, and the people
/// the child admitted itself keep their grants.
#[test]
fn a_linked_child_stops_inheriting_from_a_parent_that_changed_hands() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 640).await;
        let owner = anchor_device_key(&person());
        let mut parent = keyed_space(&mut anchor, "project-parent", 81).await;
        let mut child = keyed_space(&mut anchor, "project-linked", 82).await;
        let member = guest(0x81).public_key();
        let edit = AccessLevel::CanEdit.capabilities();
        propose_in_child(&mut anchor, &mut parent, &owner, admit(&member, edit, None))
            .await
            .unwrap();
        let visitor = guest(0x82).public_key();
        let comment = Capabilities::COMMENT;
        propose_in_child(
            &mut anchor,
            &mut child,
            &owner,
            admit(&visitor, comment, None),
        )
        .await
        .unwrap();
        let inherit = SpaceMembership::Inherit;
        propose_in_child(
            &mut anchor,
            &mut child,
            &owner,
            space_parent(parent.ctx.space, inherit),
        )
        .await
        .unwrap();
        assert_eq!(mirror(&mut anchor, &mut child).await.unwrap().len(), 1);
        let space = child.ctx.space;
        assert_eq!(
            person_row(&mut anchor, space, &member).await,
            (None, Some(i64::from(edit.bits())), None)
        );

        let candidate = guest(0x83);
        transfer(&mut anchor, &mut parent, &candidate).await;
        assert_eq!(mirror(&mut anchor, &mut child).await.unwrap().len(), 1);
        assert!(person_row(&mut anchor, space, &member).await.2.is_some());
        // Losing the inherited grant ends membership in the access history the judge reads.
        let latest: i64 = sqlx::query_scalar(
            "SELECT member FROM sync_person_access WHERE space_id = ? AND person_key = ?
             ORDER BY revision DESC LIMIT 1",
        )
        .bind(space.as_bytes().as_slice())
        .bind(member.as_bytes().as_slice())
        .fetch_one(&mut anchor.conn)
        .await
        .unwrap();
        assert_eq!(latest, 0);
        let admitted: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM sync_people WHERE space_id = ? AND person_key = ?",
        )
        .bind(space.as_bytes().as_slice())
        .bind(candidate.public_key().as_bytes().as_slice())
        .fetch_one(&mut anchor.conn)
        .await
        .unwrap();
        assert_eq!(
            admitted, 0,
            "the parent's new owner never holds {OWNER_CAPABILITIES:?}"
        );
        assert_eq!(
            person_row(&mut anchor, space, &visitor).await,
            (Some(i64::from(comment.bits())), None, None)
        );
        assert_eq!(mirror(&mut anchor, &mut child).await, Ok(Vec::new()));
    });
}

/// A transfer moves ownership from its revision on: the new owner's operations sealed while they
/// were an admitted member stay a member's, as a replica that judged them before the transfer
/// judged them, and the previous owner is a member from the transfer on.
#[test]
fn a_new_owner_stays_a_member_at_revisions_before_the_transfer() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 641).await;
        let mut space = keyed_space(&mut anchor, "project-transferred", 83).await;
        let candidate = guest(0x84);
        transfer(&mut anchor, &mut space, &candidate).await;
        let id = space.ctx.space;
        let revision = |sql: &'static str| {
            sqlx::query_scalar::<_, i64>(sql)
                .bind(id.as_bytes().to_vec())
                .bind(candidate.public_key().as_bytes().to_vec())
        };
        let enrolled = revision(
            "SELECT enrolled_revision FROM sync_devices WHERE space_id = ? AND person_key = ?",
        )
        .fetch_one(&mut anchor.conn)
        .await
        .unwrap();
        let taken = revision(
            "SELECT revision FROM sync_space_owners WHERE space_id = ? AND person_key = ?",
        )
        .fetch_one(&mut anchor.conn)
        .await
        .unwrap();
        let (enrolled, taken) = (
            u64::try_from(enrolled).unwrap(),
            u64::try_from(taken).unwrap(),
        );
        assert!(enrolled < taken);
        let candidate_device = device_named(CANDIDATE_LABEL);
        for revision in [enrolled, taken - 1, taken, taken + 1] {
            assert!(
                member_at(&mut anchor, id, &candidate_device, revision).await,
                "revision {revision}"
            );
        }
        let previous = anchor.device_id.clone();
        for revision in [taken - 1, taken] {
            assert!(member_at(&mut anchor, id, &previous, revision).await);
        }
    });
}
