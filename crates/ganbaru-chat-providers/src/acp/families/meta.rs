//! Meta: launch, the tools of a conversation, the version probe, and continuation identity.

use super::vendor_cli::{CliProbe, spawn_session};
use crate::ProviderDriver;
use crate::account_use::AccountRule;
use crate::acp::driver::AcpProviderDriver;
use crate::acp::executable::process_environment_for;
use crate::acp::profile::*;
use crate::acp::protocol::{AcpProviderSettings, acp_capability_kinds, protocol_error};
use crate::cli_changelog::Changelog;
use crate::cli_install::{Installer, WindowsRoot};
use crate::family::{ProviderFamily, SupportedVersions};
use crate::host_conversation::{organizational_conversation, pre_approved_tool_names};
use crate::models::*;
use crate::process::ProviderProcessHandle;
use crate::registry::{CoreVersion, ProviderCompatibilityRange};
use crate::runtime_review::RuntimeAllowlist;
use crate::vendor_cli::ReservedArguments;
use ganbaru_chat_contracts::model_recommendation::NativeCompany;
use ganbaru_chat_contracts::provider_names::META_DISPLAY_NAME;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;

/// Muse Code versions the driver relies on.
pub const META_COMPATIBILITY: ProviderCompatibilityRange = ProviderCompatibilityRange {
    minimum: "1.5.0",
    maximum_tested: "1.5.1",
    ceiling_exclusive: Some("2.0.0"),
};

/// Muse Code, through the ACP server it ships.
pub static META_PROFILE: AcpProfile = AcpProfile {
    family: ProviderFamily {
        id: "meta",
        display_name: META_DISPLAY_NAME,
        native_company: NativeCompany::None,
        protocol_name: "acp",
        maturity: ProviderMaturity::Beta,
        executable_candidates: &["muse"],
        executable_aliases: &[],
        versions: Some(SupportedVersions::new::<CoreVersion>(META_COMPATIBILITY)),
        capabilities: || acp_capability_kinds(&META_PROFILE),
        installer: Some(Installer {
            unix: "curl -fsSL https://dev.meta.ai/install.sh | bash",
            windows: "irm 'https://dev.meta.ai/install.ps1' | iex",
            sign_in: "muse login",
            unix_sign_in_after_install: "~/.local/bin/muse login",
            windows_sign_in_after_install: "muse login",
            docs_url: "https://dev.meta.ai/docs/muse-code",
            windows_requirement: None,
            unix_directories: &[&[".local", "bin"]],
            windows_directories: &[(WindowsRoot::LocalAppData, &["Programs", "muse"])],
        }),
        // The CLI updates itself when a session starts, and has no command for it.
        updates: None,
        changelog: Some(Changelog::Page {
            page: "https://dev.meta.ai/docs/muse-code/changelog",
        }),
        // Only the XDG folders of the environment move its files.
        default_home: None,
        automatic_setup: false,
        unattended_starts: true,
        account_rule: AccountRule::ConfiguredKey {
            keys: &[META_API_KEY.variables],
            overrides: &[],
        },
        acp_registry_ids: &["muse-code"],
        runtime_allowlist: RuntimeAllowlist {
            silent_inherited: &["META_API_KEY"],
            ..RuntimeAllowlist::EMPTY
        },
        create_driver: |configuration| {
            AcpProviderDriver::new(&META_PROFILE, configuration)
                .map(|driver| Box::new(driver) as Box<dyn ProviderDriver>)
        },
    },
    program: AcpProgram {
        probe: Some(probe_meta),
        prepare_environment: None,
        spawn: spawn_meta,
        continuation_group: meta_continuation_group,
    },
    sign_in: AcpSignIn::Vendor {
        // The method it advertises starts a sign-in.
        account: AcpAccountSignIn::Saved,
        credentials: &[META_API_KEY],
    },
    private_home_for_api_key: false,
    session: AcpSessionTraits {
        callbacks: AcpClientCallbacks::NONE,
        models_optional: true,
        models_in_options: true,
        prompt_usage: None,
        streams_reasoning: true,
        structured_extensions: false,
        steering: AcpSteering::None,
        approvals: Some(AcpApprovalOption {
            id: "mode",
            ask: "promptUnmatched",
            allow_all: "allowAll",
            missing_asks: false,
            // The tool list already holds the conversation to what needs no approval.
            conversation: "allowAll",
            custom_keeps_settings: true,
        }),
        conversation_mode: None,
        person_driven_metadata: None,
        lists_before_load: false,
        mentions: AcpMentions::ResourceLinks,
        host_tool_prefix: Some(meta_host_tool_prefix),
        requests: &[],
    },
    project_paths: &[
        ProviderConfigurationPath::Muse,
        ProviderConfigurationPath::Agents,
        ProviderConfigurationPath::ClaudeSkills,
        ProviderConfigurationPath::Codex,
        ProviderConfigurationPath::ProjectMcp,
    ],
    // The CLI remembers the folders the person trusted, and no argument overrides that.
    project_restriction: ProjectConfigurationRestriction::Unavailable,
};

/// A Meta API key. The CLI reads it before the account signed in to it, so only the
/// configuration passes one on.
pub const META_API_KEY: AcpCredential = AcpCredential {
    variables: &["META_API_KEY"],
    method: None,
    source: ProviderAuthSource::ApiKey,
};

/// The CLI has no command that reports an account without starting a sign-in.
const PROBE: CliProbe = CliProbe {
    version: reported_version,
    sign_in_status: None,
    credentials: &[META_API_KEY],
};

/// Keeps a status check from starting the update that a launch runs in the background.
const NO_UPDATE_VARIABLE: &str = "MUSE_NO_AUTO_UPDATE";

/// The variables that move the files of the CLI, its sessions among them.
const HOME_VARIABLES: [&str; 2] = ["XDG_CONFIG_HOME", "XDG_DATA_HOME"];

fn probe_meta<'a>(
    executable: &'a Path,
    working_directory: &'a Path,
    mut environment: BTreeMap<String, String>,
) -> AcpProbeFuture<'a> {
    environment.insert(NO_UPDATE_VARIABLE.to_string(), "1".to_string());
    Box::pin(async move {
        PROBE
            .run(
                &META_PROFILE.family,
                executable,
                working_directory,
                &environment,
            )
            .await
    })
}

/// The version in `Muse Code 1.5.1 (1.5.1-R11278.1)`.
fn reported_version(output: &str) -> Option<String> {
    let version = output.lines().next()?.trim().strip_prefix("Muse Code ")?;
    Some(version.split_whitespace().next()?.to_string())
}

/// The CLI writes a hyphen of a server name as an underscore.
fn meta_host_tool_prefix(server: &str) -> String {
    format!("mcp__{}__", server.replace('-', "_"))
}

const RESERVED_ARGUMENTS: ReservedArguments = ReservedArguments {
    names: &[
        // The command and the record of its sessions, which a later launch loads.
        "",
        "acp",
        "no-session-log",
        // Trust, tools, and the settings that can hold both.
        "trust-workspace",
        "preset",
        "c",
        "config",
        // Set through the session.
        "model",
        "provider",
        "disable-request-user-input",
        "help",
    ],
    short_options: true,
};

fn meta_launch_arguments(
    configuration: &ProviderInstanceConfig,
    trusted: bool,
) -> ChatResult<Vec<String>> {
    let family = &META_PROFILE.family;
    RESERVED_ARGUMENTS.check(family, &configuration.launch_arguments)?;
    let mut arguments = vec!["acp".to_string()];
    // The boundary of a conversation comes last, so that no configured argument undoes it.
    arguments.extend(configuration.launch_arguments.iter().cloned());
    match organizational_conversation(family.display_name, configuration.internal_mcp.as_ref())? {
        Some(server) => arguments.extend(conversation_arguments(server)?),
        None if trusted => arguments.push("--trust-workspace".to_string()),
        None => {}
    }
    Ok(arguments)
}

/// Holds a conversation to the host tools that need no approval. The neutral folder carries
/// nothing to trust, and the CLI connects no server in a folder without trust.
///
/// The CLI refuses a run whose list names an absent tool, so the conditional ones stay out.
fn conversation_arguments(server: &ProviderInternalMcpConfig) -> ChatResult<[String; 6]> {
    let provider_name = META_PROFILE.family.display_name;
    let own_prefix = format!("mcp__{}__", server.name);
    let prefix = meta_host_tool_prefix(&server.name);
    let tools = pre_approved_tool_names(provider_name, server)?
        .into_iter()
        .filter(|tool| {
            !server
                .conditional_tools
                .iter()
                .any(|name| name.strip_prefix(&own_prefix) == Some(*tool))
        })
        .map(|tool| format!("{prefix}{tool}"))
        .collect::<Vec<_>>();
    if tools.is_empty() {
        return Err(ChatError::new(
            ChatErrorCode::Permission,
            format!("{provider_name} has no tool for this conversation"),
            false,
        ));
    }
    let tools = serde_json::to_string(&tools).map_err(|_| protocol_error("conversation tools"))?;
    Ok([
        "--trust-workspace".to_string(),
        "--disable-write".to_string(),
        "--disable-shell".to_string(),
        "--disable-request-user-input".to_string(),
        "-c".to_string(),
        format!("run.toolset={tools}"),
    ])
}

fn spawn_meta(
    configuration: &ProviderInstanceConfig,
    folder: AcpLaunchFolder<'_>,
) -> ChatResult<ProviderProcessHandle> {
    let trusted = folder.project_configuration == ProjectConfigurationAccess::Trusted;
    let arguments = meta_launch_arguments(configuration, trusted)?;
    let environment = process_environment_for(configuration, &META_PROFILE)?;
    spawn_session(
        &META_PROFILE.family,
        configuration,
        environment,
        arguments,
        folder,
    )
}

/// The sessions live in the data folder of the CLI, under who pays for them.
fn meta_continuation_group(
    configuration: &ProviderInstanceConfig,
    _settings: &AcpProviderSettings,
    _account_label: Option<&str>,
) -> ChatResult<ContinuationGroupId> {
    let mut digest = Sha256::new();
    digest.update(b"ganbaru-chat-meta-account-v1\0");
    digest.update(match META_PROFILE.auth_source(configuration) {
        Some(ProviderAuthSource::ApiKey) => &b"api-key\0"[..],
        _ => &b"account\0"[..],
    });
    for variable in HOME_VARIABLES {
        let folder = configuration.environment.get(variable);
        digest.update(folder.map(String::as_str).unwrap_or_default().as_bytes());
        digest.update(b"\0");
    }
    ContinuationGroupId::new(format!("meta-account-{:x}", digest.finalize()))
        .map_err(|_| protocol_error("continuation identity"))
}

#[cfg(test)]
mod tests;
