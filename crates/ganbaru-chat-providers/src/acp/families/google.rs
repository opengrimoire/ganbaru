//! Google through the Antigravity CLI: version and sign-in probe, launch, usage, and
//! continuation identity.

use super::vendor_cli::{CliProbe, spawn_session};
use crate::ProviderDriver;
use crate::account_use::AccountRule;
use crate::acp::driver::AcpProviderDriver;
use crate::acp::executable::process_environment_for;
use crate::acp::profile::*;
use crate::acp::protocol::{AcpProviderSettings, acp_capability_kinds, protocol_error};
use crate::cli_changelog::Changelog;
use crate::cli_install::{Installer, WindowsRoot};
use crate::cli_updates::{CliUpdates, VersionPin};
use crate::events::*;
use crate::family::{ProviderFamily, SupportedVersions};
use crate::host_conversation::organizational_conversation;
use crate::models::*;
use crate::process::ProviderProcessHandle;
use crate::registry::{CoreVersion, ProviderCompatibilityRange};
use crate::runtime_review::RuntimeAllowlist;
use crate::vendor_cli::ReservedArguments;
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
        automatic_setup: true,
        unattended_starts: true,
        account_rule: AccountRule::ConfiguredKey {
            keys: &[GEMINI_API_KEY.variables, GOOGLE_CLOUD.variables],
            overrides: &[],
        },
        acp_registry_ids: &["antigravity-acp", "gemini"],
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
        steering: AcpSteering::NextPrompt,
        approvals: None,
        conversation_mode: None,
        person_driven_metadata: None,
        lists_before_load: false,
        mentions: AcpMentions::ResourceLinks,
        host_tool_prefix: Some(google_host_tool_prefix),
        requests: &[],
    },
    project_paths: GOOGLE_PROJECT_PATHS,
    project_restriction: ProjectConfigurationRestriction::Unavailable,
};

/// A Gemini API key.
pub const GEMINI_API_KEY: AcpCredential = AcpCredential {
    variables: &["GEMINI_API_KEY"],
    method: Some("gemini-api-key"),
    source: ProviderAuthSource::ApiKey,
};

/// A Google Cloud project, with the Application Default Credentials of the device.
pub const GOOGLE_CLOUD: AcpCredential = AcpCredential {
    variables: &["GOOGLE_CLOUD_PROJECT", "GOOGLE_CLOUD_LOCATION"],
    method: Some("agent-platform"),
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
const RESERVED_ARGUMENTS: ReservedArguments = ReservedArguments {
    names: &[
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
    ],
    // One dash starts a name too.
    short_options: false,
};

/// The ACP command with the configured arguments and, in an organizational conversation, the
/// agent that holds no tools of its own.
fn google_launch_arguments(configured: &[String], conversation: bool) -> ChatResult<Vec<String>> {
    RESERVED_ARGUMENTS.check(&GOOGLE_PROFILE.family, configured)?;
    let mut arguments = vec![GOOGLE_COMMAND.to_string()];
    if conversation {
        arguments.extend(["--agent".to_string(), CONVERSATION_AGENT.to_string()]);
    }
    arguments.extend(configured.iter().cloned());
    Ok(arguments)
}

fn spawn_google_connection_process(
    configuration: &ProviderInstanceConfig,
    folder: AcpLaunchFolder<'_>,
) -> ChatResult<ProviderProcessHandle> {
    let conversation = organizational_conversation(
        GOOGLE_PROFILE.family.display_name,
        configuration.internal_mcp.as_ref(),
    )?;
    let arguments =
        google_launch_arguments(&configuration.launch_arguments, conversation.is_some())?;
    let environment = process_environment_for(configuration, &GOOGLE_PROFILE)?;
    if let Some(server) = conversation {
        write_conversation_boundary(folder.path, &google_host_tool_prefix(&server.name))?;
    }
    spawn_session(
        &GOOGLE_PROFILE.family,
        configuration,
        environment,
        arguments,
        folder,
    )
}

const PROBE: CliProbe = CliProbe {
    version: reported_version,
    sign_in_status: Some(&["login", "--status"]),
    credentials: &[GEMINI_API_KEY, GOOGLE_CLOUD],
};

fn probe_supported_about<'a>(
    executable: &'a Path,
    working_directory: &'a Path,
    environment: BTreeMap<String, String>,
) -> AcpProbeFuture<'a> {
    Box::pin(async move {
        PROBE
            .run(
                &GOOGLE_PROFILE.family,
                executable,
                working_directory,
                &environment,
            )
            .await
    })
}

/// The version `agy --version` prints alone on its first line.
fn reported_version(output: &str) -> Option<String> {
    Some(output.lines().next()?.trim().to_string())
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
        Some(ProviderAuthSource::AccountLogin | ProviderAuthSource::ModelProvider) | None => {
            digest.update(b"account")
        }
    }
    ContinuationGroupId::new(format!("google-account-{:x}", digest.finalize()))
        .map_err(|_| protocol_error("continuation identity"))
}

#[cfg(test)]
mod tests;
