//! How Notes views name the people behind history versions and conflict versions.
//!
//! Notes rows name a person by contact id only. The caller resolves the name and color from its
//! own people sources (the own identity, contacts, and the member directory of the row's space)
//! when it builds a view, so no name is ever stored in or read from a replicated Notes row.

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
