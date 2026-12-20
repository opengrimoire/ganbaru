//! The places a search can find and the inputs that describe them.

use serde::{Deserialize, Serialize};
use std::fmt;

/// What a place is.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "kebab-case")]
pub enum PlaceKind {
    /// A whole app area outside any project, such as Calendar.
    App,
    Group,
    Project,
    /// A view in a project's sidebar, such as List, Kanban, Notes, or Chat.
    View,
    Channel,
    Folder,
    Page,
    /// A Notes database, which lives on a page.
    Database,
}

impl PlaceKind {
    fn prefix(self) -> &'static str {
        match self {
            Self::App => "app",
            Self::Group => "group",
            Self::Project => "project",
            Self::View => "view",
            Self::Channel => "channel",
            Self::Folder => "folder",
            Self::Page => "page",
            Self::Database => "database",
        }
    }

    /// Whether the client supplies places of this kind; Notes folders, pages, and databases come from the vault database.
    pub fn is_client_supplied(self) -> bool {
        matches!(
            self,
            Self::App | Self::Group | Self::Project | Self::View | Self::Channel
        )
    }

    /// Whether a search lists places of this kind. Groups, projects, and folders only hold others, so they show in the
    /// route of what they hold and a tab never lands on them.
    pub fn is_destination(self) -> bool {
        matches!(
            self,
            Self::App | Self::View | Self::Channel | Self::Page | Self::Database
        )
    }
}

/// The key that names a place across sessions and frecency records: `{kind}:{id}`.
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

/// What a project's content view shows: its notes or its chat.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum ContentView {
    Notes,
    Chat,
}

/// A place the client lists from its own stores: project groups, projects, project views, and Chat channels.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientPlace {
    pub kind: PlaceKind,
    pub id: String,
    pub title: String,
    /// The place that holds it, as a key: a project's group, a view's project, or a channel's Chat view or project.
    #[serde(default)]
    pub parent: Option<String>,
    /// What a content view shows, or none for a task view. The Notes places of a project hang from its Notes view.
    #[serde(default)]
    pub hosts: Option<ContentView>,
    /// Archived or inactive places, and everything they hold, rank below the others.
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

/// A Notes database read from the vault database, found on the page that holds it.
#[derive(Clone, Debug)]
pub struct NotesDatabasePlace {
    pub id: String,
    pub page_id: String,
    pub title: String,
}

/// The Notes places of one vault.
#[derive(Clone, Debug, Default)]
pub struct NotesPlaces {
    pub folders: Vec<NotesFolderPlace>,
    pub pages: Vec<NotesPagePlace>,
    pub databases: Vec<NotesDatabasePlace>,
    /// The name a page or database with a blank title goes by, in the person's language.
    pub untitled: String,
}

impl NotesPlaces {
    /// The name a page or database shows and is found by.
    pub(crate) fn shown_title(&self, title: &str) -> String {
        if title.trim().is_empty() {
            self.untitled.clone()
        } else {
            title.to_owned()
        }
    }
}

/// How often and how recently a place was used, already decayed to now by the client.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaceWeight {
    pub key: String,
    pub weight: f64,
}
