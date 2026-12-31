//! The Notes places the search tab finds.

use ganbaru_navigation::{NotesDatabasePlace, NotesFolderPlace, NotesPagePlace, NotesPlaces};

use crate::workspace_shell::NotesNavigationRows;

/// Page parent types that place a page in the Notes hierarchy.
const PAGE_PARENT_TYPE: &str = "page_id";
const WORKSPACE_PARENT_TYPE: &str = "workspace";

/// Keeps the pages the Notes sidebar places in its hierarchy: subpages under their page and workspace pages in their
/// folder or at the project root, with the databases on them. Pages inside blocks are reached through their page.
/// `untitled` names the ones without a title.
pub fn notes_places(rows: NotesNavigationRows, untitled: String) -> NotesPlaces {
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
mod tests;
