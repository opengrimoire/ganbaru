//! Commands over [`crate::chat::live_execution::answer`].

use crate::chat::context::AgentRuns;
use crate::chat::live_execution::answer as service;
use crate::chat::live_execution::answer::ChatRemoteApprovalOutcome;
use ganbaru_chat_contracts::models::ChatResult;
use ganbaru_sync_network::protocol::ChatRemoteApprovalDecision;
use tauri::State;

#[tauri::command]
pub async fn chat_resolve_remote_approval(
    runs: State<'_, AgentRuns>,
    db_url: String,
    assignment_id: String,
    request_id: String,
    decision: ChatRemoteApprovalDecision,
    provider_option_id: String,
    command_id: String,
) -> ChatResult<ChatRemoteApprovalOutcome> {
    service::chat_resolve_remote_approval(
        &runs,
        db_url,
        assignment_id,
        request_id,
        decision,
        provider_option_id,
        command_id,
    )
    .await
}
