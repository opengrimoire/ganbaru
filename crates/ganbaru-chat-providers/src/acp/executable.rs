//! Executable resolution, environment, launch, and continuation identity of ACP agents.

use super::driver::AcpProviderFlavor;
use super::families::{cursor, grok};
use super::protocol::{AcpProviderSettings, protocol_error};
use crate::models::*;
use crate::process::{ProviderProcessConfig, spawn_provider_process};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

pub const ACP_STDERR_LIMIT_BYTES: usize = 256 * 1024;
pub(super) const VERSION_OUTPUT_LIMIT_BYTES: usize = 16 * 1024;
pub(super) const ABOUT_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AcpProviderAbout {
    pub version: String,
    pub account_label: Option<String>,
    pub authenticated: Option<bool>,
}

pub fn process_environment_for(
    configuration: &ProviderInstanceConfig,
    provider_name: &str,
) -> ChatResult<BTreeMap<String, String>> {
    let mut environment = BTreeMap::new();
    for name in crate::host_path::BASE_VARIABLE_NAMES {
        if let Some(value) = crate::host_path::host_variable(name) {
            if !value.contains('\0') {
                environment.insert((*name).to_string(), value);
            }
        }
    }
    for (name, value) in &configuration.environment {
        if name.is_empty()
            || name.contains(['=', '\0'])
            || value.contains('\0')
            || matches!(name.to_ascii_uppercase().as_str(), "HOME" | "USERPROFILE")
        {
            return Err(ChatError::validation(
                "environment",
                format!("{provider_name} environment contains a prohibited entry"),
            ));
        }
        environment.insert(name.clone(), value.clone());
    }
    if configuration.family_id.as_str() == "grok" {
        grok::insert_grok_home(configuration, &mut environment)?;
    }
    Ok(environment)
}

pub fn resolve_executable(
    configured: &str,
    environment: &BTreeMap<String, String>,
) -> ChatResult<PathBuf> {
    let configured = configured.trim();
    if configured.is_empty() || configured.contains('\0') {
        return Err(ChatError::validation(
            "executable",
            "ACP provider executable is required",
        ));
    }
    let candidate = if path_has_separator(configured) {
        let path = PathBuf::from(configured);
        if !path.is_absolute() || path.components().any(|part| part == Component::ParentDir) {
            return Err(ChatError::validation(
                "executable",
                "ACP provider executable path must be absolute",
            ));
        }
        path
    } else {
        find_on_path(configured, environment).ok_or_else(executable_missing_error)?
    };
    let resolved = fs::canonicalize(candidate).map_err(|_| executable_missing_error())?;
    if !resolved.is_file() || !is_executable(&resolved) {
        return Err(executable_missing_error());
    }
    if matches!(
        resolved.extension().and_then(|value| value.to_str()),
        Some("cmd" | "bat" | "ps1")
    ) {
        return Err(ChatError::unsupported(
            "ACP command shims are unsupported; configure the native executable",
        ));
    }
    Ok(resolved)
}

pub fn spawn_acp_connection_process(
    configuration: &ProviderInstanceConfig,
    settings: &AcpProviderSettings,
    flavor: AcpProviderFlavor,
    working_directory: &Path,
) -> ChatResult<crate::process::ProviderProcessHandle> {
    match flavor {
        AcpProviderFlavor::Cursor => {
            cursor::spawn_connection_process(configuration, settings, working_directory)
        }
        AcpProviderFlavor::Grok => {
            grok::spawn_grok_connection_process(configuration, working_directory)
        }
        AcpProviderFlavor::Generic => {
            let environment = process_environment_for(configuration, flavor.display_name())?;
            let executable = resolve_executable(&configuration.executable, &environment)?;
            let arguments = generic_launch_arguments(&configuration.launch_arguments)?;
            spawn_provider_process(ProviderProcessConfig {
                executable,
                arguments,
                working_directory: working_directory.to_path_buf(),
                environment,
                stderr_limit_bytes: ACP_STDERR_LIMIT_BYTES,
                purpose: crate::process::ProviderProcessPurpose::Session,
                provider_instance_label: Some(configuration.label.clone()),
            })
        }
    }
}

/// Passes the configured arguments of a generic ACP agent through unchanged.
///
/// The agent speaks ACP on standard input and output as launched, so Ganbaru adds no argument;
/// only arguments that cannot reach a process are refused.
pub fn generic_launch_arguments(configured: &[String]) -> ChatResult<Vec<String>> {
    if configured.iter().any(|argument| argument.contains('\0')) {
        return Err(ChatError::validation(
            "launchArguments",
            "ACP agent launch arguments cannot contain NUL characters",
        ));
    }
    Ok(configured.to_vec())
}

pub fn acp_continuation_group(
    configuration: &ProviderInstanceConfig,
    settings: &AcpProviderSettings,
    flavor: AcpProviderFlavor,
    account_identity: Option<&str>,
) -> ChatResult<ContinuationGroupId> {
    match flavor {
        AcpProviderFlavor::Cursor => {
            cursor::continuation_group(configuration, settings, account_identity)
        }
        AcpProviderFlavor::Grok => grok::grok_continuation_group(configuration, account_identity),
        AcpProviderFlavor::Generic => generic_continuation_group(configuration),
    }
}

/// Names the native session store of a generic ACP agent.
///
/// A generic agent reports no account, so its sessions are grouped by the configured executable
/// and launch arguments: another agent, or the same one launched differently, cannot resume them.
fn generic_continuation_group(
    configuration: &ProviderInstanceConfig,
) -> ChatResult<ContinuationGroupId> {
    let mut digest = Sha256::new();
    digest.update(b"ganbaru-chat-acp-agent-v1\0");
    digest.update(configuration.executable.trim().as_bytes());
    for argument in &configuration.launch_arguments {
        digest.update(b"\0");
        digest.update(argument.as_bytes());
    }
    ContinuationGroupId::new(format!("acp-agent-{:x}", digest.finalize()))
        .map_err(|_| protocol_error("continuation identity"))
}

fn path_has_separator(value: &str) -> bool {
    value.contains('/') || value.contains('\\')
}

fn find_on_path(name: &str, environment: &BTreeMap<String, String>) -> Option<PathBuf> {
    let path = environment
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case("PATH"))?
        .1
        .as_str();
    crate::executable_search::path_search_directories(std::ffi::OsStr::new(path))
        .into_iter()
        .find_map(|directory| {
            executable_names(name)
                .into_iter()
                .map(|candidate| directory.join(candidate))
                .find(|candidate| crate::executable_search::is_safe_executable_candidate(candidate))
        })
}

fn executable_names(name: &str) -> Vec<String> {
    #[cfg(windows)]
    {
        if Path::new(name).extension().is_some() {
            vec![name.to_string()]
        } else {
            vec![format!("{name}.exe"), name.to_string()]
        }
    }
    #[cfg(not(windows))]
    {
        vec![name.to_string()]
    }
}

fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path).is_ok_and(|metadata| metadata.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

pub(super) fn executable_missing_error() -> ChatError {
    ChatError::new(
        ChatErrorCode::ExecutableMissing,
        "Cursor executable is unavailable",
        true,
    )
}
