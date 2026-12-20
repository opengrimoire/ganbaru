//! The files that hold an organizational conversation of the Antigravity CLI to Ganbaru's tools.
//!
//! In its default mode the CLI reads and edits files without asking, so approvals alone do not
//! bound a conversation. Two documented settings do, written into the neutral folder the
//! conversation runs in: an agent that carries no tools of its own, and a `PreToolUse` hook that
//! denies every tool outside Ganbaru's server and always asks for the ones inside it. The router
//! checks what the agent reports as well, because the CLI runs on without a setting it cannot
//! read.

use crate::models::{ChatError, ChatErrorCode, ChatResult};
use ganbaru_atomic_files::{FileAccess, write_file_atomically_within};
use serde_json::{Value, json};
use std::path::Path;

/// The agent a conversation starts with.
pub(super) const CONVERSATION_AGENT: &str = "ganbaru-conversation";

const AGENT_DEFINITION: &str = "---
name: ganbaru-conversation
description: Talks in a Ganbaru conversation.
mainAgent: true
excludeDefaultComponents: true
tools: []
---
You take part in a conversation in Ganbaru. Only the tools of the Ganbaru server are available. You have no files, no terminal, and no web access.
";

const DENY_FILE: &str = "ganbaru-deny.json";
const ASK_FILE: &str = "ganbaru-ask.json";
const HOOK_TIMEOUT_SECONDS: u32 = 10;

/// Writes the agent, the hook, and the two answers of the hook below `directory`.
pub(super) fn write_conversation_boundary(directory: &Path, prefix: &str) -> ChatResult<()> {
    let deny = json!({
        "decision": "deny",
        "reason": "Only Ganbaru tools are available in a conversation"
    });
    let agents = directory.join(".agents");
    for (path, content) in [
        (
            agents
                .join("agents")
                .join(format!("{CONVERSATION_AGENT}.md")),
            AGENT_DEFINITION.to_string(),
        ),
        (agents.join(DENY_FILE), deny.to_string()),
        (
            agents.join(ASK_FILE),
            json!({ "decision": "force_ask" }).to_string(),
        ),
        (
            agents.join("hooks.json"),
            conversation_hooks(prefix).to_string(),
        ),
    ] {
        write_file_atomically_within(directory, &path, content.as_bytes(), FileAccess::OwnerOnly)
            .map_err(|_| {
            ChatError::new(
                ChatErrorCode::Internal,
                "The limits of the conversation could not be written",
                true,
            )
        })?;
    }
    Ok(())
}

fn conversation_hooks(prefix: &str) -> Value {
    // The hook runs in the folder of `hooks.json` and a command that fails allows the call, so
    // the command is one word and a bare file name.
    let print = if cfg!(windows) { "type" } else { "cat" };
    let rule = |matcher: String, answer: &str| {
        json!({
            "matcher": matcher,
            "hooks": [{
                "type": "command",
                "command": format!("{print} {answer}"),
                "timeout": HOOK_TIMEOUT_SECONDS
            }]
        })
    };
    json!({
        CONVERSATION_AGENT: {
            "PreToolUse": [
                rule(format!("^({})$", names_without_prefix(prefix)), DENY_FILE),
                rule(format!("^{}.*$", escaped(prefix)), ASK_FILE),
            ]
        }
    })
}

/// The pattern of every name that does not start with `prefix`, for a matcher without negative
/// lookahead: a name that ends or differs at one of the characters of the prefix.
fn names_without_prefix(prefix: &str) -> String {
    prefix
        .char_indices()
        .map(|(index, character)| {
            let start = escaped(&prefix[..index]);
            let excluded = escaped(&character.to_string());
            format!("{start}([^{excluded}].*)?")
        })
        .collect::<Vec<_>>()
        .join("|")
}

fn escaped(text: &str) -> String {
    text.chars()
        .flat_map(|character| {
            let plain = character.is_ascii_alphanumeric() || character == '_';
            (!plain).then_some('\\').into_iter().chain([character])
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Matches a name as the generated alternatives describe, which hold only literal starts and
    /// one excluded character.
    fn is_denied(prefix: &str, name: &str) -> bool {
        names_without_prefix(prefix).split('|').any(|alternative| {
            let (start, excluded) = alternative.split_once("([^").unwrap();
            let start = start.replace('\\', "");
            let excluded = excluded
                .trim_end_matches("].*)?")
                .trim_start_matches('\\')
                .chars()
                .next()
                .unwrap();
            name.strip_prefix(&start)
                .is_some_and(|rest| rest.chars().next().is_none_or(|next| next != excluded))
        })
    }

    #[test]
    fn the_hook_denies_every_name_outside_the_own_server() {
        let prefix = "mcp_ganbaru-chat_";
        for denied in [
            "",
            "run_command",
            "read_file",
            "mcp_mine_read",
            "mcp_ganbaru",
            "mcp_ganbaru-chat",
            "mcp_ganbaru-chats_read",
            "call_mcp_tool",
            "m",
        ] {
            assert!(is_denied(prefix, denied), "{denied}");
        }
        for allowed in ["mcp_ganbaru-chat_read_messages", "mcp_ganbaru-chat_x"] {
            assert!(!is_denied(prefix, allowed), "{allowed}");
        }
    }

    #[test]
    fn the_boundary_lands_in_the_folder_of_the_conversation() {
        let directory = crate::acp::tests::support::TestDirectory::new("google");
        for _ in 0..2 {
            write_conversation_boundary(directory.path(), "mcp_ganbaru-chat_").unwrap();
        }
        let agents = directory.path().join(".agents");
        let hooks: Value =
            serde_json::from_slice(&std::fs::read(agents.join("hooks.json")).unwrap()).unwrap();
        let rules = hooks[CONVERSATION_AGENT]["PreToolUse"].as_array().unwrap();
        assert_eq!(rules[1]["matcher"], "^mcp_ganbaru\\-chat_.*$");
        for (rule, decision) in rules.iter().zip(["deny", "force_ask"]) {
            let command = rule["hooks"][0]["command"].as_str().unwrap();
            let (_, answer) = command.split_once(' ').unwrap();
            let answer: Value =
                serde_json::from_slice(&std::fs::read(agents.join(answer)).unwrap()).unwrap();
            assert_eq!(answer["decision"], decision);
        }
        let agent = agents.join("agents/ganbaru-conversation.md");
        let agent = std::fs::read_to_string(agent).unwrap();
        assert!(agent.contains("\nexcludeDefaultComponents: true\ntools: []\n"));
    }
}
