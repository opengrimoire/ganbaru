//! ACP session startup, configuration, and inbound request routing.

use super::conversation::ConversationGuard;
use super::families::grok::*;
use super::interactions::*;
use super::normalizer::{AcpEventNormalizer, AcpRouteState};
use super::profile::*;
use super::protocol::*;
use super::transport::{AcpInboundMessage, AcpRpcClient, AcpRpcConnection, AcpRpcFailure};
use crate::events::*;
use crate::host_conversation::HostTool;
use crate::live_session::{ConnectionKill, LiveSessionLifecycle};
use crate::models::*;
use crate::process::systemd_scope::{memory_limit_warning, reached_memory_limit};
use crate::{DriverOperationContext, ProviderEventSink};
use agent_client_protocol::schema::{
    ProtocolVersion,
    v1::{
        CreateTerminalRequest, CreateTerminalResponse, HttpHeader, Implementation,
        InitializeRequest, InitializeResponse as OfficialInitializeResponse, KillTerminalRequest,
        KillTerminalResponse, McpServer, McpServerHttp, ReadTextFileRequest, ReadTextFileResponse,
        ReleaseTerminalRequest, ReleaseTerminalResponse, TerminalExitStatus, TerminalOutputRequest,
        TerminalOutputResponse, WaitForTerminalExitRequest, WaitForTerminalExitResponse,
        WriteTextFileRequest, WriteTextFileResponse,
    },
};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
};
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::sync::{Notify, mpsc};
use tokio::task::JoinHandle;

mod callbacks;
mod configuration;
mod load_replay;
mod router;

#[cfg(test)]
use callbacks::{
    TerminalStreamDecoder, append_terminal_bytes, atomic_write_text, verified_existing_file,
    verified_write_path,
};
use callbacks::{callback_permission_error, require_acp_session};
pub use configuration::{
    AcpAuthPreference, AcpRequestedConfiguration, AcpSessionInitialization, AcpSessionPurpose,
    apply_provider_configuration, auth_preference, initialize_provider_session,
    negotiate_initialize, select_auth_method, signed_out_message,
};
#[cfg(test)]
pub use configuration::{initialize_session, require_session_loading};
pub use load_replay::AcpInboundQueue;
pub use router::{restore_pending, spawn_acp_router, take_pending};

const MAX_ACP_FILE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_ACP_FILE_LINES: u32 = 100_000;
const DEFAULT_ACP_TERMINAL_OUTPUT_BYTES: usize = 1024 * 1024;
const MAX_ACP_TERMINAL_OUTPUT_BYTES: usize = 4 * 1024 * 1024;
/// How long a terminal waits for its output pipes to close after the command exits.
const ACP_TERMINAL_OUTPUT_DRAIN: std::time::Duration = std::time::Duration::from_millis(250);
/// Loader variables an agent may not set on a terminal, since they inject code into every
/// process the command starts.
const ACP_TERMINAL_ENVIRONMENT_DENYLIST: &[&str] = &["LD_PRELOAD", "LD_AUDIT", "LD_LIBRARY_PATH"];
/// Loader variable prefixes an agent may not set on a terminal.
const ACP_TERMINAL_ENVIRONMENT_DENYLIST_PREFIXES: &[&str] = &["DYLD_"];
/// Variables that keep Git and its credential helpers from waiting for terminal input.
const TERMINAL_NONINTERACTIVE_ENVIRONMENT: &[(&str, &str)] =
    &[("GIT_TERMINAL_PROMPT", "0"), ("GCM_INTERACTIVE", "never")];
/// The shell POSIX guarantees, which runs terminal command lines on Unix.
#[cfg(unix)]
const POSIX_SHELL: &str = "/bin/sh";
static NEXT_ACP_FILE_WRITE: AtomicU64 = AtomicU64::new(1);
static NEXT_ACP_TERMINAL: AtomicU64 = AtomicU64::new(1);

#[derive(Debug)]
pub struct AcpStartedSession {
    pub initialize: AcpInitializeResponse,
    pub setup: AcpSessionSetup,
    pub session_id: String,
    pub models: Vec<ProviderModel>,
    /// The internal MCP server was left out because the agent takes no HTTP MCP servers.
    pub host_tools_omitted: bool,
}

pub struct AcpRouterResources {
    pub client: AcpRpcClient,
    pub inbound: AcpInboundQueue,
    pub normalizer: Arc<AcpEventNormalizer>,
    pub route: Arc<Mutex<AcpRouteState>>,
    pub pending: PendingAcpRequests,
    pub sink: Arc<dyn ProviderEventSink>,
    pub lifecycle: LiveSessionLifecycle,
    /// Stops the provider process when the session fails.
    pub kill: ConnectionKill,
    pub profile: &'static AcpProfile,
    /// The client callbacks this session offered; any other is refused.
    pub callbacks: AcpClientCallbacks,
    pub terminal_callbacks: AcpTerminalCallbacks,
    /// Checks the tools of an organizational conversation, for a family that needs it.
    pub conversation_guard: Option<ConversationGuard>,
    /// Tells whether the resource scope's memory ceiling stopped the provider; `None` when unscoped.
    pub memory_limit: Option<crate::process::systemd_scope::MemoryLimitWatch>,
}

#[derive(Clone)]
pub struct AcpTerminalCallbacks {
    workspace: PathBuf,
    session_id: String,
    terminals: Arc<Mutex<HashMap<String, AcpTerminal>>>,
}

#[derive(Clone)]
struct AcpTerminal {
    state: Arc<Mutex<AcpTerminalState>>,
    kill: mpsc::Sender<()>,
    completed: Arc<Notify>,
    /// Process group or job of the command, signaled on kill, release, and session stop so
    /// background descendants never outlive the terminal.
    tree: Arc<crate::process::ProcessTree>,
}

impl AcpTerminal {
    /// Stops every process of the terminal, even after the command itself exited. The group
    /// is signaled only while the command is unreaped, so its ID cannot belong to another
    /// process group.
    fn terminate(&self) {
        self.tree.terminate();
        let _ = self.kill.try_send(());
    }
}

#[derive(Clone, Default)]
struct AcpTerminalState {
    output: Vec<u8>,
    output_limit: usize,
    truncated: bool,
    exit_status: Option<TerminalExitStatus>,
}

impl AcpTerminalCallbacks {
    pub fn new(workspace: PathBuf, session_id: String) -> Self {
        Self {
            workspace,
            session_id,
            terminals: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    fn terminal(&self, id: &str) -> ChatResult<AcpTerminal> {
        self.terminals
            .lock()
            .map_err(|_| driver_state_error())?
            .get(id)
            .cloned()
            .ok_or_else(callback_permission_error)
    }

    fn verify_session(&self, session_id: &str) -> ChatResult<()> {
        require_acp_session(session_id, &self.session_id)
    }

    fn shutdown(&self) {
        if let Ok(mut terminals) = self.terminals.lock() {
            for terminal in terminals.values() {
                terminal.terminate();
            }
            terminals.clear();
        }
    }
}

#[cfg(test)]
mod tests;

pub fn driver_state_error() -> ChatError {
    ChatError::new(
        ChatErrorCode::Internal,
        "ACP provider driver state is unavailable",
        false,
    )
}
