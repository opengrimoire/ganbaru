//! Google through the Antigravity CLI: version and sign-in probe, launch, usage, and
//! continuation identity.

use crate::ProviderDriver;
use crate::acp::conversation::organizational_conversation;
use crate::acp::driver::AcpProviderDriver;
use crate::acp::executable::{
    ABOUT_TIMEOUT, ACP_STDERR_LIMIT_BYTES, AcpProviderAbout, VERSION_OUTPUT_LIMIT_BYTES,
    process_environment_for, resolve_executable,
};
use crate::acp::profile::*;
use crate::acp::protocol::{AcpProviderSettings, acp_capability_kinds, protocol_error};
use crate::cli_changelog::Changelog;
use crate::cli_install::{Installer, WindowsRoot};
use crate::cli_updates::{CliUpdates, VersionPin};
use crate::events::*;
use crate::family::{ProviderFamily, SupportedVersions};
use crate::models::*;
use crate::process::{
    BoundedCommand, BoundedCommandFailure, ProviderProcessConfig, ProviderProcessHandle,
    run_bounded_command, spawn_provider_process,
};
use crate::registry::{
    CoreVersion, ProviderCompatibilityRange, admit_version, admits_sessions, version_refusal,
};
use crate::runtime_review::RuntimeAllowlist;
use conversation::{CONVERSATION_AGENT, write_conversation_boundary};
use ganbaru_chat_contracts::model_recommendation::NativeCompany;
use ganbaru_chat_contracts::provider_names::GOOGLE_DISPLAY_NAME;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;

mod conversation;

/// Antigravity CLI versions the driver relies on. The first one reports the sign-in state
/// through `agy login --status`; it also honors the `PreToolUse` decisions that hold a
/// conversation, which earlier versions skip for tools without a static permission.
pub const GOOGLE_COMPATIBILITY: ProviderCompatibilityRange = ProviderCompatibilityRange {
    minimum: "1.5.28",
    maximum_tested: "1.6.1",
    ceiling_exclusive: Some("2.0.0"),
};

/// The Antigravity CLI, through the ACP server it ships.
pub static GOOGLE_PROFILE: AcpProfile = AcpProfile {
    family: ProviderFamily {
        id: "google",
        display_name: GOOGLE_DISPLAY_NAME,
        native_company: NativeCompany::Google,
        protocol_name: "acp",
        maturity: ProviderMaturity::Beta,
        executable_candidates: &["agy"],
        executable_aliases: &[],
        versions: Some(SupportedVersions::new::<CoreVersion>(GOOGLE_COMPATIBILITY)),
        capabilities: || acp_capability_kinds(&GOOGLE_PROFILE),
        installer: Some(Installer {
            unix: "curl -fsSL https://antigravity.google/cli/install.sh | bash",
            windows: "irm https://antigravity.google/cli/install.ps1 | iex",
            sign_in: "agy login",
            unix_sign_in_after_install: "~/.local/bin/agy login",
            windows_sign_in_after_install: "& \"$env:LOCALAPPDATA\\agy\\bin\\agy.exe\" login",
            docs_url: "https://antigravity.google/docs/install/",
            windows_requirement: None,
            unix_directories: &[&[".local", "bin"]],
            windows_directories: &[(WindowsRoot::LocalAppData, &["agy", "bin"])],
        }),
        // Google publishes no list of versions, so the CLI finds its own.
        updates: Some(CliUpdates {
            command: "agy update",
            older_line: None,
            pin: VersionPin::None,
            releases: None,
        }),
        changelog: Some(Changelog::Page {
            page: "https://antigravity.google/docs/changelog/",
        }),
        // No setting of the CLI moves its home.
        default_home: None,
        unattended_starts: true,
        runtime_allowlist: RuntimeAllowlist {
            silent_inherited: &["GEMINI_API_KEY"],
            ..RuntimeAllowlist::EMPTY
        },
        create_driver: |configuration| {
            AcpProviderDriver::new(&GOOGLE_PROFILE, configuration)
                .map(|driver| Box::new(driver) as Box<dyn ProviderDriver>)
        },
    },
    program: AcpProgram {
        probe: Some(probe_supported_about),
        prepare_environment: None,
        spawn: spawn_google_connection_process,
        continuation_group: google_continuation_group,
    },
    sign_in: AcpSignIn::Vendor {
        account: AcpAccountSignIn::Saved,
        credentials: &[GEMINI_API_KEY, GOOGLE_CLOUD],
    },
    private_home_for_api_key: false,
    session: AcpSessionTraits {
        callbacks: AcpClientCallbacks::NONE,
        models_optional: false,
        models_in_options: true,
        prompt_usage: Some(google_prompt_usage),
        streams_reasoning: true,
        structured_extensions: false,
        steering: true,
        mentions: AcpMentions::ResourceLinks,
        host_tool_prefix: Some(google_host_tool_prefix),
        requests: &[],
    },
    project_paths: GOOGLE_PROJECT_PATHS,
};

/// A Gemini API key.
pub const GEMINI_API_KEY: AcpCredential = AcpCredential {
    variables: &["GEMINI_API_KEY"],
    method: "gemini-api-key",
    source: ProviderAuthSource::ApiKey,
};

/// A Google Cloud project, with the Application Default Credentials of the device.
pub const GOOGLE_CLOUD: AcpCredential = AcpCredential {
    variables: &["GOOGLE_CLOUD_PROJECT", "GOOGLE_CLOUD_LOCATION"],
    method: "agent-platform",
    source: ProviderAuthSource::CloudProject,
};

const GOOGLE_PROJECT_PATHS: &[ProviderConfigurationPath] = &[
    ProviderConfigurationPath::Agents,
    ProviderConfigurationPath::AgentsUnderscore,
    ProviderConfigurationPath::Agent,
    ProviderConfigurationPath::AgentUnderscore,
    ProviderConfigurationPath::Gemini,
];

/// The prefix of the tools of the MCP server `server`.
fn google_host_tool_prefix(server: &str) -> String {
    format!("mcp_{server}_")
}

/// The command that serves ACP over stdio.
const GOOGLE_COMMAND: &str = "acp";

/// Arguments Ganbaru sets itself or that would change who the agent talks to, without their
/// dashes. The CLI reads a flag with one or two dashes, and some with `_` for `-`.
const GOOGLE_RESERVED_ARGUMENTS: &[&str] = &[
    // The command and its transport.
    "",
    "acp",
    "stdio",
    "worker",
    // Sign-in, endpoints, and client identity.
    "login",
    "cloud-code-endpoint",
    "override-user-agent-name",
    "use-stubby-auth",
    "is-google-internal",
    "is-google3-workspace",
    // The home of the CLI.
    "gemini-dir",
    "app-data-dir",
    "cli-dir-name",
    // Approvals and the agent of a conversation.
    "dangerously-skip-permissions",
    "agent",
    "ide-mcp-port",
];

/// The ACP command with the configured arguments and, in an organizational conversation, the
/// agent that holds no tools of its own.
fn google_launch_arguments(configured: &[String], conversation: bool) -> ChatResult<Vec<String>> {
    if configured.iter().any(|argument| {
        let name = argument
            .trim()
            .trim_start_matches('-')
            .to_ascii_lowercase()
            .replace('_', "-");
        let name = name.split('=').next().unwrap_or_default();
        argument.contains('\0') || GOOGLE_RESERVED_ARGUMENTS.contains(&name)
    }) {
        return Err(ChatError::validation(
            "launchArguments",
            "Google launch arguments cannot override the ACP transport, credentials, or approvals",
        ));
    }
    let mut arguments = vec![GOOGLE_COMMAND.to_string()];
    if conversation {
        arguments.extend(["--agent".to_string(), CONVERSATION_AGENT.to_string()]);
    }
    arguments.extend(configured.iter().cloned());
    Ok(arguments)
}

fn spawn_google_connection_process(
    configuration: &ProviderInstanceConfig,
    _settings: &AcpProviderSettings,
    working_directory: &Path,
) -> ChatResult<ProviderProcessHandle> {
    let conversation =
        organizational_conversation(&GOOGLE_PROFILE, configuration.internal_mcp.as_ref())?;
    let arguments =
        google_launch_arguments(&configuration.launch_arguments, conversation.is_some())?;
    let environment = process_environment_for(configuration, &GOOGLE_PROFILE)?;
    let executable = resolve_executable(&configuration.executable, &environment)
        .map_err(|_| executable_missing_error())?;
    if let Some(server) = conversation {
        write_conversation_boundary(working_directory, &google_host_tool_prefix(&server.name))?;
    }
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

fn probe_supported_about<'a>(
    executable: &'a Path,
    working_directory: &'a Path,
    environment: BTreeMap<String, String>,
) -> AcpProbeFuture<'a> {
    Box::pin(async move {
        let run = |arguments: &'a [&'a str]| {
            run_bounded_command(BoundedCommand {
                executable,
                arguments,
                working_directory,
                environment: &environment,
                output_limit_bytes: VERSION_OUTPUT_LIMIT_BYTES,
                timeout: ABOUT_TIMEOUT,
            })
        };
        let output = run(&["--version"]).await.map_err(probe_failure)?;
        let version = output
            .successful
            .then(|| reported_version(&String::from_utf8_lossy(&output.stdout)))
            .flatten()
            .ok_or_else(|| {
                ChatError::new(
                    ChatErrorCode::UnsupportedVersion,
                    "Google did not report a supported version",
                    true,
                )
            })?;
        ensure_supported_google_version(&version)?;
        let uses_credential = [GEMINI_API_KEY, GOOGLE_CLOUD]
            .iter()
            .any(|credential| credential.is_configured(&environment));
        // The command answers through its exit code. Its text can name the account, so it is
        // not read.
        let authenticated = if uses_credential {
            None
        } else {
            let status = run(&["login", "--status"]).await.map_err(probe_failure)?;
            Some(status.successful)
        };
        Ok(AcpProviderAbout {
            version,
            account_label: None,
            authenticated,
        })
    })
}

fn probe_failure(failure: BoundedCommandFailure) -> ChatError {
    match failure {
        BoundedCommandFailure::Unavailable => executable_missing_error(),
        BoundedCommandFailure::TimedOut => ChatError::new(
            ChatErrorCode::Timeout,
            "Google did not answer a status command in time",
            true,
        ),
        BoundedCommandFailure::Oversized => protocol_error("Google status output"),
    }
}

/// The version `agy --version` prints alone on its first line.
fn reported_version(output: &str) -> Option<String> {
    let version = output.lines().next()?.trim();
    (!version.is_empty() && version.len() <= 64).then(|| version.to_string())
}

fn ensure_supported_google_version(version: &str) -> ChatResult<ProviderVersionAdmission> {
    let range = &GOOGLE_COMPATIBILITY;
    let admission = admit_version::<CoreVersion>(range, version)?;
    if admits_sessions(admission) {
        return Ok(admission);
    }
    let message = if admission == ProviderVersionAdmission::BelowMinimum {
        format!(
            "Google {version} is too old; run `agy update` to get {} or later",
            range.minimum
        )
    } else {
        format!(
            "Google {version} is unsupported; Ganbaru supports versions from {} and below {}",
            range.minimum,
            range.ceiling_exclusive.unwrap_or_default()
        )
    };
    Err(version_refusal(admission, version, message, true))
}

/// What a turn used, from the `usage` of a `session/prompt` result.
///
/// The input leaves cached reads out and the output holds the thoughts. The counts add every
/// step of the turn, so how full the context is comes from `usage_update` alone.
fn google_prompt_usage(
    result: &Value,
    _context_limit: Option<u64>,
) -> Option<ThreadUsageUpdatedEvent> {
    let usage = result.get("usage")?;
    let count = |name: &str| usage.get(name).and_then(Value::as_u64);
    Some(ThreadUsageUpdatedEvent {
        input_tokens: Some(count("inputTokens")?),
        output_tokens: Some(count("outputTokens")?),
        cached_input_tokens: count("cachedReadTokens"),
        cache_write_input_tokens: count("cachedWriteTokens"),
        context_tokens: None,
        context_limit: None,
        cost: None,
        count_scope: Some(UsageCountScope::Turn),
    })
}

/// The sessions live in the one home the CLI has, so only who pays tells two groups apart.
fn google_continuation_group(
    configuration: &ProviderInstanceConfig,
    _settings: &AcpProviderSettings,
    _account_label: Option<&str>,
) -> ChatResult<ContinuationGroupId> {
    let mut digest = Sha256::new();
    digest.update(b"ganbaru-chat-google-account-v1\0");
    match GOOGLE_PROFILE.auth_source(configuration) {
        Some(ProviderAuthSource::ApiKey) => digest.update(b"api-key"),
        Some(ProviderAuthSource::CloudProject) => {
            digest.update(b"cloud-project\0");
            let project = configuration
                .environment
                .get("GOOGLE_CLOUD_PROJECT")
                .map(String::as_str)
                .unwrap_or_default();
            digest.update(project.trim().as_bytes());
        }
        Some(ProviderAuthSource::AccountLogin) | None => digest.update(b"account"),
    }
    ContinuationGroupId::new(format!("google-account-{:x}", digest.finalize()))
        .map_err(|_| protocol_error("continuation identity"))
}

fn executable_missing_error() -> ChatError {
    ChatError::new(
        ChatErrorCode::ExecutableMissing,
        "Google executable is unavailable",
        true,
    )
}

#[cfg(test)]
mod tests;
