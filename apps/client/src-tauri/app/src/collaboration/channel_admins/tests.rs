//! Admin change, channel leave, and project leave plans for private channels.

use super::*;
use ganbaru_contacts::PersonKeyPair;

fn person(seed: u8) -> PersonPublicKey {
    PersonKeyPair::from_seed(&[seed; 32]).unwrap().public_key()
}

fn space(tag: u8) -> SpaceId {
    SpaceId::from_slice(&[tag; 16]).unwrap()
}

fn member(seed: u8, source: GrantSource, capabilities: Capabilities, end: Option<i64>) -> Member {
    Member {
        person: person(seed),
        status: MemberStatus::Active,
        source,
        capabilities,
        level: None,
        access_end_ms: end,
    }
}

fn owner(seed: u8) -> Member {
    member(seed, GrantSource::Owner, Capabilities::ALL, None)
}

fn admin(seed: u8) -> Member {
    member(
        seed,
        GrantSource::Direct,
        Capabilities::COMMENT.union(Capabilities::CHANNEL_ADMIN),
        None,
    )
}

fn plain(seed: u8) -> Member {
    member(seed, GrantSource::Direct, Capabilities::COMMENT, None)
}

fn caller(own: u8, members: Vec<Member>) -> Caller {
    let member = *members
        .iter()
        .find(|member| member.person == person(own))
        .unwrap();
    Caller {
        space: space(9),
        member,
        members,
    }
}

fn code(error: CollaborationError) -> &'static str {
    match error {
        CollaborationError::NotPermitted(_) => "not_permitted",
        CollaborationError::Refused(_) => "refused",
        CollaborationError::LastChannelAdmin(_) => "last_channel_admin",
        CollaborationError::InvalidRequest(_) => "invalid_request",
        _ => "other",
    }
}

fn access(entry: Entry) -> PersonAccess {
    match entry {
        Entry::PersonAccess(access) => access,
        other => panic!("expected a PersonAccess entry, got {other:?}"),
    }
}

#[test]
fn an_admin_grants_and_takes_admin_from_another_person() {
    let channel = caller(2, vec![owner(1), admin(2), plain(3)]);
    let granted = access(plan_admin_change(&channel, &person(3), true).unwrap());
    assert!(granted.capabilities.grants(Capabilities::CHANNEL_ADMIN));
    assert!(granted.capabilities.grants(Capabilities::COMMENT));
    assert_eq!(granted.expires_at_ms, None);

    let timed = member(
        4,
        GrantSource::Direct,
        Capabilities::COMMENT.union(Capabilities::CHANNEL_ADMIN),
        Some(5),
    );
    let channel = caller(1, vec![owner(1), timed]);
    let taken = access(plan_admin_change(&channel, &person(4), false).unwrap());
    assert_eq!(taken.capabilities, Capabilities::COMMENT);
    assert_eq!(taken.expires_at_ms, Some(5));
}

#[test]
fn only_an_admin_changes_admins_and_never_for_themselves_or_the_owner() {
    let channel = caller(3, vec![owner(1), plain(3), plain(4)]);
    assert_eq!(
        plan_admin_change(&channel, &person(4), true).map_err(code),
        Err("not_permitted")
    );
    assert_eq!(
        plan_admin_change(&channel, &person(3), true).map_err(code),
        Err("not_permitted")
    );

    let channel = caller(2, vec![owner(1), admin(2), plain(3)]);
    assert_eq!(
        plan_admin_change(&channel, &person(2), false).map_err(code),
        Err("not_permitted")
    );
    assert_eq!(
        plan_admin_change(&channel, &person(1), false).map_err(code),
        Err("not_permitted")
    );
    assert_eq!(
        plan_admin_change(&channel, &person(8), true).map_err(code),
        Err("refused")
    );
}

#[test]
fn a_person_who_is_not_an_admin_leaves_by_removing_themselves() {
    let channel = caller(3, vec![owner(1), plain(3)]);
    let leave = plan_channel_leave(&channel, None).unwrap();
    assert_eq!(leave.grant, None);
    assert_eq!(
        leave.exit,
        ChannelExit::Remove(Box::new(Entry::PersonRemove(PersonRemove {
            person_key: person(3)
        })))
    );
    assert_eq!(
        plan_channel_leave(&channel, Some(&person(1))).map_err(code),
        Err("not_permitted")
    );
}

#[test]
fn the_last_admin_names_another_before_leaving() {
    let channel = caller(2, vec![owner(1), admin(2), plain(3)]);
    let leave = plan_channel_leave(&channel, None).unwrap();
    assert_eq!(leave.grant, None, "the owner still takes over");

    let channel = caller(1, vec![owner(1), plain(3)]);
    assert_eq!(
        plan_channel_leave(&channel, None).map_err(code),
        Err("last_channel_admin")
    );
    let leave = plan_channel_leave(&channel, Some(&person(3))).unwrap();
    assert!(
        access(leave.grant.unwrap())
            .capabilities
            .grants(Capabilities::CHANNEL_ADMIN)
    );
    assert_eq!(
        leave.exit,
        ChannelExit::StepDown {
            successor: person(3)
        }
    );
    assert_eq!(
        plan_channel_leave(&channel, Some(&person(1))).map_err(code),
        Err("invalid_request")
    );
}

#[test]
fn an_admin_whose_access_ends_does_not_count_as_a_successor() {
    let timed = member(
        3,
        GrantSource::Direct,
        Capabilities::COMMENT.union(Capabilities::CHANNEL_ADMIN),
        Some(5),
    );
    let channel = caller(1, vec![owner(1), timed]);
    assert_eq!(
        plan_channel_leave(&channel, None).map_err(code),
        Err("last_channel_admin")
    );
    let leave = plan_channel_leave(&channel, Some(&person(3))).unwrap();
    assert_eq!(access(leave.grant.unwrap()).expires_at_ms, None);
}

#[test]
fn the_owner_steps_down_to_the_first_other_admin_in_key_order() {
    let mut admins = vec![admin(5), admin(6)];
    admins.sort_by_key(|member| member.person);
    let first = admins[0].person;
    let mut members = vec![owner(1)];
    members.extend(admins);
    let channel = caller(1, members);
    let leave = plan_channel_leave(&channel, None).unwrap();
    assert_eq!(leave.grant, None);
    assert_eq!(leave.exit, ChannelExit::StepDown { successor: first });
}

#[test]
fn a_project_leave_needs_a_named_successor_for_every_sole_admin_channel() {
    let channels = vec![SoleAdminChannel {
        space: space(4),
        view: SoleAdminChannelView {
            channel_id: "channel-a".to_string(),
            name: None,
            people: Vec::new(),
        },
        members: vec![owner(1), plain(3)],
    }];
    assert_eq!(
        plan_project_leave(&channels, &[]).map_err(code),
        Err("last_channel_admin")
    );
    let named = ChannelSuccessor {
        channel_id: "channel-a".to_string(),
        person_key: person(3).to_text(),
    };
    let grants = plan_project_leave(&channels, &[named]).unwrap();
    assert_eq!(grants.len(), 1);
    assert_eq!(grants[0].0, space(4));
    assert!(
        access(grants[0].1.clone())
            .capabilities
            .grants(Capabilities::CHANNEL_ADMIN)
    );

    let stranger = ChannelSuccessor {
        channel_id: "channel-a".to_string(),
        person_key: person(8).to_text(),
    };
    assert_eq!(
        plan_project_leave(&channels, &[stranger]).map_err(code),
        Err("refused")
    );
    assert!(plan_project_leave(&[], &[]).unwrap().is_empty());
}
