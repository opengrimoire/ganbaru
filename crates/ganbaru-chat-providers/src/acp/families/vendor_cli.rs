//! What the ACP families of a vendor CLI share: the version and sign-in probe, and the launch.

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
use crate::vendor_cli::{ensure_supported_version, executable_missing_error};
use std::collections::BTreeMap;
use std::path::Path;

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
