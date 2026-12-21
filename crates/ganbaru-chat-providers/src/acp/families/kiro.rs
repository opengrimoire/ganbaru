//! Kiro: launch, workspace trust, sign-in probe, and continuation identity.

use super::vendor_cli::{CliProbe, spawn_session};
use crate::ProviderDriver;
use crate::account_use::AccountRule;
use crate::acp::driver::AcpProviderDriver;
use crate::acp::executable::process_environment_for;
use crate::acp::profile::*;
use crate::acp::protocol::{AcpProviderSettings, acp_capability_kinds, protocol_error};
use crate::cli_changelog::Changelog;
use crate::cli_install::Installer;
use crate::cli_updates::{CliUpdates, VersionPin};
use crate::family::{ProviderFamily, SupportedVersions};
use crate::home_identity::DefaultHome;
use crate::host_conversation::{organizational_conversation, pre_approved_tool_names};
use crate::models::*;
use crate::process::ProviderProcessHandle;
use crate::registry::{CoreVersion, ProviderCompatibilityRange};
use crate::runtime_review::RuntimeAllowlist;
use crate::vendor_cli::{ReservedArguments, home_setting, insert_home};
use conversation::{CONVERSATION_AGENT, write_conversation_agent};
use ganbaru_chat_contracts::model_recommendation::NativeCompany;
use ganbaru_chat_contracts::provider_names::KIRO_DISPLAY_NAME;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;

mod conversation;

/// Kiro CLI versions the driver relies on. From the first one, an untrusted workspace loads no
/// hooks, agents, settings, or MCP servers of its own.
pub const KIRO_COMPATIBILITY: ProviderCompatibilityRange = ProviderCompatibilityRange {
    minimum: "3.12.0",
    maximum_tested: "3.13.0",
    ceiling_exclusive: Some("4.0.0"),
};

/// The Kiro CLI, through the ACP server it ships.
pub static KIRO_PROFILE: AcpProfile = AcpProfile {
    family: ProviderFamily {
        id: "kiro",
        display_name: KIRO_DISPLAY_NAME,
        native_company: NativeCompany::None,
        protocol_name: "acp",
        maturity: ProviderMaturity::Beta,
        executable_candidates: &["kiro-cli"],
        executable_aliases: &[],
        versions: Some(SupportedVersions::new::<CoreVersion>(KIRO_COMPATIBILITY)),
        capabilities: || acp_capability_kinds(&KIRO_PROFILE),
        installer: Some(Installer {
            unix: "curl -fsSL https://cli.kiro.dev/install | bash",
            windows: "irm 'https://cli.kiro.dev/install.ps1' | iex",
            sign_in: "kiro-cli login",
            unix_sign_in_after_install: "~/.local/bin/kiro-cli login",
            windows_sign_in_after_install: "kiro-cli login",
            docs_url: "https://kiro.dev/docs/cli/",
            windows_requirement: None,
            unix_directories: &[&[".local", "bin"]],
            windows_directories: &[],
        }),
        // Kiro publishes no list of versions, so the CLI finds its own.
        updates: Some(CliUpdates {
            command: "kiro-cli update",
            older_line: None,
            pin: VersionPin::None,
            releases: None,
        }),
        changelog: Some(Changelog::Page {
            page: "https://kiro.dev/changelog/cli/",
        }),
        default_home: Some(DefaultHome {
            variable: "KIRO_HOME",
            reserved: false,
            folder: &[".kiro"],
        }),
        automatic_setup: false,
        // Kiro's terms do not permit third-party automation harnesses.
        unattended_starts: false,
        account_rule: AccountRule::OwnerOnly,
        acp_registry_ids: &["kiro"],
        runtime_allowlist: RuntimeAllowlist {
            silent_inherited: &["KIRO_API_KEY"],
            ..RuntimeAllowlist::EMPTY
        },
        create_driver: |configuration| {
            AcpProviderDriver::new(&KIRO_PROFILE, configuration)
                .map(|driver| Box::new(driver) as Box<dyn ProviderDriver>)
        },
    },
    program: AcpProgram {
        probe: Some(probe_kiro),
        prepare_environment: Some(|configuration, environment| {
            insert_home(
                &KIRO_PROFILE.family,
                home_setting(configuration),
                "KIRO_HOME",
                environment,
            )
        }),
        spawn: spawn_kiro,
        continuation_group: kiro_continuation_group,
    },
    sign_in: AcpSignIn::Vendor {
        // The methods it advertises each start a sign-in.
        account: AcpAccountSignIn::Saved,
        credentials: &[KIRO_API_KEY],
    },
    private_home_for_api_key: false,
    session: AcpSessionTraits {
        callbacks: AcpClientCallbacks::NONE,
        models_optional: true,
        models_in_options: true,
        prompt_usage: None,
        streams_reasoning: false,
        structured_extensions: false,
        steering: AcpSteering::None,
        // A session starts with autopilot on, which runs every tool without asking.
        approvals: Some(AcpApprovalOption {
            id: "autopilot",
            ask: "off",
            allow_all: "on",
            missing_asks: false,
            conversation: "off",
            custom_keeps_settings: false,
        }),
        conversation_mode: Some(CONVERSATION_AGENT),
        person_driven_metadata: None,
        lists_before_load: true,
        mentions: AcpMentions::ResourceLinks,
        // The agent of a conversation holds no other tools, and the calls carry no tool name.
        host_tool_prefix: None,
        requests: &[("_kiro/terminal/shell_type", AcpRequestExtension::Declined)],
    },
    project_paths: &[
        ProviderConfigurationPath::Kiro,
        ProviderConfigurationPath::Agents,
    ],
    project_restriction: ProjectConfigurationRestriction::Enforced,
};

/// A Kiro API key. The CLI reads it by itself, and an account signed in to the CLI goes first.
pub const KIRO_API_KEY: AcpCredential = AcpCredential {
    variables: &["KIRO_API_KEY"],
    method: None,
    source: ProviderAuthSource::ApiKey,
};

const PROBE: CliProbe = CliProbe {
    version: reported_version,
    sign_in_status: Some(&["whoami", "--format", "json"]),
    credentials: &[KIRO_API_KEY],
};

fn probe_kiro<'a>(
    executable: &'a Path,
    working_directory: &'a Path,
    environment: BTreeMap<String, String>,
) -> AcpProbeFuture<'a> {
    Box::pin(async move {
        PROBE
            .run(
                &KIRO_PROFILE.family,
                executable,
                working_directory,
                &environment,
            )
            .await
    })
}

/// The version in `kiro-cli 3.13.0`.
fn reported_version(output: &str) -> Option<String> {
    let version = output.lines().next()?.trim().strip_prefix("kiro-cli ")?;
    Some(version.trim().to_string())
}

const RESERVED_ARGUMENTS: ReservedArguments = ReservedArguments {
    names: &[
        // The command, its transport, and the engine that speaks it.
        "",
        "acp",
        "agent-engine",
        // Sign-in.
        "login",
        "auth-method",
        "authmethod",
        // Trust, approvals, and the agent of a conversation.
        "workspace-trust",
        "trust-all-tools",
        "trust-tools",
        "agent",
        // Set through the session.
        "model",
        "effort",
    ],
    short_options: true,
};

/// The ACP command, with the trust of the folder stated both ways because the CLI trusts a
/// folder nobody named.
fn kiro_launch_arguments(configured: &[String], trusted: bool) -> ChatResult<Vec<String>> {
    RESERVED_ARGUMENTS.check(&KIRO_PROFILE.family, configured)?;
    let trust = if trusted { "trusted" } else { "untrusted" };
    let mut arguments = vec![
        "acp".to_string(),
        "--agent-engine=v3".to_string(),
        format!("--workspace-trust={trust}"),
    ];
    arguments.extend(configured.iter().cloned());
    Ok(arguments)
}

fn spawn_kiro(
    configuration: &ProviderInstanceConfig,
    folder: AcpLaunchFolder<'_>,
) -> ChatResult<ProviderProcessHandle> {
    let conversation = organizational_conversation(
        KIRO_PROFILE.family.display_name,
        configuration.internal_mcp.as_ref(),
    )?;
    // The neutral folder of a conversation holds only the agent written here, which an untrusted
    // folder would not load.
    let trusted = conversation.is_some()
        || folder.project_configuration == ProjectConfigurationAccess::Trusted;
    let arguments = kiro_launch_arguments(&configuration.launch_arguments, trusted)?;
    let environment = process_environment_for(configuration, &KIRO_PROFILE)?;
    if let Some(server) = conversation {
        let pre_approved = pre_approved_tool_names(KIRO_PROFILE.family.display_name, server)?;
        write_conversation_agent(folder.path, &server.name, &pre_approved)?;
    }
    spawn_session(
        &KIRO_PROFILE.family,
        configuration,
        environment,
        arguments,
        folder,
    )
}

/// The sessions live in the home of the CLI, under who pays for them.
fn kiro_continuation_group(
    configuration: &ProviderInstanceConfig,
    _settings: &AcpProviderSettings,
    _account_label: Option<&str>,
) -> ChatResult<ContinuationGroupId> {
    let mut digest = Sha256::new();
    digest.update(b"ganbaru-chat-kiro-account-v1\0");
    digest.update(match KIRO_PROFILE.auth_source(configuration) {
        Some(ProviderAuthSource::ApiKey) => &b"api-key\0"[..],
        _ => &b"account\0"[..],
    });
    digest.update(home_setting(configuration).unwrap_or_default().as_bytes());
    ContinuationGroupId::new(format!("kiro-account-{:x}", digest.finalize()))
        .map_err(|_| protocol_error("continuation identity"))
}

#[cfg(test)]
mod tests;
