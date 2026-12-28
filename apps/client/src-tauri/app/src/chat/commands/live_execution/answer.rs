//! Commands over [`ganbaru_chat_services::live_execution::answer`].

use ganbaru_chat_contracts::models::ChatResult;
use ganbaru_chat_services::context::AgentRuns;
use ganbaru_chat_services::live_execution::answer as service;
use ganbaru_chat_services::live_execution::answer::ChatRemoteApprovalOutcome;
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
