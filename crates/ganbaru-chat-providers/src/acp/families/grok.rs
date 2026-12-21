//! Grok Build: version probe, launch, private home, questions, plans, and continuation identity.

use crate::ProviderDriver;
use crate::account_use::AccountRule;
use crate::acp::driver::AcpProviderDriver;
use crate::acp::executable::{
    ABOUT_TIMEOUT, ACP_STDERR_LIMIT_BYTES, AcpProviderAbout, VERSION_OUTPUT_LIMIT_BYTES,
    process_environment_for, resolve_executable,
};
use crate::acp::interactions::{ParsedQuestion, is_valid_display_text, text};
use crate::acp::profile::*;
use crate::acp::protocol::{
    AcpProviderSettings, MAX_PROTOCOL_TEXT_BYTES, acp_capability_kinds, bounded_text,
    is_valid_identifier, object, protocol_error, tool_call_identifier,
};
use crate::cli_changelog::Changelog;
use crate::cli_install::{Installer, WindowsRoot};
use crate::cli_updates::{CliUpdates, ReleaseSource, VersionPin};
use crate::events::*;
use crate::family::{ProviderFamily, SupportedVersions};
use crate::home_identity::DefaultHome;
use crate::host_conversation::{organizational_conversation, pre_approved_tool_names};
use crate::models::*;
use crate::process::{
    BoundedCommand, BoundedCommandFailure, ProviderProcessConfig, run_bounded_command,
    spawn_provider_process,
};
use crate::registry::{CoreVersion, VersionOrder, admit_version, admits_sessions, version_refusal};
use crate::runtime_review::RuntimeAllowlist;
use ganbaru_chat_contracts::model_recommendation::NativeCompany;
use ganbaru_chat_contracts::provider_names::GROK_DISPLAY_NAME;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path};

/// Grok CLI versions whose ACP surface and launch switches the driver relies on, from the first
/// unified release up to the version the recorded fixtures come from, below the next major line.
pub const GROK_COMPATIBILITY: crate::registry::ProviderCompatibilityRange =
    crate::registry::ProviderCompatibilityRange {
        minimum: "2.0.21",
        maximum_tested: "2.0.25",
        ceiling_exclusive: Some("3.0.0"),
    };

/// A Grok CLI version. A dated build of the legacy agent CLI, such as `2026.04.08-a1b2c3d`,
/// orders before every numbered release, because the unified CLI replaces it.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum GrokVersion {
    Dated(CoreVersion),
    Release(CoreVersion),
}

/// The smallest first part that reads as a year rather than a major version.
const FIRST_DATED_MAJOR: u64 = 1000;

impl VersionOrder for GrokVersion {
    fn parse_version(value: &str) -> ChatResult<Self> {
        let version = CoreVersion::parse_version(value)?;
        Ok(if version.major >= FIRST_DATED_MAJOR {
            Self::Dated(version)
        } else {
            Self::Release(version)
        })
    }
}

/// The command that moves a CLI below the minimum to the unified line, which the plain
/// `grok update` of the older lines does not do.
fn unified_update_command(version: &str) -> Option<&'static str> {
    match GrokVersion::parse_version(version).ok()? {
        GrokVersion::Dated(_) => Some("cursor-agent update --channel grok"),
        GrokVersion::Release(version) if version.major < 2 => Some("grok update --channel unified"),
        GrokVersion::Release(_) => None,
    }
}

/// Grok Build, through ACP with Grok's question and plan extensions.
pub static GROK_PROFILE: AcpProfile = AcpProfile {
    family: ProviderFamily {
        id: "grok",
        display_name: GROK_DISPLAY_NAME,
        native_company: NativeCompany::Xai,
        protocol_name: "acp",
        maturity: ProviderMaturity::Beta,
        executable_candidates: &["grok"],
        executable_aliases: &["agent", "cursor-agent"],
        versions: Some(SupportedVersions::new::<GrokVersion>(GROK_COMPATIBILITY)),
        capabilities: || acp_capability_kinds(&GROK_PROFILE),
        installer: Some(Installer {
            unix: "curl -fsSL https://x.ai/cli/unified/install.sh | bash",
            windows: "irm https://x.ai/cli/unified/install.ps1 | iex",
            sign_in: "grok login",
            unix_sign_in_after_install: "grok login",
            windows_sign_in_after_install: "grok login",
            docs_url: "https://docs.grok.com/build/overview",
            windows_requirement: None,
            // The program lives in `.grok/bin`, linked from `.local/bin` only when that is on
            // `PATH`.
            unix_directories: &[&[".grok", "bin"], &[".local", "bin"]],
            windows_directories: &[(WindowsRoot::Home, &[".grok", "bin"])],
        }),
        updates: Some(CliUpdates {
            command: "grok update",
            older_line: Some(unified_update_command),
            pin: VersionPin::VersionOption,
            releases: Some(ReleaseSource::GrokSelfCheck),
        }),
        // The page has no anchor per release.
        changelog: Some(Changelog::Page {
            page: "https://grok.com/product/build/changelog",
        }),
        default_home: Some(DefaultHome {
            variable: "GROK_HOME",
            reserved: false,
            folder: &[".grok"],
        }),
        automatic_setup: true,
        unattended_starts: true,
        account_rule: AccountRule::ConfiguredKey {
            keys: &[GROK_API_KEY.variables],
            overrides: &[],
        },
        acp_registry_ids: &["grok-build"],
        runtime_allowlist: RuntimeAllowlist {
            silent_inherited: &["GROK_API_KEY", "XAI_API_KEY"],
            ..RuntimeAllowlist::EMPTY
        },
        create_driver: |configuration| {
            AcpProviderDriver::new(&GROK_PROFILE, configuration)
                .map(|driver| Box::new(driver) as Box<dyn ProviderDriver>)
        },
    },
    program: AcpProgram {
        probe: Some(probe_supported_about),
        prepare_environment: Some(insert_grok_home),
        spawn: spawn_grok_connection_process,
        continuation_group: grok_continuation_group,
    },
    sign_in: AcpSignIn::Vendor {
        // Advertised only while an account is signed in. The other method, `grok.com`, starts a
        // sign-in, which is the person's to run.
        account: AcpAccountSignIn::Method("cached_token"),
        credentials: &[GROK_API_KEY],
    },
    private_home_for_api_key: true,
    session: AcpSessionTraits {
        // Grok reads, edits, and runs commands with its own tools and calls none of these.
        callbacks: AcpClientCallbacks::NONE,
        models_optional: false,
        models_in_options: false,
        prompt_usage: Some(grok_prompt_usage),
        streams_reasoning: true,
        structured_extensions: true,
        steering: AcpSteering::None,
        approvals: None,
        conversation_mode: None,
        person_driven_metadata: None,
        lists_before_load: false,
        mentions: AcpMentions::PathsInText,
        host_tool_prefix: None,
        // Grok ends Plan mode with `_x.ai/exit_plan_mode` and sends the plan again as
        // `cursor/create_plan`, which also names its steps, once the first is refused.
        requests: &[
            ("_x.ai/ask_user_question", AcpRequestExtension::QuestionForm),
            ("_x.ai/exit_plan_mode", AcpRequestExtension::Declined),
            ("cursor/create_plan", AcpRequestExtension::Plan),
        ],
    },
    project_paths: GROK_PROJECT_PATHS,
    project_restriction: ProjectConfigurationRestriction::Unavailable,
};

/// The xAI API key. Grok advertises the method only for a key it can use, and an account signed
/// in to its home wins over the key, so a key needs a home without a sign-in.
pub const GROK_API_KEY: AcpCredential = AcpCredential {
    variables: &["XAI_API_KEY"],
    method: Some("xai.api_key"),
    source: ProviderAuthSource::ApiKey,
};

/// Grok (docs.grok.com/build: `settings`, `features/hooks`, `features/mcp-servers`,
/// `features/skills-plugins-marketplaces`) loads `.grok/config.toml`, `.grok/hooks`,
/// `.grok/skills`, and `.grok/plugins`, project `.mcp.json`, Claude Code hooks from
/// `.claude/settings.json`, Cursor hooks from `.cursor/hooks.json`, and Claude Code skills,
/// agents, and other assets. Claude compatibility is documented without a file list, so every
/// Claude path stays listed, and `.cursorrules` stays with the rest of Cursor's files.
const GROK_PROJECT_PATHS: &[ProviderConfigurationPath] = &[
    ProviderConfigurationPath::ClaudeSettings,
    ProviderConfigurationPath::ClaudeLocalSettings,
    ProviderConfigurationPath::ProjectMcp,
    ProviderConfigurationPath::CursorRules,
    ProviderConfigurationPath::ClaudeSkills,
    ProviderConfigurationPath::ClaudeAgents,
    ProviderConfigurationPath::ClaudeCommands,
    ProviderConfigurationPath::Cursor,
    ProviderConfigurationPath::Grok,
];

/// Reads the version and refuses one the driver does not support.
fn probe_supported_about<'a>(
    executable: &'a Path,
    working_directory: &'a Path,
    environment: BTreeMap<String, String>,
) -> AcpProbeFuture<'a> {
    Box::pin(async move {
        let about = probe_grok_about(executable, working_directory, environment).await?;
        ensure_supported_grok_version(&about.version)?;
        Ok(about)
    })
}

/// What a turn used, from the `_meta` of Grok's `session/prompt` result. A cancelled turn
/// carries it too.
///
/// `inputTokens` counts cached reads and writes, which Ganbaru keeps apart. `totalTokens` is how
/// much of the context window the session fills after the turn.
pub fn grok_prompt_usage(
    result: &Value,
    context_limit: Option<u64>,
) -> Option<ThreadUsageUpdatedEvent> {
    let metadata = result.get("_meta")?;
    let count = |name: &str| metadata.get(name).and_then(Value::as_u64);
    let input = count("inputTokens")?;
    let output = count("outputTokens")?;
    let cached = count("cachedReadTokens").unwrap_or_default();
    let written = metadata
        .pointer("/usage/cacheCreationTokens")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    Some(ThreadUsageUpdatedEvent {
        input_tokens: Some(input.saturating_sub(cached).saturating_sub(written)),
        output_tokens: Some(output),
        cached_input_tokens: Some(cached),
        cache_write_input_tokens: Some(written),
        context_tokens: count("totalTokens"),
        context_limit,
        cost: None,
        count_scope: Some(UsageCountScope::Turn),
    })
}

/// The Grok home a launch names: the private home Ganbaru owns when one is set, otherwise the
/// configured provider home.
pub fn grok_home_setting(configuration: &ProviderInstanceConfig) -> Option<&str> {
    configuration
        .private_home
        .as_deref()
        .or(configuration.provider_home.as_deref())
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

/// Points the launch environment at the Grok home the configuration names, if any.
pub fn insert_grok_home(
    configuration: &ProviderInstanceConfig,
    environment: &mut BTreeMap<String, String>,
) -> ChatResult<()> {
    let Some(home) = grok_home_setting(configuration) else {
        return Ok(());
    };
    let path = Path::new(home);
    if !path.is_absolute() || path.components().any(|part| part == Component::ParentDir) {
        return Err(ChatError::validation(
            "providerHome",
            "xAI home must be an absolute path",
        ));
    }
    environment.insert("GROK_HOME".to_string(), home.to_string());
    Ok(())
}

/// Names the Grok account and home whose native sessions an instance can resume.
pub fn grok_continuation_group(
    configuration: &ProviderInstanceConfig,
    _settings: &AcpProviderSettings,
    account_identity: Option<&str>,
) -> ChatResult<ContinuationGroupId> {
    let mut digest = Sha256::new();
    digest.update(b"ganbaru-chat-grok-account-v1\0");
    if let Some(home) = grok_home_setting(configuration) {
        digest.update(home.as_bytes());
    }
    digest.update(b"\0");
    digest.update(account_identity.unwrap_or("default").as_bytes());
    ContinuationGroupId::new(format!("grok-account-{:x}", digest.finalize()))
        .map_err(|_| protocol_error("continuation identity"))
}

/// Creates the private Grok home of an API key launch, readable only by this user, since Grok
/// keeps its sessions there.
fn create_private_home(home: &Path) -> ChatResult<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(home).map_err(|error| {
        ChatError::new(
            ChatErrorCode::ConfigurationInvalid,
            format!("xAI private home could not be created: {}", error.kind()),
            true,
        )
    })
}

pub async fn probe_grok_about(
    executable: &Path,
    working_directory: &Path,
    environment: BTreeMap<String, String>,
) -> ChatResult<AcpProviderAbout> {
    let output = run_bounded_command(BoundedCommand {
        executable,
        arguments: &["--version"],
        working_directory,
        environment: &environment,
        output_limit_bytes: VERSION_OUTPUT_LIMIT_BYTES,
        timeout: ABOUT_TIMEOUT,
    })
    .await
    .map_err(|failure| match failure {
        BoundedCommandFailure::Unavailable => grok_executable_missing_error(),
        BoundedCommandFailure::TimedOut => {
            ChatError::new(ChatErrorCode::Timeout, "xAI version probe timed out", true)
        }
        BoundedCommandFailure::Oversized => protocol_error("xAI version output"),
    })?;
    if !output.successful {
        return Err(ChatError::new(
            ChatErrorCode::UnsupportedVersion,
            "xAI did not report a supported version",
            true,
        ));
    }
    let combined = format!(
        "{} {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let version = reported_grok_version(&combined).ok_or_else(|| protocol_error("xAI version"))?;
    Ok(AcpProviderAbout {
        version: version.to_string(),
        account_label: None,
        authenticated: None,
    })
}

/// The version in `--version` output: the word after the program's own name, or the bare dated
/// build the legacy agent CLI prints. A number under another name belongs to another program,
/// because the CLI is also installed under names that other programs use.
pub(crate) fn reported_grok_version(output: &str) -> Option<&str> {
    let mut words = output.split_whitespace();
    let first = words.next()?;
    let version = if first == "grok" {
        words.next()?
    } else if matches!(GrokVersion::parse_version(first), Ok(GrokVersion::Dated(_))) {
        first
    } else {
        return None;
    };
    let version = version.trim_matches(|character: char| {
        !character.is_ascii_alphanumeric() && character != '.' && character != '-'
    });
    (version.contains(|character: char| character.is_ascii_digit()) && version.len() <= 128)
        .then_some(version)
}

/// Where the Grok `version` falls in `GROK_COMPATIBILITY`, refusing one below the minimum or at
/// or above the ceiling, with the command that brings an older build into the range.
pub fn ensure_supported_grok_version(version: &str) -> ChatResult<ProviderVersionAdmission> {
    let admission = admit_version::<GrokVersion>(&GROK_COMPATIBILITY, version)?;
    if admits_sessions(admission) {
        return Ok(admission);
    }
    let minimum = GROK_COMPATIBILITY.minimum;
    let message = if admission == ProviderVersionAdmission::BelowMinimum {
        let command = unified_update_command(version).unwrap_or("grok update");
        format!("xAI {version} is too old; run `{command}` to get {minimum} or later")
    } else {
        format!(
            "xAI {version} is unsupported; Ganbaru supports versions from {minimum} and below {}",
            GROK_COMPATIBILITY.ceiling_exclusive.unwrap_or_default()
        )
    };
    Err(version_refusal(admission, version, message, true))
}

/// Starts Grok over ACP, without its file, command, and web tools in an organizational
/// conversation.
pub fn spawn_grok_connection_process(
    configuration: &ProviderInstanceConfig,
    folder: AcpLaunchFolder<'_>,
) -> ChatResult<crate::process::ProviderProcessHandle> {
    let conversation = organizational_conversation(
        GROK_PROFILE.family.display_name,
        configuration.internal_mcp.as_ref(),
    )?;
    let mut environment = process_environment_for(configuration, &GROK_PROFILE)?;
    environment.insert("GROK_OAUTH2_REFERRER".to_string(), "ganbaru".to_string());
    if conversation.is_some() {
        environment.extend(
            GROK_CONVERSATION_ENVIRONMENT
                .iter()
                .map(|(name, value)| ((*name).to_string(), (*value).to_string())),
        );
    }
    if let Some(home) = configuration
        .private_home
        .as_deref()
        .map(str::trim)
        .filter(|home| !home.is_empty())
    {
        create_private_home(Path::new(home))?;
    }
    let executable = resolve_executable(&configuration.executable, &environment)
        .map_err(|_| grok_executable_missing_error())?;
    spawn_provider_process(ProviderProcessConfig {
        executable,
        arguments: grok_launch_arguments(&configuration.launch_arguments, conversation)?,
        working_directory: folder.path.to_path_buf(),
        environment,
        stderr_limit_bytes: ACP_STDERR_LIMIT_BYTES,
        purpose: crate::process::ProviderProcessPurpose::Session,
        provider_instance_label: Some(configuration.label.clone()),
    })
}

/// The Grok command that serves ACP on standard input and output, after any global switch.
const GROK_COMMAND_ARGUMENTS: [&str; 2] = ["agent", "stdio"];

/// Switches every launch sets: no update may replace the program during a session, and the
/// permission mode of the person's own settings never answers for them.
const GROK_LAUNCH_SWITCHES: [&str; 3] = ["--no-auto-update", "--permission-mode", "default"];

/// Tools an organizational conversation may not use. A deny rule wins over every allow rule and
/// permission mode, and `Edit` also covers deletion.
const GROK_CONVERSATION_DENIED_TOOLS: [&str; 7] = [
    "Bash",
    "Edit",
    "Write",
    "Read",
    "Grep",
    "WebFetch",
    "WebSearch",
];

/// Environment of an organizational conversation: no page fetches or telemetry, none of the
/// subagents and workflows that run tools of their own, and none of the hooks and MCP servers
/// Grok imports from other agents' homes.
const GROK_CONVERSATION_ENVIRONMENT: &[(&str, &str)] = &[
    ("GROK_WEB_FETCH", "0"),
    ("GROK_TELEMETRY_ENABLED", "0"),
    ("GROK_SUBAGENTS", "0"),
    ("GROK_WORKFLOWS", "0"),
    ("GROK_CLAUDE_HOOKS_ENABLED", "0"),
    ("GROK_CLAUDE_MCPS_ENABLED", "0"),
    ("GROK_CURSOR_HOOKS_ENABLED", "0"),
    ("GROK_CURSOR_MCPS_ENABLED", "0"),
];

/// The switches of an organizational conversation: deny rules for Grok's own tools, and allow
/// rules for the host tools Ganbaru pre-approves, which may only name tools of its own server.
fn grok_conversation_switches(server: &ProviderInternalMcpConfig) -> ChatResult<Vec<String>> {
    let mut switches = vec!["--disable-web-search".to_string()];
    for tool in GROK_CONVERSATION_DENIED_TOOLS {
        switches.extend(["--deny".to_string(), tool.to_string()]);
    }
    for name in pre_approved_tool_names(GROK_PROFILE.family.display_name, server)? {
        switches.extend([
            "--allow".to_string(),
            format!("MCPTool({}__{name})", server.name),
        ]);
    }
    Ok(switches)
}

/// Arguments Ganbaru sets itself or that would change who the agent talks to.
const GROK_RESERVED_ARGUMENTS: &[&str] = &[
    // The command and its transport.
    "agent",
    "stdio",
    "--leader",
    "--no-leader",
    "--leader-socket",
    "--grok-ws-origin",
    "--grok-ws-url",
    // Credentials, sign-in, and endpoints.
    "--api-key",
    "--oauth",
    "--reauth",
    "----reauthenticate",
    "--cli-chat-proxy-base-url",
    "--xai-api-base-url",
    // Approvals.
    "--always-approve",
    "--yolo",
    "--permission-mode",
    "--allow",
    "--allowedtools",
    "--allowed-tools",
    // Updates.
    "--no-auto-update",
];

/// The configured arguments, the switches every launch sets, those of an organizational
/// `conversation`, and the command, which global switches must precede.
pub fn grok_launch_arguments(
    configured: &[String],
    conversation: Option<&ProviderInternalMcpConfig>,
) -> ChatResult<Vec<String>> {
    if configured.iter().any(|argument| {
        let normalized = argument.trim().to_ascii_lowercase();
        let name = normalized.split('=').next().unwrap_or_default();
        argument.contains('\0') || GROK_RESERVED_ARGUMENTS.contains(&name)
    }) {
        return Err(ChatError::validation(
            "launchArguments",
            "xAI launch arguments cannot override the ACP transport, credentials, or approvals",
        ));
    }
    let mut arguments = configured.to_vec();
    arguments.extend(GROK_LAUNCH_SWITCHES.map(str::to_string));
    if let Some(server) = conversation {
        arguments.extend(grok_conversation_switches(server)?);
    }
    arguments.extend(GROK_COMMAND_ARGUMENTS.map(str::to_string));
    Ok(arguments)
}

fn grok_executable_missing_error() -> ChatError {
    ChatError::new(
        ChatErrorCode::ExecutableMissing,
        "xAI executable is unavailable",
        true,
    )
}

#[derive(Clone, Debug)]
pub struct XaiQuestion {
    pub id: String,
    pub question: String,
    pub options: Vec<(String, String)>,
    pub multiple: bool,
}

pub fn parse_xai_question(params: &Value) -> ChatResult<(ParsedQuestion, Vec<XaiQuestion>)> {
    let object = object(params)?;
    let object = if object.get("method").and_then(Value::as_str).is_some() {
        object
            .get("params")
            .and_then(Value::as_object)
            .ok_or_else(|| protocol_error("xAI question parameters"))?
    } else {
        object
    };
    let tool_call_id = text(object, "toolCallId")
        .and_then(tool_call_identifier)
        .ok_or_else(|| protocol_error("xAI question tool call ID"))?;
    text(object, "sessionId")
        .filter(|value| is_valid_identifier(value, 512))
        .ok_or_else(|| protocol_error("xAI question session ID"))?;
    text(object, "mode")
        .filter(|value| matches!(*value, "default" | "plan"))
        .ok_or_else(|| protocol_error("xAI question mode"))?;
    let provider_request_id = ProviderRequestId::new(tool_call_id)
        .map_err(|_| protocol_error("xAI question request ID"))?;
    let raw_questions = object
        .get("questions")
        .and_then(Value::as_array)
        .ok_or_else(|| protocol_error("xAI questions"))?;
    if raw_questions.is_empty() || raw_questions.len() > 16 {
        return Err(protocol_error("xAI questions"));
    }
    let mut canonical = Vec::new();
    let mut pending = Vec::new();
    let mut question_ids = BTreeSet::new();
    for raw in raw_questions {
        let raw = raw
            .as_object()
            .ok_or_else(|| protocol_error("xAI question"))?;
        let question = text(raw, "question")
            .filter(|value| is_valid_display_text(value, MAX_PROTOCOL_TEXT_BYTES))
            .ok_or_else(|| protocol_error("xAI question text"))?;
        let id = text(raw, "id")
            .filter(|value| is_valid_identifier(value, 256))
            .unwrap_or(question)
            .to_string();
        if !question_ids.insert(id.clone()) {
            return Err(protocol_error("duplicate xAI question ID"));
        }
        let raw_options = raw
            .get("options")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if raw_options.len() > 64 {
            return Err(protocol_error("xAI question options"));
        }
        let mut options = Vec::new();
        let mut canonical_options = Vec::new();
        let mut option_ids = BTreeSet::new();
        for option in raw_options {
            let option = option
                .as_object()
                .ok_or_else(|| protocol_error("xAI question option"))?;
            let label = text(option, "label")
                .filter(|value| is_valid_display_text(value, 512))
                .ok_or_else(|| protocol_error("xAI question option label"))?;
            let option_id = text(option, "id")
                .filter(|value| is_valid_identifier(value, 256))
                .unwrap_or(label)
                .to_string();
            if !option_ids.insert(option_id.clone()) {
                return Err(protocol_error("duplicate xAI question option ID"));
            }
            options.push((option_id.clone(), label.to_string()));
            canonical_options.push(UserInputOption {
                id: option_id,
                label: bounded_text(label, 512),
                description: text(option, "description").map(|value| bounded_text(value, 512)),
            });
        }
        let multiple = raw
            .get("multiSelect")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        canonical.push(UserInputQuestion {
            id: id.clone(),
            header: Some("Question".to_string()),
            question: bounded_text(question, MAX_PROTOCOL_TEXT_BYTES),
            options: canonical_options,
            multiple,
            free_form_allowed: true,
            required: true,
        });
        pending.push(XaiQuestion {
            id,
            question: question.to_string(),
            options,
            multiple,
        });
    }
    Ok((
        ParsedQuestion {
            provider_request_id: provider_request_id.clone(),
            request: UserInputRequestedEvent {
                request_id: provider_request_id,
                questions: canonical,
            },
        },
        pending,
    ))
}

pub fn resolve_xai_question_result(
    questions: &[XaiQuestion],
    answers: &[UserInputAnswer],
) -> ChatResult<Value> {
    let mut by_id = BTreeMap::new();
    for answer in answers {
        if by_id.insert(answer.question_id.as_str(), answer).is_some() {
            return Err(ChatError::validation(
                "answers",
                "xAI question answers must have unique question IDs",
            ));
        }
    }
    let mut result = Map::new();
    for question in questions {
        let answer = by_id.get(question.id.as_str()).ok_or_else(|| {
            ChatError::validation("answers", "xAI requires an answer for every question")
        })?;
        if !question.multiple && answer.selected_option_ids.len() > 1 {
            return Err(ChatError::validation(
                "answers",
                "xAI question allows only one option",
            ));
        }
        let labels = answer
            .selected_option_ids
            .iter()
            .map(|id| {
                question
                    .options
                    .iter()
                    .find(|(option_id, _)| option_id == id)
                    .map(|(_, label)| label.clone())
                    .ok_or_else(|| {
                        ChatError::validation(
                            "answers",
                            "xAI answer contains an option the provider did not offer",
                        )
                    })
            })
            .collect::<ChatResult<Vec<_>>>()?;
        let mut values = labels;
        if let Some(text) = answer
            .free_form_text
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
        {
            values.push(bounded_text(text, MAX_PROTOCOL_TEXT_BYTES));
        }
        if values.is_empty() {
            return Err(ChatError::validation(
                "answers",
                "xAI answer cannot be empty",
            ));
        }
        result.insert(
            question.question.clone(),
            Value::Array(values.into_iter().map(Value::String).collect()),
        );
    }
    Ok(json!({ "outcome": "accepted", "answers": result }))
}
