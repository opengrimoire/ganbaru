//! ACP provider tests.

use super::driver::AcpProviderDriver;
use super::executable::*;
use super::families::{cursor::*, generic::GENERIC_PROFILE, grok::*};
use super::interactions::*;
use super::normalizer::{AcpEventNormalizer, AcpRouteState};
use super::protocol::*;
use super::session::{
    AcpAuthPreference, AcpInboundQueue, auth_preference, initialize_session,
    require_session_loading, select_auth_method,
};
use super::transport::AcpInboundMessage;
use crate::events::{CanonicalEvent, CanonicalRuntimeEvent, UsageCountScope};
use crate::models::*;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use support::*;

mod integration;
pub(super) mod support;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CompatibilityMatrix {
    minimum_cursor_version: String,
    installed_local_version_supported: bool,
    protocol_version: u32,
    transport: String,
    required_cases: CompatibilityCases,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CompatibilityCases {
    authentication: bool,
    session_resume: bool,
    offered_permissions: bool,
    structured_questions: bool,
    native_plan: bool,
    model_traits: bool,
    cancellation: bool,
    unknown_blocks: bool,
}

#[test]
fn compatibility_matrix_pins_the_native_acp_boundary() {
    let matrix: CompatibilityMatrix =
        serde_json::from_str(include_str!("fixtures/compatibility-matrix.json")).unwrap();
    assert_eq!(matrix.minimum_cursor_version, MINIMUM_CURSOR_VERSION);
    assert_eq!(matrix.protocol_version, ACP_PROTOCOL_VERSION);
    assert_eq!(matrix.transport, "native_rust_acp_stdio");
    assert!(!matrix.installed_local_version_supported);
    assert!(matrix.required_cases.authentication);
    assert!(matrix.required_cases.session_resume);
    assert!(matrix.required_cases.offered_permissions);
    assert!(matrix.required_cases.structured_questions);
    assert!(matrix.required_cases.native_plan);
    assert!(matrix.required_cases.model_traits);
    assert!(matrix.required_cases.cancellation);
    assert!(matrix.required_cases.unknown_blocks);

    let metadata = CURSOR_PROFILE.family.metadata();
    assert_eq!(
        metadata.implementation_status,
        ProviderImplementationStatus::Available
    );
    assert_eq!(
        metadata.minimum_tested_cli_version.as_deref(),
        Some(MINIMUM_CURSOR_VERSION)
    );
}

#[test]
fn available_command_updates_are_typed_bounded_and_deduplicated() {
    let update = json!({
        "availableCommands": [{
            "name": "review",
            "description": "Review changes",
            "input": { "hint": "[scope]" }
        }]
    });
    let commands = parse_available_commands_update(update.as_object().unwrap()).unwrap();
    assert_eq!(commands[0].name, "review");
    assert_eq!(commands[0].argument_hint.as_deref(), Some("[scope]"));
    let duplicate = json!({
        "availableCommands": [
            { "name": "review", "description": "One" },
            { "name": "/REVIEW", "description": "Two" }
        ]
    });
    assert!(parse_available_commands_update(duplicate.as_object().unwrap()).is_err());
}

#[test]
fn executable_probe_parses_versions_accounts_and_protected_arguments() {
    let parsed = parse_about(
        br#"{"cliVersion":"2026.04.08","userEmail":"fixture@example.test"}"#,
        b"",
        true,
    )
    .unwrap();
    assert_eq!(
        parsed.version,
        parse_version(MINIMUM_CURSOR_VERSION).unwrap()
    );
    assert_eq!(
        parsed.account_label.as_deref(),
        Some("fixture@example.test")
    );
    assert_eq!(parsed.authenticated, Some(true));
    assert_eq!(
        ensure_supported_version(parse_version("2026.04.07").unwrap())
            .unwrap_err()
            .code,
        ChatErrorCode::UnsupportedVersion
    );

    let settings = AcpProviderSettings {
        api_endpoint: Some("https://cursor.example.test/api".to_string()),
        auth_method: None,
    };
    assert_eq!(
        launch_arguments(&["--verbose".to_string()], &settings).unwrap(),
        ["--verbose", "-e", "https://cursor.example.test/api", "acp"]
    );
    assert!(launch_arguments(&["--api-key=secret".to_string()], &settings).is_err());
}

#[test]
fn grok_acp_arguments_models_and_questions_preserve_provider_values() {
    assert_eq!(
        grok_launch_arguments(&["--verbose".to_string()]).unwrap(),
        [
            "--verbose",
            "--no-auto-update",
            "--permission-mode",
            "default",
            "agent",
            "stdio"
        ]
    );
    for refused in [
        "agent",
        "--api-key=secret",
        "--Always-Approve",
        "--yolo",
        "--allowedTools=Bash",
        "--permission-mode=bypassPermissions",
        "--xai-api-base-url",
        "--leader",
    ] {
        assert!(
            grok_launch_arguments(&[refused.to_string()]).is_err(),
            "{refused}"
        );
    }

    let setup = parse_session_setup(
        json!({
            "sessionId": "grok-session",
            "models": {
                "currentModelId": "grok-4.7",
                "availableModels": [{
                    "modelId": "grok-4.7",
                    "name": "Grok 4.7",
                    "description": "For complex work.",
                    "_meta": { "totalContextTokens": 256_000 }
                }],
                "_meta": { "acceptsUnlistedModelIds": true }
            },
            "configOptions": [{
                "id": "reasoning_effort",
                "name": "Reasoning effort",
                "category": "thought_level",
                "type": "select",
                "currentValue": "medium",
                "options": [
                    { "value": "low", "name": "Low" },
                    { "value": "medium", "name": "Medium" }
                ]
            }]
        }),
        true,
    )
    .unwrap();
    let models = parse_acp_models(&setup).unwrap();
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].id.as_str(), "grok-4.7");
    assert_eq!(models[0].display_name, "Grok 4.7");
    assert_eq!(models[0].description.as_deref(), Some("For complex work."));
    assert_eq!(models[0].context_limit, Some(256_000));
    assert_eq!(models[0].options.len(), 1);
    assert!(matches!(
        &models[0].options[0],
        ModelOptionDefinition::Choice { key, .. } if key == "reasoning"
    ));
    let state = setup.models.unwrap();
    assert_eq!(state.current_context_limit(), Some(256_000));
    assert!(state.admits("grok-4.7"));
    // A model the account may use without seeing it listed; `default` is Grok's own "Auto".
    assert!(state.admits("grok-code"));

    let (parsed, questions) = parse_xai_question(&json!({
        "method": "_x.ai/ask_user_question",
        "params": {
            "sessionId": "grok-session",
            "toolCallId": "grok-question",
            "mode": "default",
            "questions": [{
                "id": "strategy",
                "question": "Which strategy?",
                "options": [
                    { "id": "focused", "label": "Focused" },
                    { "id": "broad", "label": "Broad" }
                ],
                "multiSelect": false
            }]
        }
    }))
    .unwrap();
    assert_eq!(parsed.request.questions[0].options[0].label, "Focused");
    let result = resolve_question_result(
        &PendingAcpRequest {
            rpc_id: json!(9),
            kind: PendingAcpRequestKind::XaiUserInput { questions },
        },
        &[UserInputAnswer {
            question_id: "strategy".to_string(),
            selected_option_ids: vec!["focused".to_string()],
            free_form_text: None,
            attachment_ids: Vec::new(),
        }],
    )
    .unwrap();
    assert_eq!(result["outcome"], "accepted");
    assert_eq!(result["answers"]["Which strategy?"][0], "Focused");
}

#[test]
fn grok_tool_call_ids_with_control_characters_stay_distinct() {
    assert_eq!(tool_call_identifier("call-1").as_deref(), Some("call-1"));
    assert_eq!(
        tool_call_identifier("call-1\nfc_1").as_deref(),
        Some("call-1%0Afc_1")
    );
    assert_eq!(
        tool_call_identifier("call%1\nfc_1").as_deref(),
        Some("call%251%0Afc_1")
    );
    assert_eq!(tool_call_identifier(""), None);
}

#[test]
fn grok_prompt_usage_separates_cached_input_and_reports_the_context_fill() {
    let result = json!({
        "stopReason": "end_turn",
        "_meta": {
            "totalTokens": 14_461,
            "inputTokens": 42_876,
            "outputTokens": 377,
            "cachedReadTokens": 30_848,
            "reasoningTokens": 299,
            "usage": { "cacheCreationTokens": 28 }
        }
    });
    let usage = grok_prompt_usage(&result, Some(256_000)).unwrap();
    assert_eq!(usage.input_tokens, Some(12_000));
    assert_eq!(usage.cached_input_tokens, Some(30_848));
    assert_eq!(usage.cache_write_input_tokens, Some(28));
    assert_eq!(usage.output_tokens, Some(377));
    assert_eq!(usage.context_tokens, Some(14_461));
    assert_eq!(usage.context_limit, Some(256_000));
    assert_eq!(usage.count_scope, Some(UsageCountScope::Turn));
    assert_eq!(
        grok_prompt_usage(&json!({ "stopReason": "end_turn" }), None),
        None
    );
}

#[test]
fn endpoint_and_continuation_validation_bind_server_home_and_account() {
    let home = TestDirectory::new("identity");
    assert!(
        AcpProviderSettings::parse_for(
            &configuration(home.path(), Some("http://localhost:3000")),
            &CURSOR_PROFILE
        )
        .is_ok()
    );
    assert!(
        AcpProviderSettings::parse_for(
            &configuration(home.path(), Some("http://localhost.evil.test")),
            &CURSOR_PROFILE
        )
        .is_err()
    );
    assert!(
        AcpProviderSettings::parse_for(
            &configuration(home.path(), Some("https://user:secret@cursor.example.test")),
            &CURSOR_PROFILE
        )
        .is_err()
    );

    let default = AcpProviderSettings::default();
    let first = continuation_group(
        &configuration(home.path(), None),
        &default,
        Some("first@example.test"),
    )
    .unwrap();
    let second = continuation_group(
        &configuration(home.path(), None),
        &default,
        Some("second@example.test"),
    )
    .unwrap();
    assert_ne!(first, second);
}

#[test]
fn grok_process_environment_uses_the_configured_provider_home() {
    let home = TestDirectory::new("grok-home");
    let mut provider = configuration(home.path(), None);
    provider.family_id = ProviderFamilyId::new("grok").unwrap();
    let environment = process_environment_for(&provider, &GROK_PROFILE).unwrap();
    assert_eq!(
        environment.get("GROK_HOME").map(String::as_str),
        Some(home.path().to_string_lossy().as_ref())
    );
}

/// A private home replaces the configured one in the environment and in the continuation group,
/// so a keyed launch never reads the login kept in the configured home or resumes its sessions.
#[test]
fn a_private_grok_home_replaces_the_configured_home() {
    let home = TestDirectory::new("grok-configured-home");
    let private = TestDirectory::new("grok-private-home");
    let mut provider = configuration(home.path(), None);
    provider.family_id = ProviderFamilyId::new("grok").unwrap();
    let settings = AcpProviderSettings::default();
    let configured_group = grok_continuation_group(&provider, &settings, None).unwrap();
    provider.private_home = Some(private.path().to_string_lossy().into_owned());
    let environment = process_environment_for(&provider, &GROK_PROFILE).unwrap();
    assert_eq!(
        environment.get("GROK_HOME").map(String::as_str),
        Some(private.path().to_string_lossy().as_ref())
    );
    let private_group = grok_continuation_group(&provider, &settings, None).unwrap();
    assert_ne!(configured_group, private_group);

    provider.private_home = Some("relative/home".to_string());
    assert!(process_environment_for(&provider, &GROK_PROFILE).is_err());
}

/// A configured xAI key, resolved from a credential reference before launch, reaches the
/// process environment and selects key authentication; a blank or absent key keeps the account
/// login, and the app's own environment never selects the key on its own.
#[test]
fn grok_authenticates_with_the_configured_api_key_and_reports_its_source() {
    let home = TestDirectory::new("grok-api-key");
    let mut provider = configuration(home.path(), None);
    provider.family_id = ProviderFamilyId::new("grok").unwrap();

    let login = AcpProviderDriver::new(&GROK_PROFILE, provider.clone()).unwrap();
    assert!(!login.uses_api_key());
    assert_eq!(login.auth_source(), Some(ProviderAuthSource::AccountLogin));
    assert_eq!(
        login.auth_preference(),
        AcpAuthPreference::Account("cached_token")
    );
    assert!(
        !process_environment_for(&provider, &GROK_PROFILE)
            .unwrap()
            .contains_key("XAI_API_KEY")
    );

    let mut blank = provider.clone();
    blank
        .environment
        .insert("XAI_API_KEY".to_string(), "  ".to_string());
    let blank = AcpProviderDriver::new(&GROK_PROFILE, blank).unwrap();
    assert_eq!(blank.auth_source(), Some(ProviderAuthSource::AccountLogin));

    let mut keyed = provider;
    keyed
        .environment
        .insert("XAI_API_KEY".to_string(), "xai-fixture-key".to_string());
    let environment = process_environment_for(&keyed, &GROK_PROFILE).unwrap();
    assert_eq!(
        environment.get("XAI_API_KEY").map(String::as_str),
        Some("xai-fixture-key")
    );
    let keyed = AcpProviderDriver::new(&GROK_PROFILE, keyed).unwrap();
    assert!(keyed.uses_api_key());
    assert_eq!(keyed.auth_source(), Some(ProviderAuthSource::ApiKey));
    assert_eq!(
        keyed.auth_preference(),
        AcpAuthPreference::ApiKey("xai.api_key")
    );

    let mut cursor = configuration(home.path(), None);
    cursor
        .environment
        .insert("XAI_API_KEY".to_string(), "xai-fixture-key".to_string());
    let cursor = AcpProviderDriver::new(&CURSOR_PROFILE, cursor).unwrap();
    assert!(!cursor.uses_api_key());
    assert_eq!(cursor.auth_source(), None);
}

#[test]
fn grok_api_key_detection_needs_the_exact_variable_with_a_value() {
    use std::collections::BTreeMap;
    let environment =
        |name: &str, value: &str| BTreeMap::from([(name.to_string(), value.to_string())]);
    assert!(GROK_API_KEY.is_configured(&environment("XAI_API_KEY", "key")));
    assert!(!GROK_API_KEY.is_configured(&environment("XAI_API_KEY", " \t")));
    assert!(!GROK_API_KEY.is_configured(&environment("GROK_API_KEY", "key")));
    assert!(!GROK_API_KEY.is_configured(&BTreeMap::new()));
    assert_eq!(
        GROK_API_KEY.is_configured(&environment("xai_api_key", "key")),
        cfg!(windows)
    );
}

#[test]
fn negotiated_capabilities_and_model_traits_are_truthful() {
    let initialize = parse_initialize(initialize_response(false)).unwrap();
    let setup = parse_session_setup(
        session_setup(Some("cursor-session-fixture"), config_options()),
        true,
    )
    .unwrap();
    let capabilities = negotiated_capabilities_for(
        &CURSOR_PROFILE,
        &initialize,
        Some(&setup),
        ObservedAcpCapabilities::default(),
    );
    for capability in [
        ProviderCapability::NativeResume,
        ProviderCapability::NativePlan,
        ProviderCapability::DynamicModelChange,
        ProviderCapability::Images,
    ] {
        assert!(capabilities.supports(capability));
    }
    let models = parse_available_models(models_response()).unwrap();
    let keys = models[0]
        .options
        .iter()
        .map(|option| match option {
            ModelOptionDefinition::Boolean { key, .. }
            | ModelOptionDefinition::Choice { key, .. }
            | ModelOptionDefinition::MultipleChoice { key, .. }
            | ModelOptionDefinition::IntegerRange { key, .. }
            | ModelOptionDefinition::Text { key, .. }
            | ModelOptionDefinition::Unknown { key, .. } => key.as_str(),
        })
        .collect::<Vec<_>>();
    assert_eq!(keys, ["reasoning", "contextWindow", "fastMode", "thinking"]);

    let disabled = negotiated_capabilities_for(
        &CURSOR_PROFILE,
        &parse_initialize(json!({
            "protocolVersion": 1,
            "agentCapabilities": {
                "loadSession": false,
                "promptCapabilities": { "image": false }
            }
        }))
        .unwrap(),
        Some(
            &parse_session_setup(
                json!({
                    "sessionId": "limited",
                    "configOptions": [{
                        "id": "thinking",
                        "name": "Thinking",
                        "type": "boolean",
                        "currentValue": false,
                        "options": []
                    }]
                }),
                true,
            )
            .unwrap(),
        ),
        ObservedAcpCapabilities::default(),
    );
    assert!(!disabled.supports(ProviderCapability::NativeResume));
    assert!(!disabled.supports(ProviderCapability::NativePlan));
    assert!(!disabled.supports(ProviderCapability::DynamicModelChange));
    assert!(!disabled.supports(ProviderCapability::Images));
}

fn minimal_initialize(agent_capabilities: Value) -> AcpInitializeResponse {
    parse_initialize(json!({ "protocolVersion": 1, "agentCapabilities": agent_capabilities }))
        .unwrap()
}

#[test]
fn every_acp_capability_has_a_source() {
    let initialize = minimal_initialize(json!({}));
    let setup = parse_session_setup(json!({ "sessionId": "minimal" }), true).unwrap();
    for profile in [&CURSOR_PROFILE, &GROK_PROFILE] {
        let capabilities = negotiated_capabilities_for(
            profile,
            &initialize,
            Some(&setup),
            ObservedAcpCapabilities::default(),
        );
        for capability in [
            ProviderCapability::Approvals,
            ProviderCapability::FileReferences,
            ProviderCapability::StructuredQuestions,
            ProviderCapability::StructuredPlans,
            ProviderCapability::ProviderDiffs,
            ProviderCapability::ReasoningSummaries,
        ] {
            assert!(
                capabilities.supports(capability),
                "{} {capability:?}",
                profile.family.display_name
            );
        }
        for capability in [
            ProviderCapability::NativeResume,
            ProviderCapability::NativePlan,
            ProviderCapability::Images,
            ProviderCapability::DynamicModelChange,
            ProviderCapability::SlashCommands,
        ] {
            assert!(
                !capabilities.supports(capability),
                "{} {capability:?}",
                profile.family.display_name
            );
        }
        assert!(
            capabilities
                .entries
                .iter()
                .filter(|entry| !entry.supported)
                .all(|entry| entry.explanation.is_some())
        );
    }
}

#[test]
fn observed_capabilities_turn_on_at_the_next_session_start() {
    let initialize = minimal_initialize(json!({}));
    let setup = parse_session_setup(json!({ "sessionId": "observed" }), true).unwrap();
    let mut observed = ObservedAcpCapabilities::default();
    observed.merge(ObservedAcpCapabilities {
        slash_commands: true,
        ..ObservedAcpCapabilities::default()
    });
    observed.merge(ObservedAcpCapabilities::default());
    assert!(observed.slash_commands);
    let capabilities =
        negotiated_capabilities_for(&CURSOR_PROFILE, &initialize, Some(&setup), observed);
    assert!(capabilities.supports(ProviderCapability::SlashCommands));
}

#[test]
fn route_state_records_commands_and_reasoning_the_agent_sends() {
    let normalizer = AcpEventNormalizer::new_for_provider(
        ProviderInstanceId::new("cursor-instance").unwrap(),
        ChatThreadId::new("thread").unwrap(),
        ProviderSessionId::new("session").unwrap(),
        "cursor",
        "Cursor",
    );
    let mut state = AcpRouteState::new(
        "provider-thread".to_string(),
        TurnModeSnapshot {
            safety_mode: SafetyMode::AskForApproval,
            interaction_mode: InteractionMode::Build,
        },
        None,
        Vec::new(),
        std::env::temp_dir(),
    );
    let update = |update: Value| json!({ "sessionId": "provider-thread", "update": update });
    normalizer
        .normalize_session_update(
            &mut state,
            update(
                json!({ "sessionUpdate": "available_commands_update", "availableCommands": [] }),
            ),
        )
        .unwrap();
    assert!(!state.observed.slash_commands);
    normalizer
        .normalize_session_update(
            &mut state,
            update(json!({
                "sessionUpdate": "available_commands_update",
                "availableCommands": [{ "name": "review", "description": "Review changes" }]
            })),
        )
        .unwrap();
    assert!(state.observed.slash_commands);
    normalizer
        .normalize_session_update(
            &mut state,
            update(
                json!({ "sessionUpdate": "available_commands_update", "availableCommands": [] }),
            ),
        )
        .unwrap();
    assert!(state.observed.slash_commands);
    assert!(!state.observed.reasoning);
    let _ = normalizer.normalize_session_update(
        &mut state,
        update(json!({
            "sessionUpdate": "agent_thought_chunk",
            "content": { "type": "text", "text": "Thinking" }
        })),
    );
    assert!(state.observed.reasoning);
}

#[test]
fn config_option_updates_replace_the_route_options() {
    let normalizer = test_normalizer();
    let mut state = test_route_state();
    let events = normalizer
        .normalize_session_update(
            &mut state,
            json!({
                "sessionId": "provider-thread",
                "update": { "sessionUpdate": "config_option_update", "configOptions": config_options() }
            }),
        )
        .unwrap();
    assert!(events.is_empty());
    assert_eq!(
        state
            .config_options
            .iter()
            .map(|option| option.id.as_str())
            .collect::<Vec<_>>(),
        [
            "model",
            "reasoning",
            "context_size",
            "fast",
            "thinking",
            "mode"
        ]
    );
}

#[test]
fn usage_updates_map_context_and_keep_only_valid_costs() {
    let normalizer = test_normalizer();
    let mut state = test_route_state();
    let usage = |update: Value, state: &mut AcpRouteState| {
        normalizer
            .normalize_session_update(
                state,
                json!({ "sessionId": "provider-thread", "update": update }),
            )
            .unwrap()
    };

    let events = usage(
        json!({ "sessionUpdate": "usage_update", "used": 42, "size": 1000 }),
        &mut state,
    );
    let [event] = events.as_slice() else {
        panic!("one usage event");
    };
    let CanonicalEvent::ThreadUsageUpdated(update) = &event.event else {
        panic!("usage event");
    };
    assert_eq!(update.context_tokens, Some(42));
    assert_eq!(update.context_limit, Some(1000));
    assert!(update.cost.is_none());
    assert!(state.observed.usage);
    assert!(
        !state.observed.cost,
        "a usage update without a cost reports no cost"
    );

    for invalid_cost in [
        json!({ "amount": -1.0, "currency": "USD" }),
        json!({ "amount": 1.0, "currency": "" }),
        json!({ "amount": 1.0, "currency": "U$D" }),
        json!("free"),
    ] {
        let events = usage(
            json!({ "sessionUpdate": "usage_update", "used": 1, "size": 2, "cost": invalid_cost }),
            &mut state,
        );
        let CanonicalEvent::ThreadUsageUpdated(update) = &events[0].event else {
            panic!("usage event");
        };
        assert!(update.cost.is_none());
    }
    assert!(!state.observed.cost);

    let events = usage(
        json!({ "sessionUpdate": "usage_update", "used": 7, "size": 9, "cost": { "amount": 0.5, "currency": "EUR" } }),
        &mut state,
    );
    let CanonicalEvent::ThreadUsageUpdated(update) = &events[0].event else {
        panic!("usage event");
    };
    let cost = update.cost.as_ref().unwrap();
    assert_eq!((cost.amount, cost.currency.as_str()), (0.5, "EUR"));
    assert!(state.observed.cost);

    for malformed in [
        json!({ "sessionUpdate": "usage_update", "used": "many", "size": 2 }),
        json!({ "sessionUpdate": "usage_update", "used": 1 }),
        json!({ "sessionUpdate": "usage_update", "used": -1, "size": 2 }),
    ] {
        let events = usage(malformed, &mut state);
        assert!(
            matches!(events.as_slice(), [event] if matches!(event.event, CanonicalEvent::Unknown(_))),
            "a malformed usage update stays visible as an unknown event"
        );
    }
}

fn test_normalizer() -> AcpEventNormalizer {
    AcpEventNormalizer::new_for_provider(
        ProviderInstanceId::new("cursor-instance").unwrap(),
        ChatThreadId::new("thread").unwrap(),
        ProviderSessionId::new("session").unwrap(),
        "cursor",
        "Cursor",
    )
}

fn test_route_state() -> AcpRouteState {
    AcpRouteState::new(
        "provider-thread".to_string(),
        TurnModeSnapshot {
            safety_mode: SafetyMode::AskForApproval,
            interaction_mode: InteractionMode::Build,
        },
        None,
        Vec::new(),
        std::env::temp_dir(),
    )
}

#[test]
fn mcp_capabilities_parse_tolerantly() {
    for (agent_capabilities, http, sse) in [
        (json!({}), false, false),
        (
            json!({ "mcpCapabilities": { "http": false } }),
            false,
            false,
        ),
        (json!({ "mcpCapabilities": { "http": true } }), true, false),
        (
            json!({ "mcpCapabilities": { "http": true, "sse": true } }),
            true,
            true,
        ),
        (
            json!({ "mcpCapabilities": { "http": "yes" } }),
            false,
            false,
        ),
        (json!({ "mcpCapabilities": "http" }), false, false),
        (json!({ "mcpCapabilities": null }), false, false),
    ] {
        let parsed = minimal_initialize(agent_capabilities.clone());
        assert_eq!(
            parsed.agent_capabilities.mcp_capabilities,
            AcpMcpCapabilities { http, sse },
            "{agent_capabilities}"
        );
    }
}

#[test]
fn only_a_profile_that_assumes_http_mcp_accepts_it_unadvertised() {
    let silent = minimal_initialize(json!({}));
    assert!(silent.agent_capabilities.accepts_http_mcp(&CURSOR_PROFILE));
    assert!(!silent.agent_capabilities.accepts_http_mcp(&GROK_PROFILE));
    let advertised = minimal_initialize(json!({ "mcpCapabilities": { "http": true } }));
    assert!(
        advertised
            .agent_capabilities
            .accepts_http_mcp(&GROK_PROFILE)
    );
}

#[test]
fn configuration_validation_rejects_partial_unintended_values() {
    let setup = parse_session_setup(
        session_setup(Some("cursor-session-fixture"), config_options()),
        true,
    )
    .unwrap();
    let valid = resolve_configuration_updates(
        &setup.config_options,
        &[
            ModelOptionSelection {
                key: "reasoning".to_string(),
                value: ModelOptionValue::Choice("high".to_string()),
            },
            ModelOptionSelection {
                key: "fastMode".to_string(),
                value: ModelOptionValue::Boolean(true),
            },
        ],
    )
    .unwrap();
    assert_eq!(valid.len(), 2);
    let model = resolve_model_update(&setup.config_options, "cursor-large")
        .unwrap()
        .unwrap();
    assert_eq!(model.value, json!("cursor-large"));
    assert_eq!(
        resolve_model_update(&setup.config_options, "cursor-small"),
        Some(None)
    );
    assert_eq!(
        resolve_model_update(&setup.config_options, "unknown-model"),
        None
    );
    let invalid = resolve_configuration_updates(
        &setup.config_options,
        &[
            ModelOptionSelection {
                key: "reasoning".to_string(),
                value: ModelOptionValue::Choice("high".to_string()),
            },
            ModelOptionSelection {
                key: "fastMode".to_string(),
                value: ModelOptionValue::Choice("true".to_string()),
            },
        ],
    )
    .unwrap_err();
    assert_eq!(invalid.field.as_deref(), Some("modelOptions"));
    assert!(
        parse_config_update_response(
            json!({ "configOptions": config_options() }),
            "fast",
            &json!(true)
        )
        .is_err()
    );
}

#[test]
fn ask_permissions_accept_only_verified_workspace_edits() {
    let workspace = TestDirectory::new("permissions");
    let source = workspace.path().join("source.rs");
    std::fs::write(&source, "fn main() {}\n").unwrap();
    let permission = |kind: &str, path: &str| {
        json!({
            "sessionId": "cursor-session-fixture",
            "toolCall": {
                "toolCallId": format!("tool-{kind}"),
                "kind": kind,
                "title": "Provider request",
                "rawInput": { "path": path },
                "locations": [{ "path": path }]
            },
            "options": [
                { "optionId": "allow-session", "name": "Always allow", "kind": "allow_always" },
                { "optionId": "allow-this", "name": "Allow", "kind": "allow_once" },
                { "optionId": "deny-this", "name": "Deny", "kind": "reject_once" }
            ]
        })
    };
    let edit = parse_permission(
        &permission("edit", source.to_string_lossy().as_ref()),
        workspace.path(),
    )
    .unwrap();
    assert_eq!(
        auto_permission_option(&edit, SafetyMode::AskForApproval)
            .unwrap()
            .option_id,
        "allow-this"
    );
    assert_eq!(
        auto_permission_option(&edit, SafetyMode::FullAccess)
            .unwrap()
            .option_id,
        "allow-session"
    );
    let command = parse_permission(
        &permission("execute", source.to_string_lossy().as_ref()),
        workspace.path(),
    )
    .unwrap();
    assert!(auto_permission_option(&command, SafetyMode::AskForApproval).is_none());
    assert_eq!(
        auto_permission_option(&edit, SafetyMode::ApproveForMe)
            .unwrap()
            .option_id,
        "allow-this",
        "self-approving work edits the workspace without asking"
    );
    assert!(
        auto_permission_option(&command, SafetyMode::ApproveForMe).is_none(),
        "a command request still reaches the person"
    );
    let external = parse_permission(
        &permission("edit", "/tmp/cursor-external-file"),
        workspace.path(),
    )
    .unwrap();
    assert!(auto_permission_option(&external, SafetyMode::AskForApproval).is_none());

    let pending = PendingAcpRequest {
        rpc_id: json!(4),
        kind: PendingAcpRequestKind::Approval {
            options: edit.options,
        },
    };
    let fabricated = ApprovalDecision {
        kind: ApprovalDecisionKind::AllowOnce,
        provider_option_id: Some("invented".to_string()),
        updated_tool_input: None,
    };
    assert!(resolve_approval_result(&pending, &fabricated).is_err());
}

#[cfg(unix)]
#[test]
fn auto_edit_rejects_a_symlink_escape() {
    use std::os::unix::fs::symlink;

    let workspace = TestDirectory::new("symlink-workspace");
    let external = TestDirectory::new("symlink-external");
    symlink(external.path(), workspace.path().join("escape")).unwrap();
    let request = json!({
        "toolCall": {
            "toolCallId": "tool-symlink",
            "kind": "edit",
            "title": "Escaped edit",
            "rawInput": { "path": "escape/new.rs" }
        },
        "options": [
            { "optionId": "allow", "name": "Allow", "kind": "allow_once" },
            { "optionId": "deny", "name": "Deny", "kind": "reject_once" }
        ]
    });
    let parsed = parse_permission(&request, workspace.path()).unwrap();
    assert!(auto_permission_option(&parsed, SafetyMode::AskForApproval).is_none());
}

#[test]
fn structured_questions_are_separate_and_validate_provider_choices() {
    let parsed = parse_question(&json!({
        "toolCallId": "question-tool",
        "title": "Choose strategy",
        "questions": [{
            "id": "strategy",
            "prompt": "Which strategy?",
            "options": [
                { "id": "focused", "label": "Focused" },
                { "id": "broad", "label": "Broad" }
            ],
            "allowMultiple": false
        }]
    }))
    .unwrap();
    let pending = PendingAcpRequest {
        rpc_id: json!(7),
        kind: PendingAcpRequestKind::UserInput {
            questions: parsed.questions,
        },
    };
    let result = resolve_question_result(
        &pending,
        &[UserInputAnswer {
            question_id: "strategy".to_string(),
            selected_option_ids: vec!["focused".to_string()],
            free_form_text: None,
            attachment_ids: Vec::new(),
        }],
    )
    .unwrap();
    assert_eq!(result["answers"]["strategy"], "focused");
    assert!(
        resolve_question_result(
            &pending,
            &[UserInputAnswer {
                question_id: "strategy".to_string(),
                selected_option_ids: vec!["invented".to_string()],
                free_form_text: None,
                attachment_ids: Vec::new(),
            }]
        )
        .is_err()
    );
}

#[test]
fn compatibility_fixture_normalizes_core_and_cursor_extensions() {
    let workspace = TestDirectory::new("normalizer");
    std::fs::create_dir_all(workspace.path().join("src")).unwrap();
    let normalizer = AcpEventNormalizer::new_for_provider(
        ProviderInstanceId::new("cursor-instance-1".to_string()).unwrap(),
        ChatThreadId::new("thread-1".to_string()).unwrap(),
        ProviderSessionId::new("session-1".to_string()).unwrap(),
        "cursor",
        "Cursor",
    );
    let setup = parse_session_setup(
        session_setup(Some("cursor-session-fixture"), config_options()),
        true,
    )
    .unwrap();
    let mut state = AcpRouteState::new(
        "cursor-session-fixture".to_string(),
        modes(SafetyMode::AskForApproval, InteractionMode::Build),
        None,
        setup.config_options,
        workspace.path().to_path_buf(),
    );
    state.active_turn_id = Some(ChatTurnId::new("turn-1".to_string()).unwrap());
    let mut events = Vec::new();
    for line in include_str!("fixtures/compatibility.jsonl").lines() {
        let value: Value = serde_json::from_str(line).unwrap();
        match value["method"].as_str().unwrap() {
            "session/update" => events.extend(
                normalizer
                    .normalize_session_update(&mut state, value["params"].clone())
                    .unwrap(),
            ),
            "cursor/update_todos" => events.push(
                normalizer
                    .normalize_todos(&state, &value["params"])
                    .unwrap(),
            ),
            method => panic!("unexpected fixture method {method}"),
        }
    }
    events.extend(
        normalizer
            .finish_turn(&mut state, "end_turn", None)
            .unwrap(),
    );
    for expected in [
        "content",
        "reasoning",
        "diff",
        "plan",
        "configured",
        "unknown",
        "completed",
    ] {
        assert!(event_kind_present(&events, expected), "missing {expected}");
    }
    assert!(events.iter().all(|event| {
        event.provider_instance_id.as_str() == "cursor-instance-1"
            && event.thread_id.as_str() == "thread-1"
    }));
    assert!(
        events
            .iter()
            .filter(|event| matches!(event.event, CanonicalEvent::ItemStarted(_)))
            .all(|event| event.provider_item_id.is_some())
    );
    assert!(
        !serde_json::to_string(&events)
            .unwrap()
            .contains("not-canonicalized")
    );
}

#[test]
fn confirmed_resume_not_found_is_narrow() {
    assert!(confirmed_session_not_found(-32004, "Session not found"));
    assert!(confirmed_session_not_found(
        -32602,
        "Conversation does not exist"
    ));
    assert!(!confirmed_session_not_found(-32603, "Session not found"));
    assert!(!confirmed_session_not_found(-32004, "Executable not found"));
}

#[test]
fn an_agent_that_cannot_load_sessions_reports_the_earlier_session_as_not_found() {
    let initialize = |load_session: bool| {
        parse_initialize(json!({
            "protocolVersion": 1,
            "agentCapabilities": { "loadSession": load_session }
        }))
        .unwrap()
    };
    assert!(require_session_loading(&initialize(true), "Cursor").is_ok());
    let error = require_session_loading(&initialize(false), "Cursor").unwrap_err();
    assert_eq!(
        error.code,
        ChatErrorCode::ResumeNotFound,
        "a continuation hands off instead of failing"
    );
}

#[test]
fn session_start_auth_resume_and_configuration_rollback_are_bounded() {
    crate::test_block_on(async {
        let healthy_state = Arc::new(AcpFixtureState::default());
        let mut healthy = fixture_connection(FixtureScenario::Healthy, Arc::clone(&healthy_state));
        let mut healthy_inbound = AcpInboundQueue::new(healthy.take_inbound().unwrap());
        let started = initialize_session(
            &healthy,
            &mut healthy_inbound,
            "/fixture/workspace",
            None,
            modes(SafetyMode::AskForApproval, InteractionMode::Plan),
            Some(&ModelId::new("cursor-large".to_string()).unwrap()),
            &[ModelOptionSelection {
                key: "reasoning".to_string(),
                value: ModelOptionValue::Choice("high".to_string()),
            }],
            &context("healthy-start"),
        )
        .await
        .unwrap();
        assert_eq!(started.session_id, "cursor-session-fixture");
        assert_eq!(started.models.len(), 2);
        let healthy_received = healthy_state.received();
        let methods = request_methods(&healthy_received);
        assert_eq!(methods[0..3], ["initialize", "authenticate", "session/new"]);
        assert!(methods.contains(&"session/set_config_option"));
        assert_eq!(methods.last(), Some(&"cursor/list_available_models"));
        healthy
            .stop(Duration::from_millis(20), Duration::from_millis(20))
            .await
            .unwrap();

        let auth_state = Arc::new(AcpFixtureState::default());
        let mut auth = fixture_connection(
            FixtureScenario::AuthenticationRequired,
            Arc::clone(&auth_state),
        );
        let mut auth_inbound = AcpInboundQueue::new(auth.take_inbound().unwrap());
        let auth_error = initialize_session(
            &auth,
            &mut auth_inbound,
            "/fixture/workspace",
            None,
            modes(SafetyMode::AskForApproval, InteractionMode::Build),
            None,
            &[],
            &context("auth"),
        )
        .await
        .unwrap_err();
        assert_eq!(auth_error.code, ChatErrorCode::AuthenticationRequired);
        auth.stop(Duration::ZERO, Duration::from_millis(20))
            .await
            .unwrap();

        let resume_state = Arc::new(AcpFixtureState::default());
        let mut resume =
            fixture_connection(FixtureScenario::ResumeMissing, Arc::clone(&resume_state));
        let mut resume_inbound = AcpInboundQueue::new(resume.take_inbound().unwrap());
        let resume_error = initialize_session(
            &resume,
            &mut resume_inbound,
            "/fixture/workspace",
            Some("missing-session"),
            modes(SafetyMode::AskForApproval, InteractionMode::Build),
            None,
            &[],
            &context("resume"),
        )
        .await
        .unwrap_err();
        assert_eq!(resume_error.code, ChatErrorCode::ResumeNotFound);
        resume
            .stop(Duration::ZERO, Duration::from_millis(20))
            .await
            .unwrap();

        let rollback_state = Arc::new(AcpFixtureState::default());
        let mut rollback =
            fixture_connection(FixtureScenario::RejectFastMode, Arc::clone(&rollback_state));
        let mut rollback_inbound = AcpInboundQueue::new(rollback.take_inbound().unwrap());
        let rollback_error = initialize_session(
            &rollback,
            &mut rollback_inbound,
            "/fixture/workspace",
            None,
            modes(SafetyMode::AskForApproval, InteractionMode::Build),
            Some(&ModelId::new("cursor-large".to_string()).unwrap()),
            &[ModelOptionSelection {
                key: "fastMode".to_string(),
                value: ModelOptionValue::Boolean(true),
            }],
            &context("rollback"),
        )
        .await
        .unwrap_err();
        assert_eq!(rollback_error.field.as_deref(), Some("modelOptions"));
        let received = rollback_state.received();
        let model_values = received
            .iter()
            .filter(|message| {
                message["method"] == "session/set_config_option"
                    && message["params"]["configId"] == "model"
            })
            .map(|message| message["params"]["value"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(model_values, ["cursor-large", "cursor-small"]);
        assert!(!request_methods(&received).contains(&"session/prompt"));
        rollback
            .stop(Duration::ZERO, Duration::from_millis(20))
            .await
            .unwrap();
    });
}

#[test]
fn turn_end_closes_open_tool_items_so_none_reach_the_next_turn() {
    let normalizer = AcpEventNormalizer::new_for_provider(
        ProviderInstanceId::new("cursor-instance-1".to_string()).unwrap(),
        ChatThreadId::new("thread-1".to_string()).unwrap(),
        ProviderSessionId::new("session-1".to_string()).unwrap(),
        "cursor",
        "Cursor",
    );
    let mut state = AcpRouteState::new(
        "cursor-session-fixture".to_string(),
        modes(SafetyMode::AskForApproval, InteractionMode::Build),
        None,
        Vec::new(),
        PathBuf::from("/fixture/workspace"),
    );
    let tool_call = |id: &str| {
        json!({
            "sessionId": "cursor-session-fixture",
            "update": {
                "sessionUpdate": "tool_call",
                "toolCallId": id,
                "title": "Run tests",
                "kind": "execute",
                "status": "in_progress"
            }
        })
    };
    let interrupted_items = |events: &[CanonicalRuntimeEvent]| {
        events
            .iter()
            .filter_map(|event| match &event.event {
                CanonicalEvent::ItemCompleted(item)
                    if item.status == ActivityStatus::Interrupted =>
                {
                    Some(item.item_id.clone())
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };

    state.active_turn_id = Some(ChatTurnId::new("turn-1".to_string()).unwrap());
    normalizer
        .normalize_session_update(&mut state, tool_call("tool-b"))
        .unwrap();
    normalizer
        .normalize_session_update(&mut state, tool_call("tool-a"))
        .unwrap();
    let completed = normalizer
        .finish_turn(&mut state, "end_turn", None)
        .unwrap();
    assert_eq!(interrupted_items(&completed), ["tool-a", "tool-b"]);
    assert!(matches!(
        completed.last().map(|event| &event.event),
        Some(CanonicalEvent::TurnCompleted(_))
    ));

    state.active_turn_id = Some(ChatTurnId::new("turn-2".to_string()).unwrap());
    let aborted = normalizer
        .interrupted(&mut state, "transport closed")
        .unwrap();
    assert!(interrupted_items(&aborted).is_empty());
    assert!(matches!(
        aborted.last().map(|event| &event.event),
        Some(CanonicalEvent::TurnAborted(_))
    ));
}

#[test]
fn session_load_drains_replayed_history_and_keeps_live_updates() {
    crate::test_block_on(async {
        let state = Arc::new(AcpFixtureState::default());
        let mut connection = fixture_connection(FixtureScenario::ReplayOnLoad, Arc::clone(&state));
        let mut inbound = AcpInboundQueue::new(connection.take_inbound().unwrap())
            .with_replay_idle(Duration::from_millis(200));
        let started = initialize_session(
            &connection,
            &mut inbound,
            "/fixture/workspace",
            Some("cursor-session-fixture"),
            modes(SafetyMode::AskForApproval, InteractionMode::Build),
            None,
            &[],
            &context("replay-load"),
        )
        .await
        .unwrap();
        assert_eq!(started.session_id, "cursor-session-fixture");
        let received = state.received();
        let permission_reply = received
            .iter()
            .find(|message| message["id"] == REPLAYED_PERMISSION_ID)
            .expect("the replayed permission request is answered");
        assert_eq!(
            permission_reply["result"]["outcome"]["outcome"],
            "cancelled"
        );

        let client = connection.client();
        let prompt = tokio::spawn(async move {
            client
                .request(
                    "session/prompt",
                    json!({ "sessionId": "cursor-session-fixture", "prompt": [] }),
                    &context("live-prompt"),
                )
                .await
        });
        let mut routed = Vec::new();
        loop {
            let message = tokio::time::timeout(Duration::from_secs(1), inbound.recv())
                .await
                .expect("the live update reaches the router")
                .expect("the transport stays open");
            let live = update_text(&message) == Some("Fixture response");
            routed.push(message);
            if live {
                break;
            }
        }
        assert!(
            routed
                .iter()
                .all(|message| update_text(message) != Some(REPLAYED_HISTORY_TEXT)),
            "replayed history never reaches the router: {routed:?}"
        );
        assert!(matches!(
            &routed[0],
            AcpInboundMessage::Notification { params, .. }
                if params["update"]["sessionUpdate"] == "available_commands_update"
        ));
        assert!(
            routed.iter().all(|message| !matches!(
                message,
                AcpInboundMessage::Notification { params, .. }
                    if matches!(
                        params["update"]["sessionUpdate"].as_str(),
                        Some("current_mode_update" | "config_option_update")
                    )
            )),
            "late mode and configuration updates are folded into the setup: {routed:?}"
        );
        let mode_requests = state
            .received()
            .into_iter()
            .filter(|message| {
                message["method"] == "session/set_config_option"
                    && message["params"]["configId"] == "mode"
            })
            .map(|message| message["params"]["value"].clone())
            .collect::<Vec<_>>();
        assert_eq!(
            mode_requests,
            [json!("code")],
            "the requested Build mode is applied over the late {LATE_MODE_ID} mode"
        );
        prompt.abort();
        connection
            .stop(Duration::ZERO, Duration::from_millis(20))
            .await
            .unwrap();
    });
}

fn update_text(message: &AcpInboundMessage) -> Option<&str> {
    match message {
        AcpInboundMessage::Notification { params, .. } => {
            params["update"]["content"]["text"].as_str()
        }
        _ => None,
    }
}

fn event_kind_present(events: &[CanonicalRuntimeEvent], expected: &str) -> bool {
    events.iter().any(|event| match expected {
        "content" => matches!(event.event, CanonicalEvent::ContentDelta(_)),
        "reasoning" => matches!(
            &event.event,
            CanonicalEvent::ContentDelta(delta)
                if delta.stream_kind == ContentStreamKind::ReasoningSummary
        ),
        "diff" => matches!(event.event, CanonicalEvent::DiffUpdated(_)),
        "plan" => matches!(event.event, CanonicalEvent::PlanUpdated(_)),
        "configured" => matches!(event.event, CanonicalEvent::SessionConfigured(_)),
        "unknown" => matches!(event.event, CanonicalEvent::Unknown(_)),
        "completed" => matches!(event.event, CanonicalEvent::TurnCompleted(_)),
        _ => false,
    })
}

#[test]
fn auto_edit_asks_for_repository_metadata_at_any_depth() {
    let workspace = TestDirectory::new("metadata-workspace");
    std::fs::create_dir_all(workspace.path().join(".git/hooks")).unwrap();
    std::fs::create_dir_all(workspace.path().join("vendor/lib/.git")).unwrap();
    std::fs::create_dir_all(workspace.path().join(".github/workflows")).unwrap();
    let edit = |path: &str| {
        let request = json!({
            "toolCall": {
                "toolCallId": "tool-metadata",
                "kind": "edit",
                "title": "Metadata edit",
                "rawInput": { "path": path }
            },
            "options": [
                { "optionId": "allow", "name": "Allow", "kind": "allow_once" },
                { "optionId": "deny", "name": "Deny", "kind": "reject_once" }
            ]
        });
        let parsed = parse_permission(&request, workspace.path()).unwrap();
        auto_permission_option(&parsed, SafetyMode::AskForApproval).is_some()
    };
    let absolute_config = workspace.path().join(".git/config");
    for protected in [
        ".git/config",
        ".GIT/config",
        ".git/hooks/pre-commit",
        "vendor/lib/.git/config",
        "new/.git/config",
        ".env",
        absolute_config.to_string_lossy().as_ref(),
    ] {
        assert!(!edit(protected), "{protected} must ask");
    }
    for editable in [".github/workflows/ci.yml", ".gitignore", "src/lib.rs"] {
        assert!(edit(editable), "{editable} must stay auto-approved");
    }
}

/// Each provider lists every covered path its documentation says it loads, or a path past the
/// digest bounds would run under a trust decision that never saw its content, and nothing it
/// never reads, so an oversized tree of another provider leaves it running.
#[test]
fn cursor_and_grok_read_their_verified_configuration_paths() {
    use crate::ProviderDriver;
    use ProviderConfigurationPath as Covered;

    let home = TestDirectory::new("configuration-paths");
    let cursor = AcpProviderDriver::new(&CURSOR_PROFILE, configuration(home.path(), None)).unwrap();
    let mut grok_configuration = configuration(home.path(), None);
    grok_configuration.family_id = ProviderFamilyId::new("grok").unwrap();
    let grok = AcpProviderDriver::new(&GROK_PROFILE, grok_configuration).unwrap();

    for (driver, loaded, never_read) in [
        (
            &cursor,
            &[
                Covered::Cursor,
                Covered::CursorRules,
                Covered::ClaudeSettings,
                Covered::ClaudeLocalSettings,
                Covered::ClaudeSkills,
                Covered::Codex,
            ][..],
            &[
                Covered::OpenCodeJson,
                Covered::OpenCodeJsonc,
                Covered::OpenCode,
                Covered::Grok,
            ][..],
        ),
        (
            &grok,
            &[
                Covered::Grok,
                Covered::ProjectMcp,
                Covered::ClaudeSettings,
                Covered::ClaudeSkills,
                Covered::ClaudeAgents,
                Covered::Cursor,
            ][..],
            &[
                Covered::OpenCodeJson,
                Covered::OpenCodeJsonc,
                Covered::OpenCode,
                Covered::Codex,
            ][..],
        ),
    ] {
        let reads = driver.project_configuration_paths();
        let name = driver.metadata().display_name;
        for path in loaded {
            assert!(reads.contains(path), "{name} loads {path:?}");
        }
        for path in never_read {
            assert!(!reads.contains(path), "{name} never loads {path:?}");
        }
    }
}

/// Cursor writes files and, under a permissive project allowlist, runs the shell without asking
/// the client, so Cursor and generic agents claim no folder boundary. Grok claims them only when
/// the sandbox confines its process on this device.
#[test]
fn acp_profiles_hold_conversation_boundaries_unless_grok_is_confined() {
    use crate::ProviderDriver;

    let home = TestDirectory::new("authority-support");
    let cursor = AcpProviderDriver::new(&CURSOR_PROFILE, configuration(home.path(), None)).unwrap();
    let mut grok_configuration = configuration(home.path(), None);
    grok_configuration.family_id = ProviderFamilyId::new("grok").unwrap();
    let grok = AcpProviderDriver::new(&GROK_PROFILE, grok_configuration).unwrap();
    let generic =
        AcpProviderDriver::new(&GENERIC_PROFILE, generic_configuration(home.path(), None)).unwrap();

    for driver in [&cursor, &generic] {
        let name = driver.metadata().display_name;
        let support = driver.authority_support();
        assert!(support.isolated_conversation, "{name}");
        assert!(support.internal_host_tools, "{name}");
        for (flag, held) in [
            ("deny_shell", support.deny_shell),
            ("read_only_root", support.read_only_root),
            ("writable_root", support.writable_root),
            ("confined_commands", support.confined_commands),
            ("network_boundary", support.network_boundary),
            ("classified_publish", support.classified_publish),
            ("person_approved_commands", support.person_approved_commands),
        ] {
            assert!(!held, "{name} must not claim {flag}");
        }
    }
    assert_eq!(
        grok.authority_support(),
        super::families::grok::confinement::grok_authority_support(
            crate::confinement::sandbox_helper().is_some()
        )
    );
}

#[test]
fn cursor_versions_admit_against_the_tested_range() {
    use crate::registry::{admits_sessions, refused_version};
    for (version, admission) in [
        ("2026.04.07", ProviderVersionAdmission::BelowMinimum),
        (MINIMUM_CURSOR_VERSION, ProviderVersionAdmission::Supported),
        ("2026.04.08-abc1234", ProviderVersionAdmission::Supported),
        ("2026.05.01", ProviderVersionAdmission::Supported),
        ("2026.11.11", ProviderVersionAdmission::Supported),
        ("2026.11.12", ProviderVersionAdmission::UntestedNewer),
        ("2031.01.01", ProviderVersionAdmission::UntestedNewer),
    ] {
        let parsed = parse_version(version).unwrap();
        let result = ensure_supported_version(parsed);
        assert_eq!(result.is_ok(), admits_sessions(admission), "{version}");
        match result {
            Ok(admitted) => assert_eq!(admitted, admission, "{version}"),
            Err(error) => assert_eq!(
                refused_version(&error),
                Some((admission, parsed.to_string())),
                "{version}"
            ),
        }
    }
}

#[test]
fn grok_versions_admit_against_the_tested_range() {
    use crate::registry::{admits_sessions, refused_version};
    for (version, admission) in [
        ("0.2.40", ProviderVersionAdmission::BelowMinimum),
        ("1.0.116", ProviderVersionAdmission::BelowMinimum),
        ("2026.04.08-a1b2c3d", ProviderVersionAdmission::BelowMinimum),
        ("2.0.20", ProviderVersionAdmission::BelowMinimum),
        ("2.0.21", ProviderVersionAdmission::Supported),
        ("2.0.25", ProviderVersionAdmission::Supported),
        ("2.1.0", ProviderVersionAdmission::UntestedNewer),
        ("3.0.0-alpha.1", ProviderVersionAdmission::AtOrAboveCeiling),
        ("3.0.0", ProviderVersionAdmission::AtOrAboveCeiling),
        ("stable", ProviderVersionAdmission::Unreadable),
    ] {
        let result = ensure_supported_grok_version(version);
        assert_eq!(result.is_ok(), admits_sessions(admission), "{version}");
        match result {
            Ok(admitted) => assert_eq!(admitted, admission, "{version}"),
            Err(error) => assert_eq!(
                refused_version(&error),
                Some((admission, version.to_string())),
                "{version}"
            ),
        }
    }
}

#[test]
fn a_grok_version_is_read_only_from_the_output_of_that_program() {
    for (output, version) in [
        (
            "grok 2.0.25 (d45bc0d81417, public 1.0.116) [unified]\n",
            Some("2.0.25"),
        ),
        ("grok 1.0.116 (0a1b2c3d4e5f)\n", Some("1.0.116")),
        ("2026.04.08-a1b2c3d\n", Some("2026.04.08-a1b2c3d")),
        ("2.4.1\n", None),
        ("agent 2.4.1\n", None),
        ("grok unknown\n", None),
        ("", None),
    ] {
        assert_eq!(reported_grok_version(output), version, "{output}");
    }
}

#[test]
fn a_grok_version_below_the_minimum_names_the_command_of_its_own_line() {
    for (version, command) in [
        ("1.0.116", "grok update --channel unified"),
        ("2026.04.08-a1b2c3d", "cursor-agent update --channel grok"),
        ("2.0.20", "grok update"),
    ] {
        let error = ensure_supported_grok_version(version).unwrap_err();
        assert!(
            error.message.contains(&format!("run `{command}` to get")),
            "{}",
            error.message
        );
    }
}

#[test]
fn cursor_agents_need_the_confined_build_only_where_the_helper_confines_them() {
    assert_eq!(
        cursor_agent_minimum_version("2026.11.10", true).as_deref(),
        Some("2026.11.11")
    );
    assert_eq!(cursor_agent_minimum_version("2026.11.11", true), None);
    assert_eq!(cursor_agent_minimum_version("2026.11.10", false), None);
    assert_eq!(cursor_agent_minimum_version("unreadable", true), None);
}

#[test]
fn auth_selection_follows_advertised_methods() {
    let select = |preference, initialize: &AcpInitializeResponse| {
        select_auth_method(&GROK_PROFILE, preference, initialize)
    };
    let cursor_preference = auth_preference(&CURSOR_PROFILE, false, None);
    let grok_cached = auth_preference(&GROK_PROFILE, false, None);
    let grok_api_key = auth_preference(&GROK_PROFILE, true, None);

    let none = minimal_initialize(json!({}));
    assert_eq!(select(cursor_preference, &none).unwrap(), None);
    assert_eq!(
        select(AcpAuthPreference::Configured(None), &none).unwrap(),
        None
    );

    let cursor = parse_initialize(initialize_response(true)).unwrap();
    assert_eq!(
        select(cursor_preference, &cursor).unwrap().as_deref(),
        Some(CURSOR_AUTH_METHOD)
    );
    assert_eq!(
        select(grok_api_key, &cursor).unwrap_err().code,
        ChatErrorCode::AuthenticationRequired
    );

    let grok = parse_initialize(json!({
        "protocolVersion": 1,
        "agentCapabilities": {},
        "authMethods": [{ "id": "cached_token", "name": "Cached token" }]
    }))
    .unwrap();
    assert_eq!(
        select(grok_cached, &grok).unwrap().as_deref(),
        Some("cached_token")
    );
    assert!(select(grok_api_key, &grok).is_err());
}

/// Grok advertises only `grok.com`, which starts a sign-in, when its home has no account and when
/// it cannot use the key, so the method is refused with what the person has to do.
#[test]
fn grok_never_starts_a_sign_in_for_a_missing_account_or_a_refused_key() {
    let signed_out = parse_initialize(json!({
        "protocolVersion": 1,
        "agentCapabilities": {},
        "authMethods": [{
            "id": "grok.com",
            "name": "Grok Build",
            "description": "Sign in with Grok Build"
        }]
    }))
    .unwrap();
    for (uses_api_key, message) in [
        (
            false,
            "xAI is signed out, so run `grok login` in a terminal",
        ),
        (true, "xAI did not accept the configured API key"),
    ] {
        let error = select_auth_method(
            &GROK_PROFILE,
            auth_preference(&GROK_PROFILE, uses_api_key, None),
            &signed_out,
        )
        .unwrap_err();
        assert_eq!(error.code, ChatErrorCode::AuthenticationRequired);
        assert_eq!(error.message, message);
    }
}

#[test]
fn generic_auth_uses_only_the_configured_method() {
    let generic = parse_initialize(json!({
        "protocolVersion": 1,
        "agentCapabilities": {},
        "authMethods": [
            { "id": "oauth", "name": "Browser sign in" },
            { "id": "api-key", "name": "API key" }
        ]
    }))
    .unwrap();
    assert_eq!(
        select_auth_method(
            &GENERIC_PROFILE,
            auth_preference(&GENERIC_PROFILE, false, Some("api-key")),
            &generic
        )
        .unwrap()
        .as_deref(),
        Some("api-key")
    );
    for configured in [None, Some("password")] {
        let error = select_auth_method(
            &GENERIC_PROFILE,
            auth_preference(&GENERIC_PROFILE, false, configured),
            &generic,
        )
        .unwrap_err();
        assert_eq!(error.code, ChatErrorCode::AuthenticationRequired);
        assert!(
            error.message.contains("Browser sign in (oauth)"),
            "{error:?}"
        );
        assert!(error.message.contains("API key (api-key)"), "{error:?}");
    }
}

#[test]
fn probe_capabilities_keep_session_dependent_entries_potential() {
    let initialize = minimal_initialize(json!({}));
    let capabilities = negotiated_capabilities_for(
        &CURSOR_PROFILE,
        &initialize,
        None,
        ObservedAcpCapabilities::default(),
    );
    assert!(capabilities.supports(ProviderCapability::NativePlan));
    assert!(capabilities.supports(ProviderCapability::DynamicModelChange));
    assert!(!capabilities.supports(ProviderCapability::NativeResume));
    assert!(!capabilities.supports(ProviderCapability::Images));
}

#[test]
fn generic_capability_table_omits_vendor_extensions() {
    let generic = acp_capability_kinds(&GENERIC_PROFILE);
    for vendor_only in [
        ProviderCapability::StructuredQuestions,
        ProviderCapability::StructuredPlans,
        ProviderCapability::ProviderDiffs,
    ] {
        assert!(!generic.contains(&vendor_only), "{vendor_only:?}");
        assert!(
            acp_capability_kinds(&CURSOR_PROFILE).contains(&vendor_only),
            "{vendor_only:?}"
        );
    }
    for standard in [
        ProviderCapability::Approvals,
        ProviderCapability::DynamicModelChange,
        ProviderCapability::FileReferences,
        ProviderCapability::NativeResume,
        ProviderCapability::ContextUsage,
        ProviderCapability::CostReporting,
    ] {
        assert!(generic.contains(&standard), "{standard:?}");
    }
}

#[test]
fn resource_links_stay_inside_the_workspace() {
    let workspace = TestDirectory::new("resource-link");
    let link =
        super::operations::resource_link(workspace.path(), "docs/read me.md", "ACP agent").unwrap();
    let expected = reqwest::Url::from_file_path(workspace.path().join("docs/read me.md")).unwrap();
    assert_eq!(link["type"], "resource_link");
    assert_eq!(link["uri"], expected.as_str());
    assert!(expected.as_str().contains("read%20me.md"));
    assert_eq!(link["name"], "read me.md");
    assert_eq!(link["title"], "docs/read me.md");
    for escaping in [
        "../secret",
        "/etc/passwd",
        "docs/../../secret",
        "./main.rs",
        "a\0b",
        "",
    ] {
        assert_eq!(
            super::operations::resource_link(workspace.path(), escaping, "ACP agent")
                .unwrap_err()
                .code,
            ChatErrorCode::Validation,
            "{escaping:?}"
        );
    }
}
