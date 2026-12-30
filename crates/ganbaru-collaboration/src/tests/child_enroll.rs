//! The child enrollment request, child checkpoint grant, and child enrollment refusal bodies and
//! their mailbox carriage.

use super::fixtures::{DAY, Device, NOW, World, person};
use crate::child_enroll::{
    CHILD_CHECKPOINT_GRANT_BYTES, CHILD_ENROLL_REFUSAL_BYTES, ChildCheckpointGrant,
    ChildEnrollRefusal, ChildEnrollRequest, MAX_CHILD_ENROLL_REQUEST_BYTES,
    child_checkpoint_grant_message, child_enroll_refusal_message, child_enroll_request_message,
    read_child_checkpoint_grant, read_child_enroll_refusal, read_child_enroll_request,
};
use crate::error::CollaborationError;
use ganbaru_sync_contracts::mailbox::{MAX_MAILBOX_BODY_BYTES, MailboxError, MailboxMessageKind};
use ganbaru_sync_contracts::{
    AdminPublicKey, AuthorizationError, CodecError, DeviceKey, DeviceKeyPair, Entry, PersonDevice,
    Proposal, SignedProposal, SpaceId, sign_device_proposal,
};

/// A parent space id distinct from the world's space, which plays the child.
fn parent() -> SpaceId {
    SpaceId::personal("vault-parent")
}

/// The device-signed `PersonDevice` proposal of `device` for the world's space.
fn proposal(world: &World, device: &Device) -> SignedProposal {
    let entry = PersonDevice::prove(
        device.certificate.clone(),
        device.tls_certificate.clone(),
        &device.tls_key,
    )
    .unwrap();
    let proposal = Proposal {
        space: world.charter.charter.space,
        charter: world.charter.hash(),
        author: AdminPublicKey::from_bytes(*device.key.public_key().as_bytes()),
        created_at_ms: NOW,
        entry: Entry::PersonDevice(entry),
    };
    sign_device_proposal(&proposal, &device.key).unwrap()
}

/// The guest device's enrollment request into the world's space under [`parent`].
pub(super) fn request(world: &World) -> ChildEnrollRequest {
    ChildEnrollRequest {
        parent: parent(),
        proposal: proposal(world, &world.guest_device),
    }
}

/// A child checkpoint grant for the guest device.
pub(super) fn grant(world: &World) -> ChildCheckpointGrant {
    ChildCheckpointGrant {
        parent: parent(),
        child: world.charter.charter.space,
        device_key: world.guest_device.key.public_key(),
        locator: [1; 32],
        secret: [2; 32],
        digest: [3; 32],
        size: 4096,
    }
}

/// A child enrollment refusal for the guest device.
pub(super) fn refusal(world: &World) -> ChildEnrollRefusal {
    ChildEnrollRefusal {
        parent: parent(),
        child: world.charter.charter.space,
        device_key: world.guest_device.key.public_key(),
    }
}

#[test]
fn a_request_round_trips_and_fits_one_mailbox_body() {
    let world = World::new();
    let request = request(&world);
    let bytes = request.encode();
    assert!(bytes.len() <= MAX_MAILBOX_BODY_BYTES);
    assert_eq!(ChildEnrollRequest::decode(&bytes).unwrap(), request);
    let message = child_enroll_request_message(&request, NOW).unwrap();
    assert_eq!(message.kind, MailboxMessageKind::ChildEnrollRequest);
    assert_eq!(message.sender, world.guest.public_key());
    assert_eq!(read_child_enroll_request(&message, NOW).unwrap(), request);
}

#[test]
fn a_truncated_padded_oversized_or_unknown_version_request_is_refused() {
    let world = World::new();
    let bytes = request(&world).encode();
    assert!(ChildEnrollRequest::decode(&bytes[..bytes.len() - 1]).is_err());
    assert!(ChildEnrollRequest::decode(&[]).is_err());
    let mut padded = bytes.clone();
    padded.push(0);
    assert_eq!(
        ChildEnrollRequest::decode(&padded),
        Err(CodecError::Trailing.into())
    );
    let mut oversized = bytes.clone();
    oversized.resize(MAX_CHILD_ENROLL_REQUEST_BYTES + 1, 0);
    assert_eq!(
        ChildEnrollRequest::decode(&oversized),
        Err(CodecError::Bounds("child enrollment request").into())
    );
    let mut versioned = bytes.clone();
    versioned[0] = 2;
    assert_eq!(
        ChildEnrollRequest::decode(&versioned),
        Err(CollaborationError::Version)
    );
    let mut overlong = bytes;
    overlong[17..21].copy_from_slice(&u32::MAX.to_be_bytes());
    assert!(ChildEnrollRequest::decode(&overlong).is_err());
}

#[test]
fn a_tampered_request_fails_the_proposal_signature() {
    let world = World::new();
    let mut bytes = request(&world).encode();
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    assert_eq!(
        ChildEnrollRequest::decode(&bytes),
        Err(AuthorizationError::Signature.into())
    );
}

#[test]
fn a_request_naming_its_own_child_as_parent_or_another_entry_is_refused() {
    let world = World::new();
    let mut looped = request(&world);
    looped.parent = looped.proposal.proposal.space;
    assert_eq!(
        child_enroll_request_message(&looped, NOW).err(),
        Some(CollaborationError::WrongSpace)
    );
    assert_eq!(
        ChildEnrollRequest::decode(&looped.encode()),
        Err(CollaborationError::WrongSpace)
    );

    let device = &world.guest_device;
    let key = sign_device_proposal(
        &Proposal {
            entry: Entry::DeviceKey(DeviceKey {
                device_id: device.certificate.certificate.device_id.clone(),
                encryption_key: device.certificate.certificate.encryption_key,
                admin_key: None,
            }),
            ..proposal(&world, device).proposal
        },
        &device.key,
    )
    .unwrap();
    let other = ChildEnrollRequest {
        parent: parent(),
        proposal: key,
    };
    assert_eq!(
        ChildEnrollRequest::decode(&other.encode()),
        Err(CollaborationError::WrongEntry)
    );
    assert_eq!(
        child_enroll_request_message(&other, NOW).err(),
        Some(CollaborationError::WrongEntry)
    );
}

#[test]
fn a_request_from_someone_other_than_the_certified_person_is_refused() {
    let world = World::new();
    let message = child_enroll_request_message(&request(&world), NOW).unwrap();
    let mut forwarded = message.clone();
    forwarded.sender = person().public_key();
    assert_eq!(
        read_child_enroll_request(&forwarded, NOW).err(),
        Some(CollaborationError::WrongSender)
    );
    let mut mislabeled = message.clone();
    mislabeled.kind = MailboxMessageKind::Acceptance;
    assert_eq!(
        read_child_enroll_request(&mislabeled, NOW).err(),
        Some(CollaborationError::Mailbox(MailboxError::UnsupportedKind(
            MailboxMessageKind::Acceptance
        )))
    );
    assert_eq!(
        read_child_enroll_request(&message, message.expires_at_ms + DAY).err(),
        Some(CollaborationError::Mailbox(MailboxError::Expired))
    );
}

#[test]
fn a_grant_round_trips_at_its_fixed_length_and_hides_its_secret() {
    let world = World::new();
    let grant = grant(&world);
    let bytes = grant.encode();
    assert_eq!(bytes.len(), CHILD_CHECKPOINT_GRANT_BYTES);
    assert_eq!(ChildCheckpointGrant::decode(&bytes).unwrap(), grant);
    let shown = format!("{grant:?}");
    assert!(!shown.contains("secret"));
    assert!(!shown.contains(&ganbaru_sync_contracts::ids::hex(&grant.secret)));
}

#[test]
fn a_truncated_padded_looped_or_unknown_version_grant_is_refused() {
    let world = World::new();
    let bytes = grant(&world).encode();
    assert_eq!(
        ChildCheckpointGrant::decode(&bytes[..bytes.len() - 1]),
        Err(CodecError::Bounds("child checkpoint grant").into())
    );
    let mut padded = bytes.clone();
    padded.push(0);
    assert_eq!(
        ChildCheckpointGrant::decode(&padded),
        Err(CodecError::Bounds("child checkpoint grant").into())
    );
    assert!(ChildCheckpointGrant::decode(&[]).is_err());
    let mut versioned = bytes;
    versioned[0] = 2;
    assert_eq!(
        ChildCheckpointGrant::decode(&versioned),
        Err(CollaborationError::Version)
    );
    let mut looped = grant(&world);
    looped.child = looped.parent;
    assert_eq!(
        ChildCheckpointGrant::decode(&looped.encode()),
        Err(CollaborationError::WrongSpace)
    );
    assert_eq!(
        child_checkpoint_grant_message(&looped, world.owner.public_key(), NOW).err(),
        Some(CollaborationError::WrongSpace)
    );
}

#[test]
fn a_grant_for_another_device_or_of_another_kind_is_refused() {
    let world = World::new();
    let grant = grant(&world);
    let message = child_checkpoint_grant_message(&grant, world.owner.public_key(), NOW).unwrap();
    assert_eq!(message.kind, MailboxMessageKind::ChildCheckpointGrant);
    assert_eq!(message.sender, world.owner.public_key());
    let device = world.guest_device.key.public_key();
    assert_eq!(
        read_child_checkpoint_grant(&message, &device, NOW).unwrap(),
        grant
    );
    let other_device = DeviceKeyPair::generate().unwrap().1.public_key();
    assert_eq!(
        read_child_checkpoint_grant(&message, &other_device, NOW).err(),
        Some(CollaborationError::WrongEntry)
    );
    let mut mislabeled = message.clone();
    mislabeled.kind = MailboxMessageKind::CheckpointGrant;
    assert_eq!(
        read_child_checkpoint_grant(&mislabeled, &device, NOW).err(),
        Some(CollaborationError::Mailbox(MailboxError::UnsupportedKind(
            MailboxMessageKind::CheckpointGrant
        )))
    );
    assert_eq!(
        read_child_checkpoint_grant(&message, &device, message.expires_at_ms + DAY).err(),
        Some(CollaborationError::Mailbox(MailboxError::Expired))
    );
}

#[test]
fn a_refusal_round_trips_and_refuses_another_length_version_or_a_looped_child() {
    let world = World::new();
    let refusal = refusal(&world);
    let bytes = refusal.encode();
    assert_eq!(bytes.len(), CHILD_ENROLL_REFUSAL_BYTES);
    assert_eq!(ChildEnrollRefusal::decode(&bytes).unwrap(), refusal);
    assert_eq!(
        ChildEnrollRefusal::decode(&bytes[..bytes.len() - 1]),
        Err(CodecError::Bounds("child enrollment refusal").into())
    );
    let mut padded = bytes.clone();
    padded.push(0);
    assert_eq!(
        ChildEnrollRefusal::decode(&padded),
        Err(CodecError::Bounds("child enrollment refusal").into())
    );
    let mut versioned = bytes;
    versioned[0] = 2;
    assert_eq!(
        ChildEnrollRefusal::decode(&versioned),
        Err(CollaborationError::Version)
    );
    let mut looped = refusal;
    looped.child = looped.parent;
    assert_eq!(
        ChildEnrollRefusal::decode(&looped.encode()),
        Err(CollaborationError::WrongSpace)
    );
    assert_eq!(
        child_enroll_refusal_message(&looped, world.owner.public_key(), NOW).err(),
        Some(CollaborationError::WrongSpace)
    );
}

#[test]
fn a_refusal_for_another_device_of_another_kind_or_past_its_time_is_refused() {
    let world = World::new();
    let refusal = refusal(&world);
    let message = child_enroll_refusal_message(&refusal, world.owner.public_key(), NOW).unwrap();
    assert_eq!(message.kind, MailboxMessageKind::ChildEnrollRefusal);
    assert_eq!(message.sender, world.owner.public_key());
    let device = world.guest_device.key.public_key();
    assert_eq!(
        read_child_enroll_refusal(&message, &device, NOW).unwrap(),
        refusal
    );
    let other_device = DeviceKeyPair::generate().unwrap().1.public_key();
    assert_eq!(
        read_child_enroll_refusal(&message, &other_device, NOW).err(),
        Some(CollaborationError::WrongEntry)
    );
    let mut mislabeled = message.clone();
    mislabeled.kind = MailboxMessageKind::ChildCheckpointGrant;
    assert_eq!(
        read_child_enroll_refusal(&mislabeled, &device, NOW).err(),
        Some(CollaborationError::Mailbox(MailboxError::UnsupportedKind(
            MailboxMessageKind::ChildCheckpointGrant
        )))
    );
    assert_eq!(
        read_child_enroll_refusal(&message, &device, message.expires_at_ms + DAY).err(),
        Some(CollaborationError::Mailbox(MailboxError::Expired))
    );
}
