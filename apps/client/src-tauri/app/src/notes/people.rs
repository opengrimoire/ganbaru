//! Names for the people Notes views show, such as history and conflict authors.
//!
//! Notes rows name a person by contact id, which cannot be turned back into a key, so the index
//! computes the contact id of every person a source knows and matches on it. Names come from the
//! viewer's own identity, contacts, and the member directory of the space the page lives in.

use std::collections::HashMap;

use ganbaru_collaboration::{PeopleSources, PersonSource};
use ganbaru_contacts::PersonPublicKey;
use ganbaru_notes::people::NotesPersonLabel;
use ganbaru_sync_contracts::SpaceId;
use sqlx::SqlitePool;
use tauri::{AppHandle, Runtime};

use super::guard::{self, Item};

/// The label of every person the viewer's sources know, keyed by contact id.
#[derive(Debug, Default)]
pub(crate) struct NotesPeopleIndex {
    labels: HashMap<String, NotesPersonLabel>,
}

impl NotesPeopleIndex {
    /// Indexes `sources` as seen from `space`, so a member's name in that space comes first.
    pub(crate) fn new(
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
    pub(crate) fn label(&self, contact_id: &str) -> NotesPersonLabel {
        self.labels
            .get(contact_id)
            .cloned()
            .unwrap_or_else(NotesPersonLabel::unknown)
    }
}

/// Reads the people index for views of `page_id`, using the member directory of the space the
/// page lives in. A page whose space cannot be confirmed reads without a directory, so its
/// authors fall back to the viewer's contacts or unknown.
pub(crate) async fn for_page<R: Runtime>(
    app: &AppHandle<R>,
    pool: &SqlitePool,
    page_id: &str,
) -> Result<NotesPeopleIndex, String> {
    let space = guard::home_space(pool, &Item::page(page_id)).await?;
    for_space(app, pool, space).await
}

/// Reads the people index for views of a row living in `space`, or in a personal row when
/// `space` is `None`.
pub(crate) async fn for_space<R: Runtime>(
    app: &AppHandle<R>,
    pool: &SqlitePool,
    space: Option<SpaceId>,
) -> Result<NotesPeopleIndex, String> {
    let own = crate::contacts::identity::load_identity_row(pool)
        .await?
        .and_then(|row| PersonPublicKey::from_text(&row.public_key).ok());
    let own_name = crate::contacts::card::read_profile(app)
        .await
        .ok()
        .map(|profile| profile.display_name);
    let named_own = own.zip(own_name);
    let now_ms = crate::vault::now_utc().timestamp_millis();
    let sources =
        crate::collaboration::scoped::people_sources(pool, named_own, space, now_ms).await?;
    Ok(NotesPeopleIndex::new(&sources, own.as_ref(), space))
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
