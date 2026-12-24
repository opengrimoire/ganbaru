//! Which tool calls of Pi run at once and which ones a person decides.
//!
//! Pi asks for no approval of its own. The extension Ganbaru loads asks for every call instead,
//! and the answer comes from here.

use super::protocol::protocol_error;
use crate::event_values::{bounded_text, text};
use crate::events::{ApprovalSubject, ApprovalSubjectKind, SessionPermissionGrant};
use crate::host_conversation::{
    HostTool, conversation_violation, organizational_conversation, pre_approved_tool_names,
};
use crate::models::*;
use crate::workspace_paths::path_is_in_workspace;
use ganbaru_chat_contracts::provider_names::PI_DISPLAY_NAME;
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const MAX_TOOL_NAME_BYTES: usize = 256;
const MAX_SUBJECT_BYTES: usize = 4_096;
/// Session approvals kept at once. An older one asks again.
const MAX_SESSION_GRANTS: usize = 256;

/// One tool call that the extension asks about.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct PiToolCall {
    pub tool_call_id: String,
    pub tool_name: String,
    pub input: Value,
}

impl PiToolCall {
    pub(super) fn parse(message: &str) -> ChatResult<Self> {
        let value: Value =
            serde_json::from_str(message).map_err(|_| protocol_error("tool call check"))?;
        let call = value
            .as_object()
            .ok_or_else(|| protocol_error("tool call check"))?;
        let name = |key: &str| {
            text(call, key)
                .filter(|value| !value.is_empty() && value.len() <= MAX_TOOL_NAME_BYTES)
                .map(str::to_string)
                .ok_or_else(|| protocol_error("tool call check"))
        };
        Ok(Self {
            tool_call_id: name("toolCallId")?,
            tool_name: name("toolName")?,
            input: call.get("input").cloned().unwrap_or(Value::Null),
        })
    }

    /// The command or the path the call works with, if the tool is one that Pi ships.
    fn target(&self) -> Option<(ApprovalSubjectKind, &str)> {
        let input = self.input.as_object()?;
        match self.tool_name.as_str() {
            "bash" | "powershell" => Some((ApprovalSubjectKind::Command, text(input, "command")?)),
            "read" | "edit" | "write" => Some((ApprovalSubjectKind::Path, text(input, "path")?)),
            _ => None,
        }
    }

    pub(super) fn request_kind(&self) -> CanonicalRequestKind {
        match self.tool_name.as_str() {
            "bash" | "powershell" => CanonicalRequestKind::CommandExecution,
            "read" => CanonicalRequestKind::FileRead,
            "edit" | "write" => CanonicalRequestKind::FileChange,
            _ => CanonicalRequestKind::DynamicTool,
        }
    }

    pub(super) fn subject(&self) -> ApprovalSubject {
        let (kind, value) = self
            .target()
            .unwrap_or((ApprovalSubjectKind::Tool, &self.tool_name));
        ApprovalSubject {
            kind,
            text: bounded_text(value, MAX_SUBJECT_BYTES),
            location: None,
            truncated: value.len() > MAX_SUBJECT_BYTES,
        }
    }

    /// What an approval for the session covers: the same command or path, or every call of a
    /// tool whose input Ganbaru cannot read. A target too long to show in full gets none.
    pub(super) fn session_grant(&self) -> Option<PiSessionGrant> {
        let target = self.target().map(|(_, value)| value);
        if target.is_some_and(|value| value.len() > MAX_SUBJECT_BYTES) {
            return None;
        }
        Some(PiSessionGrant {
            tool_name: self.tool_name.clone(),
            target: target.map(str::to_string),
        })
    }
}

/// A tool call that runs without asking for the rest of the session.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct PiSessionGrant {
    tool_name: String,
    target: Option<String>,
}

impl PiSessionGrant {
    pub(super) fn permission(&self) -> SessionPermissionGrant {
        SessionPermissionGrant::AllowRule {
            tool_name: self.tool_name.clone(),
            rule_content: self.target.clone(),
        }
    }
}

/// What happens with a tool call.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum PiToolDecision {
    Allow,
    Ask,
}

/// The host tools an organizational conversation may use.
#[derive(Clone, Debug)]
struct PiConversation {
    prefix: String,
    pre_approved: BTreeSet<String>,
}

impl PiConversation {
    fn admit(&self, tool_name: &str) -> ChatResult<HostTool> {
        let name = tool_name
            .strip_prefix(&self.prefix)
            .filter(|name| !name.is_empty())
            .ok_or_else(|| conversation_violation(PI_DISPLAY_NAME))?;
        Ok(if self.pre_approved.contains(name) {
            HostTool::PreApproved
        } else {
            HostTool::NeedsApproval
        })
    }
}

/// The rules of one session.
#[derive(Clone, Debug)]
pub(super) struct PiToolPolicy {
    workspace: PathBuf,
    conversation: Option<PiConversation>,
    grants: Vec<PiSessionGrant>,
}

impl PiToolPolicy {
    /// The policy of a session in `workspace`, a canonical path.
    pub(super) fn new(
        workspace: PathBuf,
        internal_mcp: Option<&ProviderInternalMcpConfig>,
    ) -> ChatResult<Self> {
        let conversation = organizational_conversation(PI_DISPLAY_NAME, internal_mcp)?
            .map(|server| -> ChatResult<PiConversation> {
                Ok(PiConversation {
                    prefix: host_tool_prefix(server),
                    pre_approved: pre_approved_tool_names(PI_DISPLAY_NAME, server)?
                        .into_iter()
                        .map(str::to_string)
                        .collect(),
                })
            })
            .transpose()?;
        Ok(Self {
            workspace,
            conversation,
            grants: Vec::new(),
        })
    }

    pub(super) fn workspace(&self) -> &Path {
        &self.workspace
    }

    pub(super) fn is_conversation(&self) -> bool {
        self.conversation.is_some()
    }

    /// Decides about `call`. A conversation that reaches for a tool outside Ganbaru's server is
    /// an error, which ends the session.
    pub(super) fn decide(
        &self,
        call: &PiToolCall,
        safety_mode: SafetyMode,
    ) -> ChatResult<PiToolDecision> {
        if let Some(conversation) = &self.conversation {
            return Ok(match conversation.admit(&call.tool_name)? {
                HostTool::PreApproved => PiToolDecision::Allow,
                HostTool::NeedsApproval => PiToolDecision::Ask,
            });
        }
        let allowed = safety_mode == SafetyMode::FullAccess
            || call
                .session_grant()
                .is_some_and(|grant| self.grants.contains(&grant))
            || matches!(call.target(), Some((ApprovalSubjectKind::Path, path))
                if names_literal_path(path) && path_is_in_workspace(path, &self.workspace));
        Ok(if allowed {
            PiToolDecision::Allow
        } else {
            PiToolDecision::Ask
        })
    }

    pub(super) fn grant(&mut self, grant: PiSessionGrant) {
        if self.grants.contains(&grant) {
            return;
        }
        if self.grants.len() == MAX_SESSION_GRANTS {
            self.grants.remove(0);
        }
        self.grants.push(grant);
    }
}

/// The prefix of the tools of Ganbaru's own server.
pub(super) fn host_tool_prefix(server: &ProviderInternalMcpConfig) -> String {
    format!("mcp__{}__", server.name)
}

/// Whether Pi opens exactly `path`. Pi drops a leading `@`, expands `~` and file URLs, turns
/// special spaces into plain ones, and converts Unix-style paths on Windows, so a path of one of
/// these forms names another file than the one a check would see.
fn names_literal_path(path: &str) -> bool {
    let converted = path.starts_with(['@', '~'])
        || path
            .get(..5)
            .is_some_and(|scheme| scheme.eq_ignore_ascii_case("file:"))
        || path.chars().any(|character| {
            character.is_control() || !character.is_ascii() && character.is_whitespace()
        })
        || path.trim() != path;
    !converted
        && !(cfg!(windows) && path.starts_with('/'))
        && !Path::new(path).as_os_str().is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn call(tool_name: &str, input: Value) -> PiToolCall {
        PiToolCall {
            tool_call_id: "call-1".to_string(),
            tool_name: tool_name.to_string(),
            input,
        }
    }

    fn policy(workspace: &Path) -> PiToolPolicy {
        PiToolPolicy::new(std::fs::canonicalize(workspace).unwrap(), None).unwrap()
    }

    #[test]
    fn files_of_the_workspace_need_no_approval_and_everything_else_does() {
        let directory = crate::probe_directory::ProbeDirectory::create().unwrap();
        let policy = policy(&directory);
        let decide = |tool: &str, input: Value| {
            policy
                .decide(&call(tool, input), SafetyMode::AskForApproval)
                .unwrap()
        };
        for path in ["notes.md", "src/new.rs", "a folder/notes.md"] {
            for tool in ["read", "edit", "write"] {
                assert_eq!(
                    decide(tool, json!({ "path": path })),
                    PiToolDecision::Allow,
                    "{tool} {path}"
                );
            }
        }
        for path in [
            "/etc/hosts",
            "../notes.md",
            ".git/config",
            ".env",
            "@/etc/hosts",
            "~/notes.md",
            "file:///etc/hosts",
            "FILE:///etc/hosts",
            "notes\u{a0}.md",
            " /etc/hosts",
            "",
        ] {
            assert_eq!(
                decide("read", json!({ "path": path })),
                PiToolDecision::Ask,
                "{path}"
            );
        }
        assert_eq!(
            decide("bash", json!({ "command": "ls" })),
            PiToolDecision::Ask
        );
        assert_eq!(decide("grep", json!({ "path": "." })), PiToolDecision::Ask);
        assert_eq!(decide("write", json!({})), PiToolDecision::Ask);
    }

    #[test]
    fn full_access_allows_every_call_of_a_direct_thread() {
        let directory = crate::probe_directory::ProbeDirectory::create().unwrap();
        let call = call("bash", json!({ "command": "ls /" }));
        assert_eq!(
            policy(&directory)
                .decide(&call, SafetyMode::FullAccess)
                .unwrap(),
            PiToolDecision::Allow
        );
    }

    #[test]
    fn an_approval_for_the_session_covers_the_same_command_only() {
        let directory = crate::probe_directory::ProbeDirectory::create().unwrap();
        let mut policy = policy(&directory);
        let approved = call("bash", json!({ "command": "ls" }));
        policy.grant(approved.session_grant().unwrap());
        let decide = |call: &PiToolCall| policy.decide(call, SafetyMode::AskForApproval).unwrap();
        assert_eq!(decide(&approved), PiToolDecision::Allow);
        assert_eq!(
            decide(&call("bash", json!({ "command": "ls; rm notes.md" }))),
            PiToolDecision::Ask
        );
        assert!(
            call("bash", json!({ "command": "x".repeat(5_000) }))
                .session_grant()
                .is_none()
        );
    }

    #[test]
    fn a_conversation_holds_only_the_host_tools() {
        let directory = crate::probe_directory::ProbeDirectory::create().unwrap();
        let server = ProviderInternalMcpConfig {
            name: "ganbaru-chat".to_string(),
            url: "http://127.0.0.1:41234/mcp".to_string(),
            bearer_token: "token".to_string(),
            organizational_authority: true,
            organizational_scope: Some(ProviderOrganizationalScope::Conversation),
            pre_approved_tools: vec!["mcp__ganbaru-chat__post_note".to_string()],
            conditional_tools: Vec::new(),
        };
        let policy = PiToolPolicy::new(directory.to_path_buf(), Some(&server)).unwrap();
        let decide = |name: &str| policy.decide(&call(name, json!({})), SafetyMode::FullAccess);
        assert_eq!(
            decide("mcp__ganbaru-chat__post_note").unwrap(),
            PiToolDecision::Allow
        );
        assert_eq!(
            decide("mcp__ganbaru-chat__delete_note").unwrap(),
            PiToolDecision::Ask
        );
        for name in [
            "read",
            "bash",
            "mcp__other__post_note",
            "mcp__ganbaru-chat__",
        ] {
            assert_eq!(decide(name).unwrap_err().code, ChatErrorCode::Permission);
        }
    }
}
