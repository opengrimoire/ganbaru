//! Kernel confinement of Grok agents.
//!
//! An organizational Grok launch runs the Grok process under the `ganbaru-sandbox` helper. The
//! process reads the system, its own Grok home, and the working folder, writes only its session
//! store and logs in a configured Grok home and a private temporary directory, executes only its
//! own binary, and connects only to TCP port 443 and the internal MCP endpoint. A launch with a
//! private Grok home, which Ganbaru owns and which holds no login, reads and writes that home
//! whole and reads the binary where it is installed. Its writes to the working folder go through
//! `fs/write_text_file`, and its commands through `terminal/create`, which Ganbaru confines again
//! with write access to the folder and no network. When the helper is missing or the kernel
//! cannot enforce a policy, folder and scratch launches are refused.

use crate::acp::confinement::AcpFolderAccess;
use crate::confinement::{
    CONFINED_TEMPORARY_PREFIX, DEVICE_WRITE, PROVIDER_API_PORT, existing_paths,
    resolver_configuration,
};
use crate::models::*;
use ganbaru_sandbox::{NetworkAccess, SandboxHelper, SandboxPolicy};
use std::path::{Path, PathBuf};

#[cfg(test)]
mod tests;

/// Agent provider named in confinement refusals.
pub(in crate::acp) const PROVIDER: &str = "xAI";

/// System trees a confined Grok process reads: programs, libraries, configuration such as TLS
/// roots and name resolution, and the kernel views a runtime inspects.
const GROK_SYSTEM_READ: &[&str] = &[
    "/usr",
    "/etc",
    "/lib",
    "/lib64",
    "/proc",
    "/sys",
    "/dev/urandom",
];

/// Grok home folders a confined Grok process writes: its session store and its logs.
const GROK_HOME_WRITABLE_FOLDERS: &[&str] = &["sessions", "logs"];

/// Grok home files a confined Grok process writes when they already exist.
const GROK_HOME_WRITABLE_FILES: &[&str] = &["managed_config.lock"];

/// Grok global switch that removes its web search tool; it must precede the `agent` command.
pub(in crate::acp) const GROK_DISABLE_WEB_SEARCH: &str = "--disable-web-search";

/// Grok environment that turns off fetching web pages and sending telemetry.
pub(in crate::acp) const GROK_CONFINED_ENVIRONMENT: &[(&str, &str)] =
    &[("GROK_WEB_FETCH", "0"), ("GROK_TELEMETRY_ENABLED", "0")];

/// Boundaries a Grok agent holds, given whether the sandbox confines its process.
///
/// Without the sandbox only a conversation is held: Grok's subagents and workflows write
/// files directly, `agent stdio` ignores the tool deny, removal, and subagent switches, and a
/// trusted folder starts hooks outside the client callbacks. Under the sandbox those writes and
/// processes fail in the kernel, every command reaches `terminal/create`, and the network is
/// limited to the provider API and the internal MCP endpoint, so publication goes only through
/// the push request host tool, which a person confirms. The
/// command boundary is the sandbox, so person approval is not claimed as one, although every
/// safety mode but full access still holds each confined command until the person allows it.
pub(in crate::acp) fn grok_authority_support(confined: bool) -> ProviderAuthoritySupport {
    ProviderAuthoritySupport {
        isolated_conversation: true,
        internal_host_tools: true,
        deny_shell: confined,
        read_only_root: confined,
        writable_root: confined,
        confined_commands: confined,
        network_boundary: confined,
        classified_publish: confined,
        person_approved_commands: false,
    }
}

/// The helper a Grok launch with `access` runs under; `None` when it runs unconfined.
///
/// A direct personal thread runs unconfined, and so does a conversation when the device has no
/// enforcing helper. A folder or scratch launch without one is refused.
pub(in crate::acp) fn grok_confinement(
    access: Option<AcpFolderAccess>,
    helper: Option<&'static SandboxHelper>,
) -> ChatResult<Option<&'static SandboxHelper>> {
    match (access, helper) {
        (None, _) => Ok(None),
        (Some(_), Some(helper)) => Ok(Some(helper)),
        (Some(access), None) if access.runs_unconfined() => Ok(None),
        (Some(_), None) => Err(sandbox_unavailable_error()),
    }
}

/// A Grok process ready to start under the helper.
pub(in crate::acp) struct ConfinedGrokLaunch {
    pub policy: SandboxPolicy,
    /// Private temporary directory of the process, removed when the launch is dropped.
    pub temporary: crate::probe_directory::ProbeDirectory,
}

/// Prepares the policy and private temporary directory of one confined Grok process.
pub(in crate::acp) fn prepare_grok_launch(
    paths: &GrokPolicyPaths<'_>,
    internal_mcp: Option<&ProviderInternalMcpConfig>,
) -> ChatResult<ConfinedGrokLaunch> {
    let internal_mcp_port = internal_mcp
        .map(|server| internal_mcp_port(&server.url))
        .transpose()?;
    if !paths.private_home {
        prepare_grok_home(paths.home)?;
    }
    let temporary =
        crate::probe_directory::ProbeDirectory::create_with_prefix(CONFINED_TEMPORARY_PREFIX)?;
    let policy = grok_process_policy(paths, &temporary, internal_mcp_port, |path| path.exists())?;
    Ok(ConfinedGrokLaunch { policy, temporary })
}

/// Paths a confined Grok process needs beyond the system.
pub(in crate::acp) struct GrokPolicyPaths<'a> {
    /// Canonical Grok home: `GROK_HOME`, or `.grok` in the home directory.
    pub home: &'a Path,
    /// Canonical Grok executable.
    pub executable: &'a Path,
    /// Canonical working folder, or the neutral directory of a conversation.
    pub workspace: &'a Path,
    /// Whether the home is a private one Ganbaru owns for an API key launch, which the process
    /// writes whole because no other program uses it.
    pub private_home: bool,
}

/// The policy of one Grok process.
///
/// `exists` decides which optional system and Grok home paths are named, so tests can supply
/// a fixed file system view.
pub(in crate::acp) fn grok_process_policy(
    paths: &GrokPolicyPaths<'_>,
    temporary: &Path,
    internal_mcp_port: Option<u16>,
    exists: impl Fn(&Path) -> bool,
) -> ChatResult<SandboxPolicy> {
    let mut read = existing_paths(GROK_SYSTEM_READ, &exists);
    read.extend(resolver_configuration().filter(|path| !path.starts_with("/etc") && exists(path)));
    read.push(paths.home.to_path_buf());
    // The executable lives outside a private home, and a self-contained build reads itself.
    if !paths.executable.starts_with(paths.home) {
        read.push(paths.executable.to_path_buf());
    }
    read.push(paths.workspace.to_path_buf());
    let mut write = if paths.private_home {
        vec![paths.home.to_path_buf()]
    } else {
        GROK_HOME_WRITABLE_FOLDERS
            .iter()
            .chain(GROK_HOME_WRITABLE_FILES)
            .map(|name| paths.home.join(name))
            .filter(|path| exists(path))
            .collect::<Vec<_>>()
    };
    write.push(temporary.to_path_buf());
    write.extend(existing_paths(DEVICE_WRITE, &exists));
    // A Grok home around the folder would also expose what surrounds it, such as the vault.
    if paths.workspace.starts_with(paths.home)
        || write
            .iter()
            .any(|path| paths.workspace.starts_with(path) || path.starts_with(paths.workspace))
    {
        return Err(sandbox_policy_error());
    }
    let mut ports = vec![PROVIDER_API_PORT];
    ports.extend(internal_mcp_port.filter(|port| *port != PROVIDER_API_PORT));
    Ok(SandboxPolicy {
        read,
        execute: vec![paths.executable.to_path_buf()],
        write,
        network: NetworkAccess::TcpConnect(ports),
    })
}

/// Creates the Grok home folders a confined process writes, so the policy can name them.
fn prepare_grok_home(home: &Path) -> ChatResult<()> {
    for name in GROK_HOME_WRITABLE_FOLDERS {
        std::fs::create_dir_all(home.join(name)).map_err(|_| sandbox_policy_error())?;
    }
    Ok(())
}

/// The canonical Grok home of a launch environment.
///
/// The confined process reads the whole Grok home, so a home that is or contains the user's
/// home directory is refused.
pub(in crate::acp) fn grok_home(
    environment: &std::collections::BTreeMap<String, String>,
) -> ChatResult<PathBuf> {
    let user_home = environment.get("HOME").map(PathBuf::from);
    let home = environment
        .get("GROK_HOME")
        .map(PathBuf::from)
        .or_else(|| user_home.as_ref().map(|home| home.join(".grok")))
        .ok_or_else(sandbox_policy_error)?;
    std::fs::create_dir_all(&home).map_err(|_| sandbox_policy_error())?;
    let home = std::fs::canonicalize(home).map_err(|_| sandbox_policy_error())?;
    let user_home = user_home.and_then(|user_home| std::fs::canonicalize(user_home).ok());
    if user_home.is_some_and(|user_home| user_home.starts_with(&home)) {
        return Err(sandbox_policy_error());
    }
    Ok(home)
}

/// The loopback port of the internal MCP endpoint.
pub(in crate::acp) fn internal_mcp_port(url: &str) -> ChatResult<u16> {
    crate::confinement::internal_mcp_port(url, PROVIDER)
}

/// Helper arguments as provider process arguments; a path that is not valid Unicode is refused.
pub(in crate::acp) fn helper_arguments(
    helper: &SandboxHelper,
    policy: &SandboxPolicy,
    program: &Path,
    arguments: &[String],
) -> ChatResult<Vec<String>> {
    crate::confinement::helper_arguments(helper, policy, program, arguments, PROVIDER)
}

pub(in crate::acp) fn sandbox_unavailable_error() -> ChatError {
    crate::confinement::sandbox_unavailable_error(PROVIDER)
}

fn sandbox_policy_error() -> ChatError {
    crate::confinement::sandbox_policy_error(PROVIDER)
}
