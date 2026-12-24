//! Claude provider compatibility and behavior tests.

use super::home::*;
use super::normalizer::{ClaudeEventNormalizer, ClaudeRouteState};
use super::protocol::*;
use super::session::{PendingClaudeRequestKind, route_control_request};
use super::support::diagnostic_confirms_resume_not_found;
use crate::events::{CanonicalEvent, CanonicalRuntimeEvent};
use crate::models::*;
#[cfg(unix)]
use crate::package_cli::PackageExecutable;
use crate::{DriverCancellation, DriverFuture, DriverOperationContext, ProviderEventSink};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{
    Mutex,
    atomic::{AtomicU64, Ordering},
};
use std::time::{Duration, Instant};

mod approvals;
mod init_gate;
mod instructions;
mod limits;
mod live_options;
mod organizational;
mod streams;
mod transport;
mod turns;
mod usage;

static NEXT_TEST_DIRECTORY: AtomicU64 = AtomicU64::new(1);

pub(super) struct TestDirectory(PathBuf);

impl TestDirectory {
    pub(super) fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "ganbaru-claude-{label}-{}-{}",
            std::process::id(),
            NEXT_TEST_DIRECTORY.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    pub(super) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Default)]
pub(super) struct RecordingSink {
    events: Mutex<Vec<CanonicalRuntimeEvent>>,
}

impl RecordingSink {
    pub(super) fn events(&self) -> Vec<CanonicalRuntimeEvent> {
        self.events.lock().unwrap().clone()
    }
}

impl ProviderEventSink for RecordingSink {
    fn emit<'a>(&'a self, event: CanonicalRuntimeEvent) -> DriverFuture<'a, ()> {
        Box::pin(async move {
            self.events.lock().unwrap().push(event);
            Ok(())
        })
    }
}

pub(super) fn context(operation_id: &str) -> DriverOperationContext {
    DriverOperationContext {
        operation_id: operation_id.to_string(),
        deadline: Instant::now() + Duration::from_secs(2),
        cancellation: DriverCancellation::default(),
    }
}

#[test]
fn initialize_commands_become_bounded_slash_catalog_entries() {
    let entries = prompt_catalog(&[
        ClaudeCommand {
            name: "compact".to_string(),
            description: Some("Compact context".to_string()),
            argument_hint: Some("[focus]".to_string()),
        },
        ClaudeCommand {
            name: "/compact".to_string(),
            description: Some("Duplicate".to_string()),
            argument_hint: None,
        },
    ]);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].value, "/compact");
    assert_eq!(entries[0].argument_hint.as_deref(), Some("[focus]"));
}

#[test]
fn slash_command_message_is_bounded_and_uses_sdk_user_input_shape() {
    let message = build_slash_command_message("/compact").unwrap();
    assert_eq!(
        message
            .pointer("/message/content/0/text")
            .and_then(Value::as_str),
        Some("/compact")
    );
    assert!(build_slash_command_message("compact").is_err());
    assert!(build_slash_command_message("/compact\nnext").is_err());
}

#[test]
fn compact_boundary_is_a_thread_level_activity() {
    let normalizer = ClaudeEventNormalizer::new(
        ProviderInstanceId::new("claude-instance-1".to_string()).unwrap(),
        ChatThreadId::new("thread-1".to_string()).unwrap(),
        ProviderSessionId::new("session-1".to_string()).unwrap(),
    );
    let mut state = route_state();
    state.active_chat_turn_id = Some(ChatTurnId::new("turn-1".to_string()).unwrap());
    let events = normalizer
        .normalize_message(
            &mut state,
            json!({
                "type": "system",
                "subtype": "compact_boundary",
                "compact_metadata": { "trigger": "manual" }
            }),
        )
        .unwrap();
    assert_eq!(events.len(), 1);
    assert!(events[0].turn_id.is_none());
    let CanonicalEvent::ItemCompleted(item) = &events[0].event else {
        panic!("expected completed compaction item");
    };
    assert_eq!(item.kind, CanonicalItemKind::ContextCompaction);
}

/// An empty user settings allowlist for organizational launches.
pub(super) fn no_user_settings() -> &'static serde_json::Map<String, Value> {
    static EMPTY: std::sync::LazyLock<serde_json::Map<String, Value>> =
        std::sync::LazyLock::new(serde_json::Map::new);
    &EMPTY
}

pub(super) fn modes(
    safety_mode: SafetyMode,
    interaction_mode: InteractionMode,
) -> TurnModeSnapshot {
    TurnModeSnapshot {
        safety_mode,
        interaction_mode,
    }
}

pub(super) fn configuration(home: &Path) -> ProviderInstanceConfig {
    serde_json::from_value(json!({
        "schemaVersion": 1,
        "instanceId": "claude-instance-1",
        "familyId": "claude",
        "label": "Claude",
        "enabled": true,
        "executable": "claude",
        "providerHome": home,
        "launchArguments": [],
        "environment": {},
        "credentialReferences": {},
        "providerConfig": {
            "schemaVersion": 1,
            "value": {}
        }
    }))
    .unwrap()
}

pub(super) fn route_state() -> ClaudeRouteState {
    ClaudeRouteState::new(
        modes(SafetyMode::AskForApproval, InteractionMode::Build),
        None,
        ClaudeResumeCursor {
            session_uuid: "11111111-1111-4111-8111-111111111111".to_string(),
            last_assistant_uuid: None,
            turn_count: 0,
        },
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CompatibilityMatrix {
    minimum_claude_code_version: String,
    installed_local_version_supported: bool,
    required_cases: CompatibilityCases,
    decision: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CompatibilityCases {
    partial_messages: bool,
    session_uuid: bool,
    resume: bool,
    approval_callback: bool,
    structured_questions: bool,
    interrupt: bool,
    model_change: bool,
    native_plan: bool,
}

#[test]
fn compatibility_matrix_selects_native_transport_only_for_complete_protocol() {
    let matrix: CompatibilityMatrix =
        serde_json::from_str(include_str!("fixtures/compatibility-matrix.json")).unwrap();
    assert!(
        ensure_supported_version(parse_version(&matrix.minimum_claude_code_version).unwrap())
            .is_ok()
    );
    assert!(matrix.required_cases.partial_messages);
    assert!(matrix.required_cases.session_uuid);
    assert!(matrix.required_cases.resume);
    assert!(matrix.required_cases.approval_callback);
    assert!(matrix.required_cases.structured_questions);
    assert!(matrix.required_cases.interrupt);
    assert!(matrix.required_cases.model_change);
    assert!(matrix.required_cases.native_plan);
    assert_eq!(matrix.decision, "native_rust_stdio");
    assert!(!matrix.installed_local_version_supported);
    assert!(ensure_supported_version(parse_version("1.0.92").unwrap()).is_err());
}

#[test]
fn native_model_metadata_resolves_names_and_supported_effort_levels() {
    let models: Vec<ClaudeModel> = serde_json::from_value(json!([{
        "value": "default",
        "resolvedModel": "claude-opus-4-8",
        "displayName": "Default (recommended)",
        "description": "Use the default model (currently Opus 4.8)",
        "supportsEffort": true,
        "supportedEffortLevels": ["low", "medium", "high", "xhigh", "max"],
        "supportsFastMode": true
    }, {
        "value": "sonnet",
        "resolvedModel": "claude-sonnet-5",
        "displayName": "Sonnet",
        "description": "Sonnet 5 · Efficient for routine tasks",
        "supportsEffort": true,
        "supportedEffortLevels": ["low", "medium", "high", "xhigh", "max"]
    }, {
        "value": "haiku",
        "resolvedModel": "claude-haiku-4-5-20251001",
        "displayName": "Haiku",
        "description": "Haiku 4.5 · Fastest for quick answers",
        "supportsEffort": false,
        "supportedEffortLevels": []
    }]))
    .unwrap();

    let models = provider_models(models).unwrap();

    assert_eq!(models[0].id.as_str(), "claude-opus-4-8");
    assert_eq!(models[0].display_name, "Opus 4.8");
    assert_eq!(models[1].display_name, "Sonnet 5");
    assert_eq!(models[2].display_name, "Haiku 4.5");
    let ModelOptionDefinition::Choice {
        options,
        default_value,
        ..
    } = &models[0].options[0]
    else {
        panic!("Claude effort metadata must remain a choice");
    };
    assert_eq!(
        options
            .iter()
            .map(|option| option.value.as_str())
            .collect::<Vec<_>>(),
        vec!["low", "medium", "high", "xhigh", "max"]
    );
    assert_eq!(default_value.as_deref(), Some("high"));
    assert!(matches!(
        models[0].options.get(1),
        Some(ModelOptionDefinition::Boolean {
            key,
            default_value: Some(false),
            ..
        }) if key == "fastMode"
    ));
    assert_eq!(models[1].options.len(), 1);
    assert!(models[2].options.is_empty());
}

#[test]
fn native_model_routes_keep_distinct_capabilities_despite_matching_labels() {
    let input: Vec<ClaudeModel> = serde_json::from_value(json!([{
        "value": "opus",
        "displayName": "Opus 9",
        "supportsFastMode": true
    }, {
        "value": "claude-opus-9",
        "displayName": "Opus 9"
    }]))
    .unwrap();
    let models = provider_models(input).unwrap();

    assert_eq!(
        models
            .iter()
            .map(|model| model.id.as_str())
            .collect::<Vec<_>>(),
        ["opus", "claude-opus-9"]
    );
    let fast_modes = models
        .iter()
        .map(|model| {
            model.options.iter().any(|option| {
                matches!(option, ModelOptionDefinition::Boolean { key, .. } if key == "fastMode")
            })
        })
        .collect::<Vec<_>>();
    assert_eq!(fast_modes, [true, false]);
}

#[test]
fn the_default_route_is_listed_only_as_the_model_it_runs() {
    let input = |resolved: &str| -> Vec<ClaudeModel> {
        serde_json::from_value(json!([{
            "value": "default",
            "resolvedModel": resolved,
            "displayName": "Default (recommended)",
            "description": "Opus 9 · Best for everyday, complex tasks",
            "supportsEffort": true,
            "supportedEffortLevels": ["low", "high"]
        }, {
            "value": "opus",
            "resolvedModel": "claude-opus-9",
            "displayName": "Opus 9"
        }]))
        .unwrap()
    };
    let ids = |models: Vec<ProviderModel>| {
        models
            .into_iter()
            .map(|model| (model.id.as_str().to_string(), model.display_name))
            .collect::<Vec<_>>()
    };

    let shared = provider_models(input("claude-opus-9")).unwrap();
    assert_eq!(ids(shared), [("opus".to_string(), "Opus 9".to_string())]);

    for long_context in ["claude-opus-9[1m]", "claude-opus-10[1m]"] {
        let models = provider_models(input(long_context)).unwrap();
        assert_eq!(ids(models), [("opus".to_string(), "Opus 9".to_string())]);
    }

    let distinct = provider_models(input("claude-opus-10")).unwrap();
    assert_eq!(distinct[0].options.len(), 1);
    assert_eq!(
        ids(distinct),
        [
            ("claude-opus-10".to_string(), "Opus 10".to_string()),
            ("opus".to_string(), "Opus 9".to_string()),
        ]
    );
}

#[test]
fn fast_mode_selection_accepts_only_boolean_values() {
    assert_eq!(
        selected_fast_mode(&[ModelOptionSelection {
            key: "fastMode".to_string(),
            value: ModelOptionValue::Boolean(true),
        }])
        .unwrap(),
        Some(true)
    );
    assert!(
        selected_fast_mode(&[ModelOptionSelection {
            key: "fastMode".to_string(),
            value: ModelOptionValue::Choice("fast".to_string()),
        }])
        .is_err()
    );
}

#[test]
fn launch_arguments_preserve_native_safety_and_resume_semantics() {
    assert_eq!(
        permission_mode(modes(SafetyMode::AskForApproval, InteractionMode::Build)),
        Some("acceptEdits")
    );
    assert_eq!(
        permission_mode(modes(SafetyMode::ApproveForMe, InteractionMode::Build)),
        Some("auto")
    );
    assert_eq!(
        permission_mode(modes(SafetyMode::Custom, InteractionMode::Build)),
        None
    );

    let fresh = launch_arguments(
        Vec::new(),
        &[],
        ClaudeLaunchOptions {
            fresh_session_uuid: Some("11111111-1111-4111-8111-111111111111"),
            resume_session_uuid: None,
            last_assistant_uuid: None,
            model: Some(&ModelId::new("claude-opus-4-8".to_string()).unwrap()),
            effort: Some("high"),
            fast_mode: Some(true),
            modes: modes(SafetyMode::FullAccess, InteractionMode::Build),
            project_configuration: ProjectConfigurationAccess::Trusted,
            internal_mcp: None,
            organizational: None,
            system_prompt: None,
            cli_version: None,
        },
    )
    .unwrap();
    assert!(
        fresh
            .windows(2)
            .any(|pair| pair == ["--session-id", "11111111-1111-4111-8111-111111111111"])
    );
    assert!(
        fresh
            .windows(2)
            .any(|pair| pair == ["--permission-mode", "bypassPermissions"])
    );
    assert!(
        fresh
            .iter()
            .any(|value| value == "--allow-dangerously-skip-permissions")
    );
    assert!(fresh.windows(2).any(|pair| pair == ["--effort", "high"]));
    assert!(
        fresh
            .windows(2)
            .any(|pair| pair == ["--settings", r#"{"fastMode":true}"#])
    );

    let custom = launch_arguments(
        Vec::new(),
        &[],
        ClaudeLaunchOptions {
            fresh_session_uuid: Some("33333333-3333-4333-8333-333333333333"),
            resume_session_uuid: None,
            last_assistant_uuid: None,
            model: None,
            effort: None,
            fast_mode: None,
            modes: modes(SafetyMode::Custom, InteractionMode::Build),
            project_configuration: ProjectConfigurationAccess::Trusted,
            internal_mcp: None,
            organizational: None,
            system_prompt: None,
            cli_version: None,
        },
    )
    .unwrap();
    assert!(
        !custom
            .iter()
            .any(|argument| argument == "--permission-mode")
    );

    let resumed = launch_arguments(
        Vec::new(),
        &[],
        ClaudeLaunchOptions {
            fresh_session_uuid: None,
            resume_session_uuid: Some("11111111-1111-4111-8111-111111111111"),
            last_assistant_uuid: Some("22222222-2222-4222-8222-222222222222"),
            model: None,
            effort: None,
            fast_mode: None,
            modes: modes(SafetyMode::AskForApproval, InteractionMode::Plan),
            project_configuration: ProjectConfigurationAccess::Trusted,
            internal_mcp: None,
            organizational: None,
            system_prompt: None,
            cli_version: None,
        },
    )
    .unwrap();
    assert!(
        resumed
            .windows(2)
            .any(|pair| pair == ["--resume", "11111111-1111-4111-8111-111111111111"])
    );
    assert!(resumed.windows(2).any(|pair| pair
        == [
            "--resume-session-at",
            "22222222-2222-4222-8222-222222222222"
        ]));
    assert!(
        resumed
            .windows(2)
            .any(|pair| pair == ["--permission-mode", "plan"])
    );
}

#[test]
fn claude_launch_arguments_restrict_project_setting_sources() {
    let launch = |project_configuration| {
        launch_arguments(
            Vec::new(),
            &[],
            ClaudeLaunchOptions {
                fresh_session_uuid: None,
                resume_session_uuid: None,
                last_assistant_uuid: None,
                model: None,
                effort: None,
                fast_mode: Some(false),
                modes: modes(SafetyMode::AskForApproval, InteractionMode::Build),
                project_configuration,
                internal_mcp: None,
                organizational: None,
                system_prompt: None,
                cli_version: None,
            },
        )
        .unwrap()
    };
    let untrusted = launch(ProjectConfigurationAccess::Restricted);
    assert!(
        untrusted
            .windows(2)
            .any(|pair| pair == ["--setting-sources", "user"])
    );
    assert!(
        !untrusted
            .iter()
            .any(|argument| argument == "--strict-mcp-config"),
        "the user's own MCP servers stay available"
    );
    assert_eq!(
        untrusted
            .iter()
            .filter(|argument| *argument == "--settings")
            .count(),
        1
    );

    let trusted = launch(ProjectConfigurationAccess::Trusted);
    assert!(
        !trusted
            .iter()
            .any(|argument| argument == "--setting-sources" || argument == "--strict-mcp-config")
    );
}

#[test]
fn protected_transport_arguments_cannot_be_overridden() {
    for argument in [
        "--permission-mode=bypassPermissions",
        "--dangerously-skip-permissions",
        "--output-format=text",
        "--mcp-config",
        "--settings",
        "--continue",
        "-c",
        "-r",
        "--fork-session",
        "--session-id=11111111-1111-4111-8111-111111111111",
    ] {
        let error = launch_arguments(
            Vec::new(),
            &[argument.to_string()],
            ClaudeLaunchOptions {
                fresh_session_uuid: Some("11111111-1111-4111-8111-111111111111"),
                resume_session_uuid: None,
                last_assistant_uuid: None,
                model: None,
                effort: None,
                fast_mode: None,
                modes: modes(SafetyMode::AskForApproval, InteractionMode::Build),
                project_configuration: ProjectConfigurationAccess::Trusted,
                internal_mcp: None,
                organizational: None,
                system_prompt: None,
                cli_version: None,
            },
        )
        .unwrap_err();
        assert_eq!(error.code, ChatErrorCode::Validation, "{argument}");
    }
}

#[test]
fn continuation_group_changes_with_claude_config_directory() {
    let first = TestDirectory::new("home-first");
    let second = TestDirectory::new("home-second");
    let first_group = resolve_claude_home(&configuration(first.path()))
        .unwrap()
        .continuation_group()
        .unwrap();
    let second_group = resolve_claude_home(&configuration(second.path()))
        .unwrap()
        .continuation_group()
        .unwrap();
    assert_ne!(first_group, second_group);
}

#[cfg(unix)]
#[test]
fn direct_continuation_group_keeps_its_v1_digest() {
    use sha2::{Digest, Sha256};
    use std::os::unix::ffi::OsStrExt;

    let home = TestDirectory::new("home-v1");
    let home = resolve_claude_home(&configuration(home.path())).unwrap();
    let mut digest = Sha256::new();
    digest.update(b"ganbaru-chat-claude-config-v1\0");
    digest.update(home.config_directory.as_os_str().as_bytes());
    assert_eq!(
        home.continuation_group_with_authority(false)
            .unwrap()
            .as_str(),
        format!("claude-config-{:x}", digest.finalize()),
        "direct threads keep resuming across the organizational lockdown"
    );
}

#[test]
fn fixture_normalizes_partial_text_cursor_plan_usage_cost_and_completion() {
    let normalizer = ClaudeEventNormalizer::new(
        ProviderInstanceId::new("claude-instance-1".to_string()).unwrap(),
        ChatThreadId::new("thread-1".to_string()).unwrap(),
        ProviderSessionId::new("session-1".to_string()).unwrap(),
    );
    let mut state = route_state();
    state.active_chat_turn_id = Some(ChatTurnId::new("turn-1".to_string()).unwrap());
    let mut events = Vec::new();
    for line in include_str!("fixtures/compatibility.jsonl").lines() {
        let value: Value = serde_json::from_str(line).unwrap();
        if value.get("type").and_then(Value::as_str) != Some("control_request") {
            events.extend(normalizer.normalize_message(&mut state, value).unwrap());
        }
    }
    assert!(
        events
            .iter()
            .any(|event| matches!(event.event, CanonicalEvent::ContentDelta(_)))
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event.event, CanonicalEvent::PlanUpdated(_)))
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event.event, CanonicalEvent::McpStatus(_)))
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event.event, CanonicalEvent::ThreadUsageUpdated(_)))
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event.event, CanonicalEvent::TurnCompleted(_)))
    );
    assert_eq!(
        state.resume_cursor.last_assistant_uuid.as_deref(),
        Some("22222222-2222-4222-8222-222222222222")
    );
    assert_eq!(state.resume_cursor.turn_count, 1);
}

#[test]
fn approval_question_and_exit_plan_are_distinct_interactions() {
    let requests = include_str!("fixtures/compatibility.jsonl")
        .lines()
        .filter_map(|line| {
            let value: Value = serde_json::from_str(line).unwrap();
            (value.get("type").and_then(Value::as_str) == Some("control_request")).then_some(value)
        })
        .collect::<Vec<_>>();
    let mut routed = Vec::new();
    for value in requests {
        let id = value.get("request_id").and_then(Value::as_str).unwrap();
        let request = value.get("request").and_then(Value::as_object).unwrap();
        routed.push(route_control_request(id, request).unwrap());
    }
    assert!(matches!(
        routed[0].pending.as_ref().unwrap().kind,
        PendingClaudeRequestKind::Approval { .. }
    ));
    assert!(matches!(
        routed[1].pending.as_ref().unwrap().kind,
        PendingClaudeRequestKind::UserInput { .. }
    ));
    assert!(matches!(
        routed[1].event,
        CanonicalEvent::UserInputRequested(_)
    ));
    assert!(routed[2].pending.is_none());
    assert!(routed[2].immediate_response.is_some());
    assert!(matches!(
        routed[2].event,
        CanonicalEvent::ProposedPlanCompleted(_)
    ));

    let without_session_scope = route_control_request(
        "approval-once",
        json!({
            "subtype": "can_use_tool",
            "tool_name": "Bash",
            "input": { "command": "printf redacted" }
        })
        .as_object()
        .unwrap(),
    )
    .unwrap();
    let CanonicalEvent::RequestOpened(opened) = without_session_scope.event else {
        panic!("expected an approval request");
    };
    assert!(
        !opened
            .allowed_decisions
            .iter()
            .any(|option| option.decision_kind == ApprovalDecisionKind::AllowSession)
    );
}

#[test]
fn tool_input_completion_waits_for_the_correlated_tool_result() {
    let normalizer = ClaudeEventNormalizer::new(
        ProviderInstanceId::new("claude-instance-1".to_string()).unwrap(),
        ChatThreadId::new("thread-1".to_string()).unwrap(),
        ProviderSessionId::new("session-1".to_string()).unwrap(),
    );
    let mut state = route_state();
    state.active_chat_turn_id = Some(ChatTurnId::new("turn-1".to_string()).unwrap());
    let started = normalizer
        .normalize_message(
            &mut state,
            json!({
                "type": "stream_event",
                "event": {
                    "type": "content_block_start",
                    "index": 0,
                    "content_block": {
                        "type": "tool_use",
                        "id": "tool-bash",
                        "name": "Bash",
                        "input": {}
                    }
                }
            }),
        )
        .unwrap();
    let stopped = normalizer
        .normalize_message(
            &mut state,
            json!({
                "type": "stream_event",
                "event": { "type": "content_block_stop", "index": 0 }
            }),
        )
        .unwrap();
    let completed = normalizer
        .normalize_message(
            &mut state,
            json!({
                "type": "user",
                "message": {
                    "role": "user",
                    "content": [{
                        "type": "tool_result",
                        "tool_use_id": "tool-bash",
                        "content": "redacted output"
                    }]
                }
            }),
        )
        .unwrap();

    assert!(matches!(started[0].event, CanonicalEvent::ItemStarted(_)));
    assert!(stopped.is_empty());
    assert!(completed.iter().any(|event| matches!(
        &event.event,
        CanonicalEvent::ItemCompleted(item)
            if item.kind == CanonicalItemKind::CommandExecution
    )));
}

#[test]
fn web_search_completes_with_its_links_instead_of_command_output() {
    let normalizer = ClaudeEventNormalizer::new(
        ProviderInstanceId::new("claude-instance-1".to_string()).unwrap(),
        ChatThreadId::new("thread-1".to_string()).unwrap(),
        ProviderSessionId::new("session-1".to_string()).unwrap(),
    );
    let mut state = route_state();
    state.active_chat_turn_id = Some(ChatTurnId::new("turn-1".to_string()).unwrap());
    let mut normalize = |message: Value| normalizer.normalize_message(&mut state, message).unwrap();
    let started = normalize(json!({
        "type": "assistant",
        "message": {
            "id": "msg-1",
            "role": "assistant",
            "content": [{
                "type": "tool_use",
                "id": "tool-search",
                "name": "WebSearch",
                "input": { "query": "rust release", "mode": "standard" }
            }]
        }
    }));
    let completed = normalize(json!({
        "type": "user",
        "message": {
            "role": "user",
            "content": [{
                "type": "tool_result",
                "tool_use_id": "tool-search",
                "content": "Web search results for query: \"rust release\"\n\nLinks: [...]"
            }]
        },
        "tool_use_result": {
            "query": "rust release",
            "results": [
                { "tool_use_id": "srvtoolu_1", "content": [{ "title": "Rust 1.94.0", "url": "https://blog.rust-lang.org/2026/03/05/Rust-1.94.0" }] },
                "The latest release is 1.94.0."
            ],
            "searchCount": 1
        }
    }));

    let item = |events: &[CanonicalRuntimeEvent]| {
        events
            .iter()
            .find_map(|event| match &event.event {
                CanonicalEvent::ItemStarted(item) | CanonicalEvent::ItemCompleted(item)
                    if item.item_id == "tool-search" =>
                {
                    Some(item.clone())
                }
                _ => None,
            })
            .expect("search item")
    };
    let started = item(&started);
    assert_eq!(started.kind, CanonicalItemKind::WebSearch);
    assert_eq!(started.title.as_deref(), Some("rust release"));
    assert!(
        !completed
            .iter()
            .any(|event| matches!(event.event, CanonicalEvent::ContentDelta(_)))
    );
    let completed = item(&completed);
    assert_eq!(completed.status, ActivityStatus::Completed);
    assert_eq!(
        completed.safe_metadata.map(|metadata| metadata.value),
        Some(json!({
            "blockType": "tool_use",
            "toolName": "WebSearch",
            "toolInput": { "query": "rust release" },
            "webResult": {
                "links": [{ "url": "https://blog.rust-lang.org/2026/03/05/Rust-1.94.0", "title": "Rust 1.94.0" }]
            },
        }))
    );
}

#[test]
fn denied_web_fetch_keeps_the_reason_as_output() {
    let normalizer = ClaudeEventNormalizer::new(
        ProviderInstanceId::new("claude-instance-1".to_string()).unwrap(),
        ChatThreadId::new("thread-1".to_string()).unwrap(),
        ProviderSessionId::new("session-1".to_string()).unwrap(),
    );
    let mut state = route_state();
    state.active_chat_turn_id = Some(ChatTurnId::new("turn-1".to_string()).unwrap());
    let mut normalize = |message: Value| normalizer.normalize_message(&mut state, message).unwrap();
    normalize(json!({
        "type": "assistant",
        "message": {
            "id": "msg-1",
            "role": "assistant",
            "content": [{
                "type": "tool_use",
                "id": "tool-fetch",
                "name": "WebFetch",
                "input": { "url": "https://example.org", "prompt": "summarize" }
            }]
        }
    }));
    let completed = normalize(json!({
        "type": "user",
        "message": {
            "role": "user",
            "content": [{
                "type": "tool_result",
                "tool_use_id": "tool-fetch",
                "is_error": true,
                "content": "The person declined this request."
            }]
        },
        "tool_use_result": "Error: The person declined this request."
    }));

    assert!(completed.iter().any(|event| matches!(
        &event.event,
        CanonicalEvent::ContentDelta(delta) if delta.delta == "The person declined this request."
    )));
    let item = completed
        .iter()
        .find_map(|event| match &event.event {
            CanonicalEvent::ItemCompleted(item) => Some(item.clone()),
            _ => None,
        })
        .expect("fetch completion");
    assert_eq!(item.status, ActivityStatus::Failed);
    assert!(item.safe_metadata.is_none());
}

#[test]
fn streamed_tool_input_is_not_output_and_the_assistant_frame_names_the_command() {
    let normalizer = ClaudeEventNormalizer::new(
        ProviderInstanceId::new("claude-instance-1".to_string()).unwrap(),
        ChatThreadId::new("thread-1".to_string()).unwrap(),
        ProviderSessionId::new("session-1".to_string()).unwrap(),
    );
    let mut state = route_state();
    state.active_chat_turn_id = Some(ChatTurnId::new("turn-1".to_string()).unwrap());
    let mut normalize = |message: Value| normalizer.normalize_message(&mut state, message).unwrap();
    normalize(json!({
        "type": "stream_event",
        "event": {
            "type": "content_block_start",
            "index": 1,
            "content_block": { "type": "tool_use", "id": "tool-bash", "name": "Bash", "input": {} }
        }
    }));
    let streamed_input = normalize(json!({
        "type": "stream_event",
        "event": {
            "type": "content_block_delta",
            "index": 1,
            "delta": { "type": "input_json_delta", "partial_json": "{\"command\": \"echo 4\"" }
        }
    }));
    normalize(json!({
        "type": "stream_event",
        "event": { "type": "content_block_stop", "index": 1 }
    }));
    let assistant = normalize(json!({
        "type": "assistant",
        "message": {
            "id": "msg-1",
            "role": "assistant",
            "content": [{
                "type": "tool_use",
                "id": "tool-bash",
                "name": "Bash",
                "input": { "command": "echo 4", "description": "Print four", "timeout": 5 }
            }]
        }
    }));
    let result = normalize(json!({
        "type": "user",
        "message": {
            "role": "user",
            "content": [{ "type": "tool_result", "tool_use_id": "tool-bash", "content": "4" }]
        }
    }));

    assert!(streamed_input.is_empty());
    let update = assistant
        .iter()
        .find_map(|event| match &event.event {
            CanonicalEvent::ItemStarted(item) if item.item_id == "tool-bash" => Some(item),
            _ => None,
        })
        .expect("tool update");
    assert_eq!(update.kind, CanonicalItemKind::CommandExecution);
    assert_eq!(update.title.as_deref(), Some("echo 4"));
    assert_eq!(
        update
            .safe_metadata
            .as_ref()
            .map(|metadata| &metadata.value),
        Some(&json!({
            "blockType": "tool_use",
            "toolName": "Bash",
            "toolInput": { "command": "echo 4", "description": "Print four" },
        }))
    );
    let output = result
        .iter()
        .filter_map(|event| match &event.event {
            CanonicalEvent::ContentDelta(delta) => Some(delta.delta.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(output, ["4"]);
}

#[test]
fn resume_not_found_classifier_requires_session_specific_evidence() {
    assert!(diagnostic_confirms_resume_not_found(
        "Anthropic session 1111 was not found"
    ));
    assert!(!diagnostic_confirms_resume_not_found(
        "Executable was not found"
    ));
    assert!(!diagnostic_confirms_resume_not_found(
        "Session transport disconnected"
    ));
}

#[test]
fn separate_sessions_never_share_event_or_fallback_item_ids() {
    let mut event_ids = std::collections::BTreeSet::new();
    let mut item_ids = std::collections::BTreeSet::new();
    for session in ["session-a", "session-b"] {
        let normalizer = ClaudeEventNormalizer::new(
            ProviderInstanceId::new("claude-instance-1".to_string()).unwrap(),
            ChatThreadId::new("thread-1".to_string()).unwrap(),
            ProviderSessionId::new(session.to_string()).unwrap(),
        );
        let mut state = route_state();
        state.active_chat_turn_id = Some(ChatTurnId::new("turn-1".to_string()).unwrap());
        let mut session_items = std::collections::BTreeSet::new();
        for line in include_str!("fixtures/compatibility.jsonl").lines() {
            let value: Value = serde_json::from_str(line).unwrap();
            if value.get("type").and_then(Value::as_str) == Some("control_request") {
                continue;
            }
            for event in normalizer.normalize_message(&mut state, value).unwrap() {
                assert!(event_ids.insert(event.event_id.as_str().to_string()));
                if let CanonicalEvent::ContentDelta(delta) = &event.event {
                    session_items.insert(delta.item_id.clone());
                }
            }
        }
        assert!(!session_items.is_empty());
        assert!(session_items.iter().all(|item| !item_ids.contains(item)));
        item_ids.extend(session_items);
    }
}

#[test]
fn environment_forwards_proxy_and_ca_variables() {
    let host = BTreeMap::from([
        ("HTTPS_PROXY", "http://proxy.example:3128"),
        ("http_proxy", "http://proxy.example:3128"),
        ("NO_PROXY", "localhost"),
        ("NODE_EXTRA_CA_CERTS", "/etc/ssl/corporate.pem"),
        ("SSL_CERT_FILE", "/etc/ssl/cert.pem"),
        ("SHELL", "/bin/zsh"),
        ("USER", "someone"),
        ("TERM", "xterm-256color"),
        ("HTTP_PROXY", "http://bad\0proxy"),
    ]);
    let environment = inherited_environment(|name| host.get(name).map(|value| value.to_string()));
    for name in [
        "HTTPS_PROXY",
        "http_proxy",
        "NO_PROXY",
        "NODE_EXTRA_CA_CERTS",
        "SSL_CERT_FILE",
        "SHELL",
        "USER",
        "TERM",
    ] {
        assert_eq!(
            environment.get(name).map(String::as_str),
            host.get(name).copied(),
            "{name}"
        );
    }
    assert!(
        !environment.contains_key("HTTP_PROXY"),
        "a value with NUL is never forwarded"
    );
    assert!(
        !environment.contains_key("https_proxy"),
        "unset variables stay unset"
    );
}

#[test]
fn environment_excludes_host_session_variables() {
    let host = BTreeMap::from([
        ("CLAUDECODE", "1"),
        ("CLAUDE_CODE_ENTRYPOINT", "cli"),
        ("CLAUDE_CODE_SSE_PORT", "4242"),
        ("CLAUDE_CONFIG_DIR", "/elsewhere"),
        ("ANTHROPIC_API_KEY", "secret"),
        ("GANBARU_CHAT_MCP_TOKEN", "token"),
        ("SSH_AUTH_SOCK", "/tmp/agent"),
        ("TERM", "dumb"),
    ]);
    let environment = inherited_environment(|name| host.get(name).map(|value| value.to_string()));
    assert_eq!(
        environment.keys().map(String::as_str).collect::<Vec<_>>(),
        ["TERM"]
    );
}

/// Every variable is set on this host, so any credential the driver would pick up shows here.
#[test]
fn environment_never_gains_a_credential_the_person_did_not_configure() {
    let environment = inherited_environment(|_| Some("1".to_string()));
    for name in environment.keys() {
        assert!(
            !ganbaru_chat_contracts::secret_names::is_secret_like_environment_name(name),
            "{name}"
        );
    }
}

#[test]
fn unsupported_control_subtype_gets_error_response() {
    let request = json!({ "subtype": "elicitation", "mcp_server_name": "other" });
    let routed = route_control_request("ctrl-9", request.as_object().unwrap()).unwrap();
    assert!(routed.pending.is_none());
    assert!(matches!(&routed.event, CanonicalEvent::Unknown(unknown)
        if unknown.source_type == "claude/control/elicitation"));
    assert_eq!(
        routed.immediate_response,
        Some(json!({
            "type": "control_response",
            "response": {
                "subtype": "error",
                "request_id": "ctrl-9",
                "error": "Unsupported control request",
            },
        }))
    );
}

fn organizational_launch<'a>(
    scope: ProviderOrganizationalScope,
    user_settings: &'a serde_json::Map<String, Value>,
) -> ClaudeOrganizationalLaunch<'a> {
    ClaudeOrganizationalLaunch {
        internal_server_name: "ganbaru-chat",
        pre_approved_tools: &[],
        scope,
        commands_confined: false,
        user_settings,
    }
}

#[test]
fn launch_settings_merge_into_one_object_or_none() {
    assert_eq!(launch_settings(None, None), None);
    assert_eq!(
        launch_settings(Some(false), None).as_deref(),
        Some(r#"{"fastMode":false}"#)
    );
    assert_eq!(
        launch_settings(
            None,
            Some(organizational_launch(
                ProviderOrganizationalScope::Conversation,
                no_user_settings()
            ))
        )
        .as_deref(),
        Some(
            r#"{"permissions":{"blockReadsOutsideWorkingDirectories":true,"blockWritesOutsideWorkingDirectories":true,"ask":["WebSearch","WebFetch"]}}"#
        )
    );
    assert_eq!(
        launch_settings(
            Some(true),
            Some(organizational_launch(
                ProviderOrganizationalScope::Scratch,
                no_user_settings()
            ))
        )
        .as_deref(),
        Some(
            r#"{"fastMode":true,"useAutoModeDuringPlan":false,"permissions":{"blockReadsOutsideWorkingDirectories":true,"blockWritesOutsideWorkingDirectories":true,"ask":["WebSearch","WebFetch","Bash"]}}"#
        )
    );
}

#[test]
fn agent_launch_settings_carry_user_preferences_below_ganbaru_keys() {
    let user_settings = json!({ "language": "Spanish", "alwaysThinkingEnabled": false });
    let user_settings = user_settings.as_object().unwrap();
    let settings = launch_settings(
        None,
        Some(organizational_launch(
            ProviderOrganizationalScope::Conversation,
            user_settings,
        )),
    )
    .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&settings).unwrap(),
        json!({
            "language": "Spanish",
            "alwaysThinkingEnabled": false,
            "permissions": {
                "blockReadsOutsideWorkingDirectories": true,
                "blockWritesOutsideWorkingDirectories": true,
                "ask": ["WebSearch", "WebFetch"],
            },
        })
    );
    assert_eq!(
        launch_settings(None, None),
        None,
        "direct runs read the file"
    );
}

#[cfg(unix)]
#[test]
fn version_cache_reuses_probe_until_metadata_changes() {
    use super::support::cached_probe_version;
    use std::os::unix::fs::PermissionsExt;

    let directory = TestDirectory::new("version-cache");
    let counter = directory.path().join("count");
    let executable = directory.path().join("claude");
    let write_script = |version: &str| {
        fs::write(
            &executable,
            format!(
                "#!/bin/sh\necho probe >> '{}'\necho '{version} (Claude Code)'\n",
                counter.display()
            ),
        )
        .unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
    };
    let probes = || {
        fs::read_to_string(&counter)
            .map(|text| text.lines().count())
            .unwrap_or(0)
    };
    let resolved = PackageExecutable {
        executable: executable.clone(),
        prefix_arguments: Vec::new(),
    };
    let environment = BTreeMap::from([("PATH".to_string(), "/usr/bin:/bin".to_string())]);
    let probe = || {
        crate::test_block_on(cached_probe_version(
            &resolved,
            directory.path(),
            environment.clone(),
        ))
        .unwrap()
    };

    write_script("2.1.322");
    assert_eq!(probe(), ClaudeVersion::new(2, 1, 322));
    assert_eq!(probe(), ClaudeVersion::new(2, 1, 322));
    assert_eq!(probes(), 1, "an unchanged executable is probed once");

    write_script("2.1.3230");
    assert_eq!(probe(), ClaudeVersion::new(2, 1, 3230));
    assert_eq!(probes(), 2, "a changed executable is probed again");
}

#[test]
fn sign_in_hint_names_only_a_custom_config_directory() {
    let default_home = Path::new("/home/person/.claude");
    assert_eq!(
        authentication_hint(default_home, default_home),
        "Anthropic authentication is required"
    );
    let custom = Path::new("/srv/claude-work");
    assert_eq!(
        authentication_hint(custom, default_home),
        "Anthropic authentication is required; sign in with CLAUDE_CONFIG_DIR=/srv/claude-work"
    );
}

#[test]
fn claude_versions_admit_against_the_tested_range() {
    assert_eq!(
        parse_version(CLAUDE_COMPATIBILITY.minimum).unwrap(),
        MINIMUM_CLAUDE_VERSION
    );
    for (version, admission) in [
        ("2.1.169", ProviderVersionAdmission::BelowMinimum),
        ("2.1.170", ProviderVersionAdmission::Supported),
        ("2.1.322 (Claude Code)", ProviderVersionAdmission::Supported),
        ("2.1.323", ProviderVersionAdmission::UntestedNewer),
        ("2.9.0-beta.1", ProviderVersionAdmission::UntestedNewer),
        ("3.0.0", ProviderVersionAdmission::AtOrAboveCeiling),
    ] {
        let parsed = parse_version(version).unwrap();
        let result = ensure_supported_version(parsed);
        assert_eq!(
            result.is_ok(),
            crate::registry::admits_sessions(admission),
            "{version}"
        );
        match result {
            Ok(admitted) => assert_eq!(admitted, admission, "{version}"),
            Err(error) => {
                assert_eq!(error.code, ChatErrorCode::UnsupportedVersion, "{version}");
                assert!(error.recoverable, "{version}");
                assert_eq!(
                    crate::registry::refused_version(&error),
                    Some((admission, parsed.to_string())),
                    "{version}"
                );
            }
        }
    }
}

#[test]
fn process_environment_keeps_user_settings_preferences_below_the_configured_environment() {
    let home = TestDirectory::new("home-context-preference");
    fs::write(
        home.path().join("settings.json"),
        json!({ "env": {
            "CLAUDE_CODE_DISABLE_1M_CONTEXT": "1",
            "ANTHROPIC_BASE_URL": "https://example.invalid",
        } })
        .to_string(),
    )
    .unwrap();
    let resolved = resolve_claude_home(&configuration(home.path())).unwrap();
    let preferences = super::preferences::user_preferences(&resolved.config_directory);
    let environment = claude_process_environment(
        &configuration(home.path()),
        &resolved,
        &preferences.environment,
    )
    .unwrap();
    assert_eq!(
        environment
            .get("CLAUDE_CODE_DISABLE_1M_CONTEXT")
            .map(String::as_str),
        Some("1")
    );
    assert!(!environment.contains_key("ANTHROPIC_BASE_URL"));

    let mut configured = configuration(home.path());
    configured.environment.insert(
        "CLAUDE_CODE_DISABLE_1M_CONTEXT".to_string(),
        "0".to_string(),
    );
    let environment =
        claude_process_environment(&configured, &resolved, &preferences.environment).unwrap();
    assert_eq!(
        environment
            .get("CLAUDE_CODE_DISABLE_1M_CONTEXT")
            .map(String::as_str),
        Some("0")
    );
}

#[test]
fn host_preference_variables_are_inherited_only_with_valid_values() {
    let host = BTreeMap::from([
        ("MAX_THINKING_TOKENS", "8000"),
        ("API_TIMEOUT_MS", "soon"),
        ("ANTHROPIC_MODEL", "claude-opus-5-5"),
    ]);
    let environment = inherited_environment(|name| host.get(name).map(|value| value.to_string()));
    assert_eq!(
        environment.get("MAX_THINKING_TOKENS").map(String::as_str),
        Some("8000")
    );
    assert!(!environment.contains_key("API_TIMEOUT_MS"));
    assert!(!environment.contains_key("ANTHROPIC_MODEL"));
}

#[test]
fn configured_environment_cannot_name_the_sandbox_variables() {
    let home = TestDirectory::new("home-sandbox-environment");
    let resolved = resolve_claude_home(&configuration(home.path())).unwrap();
    for name in [
        "CLAUDE_CODE_SHELL_PREFIX",
        "claude_code_tmpdir",
        ganbaru_sandbox::POLICY_FILE_VARIABLE,
    ] {
        let mut configured = configuration(home.path());
        configured
            .environment
            .insert(name.to_string(), "/tmp/elsewhere".to_string());
        let error =
            claude_process_environment(&configured, &resolved, &BTreeMap::new()).unwrap_err();
        assert_eq!(error.code, ChatErrorCode::Validation, "{name}");
    }
}

#[test]
fn account_plans_follow_the_claude_subscription() {
    let plan = |account: Value| {
        serde_json::from_value::<ClaudeAccount>(account)
            .unwrap()
            .plan()
    };
    for paid in ["pro", "max", "team", "enterprise"] {
        assert_eq!(
            plan(json!({ "subscriptionType": paid })),
            Some(ProviderAccountPlan::Subscription),
            "{paid}"
        );
    }
    assert_eq!(
        plan(json!({ "subscriptionType": "free" })),
        Some(ProviderAccountPlan::Free)
    );
    assert_eq!(
        plan(json!({ "email": "redacted@example.test", "subscriptionType": null })),
        None
    );
    assert_eq!(plan(json!({})), None);
}
