//! Claude executable, configuration directory, environment, and continuation identity.

use super::preferences::{host_preference_variable, preference_variable_names};
use crate::models::{
    ChatError, ChatErrorCode, ChatResult, ContinuationGroupId, ProviderInstanceConfig,
};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::path::{Component, Path, PathBuf};

#[cfg(windows)]
const MAX_SHIM_BYTES: u64 = 64 * 1024;
/// Variables Ganbaru sets to run shell commands under the sandbox, which a configured
/// environment may not name.
const SANDBOX_ENVIRONMENT_NAMES: &[&str] = &[
    super::protocol::SHELL_PREFIX_ENVIRONMENT,
    super::protocol::TEMPORARY_DIRECTORY_ENVIRONMENT,
    ganbaru_sandbox::POLICY_FILE_VARIABLE,
];
/// Appended to the continuation group digest of organizational sessions only.
const ORGANIZATIONAL_CONTINUATION_MARKER: &[u8] = b"\0organizational";

/// Validates a Claude provider configuration. Claude takes no provider settings, so only the
/// schema version and the object shape are checked.
pub fn validate_provider_config(configuration: &ProviderInstanceConfig) -> ChatResult<()> {
    if configuration.provider_config.schema_version != 1 {
        return Err(ChatError::validation(
            "providerConfig.schemaVersion",
            "Anthropic provider config schema is unsupported",
        ));
    }
    if !configuration.provider_config.value.is_object() {
        return Err(ChatError::validation(
            "providerConfig",
            "Anthropic provider config is invalid",
        ));
    }
    Ok(())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClaudeHome {
    pub config_directory: PathBuf,
}

impl ClaudeHome {
    /// The continuation group of a direct session in this config directory, which tests use to
    /// compare config directories.
    #[cfg(test)]
    pub fn continuation_group(&self) -> ChatResult<ContinuationGroupId> {
        self.continuation_group_with_authority(false)
    }

    /// The continuation group of a session in this config directory. Organizational sessions
    /// launch with a different surface, so they never continue a direct session or the reverse.
    /// Only organizational groups carry the authority marker, because the direct launch
    /// identity is unchanged by it.
    pub fn continuation_group_with_authority(
        &self,
        organizational_authority: bool,
    ) -> ChatResult<ContinuationGroupId> {
        let mut digest = Sha256::new();
        digest.update(b"ganbaru-chat-claude-config-v1\0");
        digest.update(path_identity_bytes(&self.config_directory));
        if organizational_authority {
            digest.update(ORGANIZATIONAL_CONTINUATION_MARKER);
        }
        ContinuationGroupId::new(format!("claude-config-{:x}", digest.finalize()))
            .map_err(|_| internal_identity_error())
    }

    /// The probe detail of a config directory with no signed-in account. A directory other than
    /// the default `~/.claude` is named, because the CLI then reads its sign-in from
    /// `CLAUDE_CONFIG_DIR` and a plain `claude` sign-in would land in the default directory.
    pub fn authentication_hint(&self) -> String {
        let default_home = PathBuf::from(default_claude_home());
        let default_home = fs::canonicalize(&default_home).unwrap_or(default_home);
        authentication_hint(&self.config_directory, &default_home)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedClaudeExecutable {
    pub executable: PathBuf,
    pub prefix_arguments: Vec<String>,
}

pub fn resolve_claude_home(configuration: &ProviderInstanceConfig) -> ChatResult<ClaudeHome> {
    let configured = configuration
        .provider_home
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .or_else(|| std::env::var("CLAUDE_CONFIG_DIR").ok())
        .unwrap_or_else(default_claude_home);
    let path = resolve_absolute_path(&configured, "providerHome")?;
    let config_directory = fs::canonicalize(&path).unwrap_or(path);
    Ok(ClaudeHome { config_directory })
}

/// The environment of a Claude process: allowlisted host variables, then the preference
/// variables of the user settings file in `preferences`, then the configured environment.
///
/// # Errors
///
/// Fails when the configured environment names a variable Ganbaru owns or holds a NUL.
pub fn claude_process_environment(
    configuration: &ProviderInstanceConfig,
    home: &ClaudeHome,
    preferences: &BTreeMap<String, String>,
) -> ChatResult<BTreeMap<String, String>> {
    let mut environment = inherited_environment(crate::host_path::host_variable);
    environment.extend(preferences.clone());
    for (name, value) in &configuration.environment {
        if name.is_empty()
            || name.contains(['=', '\0'])
            || value.contains('\0')
            || name.eq_ignore_ascii_case("CLAUDE_CONFIG_DIR")
            || name.eq_ignore_ascii_case("HOME")
            || name.eq_ignore_ascii_case("USERPROFILE")
            || SANDBOX_ENVIRONMENT_NAMES
                .iter()
                .any(|reserved| name.eq_ignore_ascii_case(reserved))
        {
            return Err(ChatError::validation(
                "environment",
                "Anthropic environment contains a prohibited entry",
            ));
        }
        environment.insert(name.clone(), value.clone());
    }
    environment.insert(
        "CLAUDE_CONFIG_DIR".to_string(),
        home.config_directory.to_string_lossy().into_owned(),
    );
    environment.insert("CLAUDE_CODE_ENTRYPOINT".to_string(), "ganbaru".to_string());
    Ok(environment)
}

pub fn resolve_claude_executable(
    configured: &str,
    environment: &BTreeMap<String, String>,
) -> ChatResult<ResolvedClaudeExecutable> {
    let configured = configured.trim();
    if configured.is_empty() || configured.contains('\0') {
        return Err(ChatError::validation(
            "executable",
            "Anthropic executable is required",
        ));
    }
    let candidate = if path_has_separator(configured) {
        resolve_absolute_path(configured, "executable")?
    } else {
        find_on_path(configured, environment).ok_or_else(executable_missing_error)?
    };
    let candidate = fs::canonicalize(candidate).map_err(|_| executable_missing_error())?;
    if !candidate.is_file() || !is_executable(&candidate) {
        return Err(executable_missing_error());
    }
    resolve_windows_command_shim(candidate, environment)
}

fn resolve_absolute_path(value: &str, field: &str) -> ChatResult<PathBuf> {
    let expanded = expand_user_path(value)?;
    if !expanded.is_absolute()
        || expanded
            .components()
            .any(|part| part == Component::ParentDir)
    {
        return Err(ChatError::validation(field, "path must be absolute"));
    }
    Ok(expanded)
}

fn expand_user_path(value: &str) -> ChatResult<PathBuf> {
    if value == "~" || value.starts_with("~/") || value.starts_with("~\\") {
        let home = user_home().ok_or_else(|| {
            ChatError::validation("path", "user home directory could not be resolved")
        })?;
        return Ok(if value.len() == 1 {
            home
        } else {
            home.join(&value[2..])
        });
    }
    if value.starts_with('~') {
        return Err(ChatError::validation(
            "path",
            "named-user home expansion is unsupported",
        ));
    }
    Ok(PathBuf::from(value))
}

fn default_claude_home() -> String {
    user_home()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".claude")
        .to_string_lossy()
        .into_owned()
}

fn user_home() -> Option<PathBuf> {
    #[cfg(windows)]
    let names = ["USERPROFILE", "HOME"];
    #[cfg(not(windows))]
    let names = ["HOME", "USERPROFILE"];
    names
        .iter()
        .find_map(|name| std::env::var_os(name).filter(|value| !value.is_empty()))
        .map(PathBuf::from)
}

fn path_identity_bytes(path: &Path) -> Vec<u8> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        path.as_os_str().as_bytes().to_vec()
    }
    #[cfg(not(unix))]
    {
        path.to_string_lossy().to_lowercase().into_bytes()
    }
}

/// Host variables every Claude process inherits when they are set: proxy and certificate
/// settings so network access works behind a corporate proxy, plus the shell and terminal
/// identity the CLI's tools read. Host Claude session variables are never inherited.
const PORTABLE_INHERITED_ENVIRONMENT_NAMES: [&str; 11] = [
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

/// Copies the allowlisted host variables that `lookup` reports, skipping values with NUL, and
/// the preference variables whose host value passes their check.
pub(super) fn inherited_environment(
    lookup: impl Fn(&str) -> Option<String>,
) -> BTreeMap<String, String> {
    let host = minimal_inherited_environment_names()
        .iter()
        .chain(PORTABLE_INHERITED_ENVIRONMENT_NAMES.iter())
        .filter_map(|name| {
            lookup(name)
                .filter(|value| !value.contains('\0'))
                .map(|value| ((*name).to_string(), value))
        });
    let preferences = preference_variable_names().filter_map(|name| {
        lookup(name)
            .filter(|value| host_preference_variable(name, value))
            .map(|value| (name.to_string(), value))
    });
    host.chain(preferences).collect()
}

fn minimal_inherited_environment_names() -> &'static [&'static str] {
    #[cfg(windows)]
    {
        &[
            "PATH",
            "PATHEXT",
            "SystemRoot",
            "WINDIR",
            "USERPROFILE",
            "TEMP",
            "TMP",
        ]
    }
    #[cfg(not(windows))]
    {
        &["PATH", "HOME", "TMPDIR", "LANG", "LC_ALL"]
    }
}

fn path_has_separator(value: &str) -> bool {
    value.contains('/') || value.contains('\\') || Path::new(value).is_absolute()
}

fn find_on_path(name: &str, environment: &BTreeMap<String, String>) -> Option<PathBuf> {
    let path = environment
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case("PATH"))?
        .1
        .clone();
    for directory in crate::executable_search::path_search_directories(OsStr::new(&path)) {
        for extension in executable_extensions(name, environment) {
            let candidate = directory.join(format!("{name}{extension}"));
            if crate::executable_search::is_safe_executable_candidate(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

#[cfg(windows)]
fn executable_extensions(name: &str, environment: &BTreeMap<String, String>) -> Vec<String> {
    if Path::new(name).extension().is_some() {
        return vec![String::new()];
    }
    environment
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case("PATHEXT"))
        .map(|(_, value)| value.split(';').map(str::to_ascii_lowercase).collect())
        .unwrap_or_else(|| vec![".exe".to_string(), ".cmd".to_string(), ".bat".to_string()])
}

#[cfg(not(windows))]
fn executable_extensions(_name: &str, _environment: &BTreeMap<String, String>) -> Vec<String> {
    vec![String::new()]
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .map(|metadata| metadata.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

#[cfg(windows)]
fn resolve_windows_command_shim(
    candidate: PathBuf,
    environment: &BTreeMap<String, String>,
) -> ChatResult<ResolvedClaudeExecutable> {
    let extension = candidate
        .extension()
        .and_then(OsStr::to_str)
        .unwrap_or_default()
        .to_ascii_lowercase();
    if extension != "cmd" && extension != "bat" && extension != "ps1" {
        return Ok(ResolvedClaudeExecutable {
            executable: candidate,
            prefix_arguments: Vec::new(),
        });
    }
    if candidate
        .metadata()
        .map_err(|_| executable_missing_error())?
        .len()
        > MAX_SHIM_BYTES
    {
        return Err(ChatError::new(
            ChatErrorCode::ConfigurationInvalid,
            "Anthropic Windows command shim is too large to inspect safely",
            true,
        ));
    }
    let parent = candidate.parent().ok_or_else(executable_missing_error)?;
    let candidates = [
        parent.join("node_modules/@anthropic-ai/claude-code/bin/claude.exe"),
        parent.join("node_modules/@anthropic-ai/claude-code/cli.js"),
    ];
    for entry in candidates {
        if !entry.is_file() {
            continue;
        }
        let entry = fs::canonicalize(entry).map_err(|_| executable_missing_error())?;
        if entry.extension().and_then(OsStr::to_str) == Some("exe") {
            return Ok(ResolvedClaudeExecutable {
                executable: entry,
                prefix_arguments: Vec::new(),
            });
        }
        let sibling_node = parent.join("node.exe");
        let node = if sibling_node.is_file() {
            sibling_node
        } else {
            find_on_path("node", environment).ok_or_else(executable_missing_error)?
        };
        return Ok(ResolvedClaudeExecutable {
            executable: fs::canonicalize(node).map_err(|_| executable_missing_error())?,
            prefix_arguments: vec![entry.to_string_lossy().into_owned()],
        });
    }
    Err(ChatError::new(
        ChatErrorCode::ConfigurationInvalid,
        "Anthropic Windows shim does not resolve to an official package entry",
        true,
    ))
}

#[cfg(not(windows))]
fn resolve_windows_command_shim(
    candidate: PathBuf,
    _environment: &BTreeMap<String, String>,
) -> ChatResult<ResolvedClaudeExecutable> {
    Ok(ResolvedClaudeExecutable {
        executable: candidate,
        prefix_arguments: Vec::new(),
    })
}

fn executable_missing_error() -> ChatError {
    ChatError::new(
        ChatErrorCode::ExecutableMissing,
        "Anthropic executable could not be resolved",
        true,
    )
}

fn internal_identity_error() -> ChatError {
    ChatError::new(
        ChatErrorCode::Internal,
        "Anthropic continuation identity could not be created",
        false,
    )
}

/// The probe detail of `config_directory` when it has no signed-in account, naming it when it
/// is not `default_home`.
pub(super) fn authentication_hint(config_directory: &Path, default_home: &Path) -> String {
    if config_directory == default_home {
        return "Anthropic authentication is required".to_string();
    }
    format!(
        "Anthropic authentication is required; sign in with CLAUDE_CONFIG_DIR={}",
        config_directory.display()
    )
}
