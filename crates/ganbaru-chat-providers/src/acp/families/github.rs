//! GitHub through the Copilot CLI: launch, usage, and continuation identity.

use super::vendor_cli::{CliProbe, spawn_session};
use crate::ProviderDriver;
use crate::account_use::AccountRule;
use crate::acp::driver::AcpProviderDriver;
use crate::acp::executable::process_environment_for;
use crate::acp::profile::*;
use crate::acp::protocol::{AcpProviderSettings, acp_capability_kinds, protocol_error};
use crate::cli_changelog::Changelog;
use crate::cli_install::{Installer, WindowsRoot};
use crate::cli_updates::{CliUpdates, ReleaseSource, VersionPin};
use crate::events::*;
use crate::family::{ProviderFamily, SupportedVersions};
use crate::home_identity::DefaultHome;
use crate::host_conversation::{organizational_conversation, pre_approved_tool_names};
use crate::models::*;
use crate::process::ProviderProcessHandle;
use crate::registry::{CoreVersion, ProviderCompatibilityRange};
use crate::runtime_review::RuntimeAllowlist;
use crate::vendor_cli::{ReservedArguments, home_setting, insert_home};
use ganbaru_chat_contracts::model_recommendation::NativeCompany;
use ganbaru_chat_contracts::provider_names::GITHUB_DISPLAY_NAME;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;

/// Copilot CLI versions the driver relies on. The first one asks before read-only shell
/// commands in manual mode; earlier ones already take messages for a running turn and an empty
/// list of tools.
pub const GITHUB_COMPATIBILITY: ProviderCompatibilityRange = ProviderCompatibilityRange {
    minimum: "1.0.127",
    maximum_tested: "1.0.129",
    ceiling_exclusive: Some("2.0.0"),
};

/// The GitHub Copilot CLI, through the ACP server it ships.
pub static GITHUB_PROFILE: AcpProfile = AcpProfile {
    family: ProviderFamily {
        id: "github",
        display_name: GITHUB_DISPLAY_NAME,
        native_company: NativeCompany::None,
        protocol_name: "acp",
        maturity: ProviderMaturity::Beta,
        executable_candidates: &["copilot"],
        executable_aliases: &[],
        versions: Some(SupportedVersions::new::<CoreVersion>(GITHUB_COMPATIBILITY)),
        capabilities: || acp_capability_kinds(&GITHUB_PROFILE),
        installer: Some(Installer {
            unix: "curl -fsSL https://gh.io/copilot-install | bash",
            windows: "winget install GitHub.Copilot",
            sign_in: "copilot login",
            unix_sign_in_after_install: "~/.local/bin/copilot login",
            windows_sign_in_after_install: "copilot login",
            docs_url: "https://docs.github.com/en/copilot/how-tos/copilot-cli",
            windows_requirement: None,
            unix_directories: &[&[".local", "bin"]],
            windows_directories: &[(WindowsRoot::LocalAppData, &["Microsoft", "WinGet", "Links"])],
        }),
        updates: Some(CliUpdates {
            command: "copilot update",
            older_line: None,
            pin: VersionPin::None,
            releases: Some(ReleaseSource::Npm("@github/copilot")),
        }),
        changelog: Some(Changelog::PerRelease {
            prefix: "https://github.com/github/copilot-cli/releases/tag/v",
        }),
        default_home: Some(DefaultHome {
            variable: "COPILOT_HOME",
            reserved: false,
            folder: &[".copilot"],
        }),
        automatic_setup: false,
        unattended_starts: true,
        account_rule: AccountRule::OwnerOnly,
        acp_registry_ids: &["github-copilot-cli"],
        runtime_allowlist: RuntimeAllowlist {
            silent_inherited: &["COPILOT_GITHUB_TOKEN"],
            ..RuntimeAllowlist::EMPTY
        },
        create_driver: |configuration| {
            AcpProviderDriver::new(&GITHUB_PROFILE, configuration)
                .map(|driver| Box::new(driver) as Box<dyn ProviderDriver>)
        },
    },
    program: AcpProgram {
        probe: Some(probe_github),
        prepare_environment: Some(prepare_github_environment),
        spawn: spawn_github,
        continuation_group: github_continuation_group,
    },
    sign_in: AcpSignIn::Vendor {
        // The method it advertises starts a sign-in.
        account: AcpAccountSignIn::Saved,
        credentials: GITHUB_CREDENTIALS,
    },
    private_home_for_api_key: false,
    session: AcpSessionTraits {
        callbacks: AcpClientCallbacks::NONE,
        models_optional: false,
        models_in_options: true,
        prompt_usage: Some(github_prompt_usage),
        streams_reasoning: true,
        structured_extensions: false,
        steering: AcpSteering::Request("_session/steering"),
        approvals: Some(AcpApprovalOption {
            id: "allow_all",
            ask: "off",
            allow_all: "on",
            missing_asks: true,
            conversation: "off",
            custom_keeps_settings: false,
        }),
        conversation_mode: None,
        person_driven_metadata: Some(|| json!({ "github.com/copilot": { "interactive": true } })),
        lists_before_load: false,
        mentions: AcpMentions::ResourceLinks,
        // The launch leaves a conversation no other tools, and the calls carry no tool name.
        host_tool_prefix: None,
        requests: &[],
    },
    project_paths: GITHUB_PROJECT_PATHS,
    project_restriction: ProjectConfigurationRestriction::Unavailable,
};

/// What a configuration can use instead of the account signed in to the CLI, in the order the
/// CLI reads it. The CLI uses each of them by itself.
///
/// A model provider of the person's own comes first, because the CLI then asks nothing of
/// GitHub. `GH_TOKEN` and `GITHUB_TOKEN` also serve other programs, so the person's own
/// environment never passes them on and only an entry of this configuration does.
const GITHUB_CREDENTIALS: &[AcpCredential] = &[
    AcpCredential {
        variables: &["COPILOT_PROVIDER_BASE_URL"],
        method: None,
        source: ProviderAuthSource::ModelProvider,
    },
    credential(&["COPILOT_GITHUB_TOKEN"]),
    credential(&["GH_TOKEN"]),
    credential(&["GITHUB_TOKEN"]),
];

const fn credential(variables: &'static [&'static str]) -> AcpCredential {
    AcpCredential {
        variables,
        method: None,
        source: ProviderAuthSource::ApiKey,
    }
}

const GITHUB_PROJECT_PATHS: &[ProviderConfigurationPath] = &[
    ProviderConfigurationPath::GithubMcp,
    ProviderConfigurationPath::GithubLsp,
    ProviderConfigurationPath::GithubCopilot,
    ProviderConfigurationPath::GithubAgents,
    ProviderConfigurationPath::GithubSkills,
    ProviderConfigurationPath::GithubHooks,
    ProviderConfigurationPath::Copilot,
    ProviderConfigurationPath::ProjectMcp,
    ProviderConfigurationPath::ClaudeSettings,
    ProviderConfigurationPath::ClaudeLocalSettings,
    ProviderConfigurationPath::ClaudeSkills,
    ProviderConfigurationPath::ClaudeAgents,
    ProviderConfigurationPath::ClaudeCommands,
    ProviderConfigurationPath::Agents,
];

const PROBE: CliProbe = CliProbe {
    version: reported_version,
    // The CLI has no command that tells whether an account is signed in. A new session does.
    sign_in_status: None,
    credentials: GITHUB_CREDENTIALS,
};

fn probe_github<'a>(
    executable: &'a Path,
    working_directory: &'a Path,
    environment: BTreeMap<String, String>,
) -> AcpProbeFuture<'a> {
    Box::pin(async move {
        PROBE
            .run(
                &GITHUB_PROFILE.family,
                executable,
                working_directory,
                &environment,
            )
            .await
    })
}

/// The version in `GitHub Copilot CLI 1.0.129.`, which a line about updates follows.
fn reported_version(output: &str) -> Option<String> {
    let version = output
        .lines()
        .next()?
        .trim()
        .strip_prefix("GitHub Copilot CLI ")?;
    Some(version.trim().trim_end_matches('.').to_string())
}

/// The variable that turns every approval off, which is a mode of a thread instead.
const ALLOW_ALL_VARIABLE: &str = "COPILOT_ALLOW_ALL";

fn prepare_github_environment(
    configuration: &ProviderInstanceConfig,
    environment: &mut BTreeMap<String, String>,
) -> ChatResult<()> {
    if environment
        .keys()
        .any(|name| name.eq_ignore_ascii_case(ALLOW_ALL_VARIABLE))
    {
        return Err(ChatError::validation(
            "environment",
            format!("{GITHUB_DISPLAY_NAME} takes its approvals from the thread"),
        ));
    }
    insert_home(
        &GITHUB_PROFILE.family,
        home_setting(configuration),
        "COPILOT_HOME",
        environment,
    )
}

const RESERVED_ARGUMENTS: ReservedArguments = ReservedArguments {
    names: &[
        // The transport.
        "",
        "acp",
        "stdio",
        "port",
        // Another session, or a run without one.
        "connect",
        "continue",
        "interactive",
        "output-format",
        "prompt",
        "resume",
        "session-id",
        "share",
        "share-gist",
        // Modes and the model, set through the session.
        "agent",
        "autopilot",
        "mode",
        "model",
        "plan",
        // Approvals, and the tools of a conversation.
        "allow-all",
        "allow-all-paths",
        "allow-all-tools",
        "allow-all-urls",
        "allow-tool",
        "allow-url",
        "assisted-approval",
        "available-tools",
        "trust-folder",
        "yolo",
    ],
    short_options: true,
};

/// The ACP command with the configured arguments and, in an organizational conversation, the
/// tools of Ganbaru's server as the only ones the model sees.
fn github_launch_arguments(
    configured: &[String],
    conversation: Option<&ProviderInternalMcpConfig>,
) -> ChatResult<Vec<String>> {
    RESERVED_ARGUMENTS.check(&GITHUB_PROFILE.family, configured)?;
    let mut arguments = vec!["--acp".to_string(), "--stdio".to_string()];
    arguments.extend(configured.iter().cloned());
    if let Some(server) = conversation {
        arguments.push(format!("--available-tools={}", server.name));
        arguments.push("--disable-builtin-mcps".to_string());
        for tool in pre_approved_tool_names(GITHUB_PROFILE.family.display_name, server)? {
            arguments.push(format!("--allow-tool={}({tool})", server.name));
        }
    }
    Ok(arguments)
}

fn spawn_github(
    configuration: &ProviderInstanceConfig,
    folder: AcpLaunchFolder<'_>,
) -> ChatResult<ProviderProcessHandle> {
    let conversation = organizational_conversation(
        GITHUB_PROFILE.family.display_name,
        configuration.internal_mcp.as_ref(),
    )?;
    let arguments = github_launch_arguments(&configuration.launch_arguments, conversation)?;
    let environment = process_environment_for(configuration, &GITHUB_PROFILE)?;
    spawn_session(
        &GITHUB_PROFILE.family,
        configuration,
        environment,
        arguments,
        folder,
    )
}

/// What the session used so far, from the `usage` of a `session/prompt` result.
///
/// The input counts the cached tokens too. How full the context is comes from `usage_update`.
fn github_prompt_usage(
    result: &Value,
    _context_limit: Option<u64>,
) -> Option<ThreadUsageUpdatedEvent> {
    let usage = result.get("usage")?;
    let count = |name: &str| usage.get(name).and_then(Value::as_u64);
    let cached = count("cachedReadTokens");
    let written = count("cachedWriteTokens");
    Some(ThreadUsageUpdatedEvent {
        input_tokens: Some(
            count("inputTokens")?
                .saturating_sub(cached.unwrap_or_default())
                .saturating_sub(written.unwrap_or_default()),
        ),
        output_tokens: Some(count("outputTokens")?),
        cached_input_tokens: cached,
        cache_write_input_tokens: written,
        context_tokens: None,
        context_limit: None,
        cost: None,
        count_scope: Some(UsageCountScope::ThreadCumulative),
    })
}

/// The sessions live in the home of the CLI, under who answers for them.
fn github_continuation_group(
    configuration: &ProviderInstanceConfig,
    _settings: &AcpProviderSettings,
    _account_label: Option<&str>,
) -> ChatResult<ContinuationGroupId> {
    let mut digest = Sha256::new();
    digest.update(b"ganbaru-chat-github-account-v1\0");
    let source = GITHUB_CREDENTIALS
        .iter()
        .find(|credential| credential.is_configured(&configuration.environment))
        .map_or("account", |credential| credential.variables[0]);
    digest.update(source.as_bytes());
    digest.update(b"\0");
    digest.update(home_setting(configuration).unwrap_or_default().as_bytes());
    ContinuationGroupId::new(format!("github-account-{:x}", digest.finalize()))
        .map_err(|_| protocol_error("continuation identity"))
}

#[cfg(test)]
mod tests;
