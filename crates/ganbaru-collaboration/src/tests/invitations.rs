//! Issuing, receiving, accepting, and revoking invitations.

use super::fixtures::{DAY, Device, GRANT, NOW, World, person, personal_charter, shared_charter};
use crate::acceptance::{ACCEPTANCE_VERSION, Acceptance, SignedAcceptance, accept_invitation};
use crate::error::CollaborationError;
use crate::invitation::{INVITATION_TEXT_PREFIX, MAX_INVITATION_BYTES, SignedInvitation};
use crate::ledger::{Honored, InviteeStanding, InviterStanding, IssuedState};
use crate::limits::{
    CLOCK_TOLERANCE_MS, MAX_PENDING_PER_INVITEE, MAX_PENDING_PER_SPACE, REGRANT_WINDOW_MS,
};
use crate::scopes::ShareableScopes;
use ganbaru_sync_contracts::codec::Reader;
use ganbaru_sync_contracts::{
    Capabilities, CodecError, Companion, Entry, ScopeKind, Server, ServerMode, SignedProposal,
};

fn decode_proposal(proposal: &SignedProposal) -> SignedProposal {
    let bytes = proposal.encode();
    let mut reader = Reader::new(&bytes);
    let decoded = SignedProposal::decode_from(&mut reader).unwrap();
    reader.finish().unwrap();
    decoded
}

#[test]
/// Invariants 7 and 9: the admission is a proposal for the anchor, naming the invitee.
fn an_issued_invitation_round_trips_and_comes_with_the_matching_admission() {
    let mut world = World::new();
    let issued = world.issue();
    let bytes = issued.invitation.encode();
    assert!(bytes.len() <= MAX_INVITATION_BYTES);
    assert_eq!(SignedInvitation::decode(&bytes).unwrap(), issued.invitation);
    let text = issued.invitation.to_text();
    assert!(text.starts_with(INVITATION_TEXT_PREFIX));
    assert_eq!(
        SignedInvitation::from_text(&text).unwrap(),
        issued.invitation
    );

    let admit = decode_proposal(&issued.admit);
    assert_eq!(admit.proposal.space, issued.invitation.invitation.space());
    assert_eq!(
        admit.proposal.charter,
        issued.invitation.invitation.charter_digest()
    );
    let Entry::PersonAdmit(entry) = admit.proposal.entry else {
        panic!("an invitation proposes a person admission");
    };
    assert_eq!(entry.person_key, world.guest.public_key());
    assert_eq!(entry.capabilities, GRANT);
    assert_eq!(entry.expires_at_ms, None);
    assert_eq!(
        world
            .ledger
            .get(&issued.invitation.invitation.id)
            .unwrap()
            .state,
        IssuedState::Pending
    );
    issued
        .invitation
        .check_received(&world.guest.public_key(), &world.scopes, NOW)
        .unwrap();
}

#[test]
/// Invariant 11.
fn an_invitation_with_a_relay_claim_round_trips() {
    let mut world = World::new();
    let mut draft = world.draft();
    draft.relay = Some(Server {
        mode: ServerMode::Relay,
        endpoints: vec!["relay.example.org:443".to_string()],
        certificate_fingerprint: [4u8; 32],
        companion: None,
    });
    let issued = world.issue_draft(draft).unwrap();
    let decoded = SignedInvitation::decode(&issued.invitation.encode()).unwrap();
    assert_eq!(decoded, issued.invitation);

    let mut draft = world.draft_for(person().public_key());
    draft.relay = Some(Server {
        mode: ServerMode::Relay,
        endpoints: Vec::new(),
        certificate_fingerprint: [4u8; 32],
        companion: None,
    });
    assert_eq!(
        world.issue_draft(draft).err(),
        Some(CollaborationError::Endpoint)
    );

    let mut draft = world.draft_for(person().public_key());
    draft.relay = Some(Server {
        mode: ServerMode::Anchor,
        endpoints: vec!["anchor.example.org:443".to_string()],
        certificate_fingerprint: [4u8; 32],
        companion: Some(Companion {
            endpoints: vec!["relay.example.org:443".to_string()],
            certificate_fingerprint: [5u8; 32],
            port: 43824,
        }),
    });
    assert_eq!(
        world.issue_draft(draft).err(),
        Some(CollaborationError::Endpoint),
        "an invitation never tells a person about the full copy"
    );
}

#[test]
/// Invariant 9.
fn an_acceptance_enrolls_a_device_of_the_invitee_once() {
    let mut world = World::new();
    let issued = world.issue();
    let acceptance = world.accept(&issued);
    let decoded = SignedAcceptance::decode(&acceptance.encode()).unwrap();
    assert_eq!(decoded, acceptance);

    let Honored::First(enrollment) = world.ledger.accept(&decoded, NOW + DAY).unwrap() else {
        panic!("the first acceptance is honored first");
    };
    let enrollment = decode_proposal(&enrollment);
    let Entry::PersonDevice(device) = &enrollment.proposal.entry else {
        panic!("an acceptance proposes a person device");
    };
    device.verify().unwrap();
    assert_eq!(
        device.certificate.certificate.person_key,
        world.guest.public_key()
    );
    assert_eq!(
        enrollment.proposal.space,
        issued.invitation.invitation.space()
    );
    assert!(matches!(
        world
            .ledger
            .get(&issued.invitation.invitation.id)
            .unwrap()
            .state,
        IssuedState::Accepted { .. }
    ));

    assert_eq!(
        world.ledger.accept(&decoded, NOW + DAY + 1),
        Ok(Honored::Again(decoded.acceptance.enrollment.clone()))
    );
    assert_eq!(
        world
            .ledger
            .accept(&decoded, NOW + DAY + REGRANT_WINDOW_MS)
            .err(),
        Some(CollaborationError::Replayed)
    );
    let laptop = Device::of(&world.guest);
    let second = accept_invitation(
        &issued.invitation,
        &world.guest,
        laptop.accepting(),
        NOW + DAY,
    )
    .unwrap();
    assert_eq!(
        world.ledger.accept(&second, NOW + DAY).err(),
        Some(CollaborationError::Replayed)
    );
}

#[test]
/// Invariant 9.
fn only_the_named_invitee_can_accept() {
    let mut world = World::new();
    let issued = world.issue();
    let stranger = person();
    let stranger_device = Device::of(&stranger);
    assert_eq!(
        issued
            .invitation
            .check_received(&stranger.public_key(), &world.scopes, NOW)
            .err(),
        Some(CollaborationError::WrongInvitee)
    );
    assert_eq!(
        accept_invitation(
            &issued.invitation,
            &stranger,
            stranger_device.accepting(),
            NOW
        )
        .err(),
        Some(CollaborationError::WrongInvitee)
    );
    assert_eq!(
        accept_invitation(
            &issued.invitation,
            &world.guest,
            stranger_device.accepting(),
            NOW
        )
        .err(),
        Some(CollaborationError::WrongInvitee)
    );

    let mut forged = world.accept(&issued);
    let stranger_issued = world
        .issue_draft(world.draft_for(stranger.public_key()))
        .unwrap();
    let stranger_acceptance = accept_invitation(
        &stranger_issued.invitation,
        &stranger,
        stranger_device.accepting(),
        NOW,
    )
    .unwrap();
    forged.acceptance.enrollment = stranger_acceptance.acceptance.enrollment;
    forged.signature = stranger.sign(&forged.acceptance.signed_message());
    let forged = SignedAcceptance::decode(&forged.encode()).unwrap();
    assert_eq!(
        world.ledger.accept(&forged, NOW).err(),
        Some(CollaborationError::WrongInvitee)
    );
    assert_eq!(
        world
            .ledger
            .get(&issued.invitation.invitation.id)
            .unwrap()
            .state,
        IssuedState::Pending
    );
}

#[test]
/// Invariant 9.
fn an_acceptance_signed_by_another_person_key_is_refused() {
    let mut world = World::new();
    let issued = world.issue();
    let mut acceptance = world.accept(&issued);
    acceptance.signature = person().sign(&acceptance.acceptance.signed_message());
    assert_eq!(
        SignedAcceptance::decode(&acceptance.encode()).err(),
        Some(CollaborationError::Signature)
    );
}

#[test]
/// Invariant 9.
fn an_acceptance_for_another_space_or_invitation_is_refused() {
    let mut world = World::new();
    let issued = world.issue();
    let other_charter = shared_charter(
        &world.owner,
        &world.owner_device,
        ScopeKind::NotesPage,
        "page-2",
    );
    let mut draft = world.draft();
    draft.charter = other_charter;
    let other = world.issue_draft(draft).unwrap();
    let mut acceptance = world.accept(&other);
    acceptance.acceptance.invitation_id = issued.invitation.invitation.id;
    acceptance.signature = world.guest.sign(&acceptance.acceptance.signed_message());
    assert_eq!(
        world.ledger.accept(&acceptance, NOW).err(),
        Some(CollaborationError::WrongSpace)
    );

    let unknown = Acceptance {
        invitation_id: crate::InvitationId::from_bytes([0xee; 16]),
        ..acceptance.acceptance.clone()
    };
    let unknown = SignedAcceptance {
        signature: world.guest.sign(&unknown.signed_message()),
        acceptance: unknown,
    };
    assert_eq!(
        world.ledger.accept(&unknown, NOW).err(),
        Some(CollaborationError::Unknown)
    );
}

#[test]
/// Invariant 9.
fn expired_invitations_cannot_be_received_or_accepted() {
    let mut world = World::new();
    let issued = world.issue();
    let expires = issued.invitation.invitation.expires_at_ms;
    let guest = world.guest.public_key();
    assert_eq!(
        issued
            .invitation
            .check_received(&guest, &world.scopes, expires)
            .err(),
        Some(CollaborationError::Expired)
    );
    assert_eq!(
        issued
            .invitation
            .check_received(&guest, &world.scopes, NOW - CLOCK_TOLERANCE_MS - 1)
            .err(),
        Some(CollaborationError::NotYetValid)
    );
    let acceptance = world.accept(&issued);
    assert_eq!(
        world.ledger.accept(&acceptance, expires).err(),
        Some(CollaborationError::Expired)
    );
    assert_eq!(world.ledger.lapsed(expires).count(), 1);
    assert_eq!(world.ledger.lapsed(expires - 1).count(), 0);
}

#[test]
/// Invariant 11.
fn an_acceptance_from_the_far_future_is_refused() {
    let mut world = World::new();
    let issued = world.issue();
    let early = accept_invitation(
        &issued.invitation,
        &world.guest,
        world.guest_device.accepting(),
        NOW + CLOCK_TOLERANCE_MS + DAY,
    )
    .unwrap();
    assert_eq!(
        world.ledger.accept(&early, NOW).err(),
        Some(CollaborationError::NotYetValid)
    );
}

#[test]
/// Invariants 7 and 9.
fn a_revoked_invitation_cannot_be_accepted_and_withdraws_the_admission() {
    let mut world = World::new();
    let issued = world.issue();
    let id = issued.invitation.invitation.id;
    let revocation = world
        .ledger
        .revoke(&id, &world.owner_device.key, NOW + 1)
        .unwrap();
    let remove = decode_proposal(&revocation.remove);
    let Entry::PersonRemove(entry) = remove.proposal.entry else {
        panic!("revoking proposes a person removal");
    };
    assert_eq!(entry.person_key, world.guest.public_key());

    let acceptance = world.accept(&issued);
    assert_eq!(
        world.ledger.accept(&acceptance, NOW + 2).err(),
        Some(CollaborationError::Revoked)
    );
    assert_eq!(
        world
            .ledger
            .revoke(&id, &world.owner_device.key, NOW + 3)
            .err(),
        Some(CollaborationError::Revoked)
    );
}

#[test]
/// Invariant 7.
fn an_accepted_invitation_cannot_be_revoked() {
    let mut world = World::new();
    let issued = world.issue();
    let acceptance = world.accept(&issued);
    world.ledger.accept(&acceptance, NOW + DAY).unwrap();
    assert_eq!(
        world
            .ledger
            .revoke(
                &issued.invitation.invitation.id,
                &world.owner_device.key,
                NOW
            )
            .err(),
        Some(CollaborationError::Replayed)
    );
}

#[test]
/// Invariants 7 and 9: the issue check mirrors the log, which refuses a second admission.
fn the_grant_stays_within_the_inviters_authority() {
    let mut world = World::new();
    let invite = |capabilities: Capabilities, access_end_ms: Option<i64>| InviterStanding {
        capabilities,
        access_end_ms,
    };
    let commenter = Capabilities::COMMENT.union(Capabilities::INVITE);
    let mut issue = |standing: InviterStanding,
                     invitee: InviteeStanding,
                     capabilities: Capabilities,
                     access_end_ms: Option<i64>| {
        let mut draft = world.draft_for(person().public_key());
        draft.capabilities = capabilities;
        draft.access_end_ms = access_end_ms;
        world
            .ledger
            .issue(
                draft,
                standing,
                invitee,
                world.owner_device.inviter(),
                &world.scopes,
                NOW,
            )
            .err()
    };

    assert_eq!(
        issue(invite(commenter, None), InviteeStanding::New, GRANT, None),
        Some(CollaborationError::AboveOwnAccess)
    );
    assert_eq!(
        issue(
            invite(Capabilities::ALL.without(Capabilities::INVITE), None),
            InviteeStanding::New,
            Capabilities::COMMENT,
            None
        ),
        Some(CollaborationError::NotPermitted)
    );
    assert_eq!(
        issue(
            invite(commenter, None),
            InviteeStanding::Removed,
            Capabilities::COMMENT,
            None
        ),
        Some(CollaborationError::NotPermitted)
    );
    assert_eq!(
        issue(
            invite(commenter, None),
            InviteeStanding::New,
            Capabilities::COMMENT.union(Capabilities::INVITE),
            None
        ),
        None
    );
    assert_eq!(
        issue(
            invite(
                Capabilities::ALL.without(Capabilities::MANAGE_MEMBERS),
                None
            ),
            InviteeStanding::New,
            Capabilities::MANAGE_SPACE,
            None
        ),
        Some(CollaborationError::Capabilities)
    );
    assert_eq!(
        issue(
            invite(commenter.union(Capabilities::MANAGE_SPACE), None),
            InviteeStanding::New,
            Capabilities::MANAGE_SPACE.union(Capabilities::MANAGE_MEMBERS),
            None
        ),
        Some(CollaborationError::NotPermitted)
    );
    assert_eq!(
        issue(
            invite(Capabilities::ALL, None),
            InviteeStanding::Removed,
            Capabilities::MANAGE_MEMBERS,
            None
        ),
        None
    );
    // A lapsed invitation leaves its admission in the log, which refuses a second admit, so a
    // narrower invitation would enroll the invitee under the earlier, wider grant.
    for held in [commenter, Capabilities::ALL] {
        assert_eq!(
            issue(
                invite(held, None),
                InviteeStanding::Admitted,
                Capabilities::COMMENT,
                None
            ),
            Some(CollaborationError::AlreadyAdmitted)
        );
    }
    assert_eq!(
        issue(
            invite(commenter, Some(NOW + DAY)),
            InviteeStanding::New,
            Capabilities::COMMENT,
            None
        ),
        Some(CollaborationError::AboveOwnAccess)
    );
    assert_eq!(
        issue(
            invite(commenter, Some(NOW + DAY)),
            InviteeStanding::New,
            Capabilities::COMMENT,
            Some(NOW + 2 * DAY)
        ),
        Some(CollaborationError::AboveOwnAccess)
    );
    assert_eq!(
        issue(
            invite(commenter, Some(NOW + DAY)),
            InviteeStanding::New,
            Capabilities::COMMENT,
            Some(NOW + DAY)
        ),
        None
    );
    assert_eq!(
        issue(
            invite(Capabilities::ALL, None),
            InviteeStanding::New,
            Capabilities::COMMENT,
            Some(NOW)
        ),
        Some(CollaborationError::AccessEnd)
    );
    assert_eq!(
        issue(
            invite(Capabilities::ALL, None),
            InviteeStanding::New,
            Capabilities::from_bits(1 << 30),
            None
        ),
        Some(CollaborationError::Capabilities)
    );
}

#[test]
/// Invariant 9.
fn invitations_to_the_owner_or_into_a_personal_space_are_refused() {
    let mut world = World::new();
    assert_eq!(
        world
            .issue_draft(world.draft_for(world.owner.public_key()))
            .err(),
        Some(CollaborationError::NamesOwner)
    );
    let mut draft = world.draft();
    draft.charter = personal_charter(&world.owner, &world.owner_device);
    assert_eq!(
        world.issue_draft(draft).err(),
        Some(CollaborationError::NotShared)
    );
}

#[test]
/// Invariant 11.
fn the_lifetime_is_bounded() {
    let mut world = World::new();
    for lifetime_ms in [0, -1, crate::limits::MAX_INVITATION_LIFETIME_MS + 1] {
        let mut draft = world.draft();
        draft.lifetime_ms = lifetime_ms;
        assert_eq!(
            world.issue_draft(draft).err(),
            Some(CollaborationError::Lifetime)
        );
    }
    let mut draft = world.draft();
    draft.lifetime_ms = crate::limits::MAX_INVITATION_LIFETIME_MS;
    world.issue_draft(draft).unwrap();
}

#[test]
/// Invariant 13.
fn only_released_scope_kinds_are_shareable() {
    let released = ShareableScopes::released();
    for kind in ScopeKind::ALL {
        assert_eq!(
            released.allows(kind),
            matches!(
                kind,
                ScopeKind::NotesPage
                    | ScopeKind::Project
                    | ScopeKind::ChatChannel
                    | ScopeKind::ChatConversation
            ),
            "{kind:?}"
        );
    }

    let mut page = World::new();
    page.scopes = released.clone();
    let issued = page.issue();
    issued
        .invitation
        .check_received(&page.guest.public_key(), &released, NOW)
        .expect("a release accepts a Notes page invitation");

    let mut project = World::new();
    project.charter = shared_charter(
        &project.owner,
        &project.owner_device,
        ScopeKind::Project,
        "project-1",
    );
    project.scopes = released.clone();
    let issued = project.issue();
    issued
        .invitation
        .check_received(&project.guest.public_key(), &released, NOW)
        .expect("a release accepts a project invitation");

    for (kind, root) in [
        (ScopeKind::ChatChannel, "channel-1"),
        (ScopeKind::ChatConversation, "conversation-1"),
    ] {
        let mut world = World::new();
        world.charter = shared_charter(&world.owner, &world.owner_device, kind, root);
        world.scopes = released.clone();
        let issued = world.issue();
        issued
            .invitation
            .check_received(&world.guest.public_key(), &released, NOW)
            .unwrap_or_else(|error| panic!("a release accepts a {kind:?} invitation: {error:?}"));
    }

    let (kind, root) = (ScopeKind::NotesFolder, "folder-1");
    {
        let mut world = World::new();
        world.charter = shared_charter(&world.owner, &world.owner_device, kind, root);
        let refused = world.ledger.issue(
            world.draft(),
            World::owner_standing(),
            InviteeStanding::New,
            world.owner_device.inviter(),
            &released,
            NOW,
        );
        assert_eq!(
            refused.err(),
            Some(CollaborationError::ScopeNotShareable),
            "{kind:?}"
        );

        world.scopes = ShareableScopes::for_tests(&[kind]);
        let issued = world.issue();
        assert_eq!(
            issued
                .invitation
                .check_received(&world.guest.public_key(), &released, NOW)
                .err(),
            Some(CollaborationError::ScopeNotShareable),
            "{kind:?}"
        );
    }
}

#[test]
/// Invariant 11.
fn pending_invitations_are_limited_per_pair_space_and_invitee() {
    let mut world = World::new();
    world.issue();
    assert_eq!(
        world.issue_draft(world.draft()).err(),
        Some(CollaborationError::Duplicate)
    );
    for _ in 1..MAX_PENDING_PER_SPACE {
        world
            .issue_draft(world.draft_for(person().public_key()))
            .unwrap();
    }
    assert_eq!(
        world
            .issue_draft(world.draft_for(person().public_key()))
            .err(),
        Some(CollaborationError::Limit)
    );

    let mut world = World::new();
    for index in 0..MAX_PENDING_PER_INVITEE {
        let mut draft = world.draft();
        draft.charter = shared_charter(
            &world.owner,
            &world.owner_device,
            ScopeKind::NotesPage,
            &format!("page-{index}"),
        );
        world.issue_draft(draft).unwrap();
    }
    let mut draft = world.draft();
    draft.charter = shared_charter(
        &world.owner,
        &world.owner_device,
        ScopeKind::NotesPage,
        "page-last",
    );
    assert_eq!(
        world.issue_draft(draft).err(),
        Some(CollaborationError::Limit)
    );
}

#[test]
/// Invariant 9.
fn an_invitation_signed_by_another_device_is_refused() {
    let mut world = World::new();
    let other = Device::of(&world.owner);
    let refused = world.ledger.issue(
        world.draft(),
        World::owner_standing(),
        InviteeStanding::New,
        crate::ledger::InviterDevice {
            device: &other.key,
            certificate: world.owner_device.certificate.clone(),
        },
        &world.scopes,
        NOW,
    );
    assert_eq!(refused.err(), Some(CollaborationError::WrongInviter));
}

#[test]
/// Invariant 11.
fn tampered_invitations_fail_their_signature() {
    let mut world = World::new();
    let issued = world.issue();
    let bytes = issued.invitation.encode();
    let mut signature = bytes.clone();
    *signature.last_mut().unwrap() ^= 1;
    assert_eq!(
        SignedInvitation::decode(&signature).err(),
        Some(CollaborationError::Signature)
    );
    let mut invitation = issued.invitation.clone();
    invitation.invitation.capabilities = Capabilities::ALL;
    assert_eq!(
        SignedInvitation::decode(&invitation.encode()).err(),
        Some(CollaborationError::Signature)
    );
    let mut invitation = issued.invitation.clone();
    invitation.invitation.expires_at_ms -= DAY;
    assert_eq!(
        SignedInvitation::decode(&invitation.encode()).err(),
        Some(CollaborationError::Signature)
    );
}

#[test]
/// Invariant 11.
fn malformed_invitations_and_acceptances_are_refused() {
    let mut world = World::new();
    let issued = world.issue();
    let bytes = issued.invitation.encode();
    for length in 0..bytes.len() {
        assert!(SignedInvitation::decode(&bytes[..length]).is_err());
    }
    let mut trailing = bytes.clone();
    trailing.push(0);
    assert!(SignedInvitation::decode(&trailing).is_err());
    let oversized = vec![0u8; MAX_INVITATION_BYTES + 1];
    assert!(matches!(
        SignedInvitation::decode(&oversized),
        Err(CollaborationError::Codec(CodecError::Bounds(_)))
    ));
    let mut version = bytes.clone();
    version[0] = 9;
    assert_eq!(
        SignedInvitation::decode(&version).err(),
        Some(CollaborationError::Version)
    );
    let text = issued.invitation.to_text();
    let wrong_prefix = text.replacen(INVITATION_TEXT_PREFIX, "GANB-", 1);
    assert!(SignedInvitation::from_text(&wrong_prefix).is_err());
    assert!(SignedInvitation::from_text(&format!("{text}!")).is_err());

    let acceptance = world.accept(&issued).encode();
    for length in 0..acceptance.len() {
        assert!(SignedAcceptance::decode(&acceptance[..length]).is_err());
    }
    let mut trailing = acceptance.clone();
    trailing.push(0);
    assert!(SignedAcceptance::decode(&trailing).is_err());
    let mut version = acceptance.clone();
    version[0] = ACCEPTANCE_VERSION + 1;
    assert_eq!(
        SignedAcceptance::decode(&version).err(),
        Some(CollaborationError::Version)
    );
}
