//! Commands over [`ganbaru_chat_services::source_control`].

use ganbaru_chat::source_control::{
    ConfigureBitbucketCredential, CreateHostedChangeRequest, HostedChangeRequestRead,
    HostedSourceControlKind, HostedSourceControlRead,
};
use ganbaru_chat_contracts::models::{ChatResult, ProjectWorkingFolderId};
use ganbaru_chat_services::context::{ChatStore, Workspaces};
use ganbaru_chat_services::source_control as service;
use tauri::State;

#[tauri::command]
pub async fn chat_discover_source_control(
    store: State<'_, ChatStore>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    execution_environment_id: Option<String>,
) -> ChatResult<Vec<HostedSourceControlRead>> {
    service::chat_discover_source_control(
        &store,
        db_url,
        working_folder_id,
        execution_environment_id,
    )
    .await
}

#[tauri::command]
pub async fn chat_list_hosted_change_requests(
    store: State<'_, ChatStore>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    execution_environment_id: Option<String>,
    provider_kind: HostedSourceControlKind,
    repository_slug: String,
    limit: u32,
) -> ChatResult<Vec<HostedChangeRequestRead>> {
    service::chat_list_hosted_change_requests(
        &store,
        db_url,
        working_folder_id,
        execution_environment_id,
        provider_kind,
        repository_slug,
        limit,
    )
    .await
}

#[tauri::command]
pub async fn chat_create_hosted_change_request(
    store: State<'_, ChatStore>,
    db_url: String,
    request: CreateHostedChangeRequest,
) -> ChatResult<HostedChangeRequestRead> {
    service::chat_create_hosted_change_request(&store, db_url, request).await
}

#[tauri::command]
pub async fn chat_checkout_hosted_change_request(
    workspaces: State<'_, Workspaces>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    execution_environment_id: Option<String>,
    provider_kind: HostedSourceControlKind,
    reference: String,
    remote_name: Option<String>,
) -> ChatResult<ganbaru_chat::git::GitStatusRead> {
    service::chat_checkout_hosted_change_request(
        &workspaces,
        db_url,
        working_folder_id,
        execution_environment_id,
        provider_kind,
        reference,
        remote_name,
    )
    .await
}

#[tauri::command]
pub async fn chat_configure_bitbucket_credential(
    request: ConfigureBitbucketCredential,
) -> ChatResult<()> {
    service::chat_configure_bitbucket_credential(request).await
}

#[tauri::command]
pub fn chat_remove_bitbucket_credential(repository_slug: String) -> ChatResult<bool> {
    service::chat_remove_bitbucket_credential(repository_slug)
}
