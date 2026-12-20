//! The conversation boundary of agents in organizational Chat.
//!
//! An agent that works with its own file and command tools cannot be confined to a scope, so its
//! organizational run holds a conversation from a neutral directory and nothing else. A run
//! authorized for a folder or a scratch directory is refused before the agent starts.

use crate::models::*;

/// What an agent whose own tools Ganbaru cannot confine holds in an organizational run.
pub(crate) const CONVERSATION_AUTHORITY: ProviderAuthoritySupport = ProviderAuthoritySupport {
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
pub(crate) fn organizational_conversation<'a>(
    provider_name: &str,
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
                "{provider_name} could not prove the required organizational authority boundary"
            ),
            false,
        )),
    }
}

/// The own names of the host tools a conversation holds without an approval, without the
/// `mcp__<server>__` prefix of their grants. Refuses a grant that names another server.
pub(crate) fn pre_approved_tool_names<'a>(
    provider_name: &str,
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
                        format!("{provider_name} cannot pre-approve a tool of another server"),
                        false,
                    )
                })
        })
        .collect()
}

/// A tool of Ganbaru's own server that a conversation asks to run.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum HostTool {
    /// The assignment already allows it.
    PreApproved,
    /// A person decides.
    NeedsApproval,
}

/// The error that ends a conversation whose agent used a tool outside Ganbaru's server.
pub(crate) fn conversation_violation(provider_name: &str) -> ChatError {
    ChatError::new(
        ChatErrorCode::Permission,
        format!("{provider_name} used a tool that this conversation does not allow"),
        false,
    )
}
