//! Commands over [`ganbaru_chat_services::execution_environment`].

use ganbaru_chat_contracts::models::{ChatResult, ChatThreadId, ProjectWorkingFolderId};
use ganbaru_chat_services::context::{ChatStore, Workspaces};
use ganbaru_chat_services::execution_environment as service;
use ganbaru_chat_services::execution_environment::{
    ChatExecutionEnvironmentRead, CreateChatWorktreeRequest,
};
use tauri::State;

#[tauri::command]
pub async fn chat_list_execution_environments(
    store: State<'_, ChatStore>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
) -> ChatResult<Vec<ChatExecutionEnvironmentRead>> {
    service::chat_list_execution_environments(&store, db_url, working_folder_id).await
}

#[tauri::command]
pub async fn chat_create_worktree_environment(
    workspaces: State<'_, Workspaces>,
    db_url: String,
    request: CreateChatWorktreeRequest,
) -> ChatResult<ChatExecutionEnvironmentRead> {
    service::chat_create_worktree_environment(&workspaces, db_url, request).await
}

#[tauri::command]
pub async fn chat_read_thread_execution_environment(
    store: State<'_, ChatStore>,
    db_url: String,
    thread_id: ChatThreadId,
) -> ChatResult<Option<String>> {
    service::chat_read_thread_execution_environment(&store, db_url, thread_id).await
}

#[tauri::command]
pub async fn chat_remove_worktree_environment(
    workspaces: State<'_, Workspaces>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    environment_id: String,
    confirmed: bool,
) -> ChatResult<()> {
    service::chat_remove_worktree_environment(
        &workspaces,
        db_url,
        working_folder_id,
        environment_id,
        confirmed,
    )
    .await
}
