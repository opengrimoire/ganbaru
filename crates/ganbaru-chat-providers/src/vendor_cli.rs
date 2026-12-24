//! What the drivers of vendor CLIs share: the environment, the home, the version range, and the
//! arguments a configuration may not set.

use crate::family::ProviderFamily;
use crate::models::*;
use crate::registry::{CoreVersion, admit_version, admits_sessions, version_refusal};
use std::collections::BTreeMap;
use std::path::{Component, Path};

/// The host variables every CLI needs and the ones the configuration sets.
pub(crate) fn base_environment(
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
    Ok(environment)
}

/// Where `version` falls in the range of `family`, refusing one outside it.
pub(crate) fn ensure_supported_version(
    family: &ProviderFamily,
    version: &str,
) -> ChatResult<ProviderVersionAdmission> {
    let provider_name = family.display_name;
    let range = family.compatibility().ok_or_else(|| {
        ChatError::new(
            ChatErrorCode::Internal,
            format!("{provider_name} supported versions are unavailable"),
            false,
        )
    })?;
    let admission = admit_version::<CoreVersion>(range, version)?;
    if admits_sessions(admission) {
        return Ok(admission);
    }
    let message = match (admission, family.updates) {
        (ProviderVersionAdmission::BelowMinimum, Some(updates)) => format!(
            "{provider_name} {version} is too old; run `{}` to get {} or later",
            updates.command, range.minimum
        ),
        _ => format!(
            "{provider_name} {version} is unsupported; Ganbaru supports versions from {} and below {}",
            range.minimum,
            range.ceiling_exclusive.unwrap_or_default()
        ),
    };
    Err(version_refusal(admission, version, message, true))
}

/// Arguments Ganbaru sets itself or that would change who the agent talks to or what it may do.
pub(crate) struct ReservedArguments {
    /// The names in lowercase, without their dashes and with `-` for `_`. An empty name stands
    /// for the dashes alone, which end the options.
    pub(crate) names: &'static [&'static str],
    /// Whether one dash starts a group of one-letter options instead of a name. No such option
    /// fits a session, so all of them are refused.
    pub(crate) short_options: bool,
}

impl ReservedArguments {
    pub(crate) fn check(&self, family: &ProviderFamily, configured: &[String]) -> ChatResult<()> {
        let refused = configured.iter().any(|argument| {
            let argument = argument.trim();
            let name = argument
                .trim_start_matches('-')
                .to_ascii_lowercase()
                .replace('_', "-");
            let name = name.split('=').next().unwrap_or_default();
            let short = argument.starts_with('-') && !argument.starts_with("--");
            argument.contains('\0') || self.short_options && short || self.names.contains(&name)
        });
        if refused {
            return Err(ChatError::validation(
                "launchArguments",
                format!(
                    "{} launch arguments cannot override the transport, credentials, or approvals",
                    family.display_name
                ),
            ));
        }
        Ok(())
    }
}

/// The home the configuration names, if any.
pub(crate) fn home_setting(configuration: &ProviderInstanceConfig) -> Option<&str> {
    configuration
        .provider_home
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

/// Points `variable` at the home the configuration names, if any.
pub(crate) fn insert_home(
    family: &ProviderFamily,
    home: Option<&str>,
    variable: &str,
    environment: &mut BTreeMap<String, String>,
) -> ChatResult<()> {
    let Some(home) = home else {
        return Ok(());
    };
    let path = Path::new(home);
    if !path.is_absolute() || path.components().any(|part| part == Component::ParentDir) {
        return Err(ChatError::validation(
            "providerHome",
            format!("{} home must be an absolute path", family.display_name),
        ));
    }
    environment.insert(variable.to_string(), home.to_string());
    Ok(())
}

pub(crate) fn executable_missing_error(family: &ProviderFamily) -> ChatError {
    ChatError::new(
        ChatErrorCode::ExecutableMissing,
        format!("{} executable is unavailable", family.display_name),
        true,
    )
}
