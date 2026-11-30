//! The people a private channel or direct conversation admits.

use super::fixtures::person;
use crate::channels::{
    MAX_PRIVATE_CHANNEL_MEMBERS, PrivateAdmission, PrivateConversationKind, PrivateMembersError,
    plan_private_members,
};
use crate::{GrantSource, Member, MemberStatus};
use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync_contracts::Capabilities;

fn member(person: PersonPublicKey, status: MemberStatus, capabilities: Capabilities) -> Member {
    Member {
        person,
        status,
        source: GrantSource::Direct,
        capabilities,
        level: None,
        access_end_ms: None,
    }
}

fn owner(person: PersonPublicKey) -> Member {
    Member {
        source: GrantSource::Owner,
        ..member(person, MemberStatus::Active, Capabilities::ALL)
    }
}

#[test]
fn channels_admit_each_listed_project_member_once_with_comment() {
    let creator = person().public_key();
    let ana = person().public_key();
    let bo = person().public_key();
    let project = [
        owner(creator),
        member(ana, MemberStatus::Active, Capabilities::ALL),
        member(bo, MemberStatus::Active, Capabilities::COMMENT),
    ];
    let planned = plan_private_members(
        PrivateConversationKind::Channel,
        &creator,
        &[ana, bo, ana, creator],
        &project,
    )
    .unwrap();
    assert_eq!(
        planned,
        vec![
            PrivateAdmission {
                person: ana,
                capabilities: Capabilities::COMMENT,
                expires_at_ms: None,
            },
            PrivateAdmission {
                person: bo,
                capabilities: Capabilities::COMMENT,
                expires_at_ms: None,
            },
        ]
    );
}

#[test]
fn channels_admit_a_view_only_member_to_view_until_their_project_access_ends() {
    let creator = person().public_key();
    let viewer = person().public_key();
    let project = [
        owner(creator),
        Member {
            access_end_ms: Some(1_000),
            ..member(viewer, MemberStatus::Active, Capabilities::NONE)
        },
    ];
    let planned = plan_private_members(
        PrivateConversationKind::Channel,
        &creator,
        &[viewer],
        &project,
    )
    .unwrap();
    assert_eq!(planned[0].capabilities, Capabilities::NONE);
    assert_eq!(planned[0].expires_at_ms, Some(1_000));
}

#[test]
fn channels_refuse_a_person_outside_the_project_or_no_longer_active() {
    let creator = person().public_key();
    let stranger = person().public_key();
    let removed = person().public_key();
    let expired = person().public_key();
    let pending = person().public_key();
    let project = [
        owner(creator),
        member(removed, MemberStatus::Removed, Capabilities::NONE),
        member(expired, MemberStatus::Expired, Capabilities::NONE),
        member(pending, MemberStatus::Pending, Capabilities::NONE),
    ];
    for pick in [stranger, removed, expired, pending] {
        assert_eq!(
            plan_private_members(
                PrivateConversationKind::Channel,
                &creator,
                &[pick],
                &project
            ),
            Err(PrivateMembersError::NotProjectMember)
        );
    }
}

#[test]
fn channels_may_start_with_only_their_creator() {
    let creator = person().public_key();
    let project = [owner(creator)];
    for picks in [&[][..], &[creator][..]] {
        assert_eq!(
            plan_private_members(PrivateConversationKind::Channel, &creator, picks, &project),
            Ok(Vec::new())
        );
    }
}

#[test]
fn channels_bound_the_people_a_private_channel_lists() {
    let creator = person().public_key();
    let people: Vec<PersonPublicKey> = (0..=MAX_PRIVATE_CHANNEL_MEMBERS)
        .map(|_| person().public_key())
        .collect();
    let mut project = vec![owner(creator)];
    project.extend(
        people
            .iter()
            .map(|key| member(*key, MemberStatus::Active, Capabilities::COMMENT)),
    );
    assert_eq!(
        plan_private_members(
            PrivateConversationKind::Channel,
            &creator,
            &people,
            &project
        ),
        Err(PrivateMembersError::TooMany)
    );
    let planned = plan_private_members(
        PrivateConversationKind::Channel,
        &creator,
        &people[..MAX_PRIVATE_CHANNEL_MEMBERS],
        &project,
    )
    .unwrap();
    assert_eq!(planned.len(), MAX_PRIVATE_CHANNEL_MEMBERS);
}

#[test]
fn channels_hold_a_direct_conversation_to_exactly_one_other_person() {
    let creator = person().public_key();
    let ana = person().public_key();
    let bo = person().public_key();
    let project = [
        owner(creator),
        member(ana, MemberStatus::Active, Capabilities::COMMENT),
        member(bo, MemberStatus::Active, Capabilities::COMMENT),
    ];
    for picks in [&[][..], &[creator][..], &[ana, bo][..]] {
        assert_eq!(
            plan_private_members(PrivateConversationKind::Direct, &creator, picks, &project),
            Err(PrivateMembersError::NotOnePerson)
        );
    }
    let planned = plan_private_members(
        PrivateConversationKind::Direct,
        &creator,
        &[ana, ana, creator],
        &project,
    )
    .unwrap();
    assert_eq!(planned.len(), 1);
    assert_eq!(planned[0].person, ana);
}
