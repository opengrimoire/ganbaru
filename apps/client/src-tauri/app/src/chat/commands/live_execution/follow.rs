//! Commands over [`ganbaru_chat_services::live_execution::follow`].

use ganbaru_chat_contracts::models::ChatResult;
use ganbaru_chat_services::context::AgentRuns;
use ganbaru_chat_services::live_execution::follow as service;
use ganbaru_chat_services::live_execution::follow::ChatLiveFollowRead;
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
