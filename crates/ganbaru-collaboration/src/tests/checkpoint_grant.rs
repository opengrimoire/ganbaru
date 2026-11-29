//! The checkpoint grant body and its mailbox carriage.

use super::fixtures::{DAY, NOW, World, person};
use crate::checkpoint_grant::{
    CHECKPOINT_GRANT_BYTES, CheckpointGrant, checkpoint_grant_message, read_checkpoint_grant,
};
use crate::error::CollaborationError;
use crate::invitation::InvitationId;
use ganbaru_sync_contracts::mailbox::{MailboxError, MailboxMessageKind};
use ganbaru_sync_contracts::{CodecError, DeviceKeyPair};

/// A checkpoint grant for the guest device joining through `invitation`.
pub(super) fn grant_for(
    world: &World,
    invitation: &crate::invitation::Invitation,
) -> CheckpointGrant {
    CheckpointGrant {
        invitation: invitation.id,
        space: invitation.space(),
        device_key: world.guest_device.key.public_key(),
        locator: [1; 32],
        secret: [2; 32],
        digest: [3; 32],
        size: 4096,
    }
}

#[test]
fn a_grant_round_trips_at_its_fixed_length_and_hides_its_secret() {
    let mut world = World::new();
    let issued = world.issue();
    let grant = grant_for(&world, &issued.invitation.invitation);
    let bytes = grant.encode();
    assert_eq!(bytes.len(), CHECKPOINT_GRANT_BYTES);
    assert_eq!(CheckpointGrant::decode(&bytes).unwrap(), grant);
    let shown = format!("{grant:?}");
    assert!(!shown.contains("secret"));
    assert!(!shown.contains(&format!("{:?}", grant.secret)[1..]));
    assert!(!shown.contains(&ganbaru_sync_contracts::ids::hex(&grant.secret)));
}

#[test]
fn a_truncated_padded_or_unknown_version_grant_is_refused() {
    let mut world = World::new();
    let issued = world.issue();
    let bytes = grant_for(&world, &issued.invitation.invitation).encode();
    assert_eq!(
        CheckpointGrant::decode(&bytes[..bytes.len() - 1]),
        Err(CodecError::Bounds("checkpoint grant").into())
    );
    let mut padded = bytes.clone();
    padded.push(0);
    assert_eq!(
        CheckpointGrant::decode(&padded),
        Err(CodecError::Bounds("checkpoint grant").into())
    );
    assert!(CheckpointGrant::decode(&[]).is_err());
    let mut versioned = bytes;
    versioned[0] = 2;
    assert_eq!(
        CheckpointGrant::decode(&versioned),
        Err(CollaborationError::Version)
    );
}

#[test]
fn a_grant_travels_from_the_inviter_to_the_joining_device() {
    let mut world = World::new();
    let issued = world.issue();
    let invitation = &issued.invitation.invitation;
    let grant = grant_for(&world, invitation);
    let message = checkpoint_grant_message(&grant, invitation, NOW).unwrap();
    assert_eq!(message.kind, MailboxMessageKind::CheckpointGrant);
    assert_eq!(message.sender, world.owner.public_key());
    let device = world.guest_device.key.public_key();
    assert_eq!(
        read_checkpoint_grant(&message, invitation, &device, NOW).unwrap(),
        grant
    );
}

#[test]
fn a_grant_from_someone_else_or_for_another_join_is_refused() {
    let mut world = World::new();
    let issued = world.issue();
    let invitation = &issued.invitation.invitation;
    let device = world.guest_device.key.public_key();
    let grant = grant_for(&world, invitation);

    let mut forwarded = checkpoint_grant_message(&grant, invitation, NOW).unwrap();
    forwarded.sender = person().public_key();
    assert_eq!(
        read_checkpoint_grant(&forwarded, invitation, &device, NOW).err(),
        Some(CollaborationError::WrongSender)
    );

    let other_device = DeviceKeyPair::generate().unwrap().1.public_key();
    let message = checkpoint_grant_message(&grant, invitation, NOW).unwrap();
    assert_eq!(
        read_checkpoint_grant(&message, invitation, &other_device, NOW).err(),
        Some(CollaborationError::WrongEntry)
    );

    let mut other_invitation = grant.clone();
    other_invitation.invitation = InvitationId::from_bytes([9; 16]);
    assert_eq!(
        checkpoint_grant_message(&other_invitation, invitation, NOW).err(),
        Some(CollaborationError::WrongSpace)
    );
    let mut smuggled = message.clone();
    smuggled.body = other_invitation.encode();
    assert_eq!(
        read_checkpoint_grant(&smuggled, invitation, &device, NOW).err(),
        Some(CollaborationError::WrongSpace)
    );

    let mut mislabeled = message.clone();
    mislabeled.kind = MailboxMessageKind::Acceptance;
    assert_eq!(
        read_checkpoint_grant(&mislabeled, invitation, &device, NOW).err(),
        Some(CollaborationError::Mailbox(MailboxError::UnsupportedKind(
            MailboxMessageKind::Acceptance
        )))
    );
    assert_eq!(
        read_checkpoint_grant(&message, invitation, &device, message.expires_at_ms + DAY).err(),
        Some(CollaborationError::Mailbox(MailboxError::Expired))
    );
}
