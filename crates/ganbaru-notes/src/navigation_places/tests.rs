use super::*;
use crate::{NoteFolderRow, NotePageSummaryDto};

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
