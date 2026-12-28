//! Tauri command adapters for hosted source-control services.

use super::credentials::PlatformSourceControlCredentialStore;
use super::workspace::{AuthorizedWorkingFolder, WorkingFolderAuthorizationOperation};
use crate::chat::context::{ChatStore, Workspaces};
use ganbaru_chat_contracts::models::{
    ChatError, ChatErrorCode, ChatResult, ProjectWorkingFolderId,
};

pub use ganbaru_chat::source_control::*;

pub async fn chat_discover_source_control(
    store: &ChatStore,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    execution_environment_id: Option<String>,
) -> ChatResult<Vec<HostedSourceControlRead>> {
    let authorized = source_control_folder(
        store,
        &db_url,
        &working_folder_id,
        execution_environment_id.as_deref(),
        WorkingFolderAuthorizationOperation::Git,
    )
    .await?;
    discover_source_control(
        authorized.git_folder(),
        &PlatformSourceControlCredentialStore::default(),
    )
    .await
}

pub async fn chat_list_hosted_change_requests(
    store: &ChatStore,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    execution_environment_id: Option<String>,
    provider_kind: HostedSourceControlKind,
    repository_slug: String,
    limit: u32,
) -> ChatResult<Vec<HostedChangeRequestRead>> {
    let authorized = source_control_folder(
        store,
        &db_url,
        &working_folder_id,
        execution_environment_id.as_deref(),
        WorkingFolderAuthorizationOperation::Git,
    )
    .await?;
    list_hosted_change_requests(
        authorized.git_folder(),
        &PlatformSourceControlCredentialStore::default(),
        provider_kind,
        repository_slug,
        limit,
    )
    .await
}

pub async fn chat_create_hosted_change_request(
    store: &ChatStore,
    db_url: String,
    request: CreateHostedChangeRequest,
) -> ChatResult<HostedChangeRequestRead> {
    let authorized = source_control_folder(
        store,
        &db_url,
        &request.working_folder_id,
        request.execution_environment_id.as_deref(),
        WorkingFolderAuthorizationOperation::GitUser,
    )
    .await?;
    create_hosted_change_request(
        authorized.git_folder(),
        &PlatformSourceControlCredentialStore::default(),
        request,
    )
    .await
}

pub async fn chat_checkout_hosted_change_request(
    workspaces: &Workspaces,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    execution_environment_id: Option<String>,
    provider_kind: HostedSourceControlKind,
    reference: String,
    remote_name: Option<String>,
) -> ChatResult<ganbaru_chat::git::GitStatusRead> {
    let authorized = source_control_folder(
        workspaces.store(),
        &db_url,
        &working_folder_id,
        execution_environment_id.as_deref(),
        WorkingFolderAuthorizationOperation::GitUser,
    )
    .await?;
    let _guard = workspaces
        .mutations()
        .try_mutation(&authorized.canonical_path)?;
    checkout_hosted_change_request(
        authorized.git_folder(),
        provider_kind,
        reference,
        remote_name,
    )
    .await
}

pub async fn chat_configure_bitbucket_credential(
    request: ConfigureBitbucketCredential,
) -> ChatResult<()> {
    configure_bitbucket_credential(&PlatformSourceControlCredentialStore::default(), request).await
}

pub fn chat_remove_bitbucket_credential(repository_slug: String) -> ChatResult<bool> {
    remove_bitbucket_credential(
        &PlatformSourceControlCredentialStore::default(),
        repository_slug,
    )
}

async fn source_control_folder(
    store: &ChatStore,
    db_url: &str,
    working_folder_id: &ProjectWorkingFolderId,
    execution_environment_id: Option<&str>,
    operation: WorkingFolderAuthorizationOperation,
) -> ChatResult<AuthorizedWorkingFolder> {
    let pool = store
        .connect(db_url.to_string())
        .await
        .map_err(|_| ChatError::new(ChatErrorCode::Persistence, "open Chat database", true))?;
    let authorized = super::workspace::commands::authorize_working_folder(
        store,
        &pool,
        working_folder_id,
        operation,
    )
    .await?;
    super::execution_environment::resolve_environment_workspace(
        store,
        &pool,
        authorized,
        execution_environment_id,
    )
    .await
}
