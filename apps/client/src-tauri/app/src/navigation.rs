//! Search tab commands: open a place search session over the vault, search it on each keystroke, and close it.
//!
//! The client sends the places its stores list (groups, projects, project views, channels) and its decayed use
//! weights; Notes folders, pages, and databases come from the vault database here, so a search reaches every note
//! without loading Notes in the webview. Index builds and searches run on the blocking pool so a large vault never stalls the async runtime.

use ganbaru_navigation::{
    ClientPlace, NamedItem, NavigationSessions, PlaceWeight, SearchRequest, SearchResults,
};
use ganbaru_notes::navigation_places::notes_places;
use ganbaru_notes::workspace_shell::load_navigation_rows;
use tauri::{AppHandle, Manager, Runtime};

/// Opens a search session, replacing one with the same id.
#[tauri::command]
pub async fn navigation_search_open<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    session_id: String,
    places: Vec<ClientPlace>,
    weights: Vec<PlaceWeight>,
    untitled: String,
) -> Result<(), String> {
    let pool = crate::db::connect_sqlite(app.clone(), db_url).await?;
    let rows = load_navigation_rows(&pool).await?;
    run_blocking(app, move |sessions| {
        sessions.open(&session_id, notes_places(rows, untitled), places, weights)
    })
    .await
}

/// Replaces the client places of a session after the client's stores finish loading.
#[tauri::command]
pub async fn navigation_search_update<R: Runtime>(
    app: AppHandle<R>,
    session_id: String,
    places: Vec<ClientPlace>,
) -> Result<(), String> {
    run_blocking(app, move |sessions| {
        sessions.update_client_places(&session_id, places)
    })
    .await
}

/// Searches a session.
#[tauri::command]
pub async fn navigation_search_query<R: Runtime>(
    app: AppHandle<R>,
    session_id: String,
    request: SearchRequest,
) -> Result<SearchResults, String> {
    run_blocking(app, move |sessions| sessions.search(&session_id, &request)).await
}

/// Closes a session; closing one that is gone does nothing.
#[tauri::command]
pub fn navigation_search_close<R: Runtime>(app: AppHandle<R>, session_id: String) {
    app.state::<NavigationSessions>().close(&session_id);
}

/// Filters a short list of names, such as the open tabs, with the rules of the place search and returns the ids of the
/// matches, best first.
#[tauri::command(async)]
pub fn navigation_filter_names(
    items: Vec<NamedItem>,
    query: String,
) -> Result<Vec<String>, String> {
    ganbaru_navigation::filter_names(&items, &query).map_err(|error| error.to_string())
}

async fn run_blocking<R: Runtime, T: Send + 'static>(
    app: AppHandle<R>,
    work: impl FnOnce(&NavigationSessions) -> Result<T, ganbaru_navigation::NavigationError>
    + Send
    + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(move || work(&app.state::<NavigationSessions>()))
        .await
        .map_err(|error| format!("navigation search task failed: {error}"))?
        .map_err(|error| error.to_string())
}
