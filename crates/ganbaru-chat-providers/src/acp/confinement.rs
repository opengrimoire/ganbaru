//! Folder access of confined ACP agents and what their client callbacks may do with it.
//!
//! An organizational launch derives its folder access from the assignment's scope. The process
//! policy of each confined agent lives with its family: [`super::families::grok::confinement`]
//! and [`super::families::cursor::confinement`].

use super::families::cursor::confinement::cursor_confinement;
use super::families::grok::confinement::{PROVIDER, grok_confinement, sandbox_unavailable_error};
use crate::confinement::{GitMetadataGuard, TerminalSandbox, sandbox_helper, scope_refusal};
use crate::models::*;
use ganbaru_sandbox::SandboxHelper;
use std::path::Path;

#[cfg(test)]
mod tests;

/// Folder access of one organizational launch, derived from its organizational scope.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum AcpFolderAccess {
    /// A neutral directory with no project folder: reads only, no writes or commands.
    Conversation,
    /// Reads the working folder; no writes or commands.
    Read,
    /// Reads the working folder and writes it through `fs/write_text_file`.
    Edit,
    /// Edit access plus confined commands through `terminal/create`.
    Commands,
}

impl AcpFolderAccess {
    /// The access an organizational launch holds; `None` for a direct personal thread, which
    /// runs unconfined.
    pub(super) fn for_launch(
        internal_mcp: Option<&ProviderInternalMcpConfig>,
    ) -> ChatResult<Option<Self>> {
        match internal_mcp {
            Some(server) if server.organizational_authority => server
                .organizational_scope
                .map(|scope| Some(Self::for_scope(scope)))
                .ok_or_else(organizational_permission_error),
            _ => Ok(None),
        }
    }

    pub(super) fn for_scope(scope: ProviderOrganizationalScope) -> Self {
        match scope {
            ProviderOrganizationalScope::Conversation => Self::Conversation,
            ProviderOrganizationalScope::Folder {
                capability: ProviderFolderCapability::Read,
            } => Self::Read,
            ProviderOrganizationalScope::Folder {
                capability: ProviderFolderCapability::Edit,
            } => Self::Edit,
            ProviderOrganizationalScope::Folder {
                capability: ProviderFolderCapability::Execute | ProviderFolderCapability::Publish,
            }
            | ProviderOrganizationalScope::Scratch => Self::Commands,
        }
    }

    /// Whether the launch may write the working folder through `fs/write_text_file`.
    pub(super) fn writes_files(self) -> bool {
        matches!(self, Self::Edit | Self::Commands)
    }

    /// Whether the launch may run commands through `terminal/create`.
    pub(super) fn runs_commands(self) -> bool {
        self == Self::Commands
    }

    /// Whether the launch may run without the sandbox: only a conversation, whose boundary
    /// does not depend on it.
    pub(super) fn runs_unconfined(self) -> bool {
        self == Self::Conversation
    }
}

fn organizational_permission_error() -> ChatError {
    ChatError::new(
        ChatErrorCode::Permission,
        "xAI could not prove the required organizational authority boundary",
        false,
    )
}

/// What the client callbacks of one confined Grok or Cursor session may do.
pub(super) struct AcpCallbackConfinement {
    access: AcpFolderAccess,
    /// Confines terminal commands; present only when a Grok access runs commands.
    terminals: Option<TerminalSandbox>,
    /// Watches the folder metadata of a Cursor edit session, whose process writes the folder
    /// itself.
    writes: Option<GitMetadataGuard>,
}

impl AcpCallbackConfinement {
    /// The confinement of a session, or `None` when its callbacks keep the plain workspace
    /// boundary: generic agents, direct personal threads, and conversations whose process runs
    /// unconfined because the device has no enforcing helper.
    pub(super) fn for_session(
        flavor: super::driver::AcpProviderFlavor,
        internal_mcp: Option<&ProviderInternalMcpConfig>,
        workspace: &Path,
    ) -> ChatResult<Option<Self>> {
        Self::with_helper(flavor, internal_mcp, workspace, sandbox_helper())
    }

    /// [`Self::for_session`] with an explicit helper in place of the one this device found.
    pub(super) fn with_helper(
        flavor: super::driver::AcpProviderFlavor,
        internal_mcp: Option<&ProviderInternalMcpConfig>,
        workspace: &Path,
        helper: Option<&'static SandboxHelper>,
    ) -> ChatResult<Option<Self>> {
        use super::driver::AcpProviderFlavor;

        let Some(access) = AcpFolderAccess::for_launch(internal_mcp)? else {
            return Ok(None);
        };
        let confining = match flavor {
            AcpProviderFlavor::Grok => grok_confinement(Some(access), helper)?,
            AcpProviderFlavor::Cursor => cursor_confinement(Some(access), helper)?,
            AcpProviderFlavor::Generic => None,
        };
        let Some(helper) = confining else {
            return Ok(None);
        };
        let terminals = if flavor == AcpProviderFlavor::Grok && access.runs_commands() {
            Some(TerminalSandbox::prepare(helper, workspace, PROVIDER)?)
        } else {
            None
        };
        let writes = if flavor == AcpProviderFlavor::Cursor && access.writes_files() {
            Some(GitMetadataGuard::watch(workspace)?)
        } else {
            None
        };
        Ok(Some(Self {
            access,
            terminals,
            writes,
        }))
    }

    /// Whether the session offers `terminal/create` to the agent.
    pub(super) fn offers_terminal(&self) -> bool {
        self.terminals.is_some()
    }

    /// Refuses a file write the folder access does not allow.
    pub(super) fn verify_write(&self) -> ChatResult<()> {
        if !self.access.writes_files() {
            return Err(scope_refusal(
                "acp_write_outside_scope: this agent may not change files in this folder",
            ));
        }
        self.guard().map_or(Ok(()), GitMetadataGuard::verify)
    }

    /// Checks the Git metadata after a write or command; a change trips the guard.
    pub(super) fn verify_git_metadata(&self) -> ChatResult<()> {
        self.guard().map_or(Ok(()), GitMetadataGuard::verify)
    }

    /// The sandbox for a terminal command, after checking the folder access and Git metadata.
    pub(super) fn terminal_sandbox(&self) -> ChatResult<&TerminalSandbox> {
        if !self.access.runs_commands() {
            return Err(scope_refusal(
                "acp_command_outside_scope: this agent may not run commands in this folder",
            ));
        }
        let sandbox = self
            .terminals
            .as_ref()
            .ok_or_else(sandbox_unavailable_error)?;
        sandbox.guard().verify()?;
        Ok(sandbox)
    }

    /// Signaled when a confined command changed Git metadata, so the session can end.
    pub(super) fn git_metadata_tripped(&self) -> Option<std::sync::Arc<tokio::sync::Notify>> {
        self.guard().map(GitMetadataGuard::tripped)
    }

    /// Whether the agent writes the folder itself, so its tool results are followed by a
    /// metadata check.
    pub(super) fn watches_direct_writes(&self) -> bool {
        self.writes.is_some()
    }

    fn guard(&self) -> Option<&GitMetadataGuard> {
        self.terminals
            .as_ref()
            .map(TerminalSandbox::guard)
            .or(self.writes.as_ref())
    }
}
