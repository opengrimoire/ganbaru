//! Commands over [`ganbaru_chat_services::workspace::commands`].

use ganbaru_chat_contracts::models::{ChatResult, ProjectWorkingFolderId};
use ganbaru_chat_services::context::{AgentRuns, ChatStore, Workspaces};
use ganbaru_chat_services::workspace::commands as service;
use ganbaru_chat_services::workspace::commands::{
    ProjectWorkingFolderSelectionRead, WorkingFolderTrustPrompt,
};
use ganbaru_chat_services::workspace::{
    CreateProjectWorkingFolderRequest, ProjectWorkingFolderRead,
};
use tauri::State;

#[tauri::command]
pub async fn projects_list_working_folders(
    store: State<'_, ChatStore>,
    db_url: String,
) -> ChatResult<Vec<ProjectWorkingFolderRead>> {
    service::projects_list_working_folders(&store, db_url).await
}

#[tauri::command]
pub async fn projects_list_working_folders_cached(
    store: State<'_, ChatStore>,
    db_url: String,
) -> ChatResult<Vec<ProjectWorkingFolderRead>> {
    service::projects_list_working_folders_cached(&store, db_url).await
}

#[tauri::command]
pub async fn projects_add_external_working_folder(
    workspaces: State<'_, Workspaces>,
    db_url: String,
    request: CreateProjectWorkingFolderRequest,
    title: String,
) -> ChatResult<Option<ProjectWorkingFolderRead>> {
    service::projects_add_external_working_folder(&workspaces, db_url, request, title).await
}

#[tauri::command]
pub async fn projects_pick_working_folder(
    workspaces: State<'_, Workspaces>,
    db_url: String,
    project_id: String,
    working_folder_id: Option<ProjectWorkingFolderId>,
    title: String,
) -> ChatResult<Option<ProjectWorkingFolderSelectionRead>> {
    service::projects_pick_working_folder(&workspaces, db_url, project_id, working_folder_id, title)
        .await
}

#[tauri::command]
pub async fn projects_add_selected_working_folder(
    workspaces: State<'_, Workspaces>,
    db_url: String,
    request: CreateProjectWorkingFolderRequest,
    selection_id: String,
) -> ChatResult<ProjectWorkingFolderRead> {
    service::projects_add_selected_working_folder(&workspaces, db_url, request, selection_id).await
}

#[tauri::command]
pub async fn projects_bind_selected_working_folder(
    runs: State<'_, AgentRuns>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    selection_id: String,
) -> ChatResult<ProjectWorkingFolderRead> {
    service::projects_bind_selected_working_folder(&runs, db_url, working_folder_id, selection_id)
        .await
}

#[tauri::command]
pub async fn projects_rename_working_folder(
    store: State<'_, ChatStore>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    display_name: String,
    expected_revision: u64,
) -> ChatResult<ProjectWorkingFolderRead> {
    service::projects_rename_working_folder(
        &store,
        db_url,
        working_folder_id,
        display_name,
        expected_revision,
    )
    .await
}

#[tauri::command]
pub async fn projects_locate_working_folder(
    runs: State<'_, AgentRuns>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    title: String,
) -> ChatResult<Option<ProjectWorkingFolderRead>> {
    service::projects_locate_working_folder(&runs, db_url, working_folder_id, title).await
}

#[tauri::command]
pub async fn projects_decide_working_folder_trust(
    workspaces: State<'_, Workspaces>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    prompt: WorkingFolderTrustPrompt,
) -> ChatResult<Option<ProjectWorkingFolderRead>> {
    service::projects_decide_working_folder_trust(&workspaces, db_url, working_folder_id, prompt)
        .await
}

#[tauri::command]
pub async fn projects_revoke_working_folder_trust(
    store: State<'_, ChatStore>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
) -> ChatResult<ProjectWorkingFolderRead> {
    service::projects_revoke_working_folder_trust(&store, db_url, working_folder_id).await
}

#[tauri::command]
pub async fn projects_rebind_working_folder(
    runs: State<'_, AgentRuns>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    title: String,
) -> ChatResult<Option<ProjectWorkingFolderRead>> {
    service::projects_rebind_working_folder(&runs, db_url, working_folder_id, title).await
}

#[tauri::command]
pub async fn projects_unbind_working_folder(
    runs: State<'_, AgentRuns>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
) -> ChatResult<ProjectWorkingFolderRead> {
    service::projects_unbind_working_folder(&runs, db_url, working_folder_id).await
}

#[tauri::command]
pub async fn projects_archive_working_folder(
    runs: State<'_, AgentRuns>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    expected_revision: u64,
) -> ChatResult<ProjectWorkingFolderRead> {
    service::projects_archive_working_folder(&runs, db_url, working_folder_id, expected_revision)
        .await
}

#[tauri::command]
pub async fn projects_restore_working_folder(
    runs: State<'_, AgentRuns>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    expected_revision: u64,
) -> ChatResult<ProjectWorkingFolderRead> {
    service::projects_restore_working_folder(&runs, db_url, working_folder_id, expected_revision)
        .await
}

#[tauri::command]
pub async fn projects_open_working_folder(
    store: State<'_, ChatStore>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
) -> ChatResult<()> {
    service::projects_open_working_folder(&store, db_url, working_folder_id).await
}

#[tauri::command]
pub async fn projects_remove_working_folder(
    workspaces: State<'_, Workspaces>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
) -> ChatResult<()> {
    service::projects_remove_working_folder(&workspaces, db_url, working_folder_id).await
}

#[tauri::command]
pub async fn projects_recreate_managed_working_folder(
    workspaces: State<'_, Workspaces>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
) -> ChatResult<ProjectWorkingFolderRead> {
    service::projects_recreate_managed_working_folder(&workspaces, db_url, working_folder_id).await
}

#[tauri::command]
pub async fn projects_remember_working_folder(
    store: State<'_, ChatStore>,
    db_url: String,
    project_id: String,
    working_folder_id: ProjectWorkingFolderId,
) -> ChatResult<()> {
    service::projects_remember_working_folder(&store, db_url, project_id, working_folder_id).await
}

#[tauri::command]
pub fn projects_last_working_folder(
    store: State<'_, ChatStore>,
    project_id: String,
) -> ChatResult<Option<ProjectWorkingFolderId>> {
    service::projects_last_working_folder(&store, project_id)
}
