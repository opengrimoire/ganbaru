//! Search tab commands: open a place search session over the vault, search it on each keystroke, and close it.
//!
//! The client sends the places its stores list (groups, projects, project views, channels) and its decayed use
//! weights; Notes folders, pages, and databases come from the vault database here, so a search reaches every note
//! without loading Notes in the webview. Index builds and searches run on the blocking pool so a large vault never stalls the async runtime.

use ganbaru_navigation::{
    ClientPlace, NamedItem, NavigationSessions, NotesDatabasePlace, NotesFolderPlace,
    NotesPagePlace, NotesPlaces, PlaceWeight, SearchRequest, SearchResults,
};
use ganbaru_notes::workspace_shell::{NotesNavigationRows, load_navigation_rows};
use tauri::{AppHandle, Manager, Runtime};

/// Page parent types that place a page in the Notes hierarchy.
const PAGE_PARENT_TYPE: &str = "page_id";
const WORKSPACE_PARENT_TYPE: &str = "workspace";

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

/// Keeps the pages the Notes sidebar places in its hierarchy: subpages under their page and workspace pages in their
/// folder or at the project root, with the databases on them. Pages inside blocks are reached through their page.
/// `untitled` names the ones without a title.
pub(crate) fn notes_places(rows: NotesNavigationRows, untitled: String) -> NotesPlaces {
    let folders = rows
        .folders
        .into_iter()
        .map(|folder| NotesFolderPlace {
            id: folder.id,
            project_id: Some(folder.project_id),
            parent_folder_id: folder.parent_folder_id,
            name: folder.name,
        })
        .collect();
    let pages = rows
        .pages
        .into_iter()
        .filter_map(|page| {
            let (parent_page_id, folder_id) = match page.parent_type.as_str() {
                PAGE_PARENT_TYPE => (page.parent_page_id, None),
                WORKSPACE_PARENT_TYPE => (None, page.folder_id),
                _ => return None,
            };
            Some(NotesPagePlace {
                id: page.id,
                project_id: page.project_id,
                parent_page_id,
                folder_id,
                title: page.title,
            })
        })
        .collect();
    let databases = rows
        .databases
        .into_iter()
        .map(|database| NotesDatabasePlace {
            id: database.id,
            page_id: database.page_id,
            title: database.title,
        })
        .collect();
    NotesPlaces {
        folders,
        pages,
        databases,
        untitled,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ganbaru_notes::{NoteFolderRow, NotePageSummaryDto};

    fn page(id: &str, parent_type: &str) -> NotePageSummaryDto {
        NotePageSummaryDto {
            id: id.to_owned(),
            parent_type: parent_type.to_owned(),
            parent_page_id: Some("parent".to_owned()),
            parent_block_id: Some("block".to_owned()),
            parent_data_source_id: None,
            folder_id: Some("folder".to_owned()),
            title: id.to_owned(),
            project_id: Some("project".to_owned()),
            icon: None,
            in_trash: false,
            archived: false,
            created_time: String::new(),
            last_edited_time: String::new(),
        }
    }

    #[test]
    fn notes_places_follow_the_sidebar_hierarchy() {
        let rows = NotesNavigationRows {
            pages: vec![
                page("subpage", PAGE_PARENT_TYPE),
                page("top", WORKSPACE_PARENT_TYPE),
                page("in-block", "block_id"),
            ],
            folders: vec![NoteFolderRow {
                id: "folder".to_owned(),
                project_id: "project".to_owned(),
                parent_folder_id: None,
                name: "Folder".to_owned(),
                created_time: String::new(),
                last_edited_time: String::new(),
            }],
            databases: Vec::new(),
        };
        let places = notes_places(rows, "Untitled".to_owned());
        let pages: Vec<_> = places
            .pages
            .iter()
            .map(|page| {
                (
                    page.id.as_str(),
                    page.parent_page_id.as_deref(),
                    page.folder_id.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            pages,
            vec![
                ("subpage", Some("parent"), None),
                ("top", None, Some("folder"))
            ]
        );
        assert_eq!(places.folders[0].project_id.as_deref(), Some("project"));
        assert_eq!(places.untitled, "Untitled");
    }
}
