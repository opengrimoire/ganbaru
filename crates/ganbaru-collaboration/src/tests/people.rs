//! The people projection: the order of trust and what a hostile name falls back to.

use super::fixtures::person;
use crate::limits::MAX_DISPLAY_NAME_BYTES;
use crate::people::{COLOR_HUES, PeopleSources, PersonEntry, PersonSource, key_hue, shows_name};
use ganbaru_sync_contracts::SpaceId;

const SPACE: SpaceId = SpaceId::from_bytes([0x40; 16]);

fn entry(name: &str) -> PersonEntry {
    PersonEntry {
        name: name.to_string(),
        hue: None,
    }
}

#[test]
fn people_own_identity_wins_over_contact_and_member() {
    let me = person().public_key();
    let mut sources = PeopleSources {
        own: Some((me, entry("Me"))),
        ..PeopleSources::default()
    };
    sources.contacts.insert(me, entry("Contact name"));
    sources.members.insert((SPACE, me), entry("Member name"));
    let view = sources.resolve(&me);
    assert_eq!(view.source, PersonSource::Own);
    assert_eq!(view.name.as_deref(), Some("Me"));
}

#[test]
fn people_contact_wins_over_member_directory() {
    let friend = person().public_key();
    let mut sources = PeopleSources::default();
    sources.contacts.insert(friend, entry("Ana"));
    sources
        .members
        .insert((SPACE, friend), entry("Someone else"));
    let view = sources.resolve(&friend);
    assert_eq!(view.source, PersonSource::Contact);
    assert_eq!(view.name.as_deref(), Some("Ana"));
}

#[test]
fn people_member_directory_names_a_non_contact() {
    let member = person().public_key();
    let mut sources = PeopleSources::default();
    sources.members.insert((SPACE, member), entry("Ben"));
    let view = sources.resolve(&member);
    assert_eq!(view.source, PersonSource::Member);
    assert_eq!(view.name.as_deref(), Some("Ben"));
}

#[test]
fn people_unknown_has_no_name_and_a_stable_hue() {
    let stranger = person().public_key();
    let sources = PeopleSources::default();
    let first = sources.resolve(&stranger);
    let second = sources.resolve(&stranger);
    assert_eq!(first.source, PersonSource::Unknown);
    assert_eq!(first.name, None);
    assert_eq!(first.hue, second.hue);
    assert_eq!(first.hue, key_hue(&stranger));
    assert!(first.hue < COLOR_HUES);
}

#[test]
fn people_hostile_member_names_fall_through_to_unknown() {
    let member = person().public_key();
    let hostile = [
        String::new(),
        "   ".to_string(),
        "a\u{202e}b".to_string(),
        "line\nbreak".to_string(),
        "x".repeat(MAX_DISPLAY_NAME_BYTES + 1),
    ];
    for name in hostile {
        assert!(!shows_name(&name));
        let mut sources = PeopleSources::default();
        sources.members.insert((SPACE, member), entry(&name));
        assert_eq!(sources.resolve(&member).source, PersonSource::Unknown);
    }
}

#[test]
fn people_hostile_contact_name_falls_to_member_row() {
    let friend = person().public_key();
    let mut sources = PeopleSources::default();
    sources.contacts.insert(friend, entry("\u{0}"));
    sources.members.insert((SPACE, friend), entry("Ben"));
    assert_eq!(sources.resolve(&friend).source, PersonSource::Member);
}

#[test]
fn people_out_of_range_hue_is_replaced_by_the_key_hue() {
    let member = person().public_key();
    let mut sources = PeopleSources::default();
    sources.members.insert(
        (SPACE, member),
        PersonEntry {
            name: "Ben".to_string(),
            hue: Some(COLOR_HUES),
        },
    );
    assert_eq!(sources.resolve(&member).hue, key_hue(&member));
    sources.members.insert(
        (SPACE, member),
        PersonEntry {
            name: "Ben".to_string(),
            hue: Some(200),
        },
    );
    assert_eq!(sources.resolve(&member).hue, 200);
}

#[test]
fn people_another_key_does_not_take_the_own_slot() {
    let me = person().public_key();
    let other = person().public_key();
    let sources = PeopleSources {
        own: Some((me, entry("Me"))),
        ..PeopleSources::default()
    };
    assert_eq!(sources.resolve(&other).source, PersonSource::Unknown);
}

#[test]
fn people_the_viewed_space_names_a_member_before_other_spaces() {
    let member = person().public_key();
    let first = SpaceId::from_bytes([0x10; 16]);
    let later = SpaceId::from_bytes([0x70; 16]);
    let mut sources = PeopleSources::default();
    sources.members.insert((first, member), entry("Ben"));
    sources.members.insert((later, member), entry("Benjamin"));
    let name = |view: crate::people::PersonView| view.name;
    assert_eq!(
        name(sources.resolve_in(Some(later), &member)).as_deref(),
        Some("Benjamin")
    );
    assert_eq!(
        name(sources.resolve_in(Some(first), &member)).as_deref(),
        Some("Ben")
    );
    // Outside a space, or in a space the person published nothing in, the lowest space id wins.
    assert_eq!(name(sources.resolve(&member)).as_deref(), Some("Ben"));
    assert_eq!(
        name(sources.resolve_in(Some(SPACE), &member)).as_deref(),
        Some("Ben")
    );
    // A hostile entry in the viewed space falls through to the person's entry in another space.
    sources.members.insert((later, member), entry("a\u{202e}b"));
    assert_eq!(
        name(sources.resolve_in(Some(later), &member)).as_deref(),
        Some("Ben")
    );
}
