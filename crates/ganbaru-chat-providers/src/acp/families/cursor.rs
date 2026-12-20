//! Cursor Agent: executable probe, launch, model catalog, and continuation identity.

pub(in crate::acp) mod confinement;

use crate::ProviderDriver;
use crate::acp::driver::AcpProviderDriver;
use crate::acp::executable::{
    ABOUT_TIMEOUT, ACP_STDERR_LIMIT_BYTES, AcpProviderAbout, VERSION_OUTPUT_LIMIT_BYTES,
    executable_missing_error, process_environment_for, resolve_executable,
};
use crate::acp::profile::*;
use crate::acp::protocol::acp_capability_kinds;
use crate::acp::protocol::{
    AcpConfigOption, AcpProviderSettings, MAX_MODELS, is_valid_identifier,
    model_option_definitions, protocol_error, validate_config_options,
};
use crate::cli_install::{Installer, WindowsRoot};
use crate::cli_updates::{CliUpdates, VersionPin};
use crate::family::{ProviderFamily, SupportedVersions};
use crate::models::*;
use crate::process::{
    BoundedCommand, BoundedCommandFailure, ProviderProcessConfig, run_bounded_command,
    spawn_provider_process,
};
use crate::registry::{VersionOrder, admit_version, version_refusal};
use crate::runtime_review::RuntimeAllowlist;
use ganbaru_chat_contracts::model_recommendation::NativeCompany;
use ganbaru_chat_contracts::provider_names::CURSOR_DISPLAY_NAME;
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub const MINIMUM_CURSOR_VERSION: &str = "2026.04.08";

/// Cursor Agent builds with the ACP surface the Cursor driver needs, up to the build the Cursor
/// replay scenarios record. Date versions have no major line, so there is no ceiling.
pub const CURSOR_COMPATIBILITY: crate::registry::ProviderCompatibilityRange =
    crate::registry::ProviderCompatibilityRange {
        minimum: MINIMUM_CURSOR_VERSION,
        maximum_tested: "2026.11.11",
        ceiling_exclusive: None,
    };

pub const CURSOR_AUTH_METHOD: &str = "cursor_login";

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct CursorAvailableModelsResponse {
    pub models: Vec<CursorAvailableModel>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct CursorAvailableModel {
    pub value: String,
    pub name: String,
    pub config_options: Vec<AcpConfigOption>,
}

pub fn parse_available_models(value: Value) -> ChatResult<Vec<ProviderModel>> {
    let response: CursorAvailableModelsResponse =
        serde_json::from_value(value).map_err(|_| protocol_error("Cursor model response"))?;
    if response.models.is_empty() || response.models.len() > MAX_MODELS {
        return Err(protocol_error("Cursor model catalog"));
    }
    let mut seen = BTreeSet::new();
    response
        .models
        .into_iter()
        .map(|model| {
            let id = model.value.trim();
            let name = model.name.trim();
            if !is_valid_identifier(id, 256)
                || name.is_empty()
                || name.len() > 256
                || !seen.insert(id.to_string())
            {
                return Err(protocol_error("Cursor model"));
            }
            validate_config_options(&model.config_options)?;
            Ok(ProviderModel {
                id: ModelId::new(id.to_string()).map_err(|_| protocol_error("model ID"))?,
                display_name: name.to_string(),
                description: None,
                context_limit: None,
                availability: ModelAvailability::Available,
                capabilities: vec![
                    ProviderCapability::FileReferences,
                    ProviderCapability::DynamicModelChange,
                ],
                options: model_option_definitions(&model.config_options),
            })
        })
        .collect()
}

/// Appended to the continuation group digest of confined Cursor launches only.
const CONFINED_CONTINUATION_MARKER: &[u8] = b"\0confined";

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct CursorVersion {
    pub date: u32,
}

impl std::fmt::Display for CursorVersion {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let year = self.date / 10_000;
        let month = (self.date / 100) % 100;
        let day = self.date % 100;
        write!(formatter, "{year:04}.{month:02}.{day:02}")
    }
}

impl VersionOrder for CursorVersion {
    fn parse_version(value: &str) -> ChatResult<Self> {
        parse_version(value)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CursorAbout {
    pub version: CursorVersion,
    pub account_label: Option<String>,
    pub authenticated: Option<bool>,
}

impl From<CursorAbout> for AcpProviderAbout {
    fn from(value: CursorAbout) -> Self {
        Self {
            version: value.version.to_string(),
            account_label: value.account_label,
            authenticated: value.authenticated,
        }
    }
}

pub fn process_environment(
    configuration: &ProviderInstanceConfig,
) -> ChatResult<BTreeMap<String, String>> {
    process_environment_for(configuration, &CURSOR_PROFILE)
}

/// Cursor Agent, through ACP with Cursor's question, plan, todo, and model list extensions.
pub static CURSOR_PROFILE: AcpProfile = AcpProfile {
    family: ProviderFamily {
        id: "cursor",
        display_name: CURSOR_DISPLAY_NAME,
        native_company: NativeCompany::None,
        protocol_name: "acp",
        maturity: ProviderMaturity::Beta,
        executable_candidates: &["cursor-agent", "agent"],
        executable_aliases: &[],
        versions: Some(SupportedVersions::new::<CursorVersion>(
            CURSOR_COMPATIBILITY,
        )),
        capabilities: || acp_capability_kinds(&CURSOR_PROFILE),
        installer: Some(Installer {
            unix: "curl https://cursor.com/install -fsS | bash",
            windows: "irm 'https://cursor.com/install?win32=true' | iex",
            sign_in: "cursor-agent login",
            // The Linux and macOS installer only prints how to add its folder to `PATH`.
            unix_sign_in_after_install: "~/.local/bin/cursor-agent login",
            windows_sign_in_after_install: "cursor-agent login",
            docs_url: "https://cursor.com/docs/cli/installation",
            windows_requirement: None,
            unix_directories: &[&[".local", "bin"]],
            windows_directories: &[(WindowsRoot::LocalAppData, &["cursor-agent"])],
        }),
        // The CLI updates itself, so there is no release to check for.
        updates: Some(CliUpdates {
            command: "cursor-agent update",
            pin: VersionPin::None,
            older_line: None,
            releases: None,
        }),
        // The CLI changelog address leads to another product's documentation.
        changelog: None,
        default_home: None,
        unattended_starts: true,
        runtime_allowlist: RuntimeAllowlist {
            silent_inherited: &["CURSOR_API_KEY"],
            ..RuntimeAllowlist::EMPTY
        },
        create_driver: |configuration| {
            AcpProviderDriver::new(&CURSOR_PROFILE, configuration)
                .map(|driver| Box::new(driver) as Box<dyn ProviderDriver>)
        },
    },
    program: AcpProgram {
        probe: Some(probe_supported_about),
        prepare_environment: None,
        accepts_api_endpoint: true,
        spawn: spawn_connection_process,
        continuation_group,
    },
    sign_in: AcpSignIn::Vendor {
        account_method: CURSOR_AUTH_METHOD,
        api_key: None,
    },
    session: AcpSessionTraits {
        callbacks: AcpClientCallbacks::ALL,
        models: AcpModels::Extension {
            method: "cursor/list_available_models",
            parse: parse_available_models,
        },
        complete_setup: None,
        // No recorded `initialize` shows whether Cursor advertises the HTTP servers it accepts.
        assumes_http_mcp: true,
        streams_reasoning: true,
        structured_extensions: true,
        reports_prompt_completion: false,
        mentions: AcpMentions::PathsInText,
        notifications: &[("cursor/update_todos", AcpNotificationExtension::Todos)],
        requests: &[
            ("cursor/ask_question", AcpRequestExtension::Question),
            ("cursor/create_plan", AcpRequestExtension::Plan),
        ],
    },
    project_paths: CURSOR_PROJECT_PATHS,
    confinement: Some(AcpConfinement {
        provider: confinement::PROVIDER,
        helper: confinement::cursor_confinement,
        authority_support: confinement::cursor_authority_support,
        writes: AcpWriteChannel::Direct,
        minimum_version: Some(cursor_agent_minimum_version),
    }),
};

/// Cursor (cursor.com/docs: `cli/reference/configuration`, `agent/hooks`,
/// `reference/third-party-hooks`, `context/mcp`, `context/skills`, `context/rules`) loads
/// `.cursor/cli.json`, `hooks.json`, `mcp.json`, rules, commands, and skills, legacy
/// `.cursorrules`, Claude Code hooks from `.claude/settings.json` and
/// `.claude/settings.local.json` through the third-party import that is on by default, and
/// skills from `.claude/skills` and `.codex/skills`. That import also names plugins and other
/// configuration without listing their files, so every Claude path and `.mcp.json` stay listed.
const CURSOR_PROJECT_PATHS: &[ProviderConfigurationPath] = &[
    ProviderConfigurationPath::ClaudeSettings,
    ProviderConfigurationPath::ClaudeLocalSettings,
    ProviderConfigurationPath::ProjectMcp,
    ProviderConfigurationPath::CursorRules,
    ProviderConfigurationPath::ClaudeSkills,
    ProviderConfigurationPath::ClaudeAgents,
    ProviderConfigurationPath::ClaudeCommands,
    ProviderConfigurationPath::Codex,
    ProviderConfigurationPath::Cursor,
];

/// Reads the build and refuses one the driver does not support.
fn probe_supported_about<'a>(
    executable: &'a Path,
    working_directory: &'a Path,
    environment: BTreeMap<String, String>,
) -> AcpProbeFuture<'a> {
    Box::pin(async move {
        let about = probe_about(executable, working_directory, environment).await?;
        ensure_supported_version(about.version)?;
        Ok(AcpProviderAbout::from(about))
    })
}

pub async fn probe_about(
    executable: &Path,
    working_directory: &Path,
    environment: BTreeMap<String, String>,
) -> ChatResult<CursorAbout> {
    let output = run_bounded_command(BoundedCommand {
        executable,
        arguments: &["about", "--json"],
        working_directory,
        environment: &environment,
        output_limit_bytes: VERSION_OUTPUT_LIMIT_BYTES,
        timeout: ABOUT_TIMEOUT,
    })
    .await
    .map_err(|failure| match failure {
        BoundedCommandFailure::Unavailable => executable_missing_error(),
        BoundedCommandFailure::TimedOut => {
            ChatError::new(ChatErrorCode::Timeout, "Cursor about probe timed out", true)
        }
        BoundedCommandFailure::Oversized => protocol_error("Cursor about output"),
    })?;
    parse_about(&output.stdout, &output.stderr, output.successful)
}

pub fn parse_about(stdout: &[u8], stderr: &[u8], success: bool) -> ChatResult<CursorAbout> {
    let stdout = String::from_utf8_lossy(stdout);
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(&stdout) {
        let version = value
            .get("cliVersion")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| protocol_error("Cursor version"))?;
        let account = value
            .get("userEmail")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        let authenticated = if value
            .get("userEmail")
            .is_some_and(serde_json::Value::is_null)
        {
            Some(false)
        } else {
            account.as_ref().map(|_| true)
        };
        return Ok(CursorAbout {
            version: parse_version(version)?,
            account_label: account,
            authenticated,
        });
    }
    let combined = format!("{stdout}\n{}", String::from_utf8_lossy(stderr));
    let version = field(&combined, "CLI Version")
        .or_else(|| {
            combined
                .split_whitespace()
                .find(|value| parse_version(value).is_ok())
        })
        .ok_or_else(|| protocol_error("Cursor version"))?;
    let account = field(&combined, "User Email").map(str::to_string);
    let lower = combined.to_ascii_lowercase();
    let authenticated = if lower.contains("not logged in")
        || lower.contains("authentication required")
        || lower.contains("login required")
    {
        Some(false)
    } else if account.is_some() {
        Some(true)
    } else if success {
        None
    } else {
        Some(false)
    };
    Ok(CursorAbout {
        version: parse_version(version)?,
        account_label: account,
        authenticated,
    })
}

/// Where `version` falls in `CURSOR_COMPATIBILITY`, refusing a build older than the minimum.
pub fn ensure_supported_version(version: CursorVersion) -> ChatResult<ProviderVersionAdmission> {
    let text = version.to_string();
    let admission = admit_version::<CursorVersion>(&CURSOR_COMPATIBILITY, &text)?;
    if admission == ProviderVersionAdmission::BelowMinimum {
        return Err(version_refusal(
            admission,
            &text,
            format!(
                "Cursor {version} is unsupported; version {MINIMUM_CURSOR_VERSION} or newer is required"
            ),
            false,
        ));
    }
    Ok(admission)
}

/// The oldest Cursor build agent runs on this device accept, when `version` is older: only a
/// device with the sandbox helper confines agents, and that needs a verified build.
pub fn cursor_agent_minimum_version(version: &str, confined_commands: bool) -> Option<String> {
    let minimum = confinement::MINIMUM_CONFINED_CURSOR_VERSION;
    parse_version(version)
        .ok()
        .filter(|version| confined_commands && *version < minimum)
        .map(|_| minimum.to_string())
}

pub fn parse_version(value: &str) -> ChatResult<CursorVersion> {
    let prefix = value.trim().split('-').next().unwrap_or_default();
    let parts = prefix.split('.').collect::<Vec<_>>();
    if parts.len() != 3 {
        return Err(protocol_error("Cursor version"));
    }
    let year = parts[0].parse::<u32>().ok();
    let month = parts[1].parse::<u32>().ok();
    let day = parts[2].parse::<u32>().ok();
    match (year, month, day) {
        (Some(year), Some(month), Some(day))
            if (2020..=9999).contains(&year)
                && (1..=12).contains(&month)
                && (1..=31).contains(&day) =>
        {
            Ok(CursorVersion {
                date: year * 10_000 + month * 100 + day,
            })
        }
        _ => Err(protocol_error("Cursor version")),
    }
}

pub fn launch_arguments(
    configured: &[String],
    settings: &AcpProviderSettings,
) -> ChatResult<Vec<String>> {
    if configured.iter().any(|argument| {
        let normalized = argument.trim().to_ascii_lowercase();
        argument.contains('\0')
            || matches!(
                normalized.as_str(),
                "acp" | "-e" | "--endpoint" | "--api-key" | "-a"
            )
            || normalized.starts_with("--endpoint=")
            || normalized.starts_with("--api-key=")
    }) {
        return Err(ChatError::validation(
            "launchArguments",
            "Cursor launch arguments cannot override protocol, endpoint, or credentials",
        ));
    }
    let mut arguments = configured.to_vec();
    if let Some(endpoint) = settings.api_endpoint.as_ref() {
        arguments.extend(["-e".to_string(), endpoint.clone()]);
    }
    arguments.push("acp".to_string());
    Ok(arguments)
}

/// Starts Cursor over ACP, under the sandbox helper for an organizational launch when the
/// device has one; see [`confinement`].
pub fn spawn_connection_process(
    configuration: &ProviderInstanceConfig,
    settings: &AcpProviderSettings,
    working_directory: &Path,
) -> ChatResult<crate::process::ProviderProcessHandle> {
    use crate::acp::confinement::AcpFolderAccess;
    use crate::confinement::sandbox_helper;
    use confinement::*;

    let access = AcpFolderAccess::for_launch(configuration.internal_mcp.as_ref())?;
    let helper = cursor_confinement(access, sandbox_helper())?;
    let environment = process_environment(configuration)?;
    let executable = resolve_executable(&configuration.executable, &environment)?;
    let arguments = launch_arguments(&configuration.launch_arguments, settings)?;
    let process = |executable, arguments, environment| {
        spawn_provider_process(ProviderProcessConfig {
            executable,
            arguments,
            working_directory: working_directory.to_path_buf(),
            environment,
            stderr_limit_bytes: ACP_STDERR_LIMIT_BYTES,
            purpose: crate::process::ProviderProcessPurpose::Session,
            provider_instance_label: Some(configuration.label.clone()),
        })
    };
    let (Some(helper), Some(access)) = (helper, access) else {
        return process(executable, arguments, environment);
    };
    ensure_confined_endpoint(settings.api_endpoint.as_deref())?;
    let workspace =
        std::fs::canonicalize(working_directory).map_err(|_| sandbox_unavailable_error())?;
    let launch = prepare_cursor_launch(
        &executable,
        &workspace,
        access,
        &environment,
        &configuration.environment,
        configuration.internal_mcp.as_ref(),
    )?;
    let mut confined_arguments = launch.leading_arguments;
    confined_arguments.extend(arguments);
    let arguments = crate::confinement::helper_arguments(
        helper,
        &launch.policy,
        &launch.program,
        &confined_arguments,
        "Cursor",
    )?;
    let mut handle = process(helper.path().to_path_buf(), arguments, launch.environment)?;
    handle.retain_directory(launch.directory);
    Ok(handle)
}

pub fn continuation_group(
    configuration: &ProviderInstanceConfig,
    settings: &AcpProviderSettings,
    account_identity: Option<&str>,
) -> ChatResult<ContinuationGroupId> {
    let mut digest = Sha256::new();
    digest.update(b"ganbaru-chat-cursor-account-v1\0");
    if let Some(home) = configuration.provider_home.as_deref() {
        digest.update(home.as_bytes());
    }
    digest.update(b"\0");
    digest.update(
        settings
            .api_endpoint
            .as_deref()
            .unwrap_or("default")
            .as_bytes(),
    );
    digest.update(b"\0");
    digest.update(account_identity.unwrap_or("default").as_bytes());
    // A confined launch keeps its sessions in a private configuration folder, so it never
    // continues an unconfined session or the reverse. Only confined groups carry the marker,
    // because the unconfined launch identity is unchanged by it.
    if confinement::cursor_launch_is_confined(
        configuration.internal_mcp.as_ref(),
        crate::confinement::sandbox_helper(),
    ) {
        digest.update(CONFINED_CONTINUATION_MARKER);
    }
    ContinuationGroupId::new(format!("cursor-account-{:x}", digest.finalize()))
        .map_err(|_| protocol_error("continuation identity"))
}

fn field<'a>(value: &'a str, name: &str) -> Option<&'a str> {
    value.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.trim()
            .eq_ignore_ascii_case(name)
            .then(|| value.trim())
            .filter(|value| !value.is_empty())
    })
}
