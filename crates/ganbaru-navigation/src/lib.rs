//! Place search for the search tab.
//!
//! A session indexes every place a person can open in a tab: app views, project groups, projects, Chat channels, and
//! Notes folders and pages. The client supplies the first four from its stores, already filtered to what the sidebar
//! shows; the host reads Notes folders and pages from the vault database. Each keystroke then searches the index in
//! memory, so a note several folders deep is as quick to reach as a project.

mod fold;
mod index;
mod matcher;
mod places;
mod sessions;

pub use index::{
    DEFAULT_RESULT_LIMIT, MAX_RESULT_LIMIT, NavigationIndex, SearchRequest, SearchResult,
    SearchResults,
};
pub use places::{
    ClientPlace, NotesFolderPlace, NotesPagePlace, NotesPlaces, PlaceKey, PlaceKind, PlaceWeight,
};
pub use sessions::{
    MAX_CLIENT_PLACES, MAX_SESSIONS, MAX_WEIGHTS, NavigationError, NavigationSessions,
};
