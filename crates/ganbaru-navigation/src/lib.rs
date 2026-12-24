//! Place search for the search tab.
//!
//! A session indexes every place a tab can land on: project views, Chat channels, and Notes pages and databases, with
//! the groups, projects, and folders that hold them as their route. The client supplies groups, projects, views, and
//! channels from its stores, already filtered to what the sidebar shows; the host reads Notes folders, pages, and
//! databases from the vault database. Each keystroke then searches the index in memory, so a note several folders deep
//! is as quick to reach as a project's List view.
//!
//! [`filter_names`] applies the same matching to a short list of names, such as the open tabs.

mod fold;
mod index;
mod matcher;
mod names;
mod places;
mod sessions;

pub use index::{
    DEFAULT_RESULT_LIMIT, MAX_RESULT_LIMIT, NavigationIndex, RouteSegment, SearchRequest,
    SearchResult, SearchResults,
};
pub use names::{MAX_NAMED_ITEM_ROUTE, MAX_NAMED_ITEMS, NamedItem, filter_names};
pub use places::{
    ClientPlace, ContentView, NotesDatabasePlace, NotesFolderPlace, NotesPagePlace, NotesPlaces,
    PlaceKey, PlaceKind, PlaceWeight,
};
pub use sessions::{
    MAX_CLIENT_PLACES, MAX_SESSIONS, MAX_WEIGHTS, NavigationError, NavigationSessions,
};
