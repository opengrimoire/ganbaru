//! Commands over [`ganbaru_chat_services::working_markdown`].

use ganbaru_chat_contracts::models::{ChatResult, ProjectWorkingFolderId};
use ganbaru_chat_services::context::ChatStore;
use ganbaru_chat_services::working_markdown as service;
use ganbaru_chat_services::working_markdown::{
    NotesWorkingMarkdownFileRead, NotesWorkingMarkdownTreeRead,
};
use tauri::State;

#[tauri::command]
pub async fn notes_list_working_markdown(
    store: State<'_, ChatStore>,
    db_url: String,
    project_id: String,
) -> ChatResult<NotesWorkingMarkdownTreeRead> {
    service::notes_list_working_markdown(&store, db_url, project_id).await
}

#[tauri::command]
pub async fn notes_read_working_markdown(
    store: State<'_, ChatStore>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    relative_path: String,
) -> ChatResult<NotesWorkingMarkdownFileRead> {
    service::notes_read_working_markdown(&store, db_url, working_folder_id, relative_path).await
}

#[tauri::command]
pub async fn notes_save_working_markdown(
    store: State<'_, ChatStore>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    relative_path: String,
    content: String,
    expected_revision: String,
) -> ChatResult<NotesWorkingMarkdownFileRead> {
    service::notes_save_working_markdown(
        &store,
        db_url,
        working_folder_id,
        relative_path,
        content,
        expected_revision,
    )
    .await
}

#[tauri::command]
pub async fn notes_open_working_markdown(
    store: State<'_, ChatStore>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    relative_path: String,
) -> ChatResult<()> {
    service::notes_open_working_markdown(&store, db_url, working_folder_id, relative_path).await
}
