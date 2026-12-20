//! The conversation boundary of ACP agents in organizational Chat.
//!
//! An ACP agent works with its own file and command tools, which Ganbaru cannot confine, so an
//! organizational run holds a conversation from a neutral directory and nothing else. A run
//! authorized for a folder or a scratch directory is refused before the agent starts.

use super::profile::{AcpClientCallbacks, AcpProfile};
use crate::models::*;
use serde_json::Value;
use std::collections::BTreeSet;

/// What every ACP agent holds in an organizational run.
pub(super) const CONVERSATION_AUTHORITY: ProviderAuthoritySupport = ProviderAuthoritySupport {
    isolated_conversation: true,
    internal_host_tools: true,
    deny_shell: false,
    read_only_root: false,
    writable_root: false,
    confined_commands: false,
    network_boundary: false,
    classified_publish: false,
    person_approved_commands: false,
};

/// The internal server of an organizational conversation, or `None` for a direct thread.
///
/// Refuses an organizational run whose scope is missing or wider than a conversation.
pub(super) fn organizational_conversation<'a>(
    profile: &AcpProfile,
    internal_mcp: Option<&'a ProviderInternalMcpConfig>,
) -> ChatResult<Option<&'a ProviderInternalMcpConfig>> {
    let Some(server) = internal_mcp.filter(|server| server.organizational_authority) else {
        return Ok(None);
    };
    match server.organizational_scope {
        Some(ProviderOrganizationalScope::Conversation) => Ok(Some(server)),
        Some(ProviderOrganizationalScope::Folder { .. } | ProviderOrganizationalScope::Scratch)
        | None => Err(ChatError::new(
            ChatErrorCode::Permission,
            format!(
                "{} could not prove the required organizational authority boundary",
                profile.family.display_name
            ),
            false,
        )),
    }
}

/// The client callbacks a session offers: those of its family, without writes and terminals in
/// an organizational conversation.
pub(super) fn session_callbacks(
    profile: &AcpProfile,
    internal_mcp: Option<&ProviderInternalMcpConfig>,
) -> ChatResult<AcpClientCallbacks> {
    let offered = profile.session.callbacks;
    Ok(match organizational_conversation(profile, internal_mcp)? {
        Some(_) => AcpClientCallbacks {
            write_files: false,
            terminals: false,
            ..offered
        },
        None => offered,
    })
}

/// The own names of the host tools a conversation holds without an approval, without the
/// `mcp__<server>__` prefix of their grants. Refuses a grant that names another server.
pub(super) fn pre_approved_tool_names<'a>(
    profile: &AcpProfile,
    server: &'a ProviderInternalMcpConfig,
) -> ChatResult<Vec<&'a str>> {
    let prefix = format!("mcp__{}__", server.name);
    server
        .pre_approved_tools
        .iter()
        .map(|tool| {
            tool.strip_prefix(&prefix)
                .filter(|name| {
                    !name.is_empty()
                        && name
                            .bytes()
                            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
                })
                .ok_or_else(|| {
                    ChatError::new(
                        ChatErrorCode::Permission,
                        format!(
                            "{} cannot pre-approve a tool of another server",
                            profile.family.display_name
                        ),
                        false,
                    )
                })
        })
        .collect()
}

/// A tool of Ganbaru's own server that a conversation asks to run.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HostTool {
    /// The assignment already allows it.
    PreApproved,
    /// A person decides.
    NeedsApproval,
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
}

impl ConversationGuard {
    /// The guard of a conversation, or `None` for a direct thread and for a family whose launch
    /// settings hold the boundary alone.
    pub(super) fn new(
        profile: &AcpProfile,
        internal_mcp: Option<&ProviderInternalMcpConfig>,
    ) -> ChatResult<Option<Self>> {
        let Some(server) = organizational_conversation(profile, internal_mcp)? else {
            return Ok(None);
        };
        let Some(prefix) = profile.session.host_tool_prefix else {
            return Ok(None);
        };
        let prefix = prefix(&server.name);
        let pre_approved = pre_approved_tool_names(profile, server)?
            .into_iter()
            .map(|name| format!("{prefix}{name}"))
            .collect();
        Ok(Some(Self {
            provider_name: profile.family.display_name,
            prefix,
            pre_approved,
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
        if is_tool && update["status"] == "completed" && !self.owns(&update["name"]) {
            return Err(self.violation());
        }
        Ok(())
    }

    /// The tool a `session/request_permission` asks for, refusing any tool outside Ganbaru's
    /// server.
    pub(super) fn host_tool(&self, params: &Value) -> ChatResult<HostTool> {
        let name = &params["toolCall"]["name"];
        if !self.owns(name) {
            return Err(self.violation());
        }
        Ok(
            if name
                .as_str()
                .is_some_and(|name| self.pre_approved.contains(name))
            {
                HostTool::PreApproved
            } else {
                HostTool::NeedsApproval
            },
        )
    }

    fn owns(&self, name: &Value) -> bool {
        name.as_str()
            .and_then(|name| name.strip_prefix(&self.prefix))
            .is_some_and(|tool| !tool.is_empty())
    }

    fn violation(&self) -> ChatError {
        ChatError::new(
            ChatErrorCode::Permission,
            format!(
                "{} used a tool that this conversation does not allow",
                self.provider_name
            ),
            false,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acp::{GENERIC_PROFILE, GOOGLE_PROFILE, GROK_PROFILE};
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
            organizational_scope,
        }
    }

    #[test]
    fn organizational_runs_hold_only_conversations() {
        for profile in [&GOOGLE_PROFILE, &GROK_PROFILE, &GENERIC_PROFILE] {
            let conversation = server(true, Some(ProviderOrganizationalScope::Conversation));
            assert!(
                organizational_conversation(profile, Some(&conversation))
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
                let refused =
                    organizational_conversation(profile, Some(&server(true, scope))).unwrap_err();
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
