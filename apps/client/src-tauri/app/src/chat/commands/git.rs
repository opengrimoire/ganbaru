//! Commands over [`ganbaru_chat_services::git`].

use ganbaru_chat::git::{ChatCommitDraftContextRead, GitStatusRead};
use ganbaru_chat_contracts::models::{ChatResult, ProjectWorkingFolderId};
use ganbaru_chat_services::context::{ChatStore, Workspaces};
use ganbaru_chat_services::git as service;
use ganbaru_chat_services::git::GitPushRequest;
use tauri::State;

#[tauri::command]
pub async fn chat_git_status(
    store: State<'_, ChatStore>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    execution_environment_id: Option<String>,
) -> ChatResult<GitStatusRead> {
    service::chat_git_status(&store, db_url, working_folder_id, execution_environment_id).await
}

#[tauri::command]
pub async fn chat_read_commit_draft_context(
    store: State<'_, ChatStore>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    execution_environment_id: Option<String>,
) -> ChatResult<ChatCommitDraftContextRead> {
    service::chat_read_commit_draft_context(
        &store,
        db_url,
        working_folder_id,
        execution_environment_id,
    )
    .await
}

#[tauri::command]
pub async fn chat_read_change_request_draft_context(
    store: State<'_, ChatStore>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    base: String,
    head: String,
    execution_environment_id: Option<String>,
) -> ChatResult<ChatCommitDraftContextRead> {
    service::chat_read_change_request_draft_context(
        &store,
        db_url,
        working_folder_id,
        base,
        head,
        execution_environment_id,
    )
    .await
}

#[tauri::command]
pub async fn chat_git_stage(
    workspaces: State<'_, Workspaces>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    paths: Vec<String>,
    execution_environment_id: Option<String>,
) -> ChatResult<GitStatusRead> {
    service::chat_git_stage(
        &workspaces,
        db_url,
        working_folder_id,
        paths,
        execution_environment_id,
    )
    .await
}

#[tauri::command]
pub async fn chat_git_unstage(
    workspaces: State<'_, Workspaces>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    paths: Vec<String>,
    execution_environment_id: Option<String>,
) -> ChatResult<GitStatusRead> {
    service::chat_git_unstage(
        &workspaces,
        db_url,
        working_folder_id,
        paths,
        execution_environment_id,
    )
    .await
}

#[tauri::command]
pub async fn chat_git_commit(
    workspaces: State<'_, Workspaces>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    message: String,
    execution_environment_id: Option<String>,
) -> ChatResult<GitStatusRead> {
    service::chat_git_commit(
        &workspaces,
        db_url,
        working_folder_id,
        message,
        execution_environment_id,
    )
    .await
}

#[tauri::command]
pub async fn chat_git_fetch(
    workspaces: State<'_, Workspaces>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    remote: Option<String>,
    execution_environment_id: Option<String>,
) -> ChatResult<GitStatusRead> {
    service::chat_git_fetch(
        &workspaces,
        db_url,
        working_folder_id,
        remote,
        execution_environment_id,
    )
    .await
}

#[tauri::command]
pub async fn chat_git_pull(
    workspaces: State<'_, Workspaces>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    remote: Option<String>,
    branch: Option<String>,
    execution_environment_id: Option<String>,
) -> ChatResult<GitStatusRead> {
    service::chat_git_pull(
        &workspaces,
        db_url,
        working_folder_id,
        remote,
        branch,
        execution_environment_id,
    )
    .await
}

#[tauri::command]
pub async fn chat_git_push(
    workspaces: State<'_, Workspaces>,
    db_url: String,
    request: GitPushRequest,
) -> ChatResult<GitStatusRead> {
    service::chat_git_push(&workspaces, db_url, request).await
}

#[tauri::command]
pub async fn chat_git_initialize(
    workspaces: State<'_, Workspaces>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    initial_branch: Option<String>,
    execution_environment_id: Option<String>,
) -> ChatResult<GitStatusRead> {
    service::chat_git_initialize(
        &workspaces,
        db_url,
        working_folder_id,
        initial_branch,
        execution_environment_id,
    )
    .await
}

#[tauri::command]
pub async fn chat_git_clone(
    workspaces: State<'_, Workspaces>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    remote_url: String,
    remote_name: String,
    execution_environment_id: Option<String>,
) -> ChatResult<GitStatusRead> {
    service::chat_git_clone(
        &workspaces,
        db_url,
        working_folder_id,
        remote_url,
        remote_name,
        execution_environment_id,
    )
    .await
}

#[tauri::command]
pub async fn chat_git_discard(
    workspaces: State<'_, Workspaces>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    paths: Vec<String>,
    destructive_confirmed: bool,
    execution_environment_id: Option<String>,
) -> ChatResult<GitStatusRead> {
    service::chat_git_discard(
        &workspaces,
        db_url,
        working_folder_id,
        paths,
        destructive_confirmed,
        execution_environment_id,
    )
    .await
}
