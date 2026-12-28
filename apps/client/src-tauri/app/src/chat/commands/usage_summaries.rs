//! Commands over [`crate::chat::usage_summaries`].

use crate::chat::context::ChatStore;
use crate::chat::usage_summaries as service;
use ganbaru_chat::usage_summaries::ChatAgentUsageDayRead;
use ganbaru_chat_contracts::models::{ChatParticipantId, ChatResult};
use tauri::State;

#[tauri::command]
pub async fn chat_read_agent_usage(
    store: State<'_, ChatStore>,
    db_url: String,
    agent_id: ChatParticipantId,
    from_date: String,
    to_date: String,
) -> ChatResult<Vec<ChatAgentUsageDayRead>> {
    service::chat_read_agent_usage(&store, db_url, agent_id, from_date, to_date).await
}
