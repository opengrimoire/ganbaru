//! Commands over [`ganbaru_chat_services::send_commands`].

use ganbaru_chat_contracts::models::{ChatResult, DriverOperationReceipt};
use ganbaru_chat_services::context::AgentRuns;
use ganbaru_chat_services::send_commands as service;
use ganbaru_chat_services::send_commands::{
    ResolveChatApprovalCommand, ResolveChatUserInputCommand, SendChatTurnCommand,
    SendChatTurnResult, SteerChatTurnCommand,
};
use tauri::State;

#[tauri::command]
pub async fn chat_send_turn(
    runs: State<'_, AgentRuns>,
    db_url: String,
    request: SendChatTurnCommand,
) -> ChatResult<SendChatTurnResult> {
    service::chat_send_turn(&runs, db_url, request).await
}

#[tauri::command]
pub async fn chat_steer_turn(
    runs: State<'_, AgentRuns>,
    db_url: String,
    request: SteerChatTurnCommand,
) -> ChatResult<DriverOperationReceipt> {
    service::chat_steer_turn(&runs, db_url, request).await
}

#[tauri::command]
pub async fn chat_resolve_approval(
    runs: State<'_, AgentRuns>,
    db_url: String,
    request: ResolveChatApprovalCommand,
) -> ChatResult<DriverOperationReceipt> {
    service::chat_resolve_approval(&runs, db_url, request).await
}

#[tauri::command]
pub async fn chat_resolve_user_input(
    runs: State<'_, AgentRuns>,
    db_url: String,
    request: ResolveChatUserInputCommand,
) -> ChatResult<DriverOperationReceipt> {
    service::chat_resolve_user_input(&runs, db_url, request).await
}
