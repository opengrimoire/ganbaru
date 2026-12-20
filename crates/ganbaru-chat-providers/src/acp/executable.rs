//! Executable resolution and process environment of ACP agents.

use super::profile::AcpProfile;
use crate::models::*;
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
    profile: &AcpProfile,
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
                format!(
                    "{} environment contains a prohibited entry",
                    profile.family.display_name
                ),
            ));
        }
        environment.insert(name.clone(), value.clone());
    }
    if let Some(prepare) = profile.program.prepare_environment {
        prepare(configuration, &mut environment)?;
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
        "ACP provider executable is unavailable",
        true,
    )
}
