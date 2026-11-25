//! The local people projection: how one person key is shown to this person.
//!
//! A key is named by the first source that knows it, in the order of trust: this person's own
//! identity, then a contact they hold, then the directory entry the person published in a space
//! they share. A name another person published is only a label; it never overrides a contact the
//! viewer chose, and it is checked before it is shown. A key no source knows is shown as unknown,
//! with a color derived from the key so the same stranger looks the same everywhere.

use crate::limits::MAX_DISPLAY_NAME_BYTES;
use ganbaru_contacts::{PersonPublicKey, validate_display_text};
use ganbaru_sync_contracts::SpaceId;
use std::collections::BTreeMap;

/// How many hues a person color takes: the color is the hue in degrees.
pub const COLOR_HUES: u16 = 360;

/// The source that named a person.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PersonSource {
    /// The viewer's own identity.
    Own,
    /// A contact the viewer holds.
    Contact,
    /// A directory entry the person published in a shared space.
    Member,
    /// No source knows the key.
    Unknown,
}

/// What one source says about a person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonEntry {
    /// The name to show.
    pub name: String,
    /// The preferred hue in degrees below [`COLOR_HUES`], or `None` to derive one from the key.
    pub hue: Option<u16>,
}

/// A person as shown to the viewer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonView {
    /// The person's key.
    pub person: PersonPublicKey,
    /// Which source named the person.
    pub source: PersonSource,
    /// The name, `None` for an unknown person so the interface supplies the localized text.
    pub name: Option<String>,
    /// The hue in degrees below [`COLOR_HUES`].
    pub hue: u16,
}

/// The stable hue of a key.
pub fn key_hue(person: &PersonPublicKey) -> u16 {
    let bytes = person.as_bytes();
    u16::from_be_bytes([bytes[0], bytes[1]]) % COLOR_HUES
}

/// Whether a name another person published may be shown.
pub fn shows_name(name: &str) -> bool {
    validate_display_text(name, MAX_DISPLAY_NAME_BYTES).is_ok()
}

/// The sources the projection reads.
#[derive(Debug, Clone, Default)]
pub struct PeopleSources {
    /// The viewer's own identity.
    pub own: Option<(PersonPublicKey, PersonEntry)>,
    /// Contacts the viewer holds.
    pub contacts: BTreeMap<PersonPublicKey, PersonEntry>,
    /// Directory entries published in shared spaces, one per space and person, since a person
    /// may publish a different name in each space.
    pub members: BTreeMap<(SpaceId, PersonPublicKey), PersonEntry>,
}

impl PeopleSources {
    /// How `person` is shown outside any one space. Among directory entries, the usable entry of
    /// the lowest space id names the person, so the choice is the same on every device.
    pub fn resolve(&self, person: &PersonPublicKey) -> PersonView {
        self.resolve_in(None, person)
    }

    /// How `person` is shown while the viewer looks at `space`: the person's entry in that space
    /// comes before their entries in other spaces. An entry whose name does not pass the display
    /// checks is skipped, so a hostile directory entry falls through to the next entry, the next
    /// source, or unknown.
    pub fn resolve_in(&self, space: Option<SpaceId>, person: &PersonPublicKey) -> PersonView {
        let usable = |entry: &PersonEntry| shows_name(&entry.name);
        let hue_of = |entry: &PersonEntry| {
            entry
                .hue
                .filter(|hue| *hue < COLOR_HUES)
                .unwrap_or_else(|| key_hue(person))
        };
        let named = |source, entry: &PersonEntry| PersonView {
            person: *person,
            source,
            name: Some(entry.name.clone()),
            hue: hue_of(entry),
        };
        if let Some((own, entry)) = &self.own
            && own == person
            && usable(entry)
        {
            return named(PersonSource::Own, entry);
        }
        if let Some(entry) = self.contacts.get(person).filter(|entry| usable(entry)) {
            return named(PersonSource::Contact, entry);
        }
        let viewed = space.and_then(|space| self.members.get(&(space, *person)));
        let others = self
            .members
            .iter()
            .filter(|((_, key), _)| key == person)
            .map(|(_, entry)| entry);
        if let Some(entry) = viewed.into_iter().chain(others).find(|entry| usable(entry)) {
            return named(PersonSource::Member, entry);
        }
        PersonView {
            person: *person,
            source: PersonSource::Unknown,
            name: None,
            hue: key_hue(person),
        }
    }
}
