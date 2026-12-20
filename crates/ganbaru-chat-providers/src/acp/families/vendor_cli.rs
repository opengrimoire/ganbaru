//! What the families of a vendor CLI share: the version and sign-in probe, the launch, the home,
//! and the arguments a configuration may not set.

use crate::acp::executable::{
    ABOUT_TIMEOUT, ACP_STDERR_LIMIT_BYTES, AcpProviderAbout, VERSION_OUTPUT_LIMIT_BYTES,
    resolve_executable,
};
use crate::acp::profile::*;
use crate::acp::protocol::protocol_error;
use crate::family::ProviderFamily;
use crate::models::*;
use crate::process::{
    BoundedCommand, BoundedCommandFailure, ProviderProcessConfig, ProviderProcessHandle,
    ProviderProcessPurpose, run_bounded_command, spawn_provider_process,
};
use crate::registry::{CoreVersion, admit_version, admits_sessions, version_refusal};
use std::collections::BTreeMap;
use std::path::{Component, Path};

/// How a vendor CLI reports its version and whether an account is signed in.
pub(super) struct CliProbe {
    /// Reads the version from the output of `--version`.
    pub version: fn(&str) -> Option<String>,
    /// The command that succeeds only while an account is signed in, for a CLI that has one.
    pub sign_in_status: Option<&'static [&'static str]>,
    /// The credentials that make the stored account irrelevant.
    pub credentials: &'static [AcpCredential],
}

impl CliProbe {
    pub async fn run(
        &self,
        family: &ProviderFamily,
        executable: &Path,
        working_directory: &Path,
        environment: &BTreeMap<String, String>,
    ) -> ChatResult<AcpProviderAbout> {
        let run = |arguments: &'static [&'static str]| {
            run_bounded_command(BoundedCommand {
                executable,
                arguments,
                working_directory,
                environment,
                output_limit_bytes: VERSION_OUTPUT_LIMIT_BYTES,
                timeout: ABOUT_TIMEOUT,
            })
        };
        let output = run(&["--version"])
            .await
            .map_err(|failure| probe_failure(family, failure))?;
        let version = output
            .successful
            .then(|| (self.version)(&String::from_utf8_lossy(&output.stdout)))
            .flatten()
            .filter(|version| !version.is_empty() && version.len() <= 64)
            .ok_or_else(|| {
                ChatError::new(
                    ChatErrorCode::UnsupportedVersion,
                    format!("{} did not report a supported version", family.display_name),
                    true,
                )
            })?;
        ensure_supported_version(family, &version)?;
        let uses_credential = self
            .credentials
            .iter()
            .any(|credential| credential.is_configured(environment));
        // The command answers through its exit code. Its text can name the account, so it is
        // not read.
        let authenticated = match self.sign_in_status {
            Some(status) if !uses_credential => Some(
                run(status)
                    .await
                    .map_err(|failure| probe_failure(family, failure))?
                    .successful,
            ),
            _ => None,
        };
        Ok(AcpProviderAbout {
            version,
            account_label: None,
            authenticated,
        })
    }
}

fn probe_failure(family: &ProviderFamily, failure: BoundedCommandFailure) -> ChatError {
    let provider_name = family.display_name;
    match failure {
        BoundedCommandFailure::Unavailable => executable_missing_error(family),
        BoundedCommandFailure::TimedOut => ChatError::new(
            ChatErrorCode::Timeout,
            format!("{provider_name} did not answer a status command in time"),
            true,
        ),
        BoundedCommandFailure::Oversized => {
            protocol_error(&format!("{provider_name} status output"))
        }
    }
}

/// Where `version` falls in the range of `family`, refusing one outside it.
pub(super) fn ensure_supported_version(
    family: &ProviderFamily,
    version: &str,
) -> ChatResult<ProviderVersionAdmission> {
    let provider_name = family.display_name;
    let range = family
        .compatibility()
        .ok_or_else(|| protocol_error("supported versions"))?;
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

/// Starts the CLI of `family` in the folder of a session.
pub(super) fn spawn_session(
    family: &ProviderFamily,
    configuration: &ProviderInstanceConfig,
    environment: BTreeMap<String, String>,
    arguments: Vec<String>,
    folder: AcpLaunchFolder<'_>,
) -> ChatResult<ProviderProcessHandle> {
    let executable = resolve_executable(&configuration.executable, &environment)
        .map_err(|_| executable_missing_error(family))?;
    spawn_provider_process(ProviderProcessConfig {
        executable,
        arguments,
        working_directory: folder.path.to_path_buf(),
        environment,
        stderr_limit_bytes: ACP_STDERR_LIMIT_BYTES,
        purpose: ProviderProcessPurpose::Session,
        provider_instance_label: Some(configuration.label.clone()),
    })
}

/// Arguments Ganbaru sets itself or that would change who the agent talks to or what it may do.
pub(super) struct ReservedArguments {
    /// The names in lowercase, without their dashes and with `-` for `_`. An empty name stands
    /// for the dashes alone, which end the options.
    pub names: &'static [&'static str],
    /// Whether one dash starts a group of one-letter options instead of a name. No such option
    /// fits a session, so all of them are refused.
    pub short_options: bool,
}

impl ReservedArguments {
    pub fn check(&self, family: &ProviderFamily, configured: &[String]) -> ChatResult<()> {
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
                    "{} launch arguments cannot override the ACP transport, credentials, or approvals",
                    family.display_name
                ),
            ));
        }
        Ok(())
    }
}

/// The home the configuration names, if any.
pub(super) fn home_setting(configuration: &ProviderInstanceConfig) -> Option<&str> {
    configuration
        .provider_home
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

/// Points `variable` at the home the configuration names, if any.
pub(super) fn insert_home(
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

pub(super) fn executable_missing_error(family: &ProviderFamily) -> ChatError {
    ChatError::new(
        ChatErrorCode::ExecutableMissing,
        format!("{} executable is unavailable", family.display_name),
        true,
    )
}
