//! The places a search can find and the inputs that describe them.

use serde::{Deserialize, Serialize};
use std::fmt;

/// What a place is.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "kebab-case")]
pub enum PlaceKind {
    /// An app view such as Calendar or Notes, by its view id.
    Kind,
    Group,
    Project,
    Channel,
    Folder,
    Page,
}

impl PlaceKind {
    fn prefix(self) -> &'static str {
        match self {
            Self::Kind => "kind",
            Self::Group => "group",
            Self::Project => "project",
            Self::Channel => "channel",
            Self::Folder => "folder",
            Self::Page => "page",
        }
    }

    /// Whether the client supplies places of this kind; Notes folders and pages come from the vault database.
    pub fn is_client_supplied(self) -> bool {
        matches!(
            self,
            Self::Kind | Self::Group | Self::Project | Self::Channel
        )
    }
}

/// The key that names a place across sessions, frecency records, and scopes: `{kind}:{id}`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PlaceKey(String);

impl PlaceKey {
    pub fn new(kind: PlaceKind, id: &str) -> Self {
        Self(format!("{}:{id}", kind.prefix()))
    }

    /// Wrap a key the client sent, which names no place when it is malformed.
    pub(crate) fn from_raw(key: &str) -> Self {
        Self(key.to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for PlaceKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// A place the client lists from its own stores: app kinds, project groups, projects, and Chat channels.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientPlace {
    pub kind: PlaceKind,
    pub id: String,
    pub title: String,
    /// The place that holds it: a project's group or a channel's project, as a key.
    #[serde(default)]
    pub parent: Option<String>,
    /// Archived or inactive places rank below the others.
    #[serde(default)]
    pub dimmed: bool,
}

/// A Notes folder read from the vault database.
#[derive(Clone, Debug)]
pub struct NotesFolderPlace {
    pub id: String,
    pub project_id: Option<String>,
    pub parent_folder_id: Option<String>,
    pub name: String,
}

/// A Notes page read from the vault database. Only pages that are neither in the trash nor archived belong here.
#[derive(Clone, Debug)]
pub struct NotesPagePlace {
    pub id: String,
    pub project_id: Option<String>,
    /// The page it is nested in, when it is a subpage.
    pub parent_page_id: Option<String>,
    /// The folder it sits in, when it is a top-level page of a folder.
    pub folder_id: Option<String>,
    pub title: String,
}

/// The Notes places of one vault.
#[derive(Clone, Debug, Default)]
pub struct NotesPlaces {
    pub folders: Vec<NotesFolderPlace>,
    pub pages: Vec<NotesPagePlace>,
}

/// How often and how recently a place was used, already decayed to now by the client.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaceWeight {
    pub key: String,
    pub weight: f64,
}
