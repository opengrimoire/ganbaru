//! Claude executable, configuration directory, environment, and continuation identity.

use super::preferences::{host_preference_variable, preference_variable_names};
use crate::models::{
    ChatError, ChatErrorCode, ChatResult, ContinuationGroupId, ProviderInstanceConfig,
};
use crate::package_cli::{
    PackageCli, PackageExecutable, absolute_path, path_identity_bytes, user_home,
};
use ganbaru_chat_contracts::provider_names::CLAUDE_DISPLAY_NAME;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Claude Code's npm package, which ships a native program and, in older versions, a script.
const CLAUDE_PACKAGE: PackageCli = PackageCli {
    provider_name: CLAUDE_DISPLAY_NAME,
    entries: &[
        "node_modules/@anthropic-ai/claude-code/bin/claude.exe",
        "node_modules/@anthropic-ai/claude-code/cli.js",
    ],
};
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

pub fn resolve_claude_home(configuration: &ProviderInstanceConfig) -> ChatResult<ClaudeHome> {
    let configured = configuration
        .provider_home
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .or_else(|| std::env::var("CLAUDE_CONFIG_DIR").ok())
        .unwrap_or_else(default_claude_home);
    let path = absolute_path(&configured, "providerHome")?;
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
) -> ChatResult<PackageExecutable> {
    CLAUDE_PACKAGE.resolve(configured, environment)
}

fn default_claude_home() -> String {
    user_home()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".claude")
        .to_string_lossy()
        .into_owned()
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
    let host = crate::host_path::BASE_VARIABLE_NAMES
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
