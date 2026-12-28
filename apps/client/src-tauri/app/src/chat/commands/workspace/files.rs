//! Commands over [`ganbaru_chat_services::workspace::files`].

use ganbaru_chat::workspace::files::{
    ProjectWorkingFolderDirectoryRead, ProjectWorkingFolderFilePreview,
    RecreateProjectWorkingFolderFileRequest, SaveProjectWorkingFolderFileCopyRequest,
    SaveProjectWorkingFolderFileRequest,
};
use ganbaru_chat_contracts::models::{ChatResult, ProjectWorkingFolderId};
use ganbaru_chat_services::context::{ChatStore, Workspaces};
use ganbaru_chat_services::workspace::files as service;
use ganbaru_chat_services::workspace::files::ExternalOpenPrompt;
use tauri::State;

#[tauri::command]
pub async fn projects_list_working_folder_directory(
    store: State<'_, ChatStore>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    relative_path: String,
    include_ignored: bool,
    execution_environment_id: Option<String>,
) -> ChatResult<ProjectWorkingFolderDirectoryRead> {
    service::projects_list_working_folder_directory(
        &store,
        db_url,
        working_folder_id,
        relative_path,
        include_ignored,
        execution_environment_id,
    )
    .await
}

#[tauri::command]
pub async fn projects_preview_working_folder_file(
    store: State<'_, ChatStore>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    relative_path: String,
    execution_environment_id: Option<String>,
) -> ChatResult<ProjectWorkingFolderFilePreview> {
    service::projects_preview_working_folder_file(
        &store,
        db_url,
        working_folder_id,
        relative_path,
        execution_environment_id,
    )
    .await
}

#[tauri::command]
pub async fn projects_save_working_folder_file(
    workspaces: State<'_, Workspaces>,
    db_url: String,
    request: SaveProjectWorkingFolderFileRequest,
) -> ChatResult<ProjectWorkingFolderFilePreview> {
    service::projects_save_working_folder_file(&workspaces, db_url, request).await
}

#[tauri::command]
pub async fn projects_save_working_folder_file_copy(
    workspaces: State<'_, Workspaces>,
    db_url: String,
    request: SaveProjectWorkingFolderFileCopyRequest,
) -> ChatResult<ProjectWorkingFolderFilePreview> {
    service::projects_save_working_folder_file_copy(&workspaces, db_url, request).await
}

#[tauri::command]
pub async fn projects_recreate_working_folder_file(
    workspaces: State<'_, Workspaces>,
    db_url: String,
    request: RecreateProjectWorkingFolderFileRequest,
) -> ChatResult<ProjectWorkingFolderFilePreview> {
    service::projects_recreate_working_folder_file(&workspaces, db_url, request).await
}

#[tauri::command]
pub async fn projects_open_working_folder_file(
    workspaces: State<'_, Workspaces>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    relative_path: String,
    execution_environment_id: Option<String>,
    prompt: ExternalOpenPrompt,
) -> ChatResult<()> {
    service::projects_open_working_folder_file(
        &workspaces,
        db_url,
        working_folder_id,
        relative_path,
        execution_environment_id,
        prompt,
    )
    .await
}
