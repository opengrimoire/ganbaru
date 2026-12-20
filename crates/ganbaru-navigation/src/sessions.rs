//! Bounded search sessions: one index per open search tab, built once and searched on every keystroke.

use crate::index::{NavigationIndex, SearchRequest, SearchResults};
use crate::places::{ClientPlace, NotesPlaces, PlaceWeight};
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard};

/// Sessions kept at once; opening another drops the least recently used. Each window shows at most one search tab.
pub const MAX_SESSIONS: usize = 8;
/// Bounds on what the client sends, far above any real vault.
pub const MAX_CLIENT_PLACES: usize = 50_000;
pub const MAX_WEIGHTS: usize = 5_000;
const MAX_SESSION_ID_BYTES: usize = 128;
const MAX_ID_BYTES: usize = 1_024;
const MAX_TITLE_BYTES: usize = 4_096;
const MAX_QUERY_BYTES: usize = 1_024;

/// Why a session operation was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NavigationError {
    /// The session was closed or dropped for a newer one; the client opens it again.
    UnknownSession,
    InvalidRequest(&'static str),
}

impl fmt::Display for NavigationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownSession => formatter.write_str("navigation search session not found"),
            Self::InvalidRequest(reason) => {
                write!(formatter, "invalid navigation search request: {reason}")
            }
        }
    }
}

impl std::error::Error for NavigationError {}

struct Session {
    id: String,
    notes: Arc<NotesPlaces>,
    client: Arc<Vec<ClientPlace>>,
    weights: Arc<Vec<PlaceWeight>>,
    index: Arc<NavigationIndex>,
}

/// The open search sessions, most recently used last.
#[derive(Default)]
pub struct NavigationSessions {
    sessions: Mutex<Vec<Session>>,
}

impl NavigationSessions {
    fn lock(&self) -> MutexGuard<'_, Vec<Session>> {
        self.sessions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Open a session, replacing one with the same id.
    pub fn open(
        &self,
        id: &str,
        notes: NotesPlaces,
        client: Vec<ClientPlace>,
        weights: Vec<PlaceWeight>,
    ) -> Result<(), NavigationError> {
        validate_session_id(id)?;
        validate_client_places(&client)?;
        validate_weights(&weights)?;
        if notes.untitled.len() > MAX_TITLE_BYTES {
            return Err(NavigationError::InvalidRequest("untitled name"));
        }
        let index = Arc::new(NavigationIndex::build(&client, &notes, &weights));
        let session = Session {
            id: id.to_owned(),
            notes: Arc::new(notes),
            client: Arc::new(client),
            weights: Arc::new(weights),
            index,
        };
        let mut sessions = self.lock();
        sessions.retain(|existing| existing.id != id);
        if sessions.len() >= MAX_SESSIONS {
            sessions.remove(0);
        }
        sessions.push(session);
        Ok(())
    }

    /// Replace the client places of a session, for stores that finish loading after it opened.
    pub fn update_client_places(
        &self,
        id: &str,
        client: Vec<ClientPlace>,
    ) -> Result<(), NavigationError> {
        validate_client_places(&client)?;
        let (notes, weights) = {
            let sessions = self.lock();
            let session = sessions
                .iter()
                .find(|session| session.id == id)
                .ok_or(NavigationError::UnknownSession)?;
            (Arc::clone(&session.notes), Arc::clone(&session.weights))
        };
        let index = Arc::new(NavigationIndex::build(&client, &notes, &weights));
        let mut sessions = self.lock();
        let session = sessions
            .iter_mut()
            .find(|session| session.id == id)
            .ok_or(NavigationError::UnknownSession)?;
        session.client = Arc::new(client);
        session.index = index;
        Ok(())
    }

    /// Search a session, marking it most recently used. The search runs outside the lock.
    pub fn search(
        &self,
        id: &str,
        request: &SearchRequest,
    ) -> Result<SearchResults, NavigationError> {
        validate_search(request)?;
        let index = {
            let mut sessions = self.lock();
            let position = sessions
                .iter()
                .position(|session| session.id == id)
                .ok_or(NavigationError::UnknownSession)?;
            let session = sessions.remove(position);
            let index = Arc::clone(&session.index);
            sessions.push(session);
            index
        };
        Ok(index.search(request))
    }

    /// Close a session; closing one that is gone does nothing.
    pub fn close(&self, id: &str) {
        self.lock().retain(|session| session.id != id);
    }

    /// How many sessions are open.
    pub fn len(&self) -> usize {
        self.lock().len()
    }

    pub fn is_empty(&self) -> bool {
        self.lock().is_empty()
    }

    #[cfg(test)]
    pub(crate) fn client_place_count(&self, id: &str) -> Option<usize> {
        self.lock()
            .iter()
            .find(|session| session.id == id)
            .map(|session| session.client.len())
    }
}

fn validate_session_id(id: &str) -> Result<(), NavigationError> {
    if id.trim().is_empty() || id.len() > MAX_SESSION_ID_BYTES {
        return Err(NavigationError::InvalidRequest("session id"));
    }
    Ok(())
}

fn validate_client_places(places: &[ClientPlace]) -> Result<(), NavigationError> {
    if places.len() > MAX_CLIENT_PLACES {
        return Err(NavigationError::InvalidRequest("too many places"));
    }
    for place in places {
        if !place.kind.is_client_supplied() {
            return Err(NavigationError::InvalidRequest("place kind"));
        }
        if place.id.is_empty()
            || place.id.len() > MAX_ID_BYTES
            || place.title.len() > MAX_TITLE_BYTES
            || place
                .parent
                .as_ref()
                .is_some_and(|parent| parent.len() > MAX_ID_BYTES)
        {
            return Err(NavigationError::InvalidRequest("place size"));
        }
    }
    Ok(())
}

fn validate_weights(weights: &[PlaceWeight]) -> Result<(), NavigationError> {
    if weights.len() > MAX_WEIGHTS || weights.iter().any(|entry| entry.key.len() > MAX_ID_BYTES) {
        return Err(NavigationError::InvalidRequest("weights"));
    }
    Ok(())
}

fn validate_search(request: &SearchRequest) -> Result<(), NavigationError> {
    if request.query.len() > MAX_QUERY_BYTES {
        return Err(NavigationError::InvalidRequest("query size"));
    }
    if request.recents.len() > MAX_WEIGHTS
        || request.recents.iter().any(|key| key.len() > MAX_ID_BYTES)
    {
        return Err(NavigationError::InvalidRequest("recents"));
    }
    validate_weights(&request.boosts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::places::{NotesPagePlace, PlaceKind};

    fn project(id: &str, title: &str) -> ClientPlace {
        ClientPlace {
            kind: PlaceKind::Project,
            id: id.to_owned(),
            title: title.to_owned(),
            parent: None,
            hosts: None,
            dimmed: false,
        }
    }

    fn notes() -> NotesPlaces {
        NotesPlaces {
            folders: Vec::new(),
            pages: vec![NotesPagePlace {
                id: "page-1".to_owned(),
                project_id: Some("p1".to_owned()),
                parent_page_id: None,
                folder_id: None,
                title: "Roadmap".to_owned(),
            }],
            databases: Vec::new(),
            untitled: "Untitled".to_owned(),
        }
    }

    fn search(
        sessions: &NavigationSessions,
        id: &str,
        query: &str,
    ) -> Result<Vec<String>, NavigationError> {
        let request = SearchRequest {
            query: query.to_owned(),
            ..SearchRequest::default()
        };
        Ok(sessions
            .search(id, &request)?
            .results
            .into_iter()
            .map(|result| result.key)
            .collect())
    }

    #[test]
    fn pages_appear_once_their_project_is_listed() {
        let sessions = NavigationSessions::default();
        sessions
            .open("s1", notes(), Vec::new(), Vec::new())
            .unwrap();
        assert!(search(&sessions, "s1", "road").unwrap().is_empty());
        sessions
            .update_client_places("s1", vec![project("p1", "Launch")])
            .unwrap();
        assert_eq!(
            search(&sessions, "s1", "road").unwrap(),
            vec!["page:page-1"]
        );
        assert_eq!(sessions.client_place_count("s1"), Some(1));
    }

    #[test]
    fn closed_and_evicted_sessions_are_unknown() {
        let sessions = NavigationSessions::default();
        for number in 0..=MAX_SESSIONS {
            sessions
                .open(
                    &format!("s{number}"),
                    NotesPlaces::default(),
                    Vec::new(),
                    Vec::new(),
                )
                .unwrap();
        }
        assert_eq!(sessions.len(), MAX_SESSIONS);
        assert_eq!(
            search(&sessions, "s0", "x"),
            Err(NavigationError::UnknownSession)
        );
        sessions.close("s1");
        assert_eq!(
            search(&sessions, "s1", "x"),
            Err(NavigationError::UnknownSession)
        );
        assert!(search(&sessions, "s2", "x").is_ok());
        sessions.close("missing");
    }

    #[test]
    fn searching_keeps_a_session_from_eviction() {
        let sessions = NavigationSessions::default();
        for number in 0..MAX_SESSIONS {
            sessions
                .open(
                    &format!("s{number}"),
                    NotesPlaces::default(),
                    Vec::new(),
                    Vec::new(),
                )
                .unwrap();
        }
        search(&sessions, "s0", "x").unwrap();
        sessions
            .open("new", NotesPlaces::default(), Vec::new(), Vec::new())
            .unwrap();
        assert!(search(&sessions, "s0", "x").is_ok());
        assert_eq!(
            search(&sessions, "s1", "x"),
            Err(NavigationError::UnknownSession)
        );
    }

    #[test]
    fn requests_out_of_bounds_are_refused() {
        let sessions = NavigationSessions::default();
        assert!(
            sessions
                .open("", NotesPlaces::default(), Vec::new(), Vec::new())
                .is_err()
        );
        let long_name = NotesPlaces {
            untitled: "x".repeat(MAX_TITLE_BYTES + 1),
            ..NotesPlaces::default()
        };
        assert_eq!(
            sessions.open("s", long_name, Vec::new(), Vec::new()),
            Err(NavigationError::InvalidRequest("untitled name"))
        );
        let page = ClientPlace {
            kind: PlaceKind::Page,
            ..project("x", "x")
        };
        assert_eq!(
            sessions.open("s", NotesPlaces::default(), vec![page], Vec::new()),
            Err(NavigationError::InvalidRequest("place kind"))
        );
        sessions
            .open("s", NotesPlaces::default(), Vec::new(), Vec::new())
            .unwrap();
        assert_eq!(
            search(&sessions, "s", &"x".repeat(MAX_QUERY_BYTES + 1)),
            Err(NavigationError::InvalidRequest("query size"))
        );
        let too_many = SearchRequest {
            recents: vec!["page:n1".to_owned(); MAX_WEIGHTS + 1],
            ..SearchRequest::default()
        };
        assert_eq!(
            sessions.search("s", &too_many),
            Err(NavigationError::InvalidRequest("recents"))
        );
    }
}
