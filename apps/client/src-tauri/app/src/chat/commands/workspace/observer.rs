//! Commands over [`crate::chat::workspace::observer`].

use crate::chat::context::Workspaces;
use crate::chat::workspace::observer as service;
use crate::chat::workspace::observer::ChatWorkspaceObserverStatusRead;
use ganbaru_chat_contracts::models::{ChatResult, ProjectWorkingFolderId};
use tauri::State;

#[tauri::command]
pub async fn chat_watch_workspace(
    workspaces: State<'_, Workspaces>,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    execution_environment_id: Option<String>,
) -> ChatResult<ChatWorkspaceObserverStatusRead> {
    service::chat_watch_workspace(
        &workspaces,
        db_url,
        working_folder_id,
        execution_environment_id,
    )
    .await
}

#[tauri::command]
pub fn chat_unwatch_workspace(
    workspaces: State<'_, Workspaces>,
    generation: u64,
) -> ChatResult<bool> {
    service::chat_unwatch_workspace(&workspaces, generation)
}
