//! Any other ACP agent, through the base protocol alone.

use crate::ProviderDriver;
use crate::account_use::AccountRule;
use crate::acp::driver::AcpProviderDriver;
use crate::acp::executable::{ACP_STDERR_LIMIT_BYTES, process_environment_for, resolve_executable};
use crate::acp::profile::*;
use crate::acp::protocol::{AcpProviderSettings, acp_capability_kinds, protocol_error};
use crate::family::ProviderFamily;
use crate::models::*;
use crate::process::{ProviderProcessConfig, ProviderProcessHandle, spawn_provider_process};
use crate::runtime_review::RuntimeAllowlist;
use ganbaru_chat_contracts::model_recommendation::NativeCompany;
use ganbaru_chat_contracts::provider_names::ACP_DISPLAY_NAME;
use sha2::{Digest, Sha256};

/// An agent the person points at, with no vendor extension, default executable, or version
/// range. It may load any known configuration and documents none, so every path is covered.
pub static GENERIC_PROFILE: AcpProfile = AcpProfile {
    family: ProviderFamily {
        id: "acp",
        display_name: ACP_DISPLAY_NAME,
        native_company: NativeCompany::None,
        protocol_name: "acp",
        maturity: ProviderMaturity::Beta,
        executable_candidates: &[],
        executable_aliases: &[],
        versions: None,
        capabilities: || acp_capability_kinds(&GENERIC_PROFILE),
        installer: None,
        updates: None,
        changelog: None,
        default_home: None,
        automatic_setup: false,
        unattended_starts: true,
        account_rule: AccountRule::Unknown,
        acp_registry_ids: &[],
        runtime_allowlist: RuntimeAllowlist::EMPTY,
        create_driver: |configuration| {
            AcpProviderDriver::new(&GENERIC_PROFILE, configuration)
                .map(|driver| Box::new(driver) as Box<dyn ProviderDriver>)
        },
    },
    program: AcpProgram {
        probe: None,
        prepare_environment: None,
        spawn: spawn_generic_connection_process,
        continuation_group: generic_continuation_group,
    },
    sign_in: AcpSignIn::Configured,
    private_home_for_api_key: false,
    session: AcpSessionTraits {
        callbacks: AcpClientCallbacks::ALL,
        models_optional: true,
        models_in_options: false,
        prompt_usage: None,
        streams_reasoning: false,
        structured_extensions: false,
        steering: AcpSteering::None,
        approvals: None,
        conversation_mode: None,
        person_driven_metadata: None,
        lists_before_load: false,
        mentions: AcpMentions::ResourceLinks,
        host_tool_prefix: None,
        requests: &[],
    },
    project_paths: ProviderConfigurationPath::ALL,
    project_restriction: ProjectConfigurationRestriction::Unavailable,
};

/// Starts the agent as configured, unconfined: a generic agent holds no folder boundary.
fn spawn_generic_connection_process(
    configuration: &ProviderInstanceConfig,
    folder: AcpLaunchFolder<'_>,
) -> ChatResult<ProviderProcessHandle> {
    let environment = process_environment_for(configuration, &GENERIC_PROFILE)?;
    let executable = resolve_executable(&configuration.executable, &environment)?;
    let arguments = generic_launch_arguments(&configuration.launch_arguments)?;
    spawn_provider_process(ProviderProcessConfig {
        executable,
        arguments,
        working_directory: folder.path.to_path_buf(),
        environment,
        stderr_limit_bytes: ACP_STDERR_LIMIT_BYTES,
        purpose: crate::process::ProviderProcessPurpose::Session,
        provider_instance_label: Some(configuration.label.clone()),
    })
}

/// Passes the configured arguments of a generic ACP agent through unchanged.
///
/// The agent speaks ACP on standard input and output as launched, so Ganbaru adds no argument;
/// only arguments that cannot reach a process are refused.
pub fn generic_launch_arguments(configured: &[String]) -> ChatResult<Vec<String>> {
    if configured.iter().any(|argument| argument.contains('\0')) {
        return Err(ChatError::validation(
            "launchArguments",
            "ACP agent launch arguments cannot contain NUL characters",
        ));
    }
    Ok(configured.to_vec())
}

/// Names the native session store of a generic ACP agent.
///
/// A generic agent reports no account, so its sessions are grouped by the configured executable
/// and launch arguments: another agent, or the same one launched differently, cannot resume them.
fn generic_continuation_group(
    configuration: &ProviderInstanceConfig,
    _settings: &AcpProviderSettings,
    _account_identity: Option<&str>,
) -> ChatResult<ContinuationGroupId> {
    let mut digest = Sha256::new();
    digest.update(b"ganbaru-chat-acp-agent-v1\0");
    digest.update(configuration.executable.trim().as_bytes());
    for argument in &configuration.launch_arguments {
        digest.update(b"\0");
        digest.update(argument.as_bytes());
    }
    ContinuationGroupId::new(format!("acp-agent-{:x}", digest.finalize()))
        .map_err(|_| protocol_error("continuation identity"))
}
