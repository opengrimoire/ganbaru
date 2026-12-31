//! How Notes views name the people behind history versions and conflict versions.
//!
//! Notes rows name a person by contact id only. The caller resolves the name and color from its
//! own people sources (the own identity, contacts, and the member directory of the row's space)
//! when it builds a view, so no name is ever stored in or read from a replicated Notes row.

use std::collections::HashMap;

use ganbaru_collaboration::{PeopleSources, PersonSource};
use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync_contracts::SpaceId;
use serde::Serialize;

/// How a view shows one person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NotesPersonLabel {
    /// The name to show, or `None` when no source knows the person, so the interface supplies
    /// the localized "Unknown person".
    pub name: Option<String>,
    /// The person's stable hue in degrees, or `None` when the person is unknown.
    pub hue: Option<u16>,
    /// Whether the person is the viewer.
    pub own: bool,
}

impl NotesPersonLabel {
    /// A person no source knows.
    pub fn unknown() -> Self {
        Self {
            name: None,
            hue: None,
            own: false,
        }
    }
}

/// Resolves the label of the person a contact id names.
pub type NotesPeople<'a> = &'a (dyn Fn(&str) -> NotesPersonLabel + Sync);

/// The label of every person the viewer's sources know, keyed by contact id.
///
/// A contact id cannot be turned back into a key, so the index computes the contact id of every
/// person a source knows and matches on it.
#[derive(Debug, Default)]
pub struct NotesPeopleIndex {
    labels: HashMap<String, NotesPersonLabel>,
}

impl NotesPeopleIndex {
    /// Indexes `sources` as seen from `space`, so a member's name in that space comes first.
    pub fn new(
        sources: &PeopleSources,
        own: Option<&PersonPublicKey>,
        space: Option<SpaceId>,
    ) -> Self {
        let known = sources
            .own
            .iter()
            .map(|(key, _)| *key)
            .chain(sources.contacts.keys().copied())
            .chain(sources.members.keys().map(|(_, key)| *key))
            .chain(own.copied());
        let labels = known
            .map(|key| {
                let view = sources.resolve_in(space, &key);
                let known = view.source != PersonSource::Unknown;
                let label = NotesPersonLabel {
                    name: view.name,
                    hue: known.then_some(view.hue),
                    own: own == Some(&key),
                };
                (key.contact_id(), label)
            })
            .collect();
        Self { labels }
    }

    /// The label of the person `contact_id` names, unknown when no source knows them.
    pub fn label(&self, contact_id: &str) -> NotesPersonLabel {
        self.labels
            .get(contact_id)
            .cloned()
            .unwrap_or_else(NotesPersonLabel::unknown)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ganbaru_collaboration::PersonEntry;

    fn key(seed: u8) -> PersonPublicKey {
        ganbaru_contacts::PersonKeyPair::from_seed(&[seed; 32])
            .expect("person key")
            .public_key()
    }

    fn entry(name: &str) -> PersonEntry {
        PersonEntry {
            name: name.to_string(),
            hue: None,
        }
    }

    #[test]
    fn the_index_names_people_by_contact_id_with_the_viewed_space_first() {
        let space = SpaceId::from_slice(&[7; 16]).expect("space");
        let other_space = SpaceId::from_slice(&[9; 16]).expect("space");
        let mut sources = PeopleSources {
            own: Some((key(1), entry("Me"))),
            ..PeopleSources::default()
        };
        sources.contacts.insert(key(2), entry("Contact"));
        sources.members.insert((space, key(3)), entry("Here"));
        sources
            .members
            .insert((other_space, key(3)), entry("There"));
        let index = NotesPeopleIndex::new(&sources, Some(&key(1)), Some(space));

        let me = index.label(&key(1).contact_id());
        assert_eq!(me.name.as_deref(), Some("Me"));
        assert!(me.own);
        let contact = index.label(&key(2).contact_id());
        assert_eq!(contact.name.as_deref(), Some("Contact"));
        assert!(!contact.own && contact.hue.is_some());
        assert_eq!(
            index.label(&key(3).contact_id()).name.as_deref(),
            Some("Here")
        );
        assert_eq!(
            index.label(&key(4).contact_id()),
            NotesPersonLabel::unknown()
        );
        assert_eq!(index.label("not a contact id"), NotesPersonLabel::unknown());
    }

    #[test]
    fn the_viewer_without_a_profile_name_is_still_marked_as_the_viewer() {
        let index = NotesPeopleIndex::new(&PeopleSources::default(), Some(&key(1)), None);
        let me = index.label(&key(1).contact_id());
        assert!(me.own);
        assert_eq!(me.name, None);
        assert_eq!(me.hue, None);
    }
}
