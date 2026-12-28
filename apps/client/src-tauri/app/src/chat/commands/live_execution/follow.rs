//! Commands over [`crate::chat::live_execution::follow`].

use crate::chat::context::AgentRuns;
use crate::chat::live_execution::follow as service;
use crate::chat::live_execution::follow::ChatLiveFollowRead;
use ganbaru_chat_contracts::models::ChatResult;
use tauri::State;

#[tauri::command]
pub async fn chat_read_live_execution(
    runs: State<'_, AgentRuns>,
    db_url: String,
    assignment_id: String,
    after_change: Option<u64>,
    wait: bool,
) -> ChatResult<ChatLiveFollowRead> {
    service::chat_read_live_execution(&runs, db_url, assignment_id, after_change, wait).await
}
