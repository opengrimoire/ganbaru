//! What each AI agent stands for: a built-in model line, one catalog model, or an agent a person
//! named. The kind is read from how the agent's id was made, so it needs no stored column and
//! every device reads it alike.

use ganbaru_chat::derived_keys::{catalog_agent_id, line_agent_id};
use ganbaru_chat_contracts::model_lines::{families_with_lines, family_model_lines};
use ganbaru_chat_contracts::models::ChatAgentKind;
use std::collections::HashMap;
use std::sync::LazyLock;

/// The family and line of every built-in line agent, by agent id. The ids are derived once,
/// since agents are read often and Google alone can name over a hundred lines.
static LINE_AGENTS: LazyLock<HashMap<String, (&'static str, &'static str)>> = LazyLock::new(|| {
    families_with_lines()
        .flat_map(|family| family_model_lines(family).map(move |line| (family, line)))
        .filter_map(|(family, line)| Some((line_agent_id(family, line).ok()?, (family, line))))
        .collect()
});

/// The model line `agent_id` runs when it is the built-in agent of a line of `family_id`.
pub(super) fn model_agent_line(family_id: &str, agent_id: &str) -> Option<&'static str> {
    LINE_AGENTS
        .get(agent_id)
        .filter(|(family, _)| *family == family_id)
        .map(|(_, line)| *line)
}

/// The kind of the agent `agent_id` of the provider family `family_id`, whose policy names
/// `model_id`. A catalog agent's id is derived from the model it runs, so an agent whose id
/// matches neither a line nor its own model was named by a person.
pub(super) fn agent_kind(family_id: &str, agent_id: &str, model_id: Option<&str>) -> ChatAgentKind {
    if model_agent_line(family_id, agent_id).is_some() {
        ChatAgentKind::Line
    } else if model_id.is_some_and(|model_id| {
        catalog_agent_id(family_id, model_id).is_ok_and(|id| id == agent_id)
    }) {
        ChatAgentKind::Model
    } else {
        ChatAgentKind::Custom
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kind_follows_how_the_id_was_made() {
        let opus = line_agent_id("claude", "opus").unwrap();
        assert_eq!(
            agent_kind("claude", &opus, Some("opus")),
            ChatAgentKind::Line
        );
        assert_eq!(model_agent_line("claude", &opus), Some("opus"));
        assert_eq!(model_agent_line("codex", &opus), None);
        let pinned = catalog_agent_id("claude", "claude-opus-4-8").unwrap();
        assert_eq!(
            agent_kind("claude", &pinned, Some("claude-opus-4-8")),
            ChatAgentKind::Model
        );
        assert_eq!(
            agent_kind("claude", &pinned, Some("claude-opus-4-7")),
            ChatAgentKind::Custom
        );
        assert_eq!(
            agent_kind("claude", "agent:custom", Some("opus")),
            ChatAgentKind::Custom
        );
        let krypton = line_agent_id("google", "krypton").unwrap();
        assert_eq!(
            agent_kind("google", &krypton, None),
            ChatAgentKind::Line,
            "a line its company has yet to release"
        );
    }
}
