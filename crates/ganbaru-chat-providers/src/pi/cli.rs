//! How Ganbaru starts Pi: the home, the environment, the arguments, and the extension.

use super::PI_FAMILY;
use super::permissions::host_tool_prefix;
use super::support::driver_state_error;
use crate::host_conversation::organizational_conversation;
use crate::models::*;
use crate::package_cli::{
    PackageCli, PackageExecutable, absolute_path, path_identity_bytes, user_home,
};
use crate::probe_directory::ProbeDirectory;
use crate::process::{
    BoundedCommand, BoundedCommandFailure, BoundedCommandOutput, ProviderProcessConfig,
    ProviderProcessHandle, ProviderProcessPurpose, run_bounded_command, spawn_provider_process,
};
use crate::registry::{CoreVersion, ProviderCompatibilityRange, VersionOrder};
use crate::vendor_cli::{
    ReservedArguments, base_environment, ensure_supported_version, executable_missing_error,
    home_setting, insert_home,
};
use ganbaru_chat_contracts::provider_names::PI_DISPLAY_NAME;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// From the first version whose `agent_settled` event says whether the run was aborted.
pub(super) const PI_COMPATIBILITY: ProviderCompatibilityRange = ProviderCompatibilityRange {
    minimum: "1.1.0",
    maximum_tested: "1.10.0",
    ceiling_exclusive: Some("2.0.0"),
};

pub(super) const PI_HOME_VARIABLE: &str = "PI_CODING_AGENT_DIR";
const PI_PACKAGE: PackageCli = PackageCli {
    provider_name: PI_DISPLAY_NAME,
    entries: &[
        "node_modules/@earendil-works/pi-coding-agent/dist/bundle/cli.js",
        // The launcher that the installer script puts next to its shim.
        "pi-launcher.js",
    ],
};
const EXTENSION: &str = include_str!("extension.js");
const EXTENSION_FILE: &str = "ganbaru.js";
const EXTENSION_DIRECTORY_PREFIX: &str = "ganbaru-pi-extension-";
const COMMAND_TIMEOUT: Duration = Duration::from_secs(20);
const COMMAND_OUTPUT_LIMIT_BYTES: usize = 4 * 1024;
const STDERR_LIMIT_BYTES: usize = 256 * 1024;
/// The loopback address of Ganbaru's own server, which no proxy may see.
const LOOPBACK_ADDRESS: &str = "127.0.0.1";

/// The options that select the mode, the session, the home, the tools, and the extensions, which
/// belong to the launch. A key belongs to the environment, because other processes can read
/// arguments.
const RESERVED_ARGUMENTS: ReservedArguments = ReservedArguments {
    names: &[
        "",
        "agent-dir",
        "api-key",
        "approve",
        "continue",
        "exclude-tools",
        "export",
        "extension",
        "fork",
        "help",
        "list-models",
        "mode",
        "no-approve",
        "no-builtin-tools",
        "no-extensions",
        "no-mcp",
        "no-session",
        "no-tools",
        "offline",
        "print",
        "resume",
        "session",
        "session-dir",
        "session-id",
        "tools",
        "version",
    ],
    short_options: true,
};

/// The options that leave a conversation with the tools of Ganbaru's server alone.
const CONVERSATION_ARGUMENTS: &[&str] = &[
    "--no-mcp",
    "--no-builtin-tools",
    "--no-extensions",
    "--no-skills",
    "--no-prompt-templates",
    "--no-context-files",
];

/// Variables with their own setting, or that move Pi's sessions and program files.
const RESERVED_VARIABLES: &[&str] = &[
    PI_HOME_VARIABLE,
    "PI_CODING_AGENT_SESSION_DIR",
    "PI_PACKAGE_DIR",
    "PI_SELF_UPDATE_COMMAND",
    ganbaru_sandbox::POLICY_FILE_VARIABLE,
];
/// The variables that Ganbaru sets for its extension.
const OWN_VARIABLE_PREFIX: &str = "GANBARU_";

/// Proxy, certificate, and terminal settings that Pi and the commands it runs read.
const INHERITED_VARIABLES: &[&str] = &[
    "HTTPS_PROXY",
    "HTTP_PROXY",
    "NO_PROXY",
    "https_proxy",
    "http_proxy",
    "no_proxy",
    "NODE_EXTRA_CA_CERTS",
    "SSL_CERT_FILE",
    "SHELL",
    "USER",
    "TERM",
];

/// Which session a process opens.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum PiLaunchSession<'a> {
    New,
    Resume(&'a str),
    /// A session that Pi does not save.
    Discarded,
    /// A new session that starts with the history of another one.
    Fork(&'a str),
}

/// The folder and the session of one launch.
#[derive(Clone, Copy, Debug)]
pub(super) struct PiLaunch<'a> {
    pub workspace: &'a Path,
    pub project_configuration: ProjectConfigurationAccess,
    pub session: PiLaunchSession<'a>,
    pub ready_nonce: &'a str,
}

/// The directory that holds Pi's settings, sign-ins, and sessions.
pub(super) fn resolve_home(configuration: &ProviderInstanceConfig) -> ChatResult<PathBuf> {
    let configured = home_setting(configuration)
        .map(str::to_string)
        .or_else(|| crate::host_path::host_variable(PI_HOME_VARIABLE));
    let path = match configured {
        Some(home) => absolute_path(&home, "providerHome")?,
        None => user_home()
            .ok_or_else(driver_state_error)?
            .join(".pi")
            .join("agent"),
    };
    Ok(std::fs::canonicalize(&path).unwrap_or(path))
}

/// Sessions continue inside one home. A conversation starts with other tools than a direct
/// thread, so neither continues the other.
pub(super) fn continuation_group(
    configuration: &ProviderInstanceConfig,
) -> ChatResult<ContinuationGroupId> {
    let mut digest = Sha256::new();
    digest.update(b"ganbaru-chat-pi-home-v1\0");
    digest.update(path_identity_bytes(&resolve_home(configuration)?));
    if organizational_conversation(PI_DISPLAY_NAME, configuration.internal_mcp.as_ref())?.is_some()
    {
        digest.update(b"\0organizational");
    }
    ContinuationGroupId::new(format!("pi-home-{:x}", digest.finalize()))
        .map_err(|_| driver_state_error())
}

/// The environment of every Pi process.
pub(super) fn process_environment(
    configuration: &ProviderInstanceConfig,
) -> ChatResult<BTreeMap<String, String>> {
    let reserved = configuration.environment.keys().any(|name| {
        name.to_ascii_uppercase().starts_with(OWN_VARIABLE_PREFIX)
            || RESERVED_VARIABLES
                .iter()
                .any(|reserved| name.eq_ignore_ascii_case(reserved))
    });
    if reserved {
        return Err(ChatError::validation(
            "environment",
            "Pi environment contains a prohibited entry",
        ));
    }
    let mut environment = base_environment(configuration, PI_DISPLAY_NAME)?;
    for name in INHERITED_VARIABLES {
        if environment.contains_key(*name) {
            continue;
        }
        if let Some(value) =
            crate::host_path::host_variable(name).filter(|value| !value.contains('\0'))
        {
            environment.insert((*name).to_string(), value);
        }
    }
    let home = resolve_home(configuration)?;
    insert_home(
        &PI_FAMILY,
        Some(home.to_string_lossy().as_ref()),
        PI_HOME_VARIABLE,
        &mut environment,
    )?;
    environment.insert("PI_SKIP_VERSION_CHECK".to_string(), "1".to_string());
    Ok(environment)
}

pub(super) fn resolve_executable(
    configuration: &ProviderInstanceConfig,
    environment: &BTreeMap<String, String>,
) -> ChatResult<PackageExecutable> {
    PI_PACKAGE.resolve(&configuration.executable, environment)
}

/// Reads the version and refuses one that the driver does not support.
pub(super) async fn read_version(
    configuration: &ProviderInstanceConfig,
) -> ChatResult<(String, ProviderVersionAdmission)> {
    let output =
        run_command(configuration, &["--version"])
            .await?
            .map_err(|failure| match failure {
                BoundedCommandFailure::Unavailable => executable_missing_error(&PI_FAMILY),
                BoundedCommandFailure::TimedOut => {
                    ChatError::new(ChatErrorCode::Timeout, "Pi version check timed out", true)
                }
                BoundedCommandFailure::Oversized => unreadable_version(),
            })?;
    let version = parse_version(&String::from_utf8_lossy(&output.stdout))
        .filter(|_| output.successful)
        .ok_or_else(unreadable_version)?;
    let admission = ensure_supported_version(&PI_FAMILY, &version)?;
    Ok((version, admission))
}

/// Runs one short Pi command with the environment of the configuration.
///
/// # Errors
///
/// The outer error is a configuration that cannot start Pi, the inner one a command that gave no
/// usable output.
async fn run_command(
    configuration: &ProviderInstanceConfig,
    command_arguments: &[&str],
) -> ChatResult<Result<BoundedCommandOutput, BoundedCommandFailure>> {
    let environment = process_environment(configuration)?;
    let executable = resolve_executable(configuration, &environment)?;
    let directory = ProbeDirectory::create()?;
    let arguments = executable
        .prefix_arguments
        .iter()
        .map(String::as_str)
        .chain(command_arguments.iter().copied())
        .collect::<Vec<_>>();
    Ok(run_bounded_command(BoundedCommand {
        executable: &executable.executable,
        arguments: &arguments,
        working_directory: &directory,
        environment: &environment,
        output_limit_bytes: COMMAND_OUTPUT_LIMIT_BYTES,
        timeout: COMMAND_TIMEOUT,
    })
    .await)
}

/// Whether Pi says that it uses an API key for `provider`, and not a sign-in. Pi answers from its
/// own state, without a request to the provider.
pub(super) async fn uses_api_key(
    configuration: &ProviderInstanceConfig,
    provider: &str,
) -> ChatResult<bool> {
    let arguments = [
        "auth",
        "check",
        "--provider",
        provider,
        "--json",
        "--no-refresh",
    ];
    let output = run_command(configuration, &arguments).await?;
    Ok(output
        .ok()
        .filter(|output| output.successful)
        .and_then(|output| serde_json::from_slice::<PiAuthStatus>(&output.stdout).ok())
        .is_some_and(|status| status.is_api_key_for(provider)))
}

/// What `pi auth check` reports about one provider.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PiAuthStatus {
    status: String,
    provider: String,
    auth_type: Option<String>,
}

impl PiAuthStatus {
    fn is_api_key_for(&self, provider: &str) -> bool {
        self.status == "ready"
            && self.provider == provider
            && self.auth_type.as_deref() == Some("api_key")
    }
}

/// The version that `pi --version` prints alone on a line.
pub(super) fn parse_version(output: &str) -> Option<String> {
    let version = output.trim();
    (!version.contains(char::is_whitespace) && CoreVersion::parse_version(version).is_ok())
        .then(|| version.to_string())
}

fn unreadable_version() -> ChatError {
    ChatError::new(
        ChatErrorCode::Protocol,
        "Pi version output could not be read",
        true,
    )
}

/// The arguments of a session process.
pub(super) fn launch_arguments(
    configuration: &ProviderInstanceConfig,
    launch: PiLaunch<'_>,
    extension: &Path,
) -> ChatResult<Vec<String>> {
    RESERVED_ARGUMENTS.check(&PI_FAMILY, &configuration.launch_arguments)?;
    let conversation =
        organizational_conversation(PI_DISPLAY_NAME, configuration.internal_mcp.as_ref())?
            .is_some();
    let mut arguments = vec![
        "--mode".to_string(),
        "rpc".to_string(),
        "-e".to_string(),
        extension.to_string_lossy().into_owned(),
    ];
    if conversation {
        // An instance's own arguments could load prompts or skills into an agent's run.
        arguments.extend(
            CONVERSATION_ARGUMENTS
                .iter()
                .map(|flag| (*flag).to_string()),
        );
    } else {
        arguments.extend(configuration.launch_arguments.iter().cloned());
    }
    // A trusted folder is left to Pi's own trust, which the person gives in Pi.
    if conversation || launch.project_configuration == ProjectConfigurationAccess::Restricted {
        arguments.push("--no-approve".to_string());
    }
    let (flag, session_id) = match launch.session {
        PiLaunchSession::New => return Ok(arguments),
        PiLaunchSession::Discarded => {
            arguments.push("--no-session".to_string());
            return Ok(arguments);
        }
        PiLaunchSession::Resume(id) => ("--session", id),
        PiLaunchSession::Fork(id) => ("--fork", id),
    };
    if !super::protocol::is_session_id(session_id) {
        return Err(ChatError::validation(
            "providerThreadId",
            "Pi session ID is invalid",
        ));
    }
    arguments.extend([flag.to_string(), session_id.to_string()]);
    Ok(arguments)
}

/// What the extension needs to know: the value that proves it is loaded, and the host tools.
pub(super) fn extension_environment(
    environment: &mut BTreeMap<String, String>,
    ready_nonce: &str,
    internal_mcp: Option<&ProviderInternalMcpConfig>,
) {
    environment.insert("GANBARU_PI_READY".to_string(), ready_nonce.to_string());
    let Some(server) = internal_mcp else {
        return;
    };
    environment.insert("GANBARU_PI_HOST_URL".to_string(), server.url.clone());
    environment.insert(
        "GANBARU_PI_HOST_TOKEN".to_string(),
        server.bearer_token.clone(),
    );
    environment.insert(
        "GANBARU_PI_HOST_PREFIX".to_string(),
        host_tool_prefix(server),
    );
    // Pi sends its requests through the proxy of the environment, and the token of Ganbaru's
    // server must stay on this device.
    let bypass = ["no_proxy", "NO_PROXY"]
        .iter()
        .find_map(|name| environment.get(*name))
        .filter(|value| !value.trim().is_empty())
        .map_or_else(
            || LOOPBACK_ADDRESS.to_string(),
            |value| format!("{value},{LOOPBACK_ADDRESS}"),
        );
    for name in ["no_proxy", "NO_PROXY"] {
        environment.insert(name.to_string(), bypass.clone());
    }
}

/// Starts a session process with Ganbaru's extension.
pub(super) async fn spawn(
    configuration: &ProviderInstanceConfig,
    launch: PiLaunch<'_>,
) -> ChatResult<ProviderProcessHandle> {
    let mut environment = process_environment(configuration)?;
    let executable = resolve_executable(configuration, &environment)?;
    let directory = ProbeDirectory::create_with_prefix(EXTENSION_DIRECTORY_PREFIX)?;
    let extension = directory.join(EXTENSION_FILE);
    std::fs::write(&extension, EXTENSION).map_err(|_| {
        ChatError::new(
            ChatErrorCode::Internal,
            "Pi extension could not be written",
            true,
        )
    })?;
    let mut arguments = executable.prefix_arguments.clone();
    arguments.extend(launch_arguments(configuration, launch, &extension)?);
    extension_environment(
        &mut environment,
        launch.ready_nonce,
        configuration.internal_mcp.as_ref(),
    );
    let mut process = spawn_provider_process(ProviderProcessConfig {
        executable: executable.executable,
        arguments,
        working_directory: launch.workspace.to_path_buf(),
        environment,
        stderr_limit_bytes: STDERR_LIMIT_BYTES,
        purpose: ProviderProcessPurpose::Session,
        provider_instance_label: Some(configuration.label.clone()),
    })?;
    process.retain_directory(directory);
    Ok(process)
}
