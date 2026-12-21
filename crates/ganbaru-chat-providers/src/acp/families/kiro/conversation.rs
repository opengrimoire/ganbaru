//! The agent that holds an organizational conversation of Kiro to Ganbaru's tools.
//!
//! A Kiro agent states its own tools and permissions, so the neutral folder of a conversation
//! carries one that has the tools of Ganbaru's server and nothing else. The session then has to
//! be in the mode of that name, which the agent lists only after it loaded the file.

use crate::models::{ChatError, ChatErrorCode, ChatResult};
use ganbaru_atomic_files::{FileAccess, write_file_atomically_within};
use serde_json::{Value, json};
use std::path::Path;

/// The agent of a conversation, and the mode it appears as.
pub(super) const CONVERSATION_AGENT: &str = "ganbaru-conversation";

const PROMPT: &str = "You take part in a conversation in Ganbaru. Only the tools of the Ganbaru server are available. You have no files, no terminal, and no web access.";

/// Writes the agent below `directory`, with `pre_approved` tools of `server` that run without
/// an approval.
pub(super) fn write_conversation_agent(
    directory: &Path,
    server: &str,
    pre_approved: &[&str],
) -> ChatResult<()> {
    let path = directory
        .join(".kiro")
        .join("agents")
        .join(format!("{CONVERSATION_AGENT}.json"));
    let agent = conversation_agent(server, pre_approved).to_string();
    write_file_atomically_within(directory, &path, agent.as_bytes(), FileAccess::OwnerOnly).map_err(
        |_| {
            ChatError::new(
                ChatErrorCode::Internal,
                "The limits of the conversation could not be written",
                true,
            )
        },
    )
}

fn conversation_agent(server: &str, pre_approved: &[&str]) -> Value {
    let mut rules = vec![json!({ "capability": "builtin", "match": ["*"], "effect": "deny" })];
    if !pre_approved.is_empty() {
        let tools = pre_approved
            .iter()
            .map(|tool| format!("{server}/{tool}"))
            .collect::<Vec<_>>();
        rules.push(json!({ "capability": "mcp", "match": tools, "effect": "allow" }));
    }
    json!({
        "name": CONVERSATION_AGENT,
        "description": "Talks in a Ganbaru conversation.",
        "prompt": PROMPT,
        "tools": [format!("@{server}")],
        "includeMcpJson": false,
        "includePowers": false,
        "permissions": { "rules": rules }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_agent_holds_the_own_server_and_denies_the_built_in_tools() {
        let directory = crate::acp::tests::support::TestDirectory::new("kiro");
        for tools in [&["post_note", "read_messages"][..], &[]] {
            write_conversation_agent(directory.path(), "ganbaru-chat", tools).unwrap();
            let file = directory
                .path()
                .join(".kiro/agents/ganbaru-conversation.json");
            let agent: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
            assert_eq!(agent["tools"], json!(["@ganbaru-chat"]));
            assert_eq!(agent["includeMcpJson"], false);
            assert_eq!(agent["includePowers"], false);
            let rules = agent["permissions"]["rules"].as_array().unwrap();
            assert_eq!(
                rules[0],
                json!({ "capability": "builtin", "match": ["*"], "effect": "deny" })
            );
            let allowed = rules.get(1).map(|rule| rule["match"].clone());
            let expected = (!tools.is_empty())
                .then(|| json!(["ganbaru-chat/post_note", "ganbaru-chat/read_messages"]));
            assert_eq!(allowed, expected);
        }
    }
}
