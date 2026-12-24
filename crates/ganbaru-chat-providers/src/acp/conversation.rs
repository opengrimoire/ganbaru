//! The conversation boundary of ACP agents in organizational Chat.
//!
//! An ACP agent works with its own file and command tools, which Ganbaru cannot confine, so an
//! organizational run holds a conversation from a neutral directory and nothing else. A run
//! authorized for a folder or a scratch directory is refused before the agent starts.

use super::profile::{AcpClientCallbacks, AcpProfile};
use crate::host_conversation::{
    HostTool, conversation_violation, organizational_conversation, pre_approved_tool_names,
};
use crate::models::*;
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
use std::sync::Mutex;

/// The client callbacks a session offers: those of its family, without writes and terminals in
/// an organizational conversation.
pub(super) fn session_callbacks(
    profile: &AcpProfile,
    internal_mcp: Option<&ProviderInternalMcpConfig>,
) -> ChatResult<AcpClientCallbacks> {
    let offered = profile.session.callbacks;
    Ok(
        match organizational_conversation(profile.family.display_name, internal_mcp)? {
            Some(_) => AcpClientCallbacks {
                write_files: false,
                terminals: false,
                ..offered
            },
            None => offered,
        },
    )
}

/// Checks that an organizational conversation runs the tools of Ganbaru's server and no other.
///
/// The agent's own settings already remove or deny its other tools. This check reads what the
/// agent reports, so a boundary that failed to load ends the session. An error from it must end
/// the session.
#[derive(Debug)]
pub struct ConversationGuard {
    provider_name: &'static str,
    prefix: String,
    pre_approved: BTreeSet<String>,
    /// The tool of each open call, for an agent that names it only when the call starts.
    open_calls: Mutex<HashMap<String, String>>,
}

/// The open calls whose tool is remembered. Any further call counts as one without a name.
const OPEN_CALL_LIMIT: usize = 256;

impl ConversationGuard {
    /// The guard of a conversation, or `None` for a direct thread and for a family whose launch
    /// settings hold the boundary alone.
    pub(super) fn new(
        profile: &AcpProfile,
        internal_mcp: Option<&ProviderInternalMcpConfig>,
    ) -> ChatResult<Option<Self>> {
        let Some(server) = organizational_conversation(profile.family.display_name, internal_mcp)?
        else {
            return Ok(None);
        };
        let Some(prefix) = profile.session.host_tool_prefix else {
            return Ok(None);
        };
        let prefix = prefix(&server.name);
        let pre_approved = pre_approved_tool_names(profile.family.display_name, server)?
            .into_iter()
            .map(|name| format!("{prefix}{name}"))
            .collect();
        Ok(Some(Self {
            provider_name: profile.family.display_name,
            prefix,
            pre_approved,
            open_calls: Mutex::default(),
        }))
    }

    /// Refuses a `session/update` that reports a finished call of a tool outside Ganbaru's
    /// server. A call that started or failed is what a denied tool also reports.
    pub(super) fn check_update(&self, params: &Value) -> ChatResult<()> {
        let update = &params["update"];
        let is_tool = matches!(
            update["sessionUpdate"].as_str(),
            Some("tool_call" | "tool_call_update")
        );
        if !is_tool {
            return Ok(());
        }
        let name = self.reported_name(update);
        match update["status"].as_str() {
            Some("completed") if !self.owns(name.as_deref()) => return Err(self.violation()),
            Some("completed" | "failed") => self.forget(update),
            _ => self.remember(update),
        }
        Ok(())
    }

    /// The tool a call or an update of it names, or the one named when the call started.
    fn reported_name(&self, call: &Value) -> Option<String> {
        if let Some(name) = call["name"].as_str() {
            return Some(name.to_string());
        }
        let id = call["toolCallId"].as_str()?;
        self.open_calls.lock().ok()?.get(id).cloned()
    }

    fn remember(&self, call: &Value) {
        let (Some(id), Some(name)) = (call["toolCallId"].as_str(), call["name"].as_str()) else {
            return;
        };
        if let Ok(mut open) = self.open_calls.lock()
            && (open.len() < OPEN_CALL_LIMIT || open.contains_key(id))
        {
            open.insert(id.to_string(), name.to_string());
        }
    }

    fn forget(&self, call: &Value) {
        if let Some(id) = call["toolCallId"].as_str()
            && let Ok(mut open) = self.open_calls.lock()
        {
            open.remove(id);
        }
    }

    /// The tool a `session/request_permission` asks for, refusing any tool outside Ganbaru's
    /// server.
    pub(super) fn host_tool(&self, params: &Value) -> ChatResult<HostTool> {
        let name = self
            .reported_name(&params["toolCall"])
            .filter(|name| self.owns(Some(name)))
            .ok_or_else(|| self.violation())?;
        Ok(if self.pre_approved.contains(&name) {
            HostTool::PreApproved
        } else {
            HostTool::NeedsApproval
        })
    }

    fn owns(&self, name: Option<&str>) -> bool {
        name.and_then(|name| name.strip_prefix(&self.prefix))
            .is_some_and(|tool| !tool.is_empty())
    }

    fn violation(&self) -> ChatError {
        conversation_violation(self.provider_name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acp::{GENERIC_PROFILE, GOOGLE_PROFILE, GROK_PROFILE, families::ACP_PROFILES};
    use serde_json::json;

    fn server(
        organizational_authority: bool,
        organizational_scope: Option<ProviderOrganizationalScope>,
    ) -> ProviderInternalMcpConfig {
        ProviderInternalMcpConfig {
            name: "ganbaru".to_string(),
            url: "http://127.0.0.1:41234/mcp".to_string(),
            bearer_token: "token".to_string(),
            organizational_authority,
            pre_approved_tools: Vec::new(),
            conditional_tools: Vec::new(),
            organizational_scope,
        }
    }

    #[test]
    fn organizational_runs_hold_only_conversations() {
        for profile in ACP_PROFILES {
            let conversation = server(true, Some(ProviderOrganizationalScope::Conversation));
            assert!(
                organizational_conversation(profile.family.display_name, Some(&conversation))
                    .unwrap()
                    .is_some()
            );
            for scope in [
                None,
                Some(ProviderOrganizationalScope::Scratch),
                Some(ProviderOrganizationalScope::Folder {
                    capability: ProviderFolderCapability::Read,
                }),
                Some(ProviderOrganizationalScope::Folder {
                    capability: ProviderFolderCapability::Publish,
                }),
            ] {
                let refused = organizational_conversation(
                    profile.family.display_name,
                    Some(&server(true, scope)),
                )
                .unwrap_err();
                assert_eq!(refused.code, ChatErrorCode::Permission);
                assert!(refused.message.starts_with(profile.family.display_name));
                assert!(session_callbacks(profile, Some(&server(true, scope))).is_err());
            }
        }
    }

    #[test]
    fn the_guard_accepts_only_tools_of_the_own_server() {
        let mut conversation = server(true, Some(ProviderOrganizationalScope::Conversation));
        conversation.pre_approved_tools = vec!["mcp__ganbaru__read_messages".to_string()];
        let guard = ConversationGuard::new(&GOOGLE_PROFILE, Some(&conversation))
            .unwrap()
            .unwrap();
        let update = |status: &str, name: Value| {
            json!({ "update": {
                "sessionUpdate": "tool_call_update", "status": status, "name": name
            } })
        };
        for (status, name, accepted) in [
            ("completed", json!("mcp_ganbaru_read_messages"), true),
            ("in_progress", json!("read_file"), true),
            ("failed", json!("read_file"), true),
            ("completed", json!("read_file"), false),
            ("completed", json!("mcp_ganbaru_"), false),
            ("completed", json!("mcp_ganbaru2_read_messages"), false),
            ("completed", Value::Null, false),
        ] {
            assert_eq!(
                guard.check_update(&update(status, name.clone())).is_ok(),
                accepted,
                "{status} {name}"
            );
        }
        let asked = |name: &str| guard.host_tool(&json!({ "toolCall": { "name": name } }));
        assert_eq!(
            asked("mcp_ganbaru_read_messages").unwrap(),
            HostTool::PreApproved
        );
        assert_eq!(
            asked("mcp_ganbaru_delete_event").unwrap(),
            HostTool::NeedsApproval
        );
        assert_eq!(
            asked("run_command").unwrap_err().code,
            ChatErrorCode::Permission
        );

        // An agent may name the tool only when the call starts.
        let call = |kind: &str, status: &str, id: &str, name: Option<&str>| {
            let mut update = json!({ "sessionUpdate": kind, "status": status, "toolCallId": id });
            if let Some(name) = name {
                update["name"] = json!(name);
            }
            json!({ "update": update })
        };
        for (id, name, accepted) in [
            ("own", "mcp_ganbaru_read_messages", true),
            ("other", "read_file", false),
        ] {
            guard
                .check_update(&call("tool_call", "pending", id, Some(name)))
                .unwrap();
            let asked = guard.host_tool(&json!({ "toolCall": { "toolCallId": id } }));
            assert_eq!(asked.is_ok(), accepted, "{id}");
            let done = call("tool_call_update", "completed", id, None);
            assert_eq!(guard.check_update(&done).is_ok(), accepted, "{id}");
        }
        assert!(
            guard
                .check_update(&call("tool_call_update", "completed", "own", None))
                .is_err(),
            "a finished call is forgotten"
        );

        conversation.pre_approved_tools = vec!["mcp__other__read_messages".to_string()];
        assert!(ConversationGuard::new(&GOOGLE_PROFILE, Some(&conversation)).is_err());
        assert!(
            ConversationGuard::new(&GOOGLE_PROFILE, Some(&server(false, None)))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn conversations_offer_no_writes_or_terminals() {
        let conversation = server(true, Some(ProviderOrganizationalScope::Conversation));
        assert_eq!(
            session_callbacks(&GENERIC_PROFILE, Some(&conversation)).unwrap(),
            AcpClientCallbacks {
                read_files: true,
                write_files: false,
                terminals: false,
            }
        );
        for direct in [None, Some(&server(false, None))] {
            assert_eq!(
                session_callbacks(&GENERIC_PROFILE, direct).unwrap(),
                AcpClientCallbacks::ALL
            );
        }
        assert_eq!(
            session_callbacks(&GROK_PROFILE, Some(&conversation)).unwrap(),
            AcpClientCallbacks::NONE
        );
    }
}
