//! Derived keys and ids of the Chat rows identified by other rows.
//!
//! Conversation memberships, AI channel memberships, conversation and reply thread read cursors,
//! and message reactions carry a `sync_key` that every device derives from the row's key columns,
//! so the same row written on two devices addresses one sync row. Built-in agents take derived
//! participant ids for the same reason.

use ganbaru_sync_contracts::derived_key;

/// Prefix of conversation membership keys, over the conversation and participant.
pub const MEMBERSHIP_KEY_PREFIX: &str = "conversation-membership";
/// Prefix of AI channel membership keys, over the conversation and agent.
pub const CHANNEL_MEMBERSHIP_KEY_PREFIX: &str = "ai-channel-membership";
/// Prefixes of the participant ids of built-in model line agents, over the family id and line,
/// and of the agent of one catalog model, over the family and model ids.
pub use ganbaru_sync_contracts::chat_agents::{CATALOG_AGENT_KEY_PREFIX, LINE_AGENT_KEY_PREFIX};
/// Prefix of conversation read cursor keys, over the conversation and participant.
pub const CONVERSATION_CURSOR_KEY_PREFIX: &str = "conversation-read-cursor";
/// Prefix of reply thread read cursor keys, over the reply thread and participant.
pub const REPLY_CURSOR_KEY_PREFIX: &str = "reply-thread-read-cursor";
/// Prefix of message reaction keys, over the message, the reacting person, and the reaction.
pub const REACTION_KEY_PREFIX: &str = "chat-message-reaction";

fn key(prefix: &str, parts: &[&str]) -> Result<String, String> {
    derived_key(prefix, parts)
        .map(|key| key.as_str().to_string())
        .map_err(|error| format!("derive {prefix} key: {error}"))
}

/// The `sync_key` of a conversation membership.
pub fn membership_key(conversation_id: &str, participant_id: &str) -> Result<String, String> {
    key(MEMBERSHIP_KEY_PREFIX, &[conversation_id, participant_id])
}

/// The `sync_key` of an AI channel membership.
pub fn channel_membership_key(conversation_id: &str, agent_id: &str) -> Result<String, String> {
    key(CHANNEL_MEMBERSHIP_KEY_PREFIX, &[conversation_id, agent_id])
}

/// The participant id of the built-in agent of the model `line`, such as `opus`, of the provider
/// family `family_id`, which every device derives alike so the agents of one line converge.
pub fn line_agent_id(family_id: &str, line: &str) -> Result<String, String> {
    key(LINE_AGENT_KEY_PREFIX, &[family_id, line])
}

/// The participant id of the agent that runs the catalog model `model_id` of the provider family
/// `family_id`, such as Opus 5.5, which every device derives alike so the agents of one model
/// converge. Its prefix differs from a line agent's, so a catalog model named like a line never
/// shares its id.
pub fn catalog_agent_id(family_id: &str, model_id: &str) -> Result<String, String> {
    key(CATALOG_AGENT_KEY_PREFIX, &[family_id, model_id])
}

/// The `sync_key` of a participant's conversation read cursor.
pub fn conversation_cursor_key(
    conversation_id: &str,
    participant_id: &str,
) -> Result<String, String> {
    key(
        CONVERSATION_CURSOR_KEY_PREFIX,
        &[conversation_id, participant_id],
    )
}

/// The `sync_key` of a participant's reply thread read cursor.
pub fn reply_cursor_key(reply_thread_id: &str, participant_id: &str) -> Result<String, String> {
    key(REPLY_CURSOR_KEY_PREFIX, &[reply_thread_id, participant_id])
}

/// The `sync_key` of one person's reaction to a message.
pub fn reaction_key(
    message_item_id: &str,
    person_id: &str,
    reaction: &str,
) -> Result<String, String> {
    key(REACTION_KEY_PREFIX, &[message_item_id, person_id, reaction])
}

#[cfg(test)]
mod tests;
