//! The conversation boundary of ACP agents in organizational Chat.
//!
//! An ACP agent works with its own file and command tools, which Ganbaru cannot confine, so an
//! organizational run holds a conversation from a neutral directory and nothing else. A run
//! authorized for a folder or a scratch directory is refused before the agent starts.

use super::profile::{AcpClientCallbacks, AcpProfile};
use crate::models::*;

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acp::{GENERIC_PROFILE, GROK_PROFILE};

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
        for profile in [&GROK_PROFILE, &GENERIC_PROFILE] {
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
