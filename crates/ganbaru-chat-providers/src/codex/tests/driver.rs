use super::*;

#[test]
fn mcp_status_without_task_uses_standalone_app_server() {
    crate::test_block_on(async {
        let workspace = TestDirectory::new("mcp-status-draft");
        let (mut driver, fixture) = fixture_driver(workspace.path(), FixtureScenario::Healthy);

        let status = driver
            .read_mcp_status(
                McpStatusRequest {
                    session_id: None,
                    working_directory: Some(workspace.path().to_path_buf()),
                    project_configuration: ProjectConfigurationAccess::Restricted,
                },
                &context("mcp-status-draft"),
            )
            .await
            .unwrap();

        assert_eq!(status.servers.len(), 1);
        assert_eq!(status.servers[0].name, "openaiDeveloperDocs");
        assert_eq!(
            status.servers[0].auth_status.as_deref(),
            Some("unsupported")
        );
        assert!(status.servers[0].enabled);
        assert_eq!(status.servers[0].runtime_status.as_deref(), Some("ready"));
        let received = fixture.received();
        let request = received
            .iter()
            .find(|message| message["method"] == "mcpServerStatus/list")
            .unwrap();
        assert!(request["params"]["threadId"].is_null());
        assert!(received.iter().all(|message| {
            !matches!(
                message["method"].as_str(),
                Some("thread/start" | "thread/resume")
            )
        }));
    });
}

#[test]
fn rejected_turn_start_releases_the_active_turn() {
    crate::test_block_on(async {
        let workspace = TestDirectory::new("driver-turn-rejected");
        let (mut driver, _fixture) =
            fixture_driver(workspace.path(), FixtureScenario::TurnNotInProgress);
        let sink: Arc<dyn ProviderEventSink> = Arc::new(RecordingSink::default());
        let snapshot = driver
            .start_session(start_request(workspace.path()), sink, &context("start"))
            .await
            .unwrap();

        let error = driver
            .send_turn(
                fixture_turn(&snapshot.session_id, "build"),
                &context("send"),
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, ChatErrorCode::Protocol);

        driver
            .compact_context(
                CompactContextRequest {
                    session_id: snapshot.session_id.clone(),
                    turn_id: identifier("chat-turn-compact", ChatTurnId::new),
                },
                &context("compact"),
            )
            .await
            .unwrap();
    });
}

#[test]
fn driver_fixture_covers_fresh_plan_interrupt_and_shutdown() {
    crate::test_block_on(async {
        let workspace = TestDirectory::new("driver-fresh");
        let (mut driver, fixture) = fixture_driver(workspace.path(), FixtureScenario::Healthy);
        let sink = Arc::new(RecordingSink::default());
        let sink_trait: Arc<dyn ProviderEventSink> = sink.clone();
        let snapshot = driver
            .start_session(
                start_request(workspace.path()),
                sink_trait,
                &context("start"),
            )
            .await
            .unwrap();
        assert_eq!(
            snapshot.provider_thread_id.as_ref().unwrap().as_str(),
            "fixture-thread-new"
        );
        assert_eq!(snapshot.state, ProviderSessionState::Ready);
        assert_eq!(
            snapshot.resume_cursor.as_ref().unwrap().value["threadId"],
            "fixture-thread-new"
        );

        let mcp_status = driver
            .read_mcp_status(
                McpStatusRequest {
                    session_id: Some(snapshot.session_id.clone()),
                    working_directory: None,
                    project_configuration: ProjectConfigurationAccess::Restricted,
                },
                &context("mcp-status-live"),
            )
            .await
            .unwrap();
        assert_eq!(mcp_status.servers[0].name, "openaiDeveloperDocs");

        let receipt = driver
            .send_turn(fixture_turn(&snapshot.session_id, "plan"), &context("send"))
            .await
            .unwrap();
        assert_eq!(
            receipt.provider_turn_id.as_ref().unwrap().as_str(),
            "fixture-provider-turn"
        );
        driver
            .interrupt_turn(
                InterruptTurnRequest {
                    command: ChatCommandContext {
                        client_command_id: identifier("interrupt-command", ChatCommandId::new),
                        expected_thread_revision: Some(3),
                    },
                    session_id: snapshot.session_id.clone(),
                    turn_id: identifier("chat-turn-fixture", ChatTurnId::new),
                },
                &context("interrupt"),
            )
            .await
            .unwrap();
        wait_for_event(&sink, |event| {
            matches!(
                event.event,
                CanonicalEvent::TurnCompleted(ref turn)
                    if turn.state == ChatTurnState::Interrupted
            )
        })
        .await;
        driver
            .stop_session(
                StopSessionRequest {
                    session_id: snapshot.session_id,
                    force: false,
                },
                &context("stop"),
            )
            .await
            .unwrap();
        for _ in 0..100 {
            if fixture.closed.load(Ordering::Acquire) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert!(fixture.closed.load(Ordering::Acquire));

        let received = fixture.received();
        assert!(
            received
                .iter()
                .any(|message| message["method"] == "thread/start")
        );
        let turn = received
            .iter()
            .find(|message| message["method"] == "turn/start")
            .unwrap();
        assert_eq!(turn["params"]["collaborationMode"]["mode"], "plan");
        assert_eq!(turn["params"]["approvalPolicy"], "on-request");
        assert!(
            received
                .iter()
                .any(|message| message["method"] == "turn/interrupt")
        );
        assert!(
            received
                .iter()
                .any(|message| message["method"] == "config/mcpServer/reload")
        );
        let mcp_request = received
            .iter()
            .find(|message| message["method"] == "mcpServerStatus/list")
            .unwrap();
        assert_eq!(mcp_request["params"]["threadId"], "fixture-thread-new");
    });
}

fn organizational_scope_driver(
    workspace: &Path,
    scope: Option<ProviderOrganizationalScope>,
) -> (CodexProviderDriver, Arc<AppServerFixtureState>) {
    fixture_driver_with(workspace, FixtureScenario::Organizational, |config| {
        if let Some(server) = config.internal_mcp.as_mut() {
            server.organizational_scope = scope;
        }
    })
}

#[test]
fn organizational_fixture_verifies_permissions_and_mcp_before_dispatch() {
    crate::test_block_on(async {
        for (scope, expected_profile) in [
            (
                ProviderOrganizationalScope::Conversation,
                ORGANIZATIONAL_READ_PERMISSION_PROFILE,
            ),
            (
                ProviderOrganizationalScope::Folder {
                    capability: ProviderFolderCapability::Read,
                },
                ORGANIZATIONAL_READ_PERMISSION_PROFILE,
            ),
            (
                ProviderOrganizationalScope::Folder {
                    capability: ProviderFolderCapability::Edit,
                },
                ORGANIZATIONAL_PERMISSION_PROFILE,
            ),
            (
                ProviderOrganizationalScope::Folder {
                    capability: ProviderFolderCapability::Execute,
                },
                ORGANIZATIONAL_PERMISSION_PROFILE,
            ),
            (
                ProviderOrganizationalScope::Scratch,
                ORGANIZATIONAL_PERMISSION_PROFILE,
            ),
        ] {
            let workspace = TestDirectory::new("driver-organizational");
            let (mut driver, fixture) = organizational_scope_driver(workspace.path(), Some(scope));
            let sink: Arc<dyn ProviderEventSink> = Arc::new(RecordingSink::default());
            let snapshot = driver
                .start_session(
                    start_request(workspace.path()),
                    sink,
                    &context("organizational-start"),
                )
                .await
                .unwrap();

            driver
                .send_turn(
                    fixture_turn(&snapshot.session_id, "build"),
                    &context("organizational-send"),
                )
                .await
                .unwrap();

            let received = fixture.received();
            let thread = received
                .iter()
                .find(|message| message["method"] == "thread/start")
                .unwrap();
            let turn = received
                .iter()
                .find(|message| message["method"] == "turn/start")
                .unwrap();
            for request in [thread, turn] {
                assert_eq!(request["params"]["permissions"], expected_profile);
                assert_eq!(
                    request["params"]["runtimeWorkspaceRoots"],
                    json!([workspace.path()])
                );
                assert!(request["params"].get("sandbox").is_none());
                assert!(request["params"].get("sandboxPolicy").is_none());
            }
            let turn_position = received
                .iter()
                .position(|message| message["method"] == "turn/start")
                .unwrap();
            let mcp_status_positions = received
                .iter()
                .enumerate()
                .filter_map(|(index, message)| {
                    (message["method"] == "mcpServerStatus/list").then_some(index)
                })
                .collect::<Vec<_>>();
            assert!(mcp_status_positions.len() >= 2);
            assert!(
                mcp_status_positions
                    .iter()
                    .any(|index| *index < turn_position)
            );
            for request_id in [
                "fixture-organizational-escalation",
                "fixture-organizational-file-change",
            ] {
                let response = wait_for_fixture_message(&fixture, |message| {
                    message["id"] == request_id && message.get("result").is_some()
                })
                .await;
                assert_eq!(response["result"]["decision"], "decline", "{request_id}");
            }

            driver
                .stop_session(
                    StopSessionRequest {
                        session_id: snapshot.session_id,
                        force: true,
                    },
                    &context("organizational-stop"),
                )
                .await
                .unwrap();
        }
    });
}

#[test]
fn organizational_session_without_a_scope_fails_before_launch() {
    crate::test_block_on(async {
        let workspace = TestDirectory::new("driver-organizational-unscoped");
        let (mut driver, fixture) = organizational_scope_driver(workspace.path(), None);
        let sink: Arc<dyn ProviderEventSink> = Arc::new(RecordingSink::default());
        let error = driver
            .start_session(
                start_request(workspace.path()),
                sink,
                &context("organizational-unscoped-start"),
            )
            .await
            .unwrap_err();

        assert_eq!(error.code, ChatErrorCode::Permission);
        assert_eq!(fixture.connections.load(Ordering::Acquire), 0);
    });
}

#[test]
fn a_device_without_the_codex_sandbox_refuses_folder_and_scratch_scopes_before_launch() {
    crate::test_block_on(async {
        for scope in [
            ProviderOrganizationalScope::Folder {
                capability: ProviderFolderCapability::Read,
            },
            ProviderOrganizationalScope::Folder {
                capability: ProviderFolderCapability::Edit,
            },
            ProviderOrganizationalScope::Folder {
                capability: ProviderFolderCapability::Execute,
            },
            ProviderOrganizationalScope::Scratch,
        ] {
            let workspace = TestDirectory::new("driver-organizational-no-sandbox");
            let (mut driver, fixture) = organizational_scope_driver(workspace.path(), Some(scope));
            driver.set_test_sandbox_starts(false);
            let sink: Arc<dyn ProviderEventSink> = Arc::new(RecordingSink::default());
            let error = driver
                .start_session(
                    start_request(workspace.path()),
                    sink,
                    &context("organizational-no-sandbox-start"),
                )
                .await
                .unwrap_err();

            assert_eq!(error.code, ChatErrorCode::Permission, "{scope:?}");
            assert!(error.message.contains("command sandbox"), "{scope:?}");
            assert_eq!(fixture.connections.load(Ordering::Acquire), 0, "{scope:?}");
        }
    });
}

#[test]
fn a_device_without_the_codex_sandbox_still_opens_conversations() {
    crate::test_block_on(async {
        let workspace = TestDirectory::new("driver-organizational-conversation-no-sandbox");
        let (mut driver, _fixture) = organizational_scope_driver(
            workspace.path(),
            Some(ProviderOrganizationalScope::Conversation),
        );
        driver.set_test_sandbox_starts(false);
        let sink: Arc<dyn ProviderEventSink> = Arc::new(RecordingSink::default());
        let snapshot = driver
            .start_session(
                start_request(workspace.path()),
                sink,
                &context("organizational-conversation-no-sandbox-start"),
            )
            .await
            .unwrap();

        assert_eq!(
            driver.authority_support(),
            organizational_conversation_support()
        );
        driver
            .stop_session(
                StopSessionRequest {
                    session_id: snapshot.session_id,
                    force: true,
                },
                &context("organizational-conversation-no-sandbox-stop"),
            )
            .await
            .unwrap();
    });
}

#[test]
fn authority_support_follows_the_codex_sandbox_check() {
    let workspace = TestDirectory::new("driver-authority-sandbox");
    let (mut driver, _fixture) = fixture_driver(workspace.path(), FixtureScenario::Healthy);
    assert_eq!(
        driver.authority_support(),
        organizational_authority_support()
    );
    driver.set_test_sandbox_starts(false);
    let support = driver.authority_support();
    assert_eq!(support, organizational_conversation_support());
    assert!(support.isolated_conversation && support.internal_host_tools);
    assert!(!support.read_only_root && !support.writable_root && !support.deny_shell);
    assert!(!support.confined_commands && !support.network_boundary);
}

#[test]
fn organizational_session_rejects_a_profile_wider_than_the_scope() {
    crate::test_block_on(async {
        let workspace = TestDirectory::new("driver-organizational-mismatch");
        let (mut driver, fixture) = organizational_scope_driver(
            workspace.path(),
            Some(ProviderOrganizationalScope::Folder {
                capability: ProviderFolderCapability::Read,
            }),
        );
        // The app server reports the writable profile although the launch asked for read.
        *fixture.organizational_access.lock().unwrap() = Some(CodexOrganizationalAccess::Edit);
        let sink: Arc<dyn ProviderEventSink> = Arc::new(RecordingSink::default());
        let error = driver
            .start_session(
                start_request(workspace.path()),
                sink,
                &context("organizational-mismatch-start"),
            )
            .await
            .unwrap_err();

        assert_eq!(error.code, ChatErrorCode::ConfigurationInvalid);
        assert!(
            !fixture
                .received()
                .iter()
                .any(|message| message["method"] == "thread/start")
        );
    });
}

#[test]
fn driver_fixture_covers_native_resume_and_confirmed_missing_fallback() {
    crate::test_block_on(async {
        for (scenario, expected_thread, expects_fallback) in [
            (FixtureScenario::Healthy, "provider-thread-existing", false),
            (
                FixtureScenario::ResumeWithoutStarted,
                "provider-thread-existing",
                false,
            ),
            (FixtureScenario::ResumeMissing, "fixture-thread-new", true),
        ] {
            let workspace = TestDirectory::new("driver-resume");
            let (mut driver, fixture) = fixture_driver(workspace.path(), scenario);
            let direct_config = configuration(workspace.path(), None);
            let layout = resolve_codex_home_layout(
                &direct_config,
                &CodexProviderSettings::parse(&direct_config).unwrap(),
            )
            .unwrap();
            let sink = Arc::new(RecordingSink::default());
            let sink_trait: Arc<dyn ProviderEventSink> = sink.clone();
            let request: ResumeSessionRequest = serde_json::from_value(json!({
                "threadId": "chat-thread-fixture",
                "workspace": {
                    "workingFolderId": "workspace-fixture",
                    "canonicalPath": workspace.path(),
                    "repositoryKind": "none",
                    "repositoryIdentity": null
                },
                "providerInstanceId": "codex-instance-1",
                "providerThreadId": "provider-thread-existing",
                "continuationGroupId": layout.continuation_group_with_authority(false).unwrap(),
                "resumeCursor": {
                    "schemaVersion": 1,
                    "value": { "threadId": "provider-thread-existing" }
                },
                "modes": { "safetyMode": "ask_for_approval", "interactionMode": "build" }
            }))
            .unwrap();
            let snapshot = driver
                .resume_session(request, sink_trait, &context("resume"))
                .await
                .unwrap();
            assert_eq!(
                snapshot.provider_thread_id.as_ref().unwrap().as_str(),
                expected_thread
            );
            assert_eq!(
                sink.events().iter().any(|event| matches!(
                    &event.event,
                    CanonicalEvent::RuntimeWarning(warning)
                        if warning.code == "codex_resume_not_found_fresh_start"
                )),
                expects_fallback
            );
            let received = fixture.received();
            assert!(
                received
                    .iter()
                    .any(|message| message["method"] == "thread/resume")
            );
            assert_eq!(
                received
                    .iter()
                    .any(|message| message["method"] == "thread/start"),
                expects_fallback
            );
            driver
                .stop_session(
                    StopSessionRequest {
                        session_id: snapshot.session_id,
                        force: true,
                    },
                    &context("stop-resume"),
                )
                .await
                .unwrap();
        }
    });
}

#[test]
fn driver_fixture_routes_native_approval_and_structured_question() {
    crate::test_block_on(async {
        for scenario in [
            FixtureScenario::CommandApproval,
            FixtureScenario::StructuredQuestion,
        ] {
            let workspace = TestDirectory::new("driver-request");
            let (mut driver, fixture) = fixture_driver(workspace.path(), scenario);
            let sink = Arc::new(RecordingSink::default());
            let sink_trait: Arc<dyn ProviderEventSink> = sink.clone();
            let snapshot = driver
                .start_session(
                    start_request(workspace.path()),
                    sink_trait,
                    &context("start"),
                )
                .await
                .unwrap();
            driver
                .send_turn(
                    fixture_turn(&snapshot.session_id, "build"),
                    &context("send"),
                )
                .await
                .unwrap();

            match scenario {
                FixtureScenario::CommandApproval => {
                    let opened = wait_for_event(&sink, |event| {
                        matches!(event.event, CanonicalEvent::RequestOpened(_))
                    })
                    .await;
                    let provider_request_id = opened.provider_request_id.unwrap();
                    driver
                        .resolve_approval(
                            ResolveApprovalRequest {
                                command: ChatCommandContext {
                                    client_command_id: identifier(
                                        "approval-command",
                                        ChatCommandId::new,
                                    ),
                                    expected_thread_revision: Some(3),
                                },
                                session_id: snapshot.session_id.clone(),
                                request_id: identifier("chat-request", ChatRequestId::new),
                                provider_request_id,
                                decision: ApprovalDecision {
                                    kind: ApprovalDecisionKind::AllowOnce,
                                    provider_option_id: Some("accept".to_string()),
                                    updated_tool_input: None,
                                },
                            },
                            &context("approve"),
                        )
                        .await
                        .unwrap();
                    wait_for_event(&sink, |event| {
                        matches!(event.event, CanonicalEvent::RequestResolved(_))
                    })
                    .await;
                    let response = wait_for_fixture_message(&fixture, |message| {
                        message["id"] == "fixture-approval" && message.get("result").is_some()
                    })
                    .await;
                    assert_eq!(response["result"]["decision"], "accept");
                }
                FixtureScenario::StructuredQuestion => {
                    let opened = wait_for_event(&sink, |event| {
                        matches!(event.event, CanonicalEvent::UserInputRequested(_))
                    })
                    .await;
                    let provider_request_id = opened.provider_request_id.unwrap();
                    let CanonicalEvent::UserInputRequested(requested) = opened.event else {
                        unreachable!();
                    };
                    assert!(!requested.questions[0].multiple);
                    assert!(requested.questions[0].free_form_allowed);
                    driver
                        .resolve_user_input(
                            ResolveUserInputRequest {
                                command: ChatCommandContext {
                                    client_command_id: identifier(
                                        "question-command",
                                        ChatCommandId::new,
                                    ),
                                    expected_thread_revision: Some(3),
                                },
                                session_id: snapshot.session_id.clone(),
                                request_id: identifier("chat-question", ChatRequestId::new),
                                provider_request_id,
                                answers: vec![UserInputAnswer {
                                    question_id: "strategy".to_string(),
                                    selected_option_ids: vec!["q0-option-0".to_string()],
                                    free_form_text: None,
                                    attachment_ids: Vec::new(),
                                }],
                            },
                            &context("answer"),
                        )
                        .await
                        .unwrap();
                    wait_for_event(&sink, |event| {
                        matches!(event.event, CanonicalEvent::UserInputResolved(_))
                    })
                    .await;
                    let response = wait_for_fixture_message(&fixture, |message| {
                        message["id"] == "fixture-question" && message.get("result").is_some()
                    })
                    .await;
                    assert_eq!(
                        response["result"]["answers"]["strategy"]["answers"][0],
                        "Focused"
                    );
                }
                _ => unreachable!(),
            }
            driver
                .stop_session(
                    StopSessionRequest {
                        session_id: snapshot.session_id,
                        force: true,
                    },
                    &context("stop-request"),
                )
                .await
                .unwrap();
        }
    });
}

#[test]
fn driver_probe_distinguishes_authentication_and_protocol_failure() {
    crate::test_block_on(async {
        for (scenario, expected_state) in [
            (
                FixtureScenario::AuthenticationRequired,
                ProbeState::AuthenticationRequired,
            ),
            (
                FixtureScenario::MalformedInitialize,
                ProbeState::UnsupportedVersion,
            ),
        ] {
            let workspace = TestDirectory::new("driver-probe");
            let (mut driver, _fixture) = fixture_driver(workspace.path(), scenario);
            let probe = driver.probe(&context("probe")).await.unwrap();
            assert_eq!(probe.state, expected_state);
        }
    });
}

#[test]
fn healthy_probe_retains_the_discovered_model_catalog() {
    crate::test_block_on(async {
        let workspace = TestDirectory::new("driver-probe-models");
        let (mut driver, _fixture) = fixture_driver(workspace.path(), FixtureScenario::Healthy);

        let probe = driver.probe(&context("probe-models")).await.unwrap();
        let catalog = driver.cached_model_catalog().unwrap();

        assert_eq!(probe.state, ProbeState::Healthy);
        assert!(!catalog.models.is_empty());
        assert_eq!(catalog.instance_id, probe.instance_id);
    });
}

#[test]
fn process_environment_cannot_override_codex_home() {
    let shared = TestDirectory::new("environment-shared");
    let mut config = configuration(shared.path(), None);
    config.environment =
        BTreeMap::from([("CODEX_HOME".to_string(), "/untrusted/override".to_string())]);
    let layout = CodexHomeLayout {
        shared_home: shared.path().to_path_buf(),
        effective_home: shared.path().to_path_buf(),
        shadowed: false,
    };
    assert!(codex_process_environment(&config, &layout).is_err());
}

#[cfg(unix)]
#[test]
fn provider_path_falls_back_to_the_standard_pnpm_user_directory() {
    use std::os::unix::fs::PermissionsExt;

    let home = TestDirectory::new("provider-path-home");
    let bin = home.path().join(".local").join("share").join("pnpm");
    fs::create_dir_all(&bin).unwrap();
    let executable = bin.join("codex");
    fs::write(&executable, "#!/bin/sh\nexit 0\n").unwrap();
    let mut permissions = fs::metadata(&executable).unwrap().permissions();
    permissions.set_mode(0o700);
    fs::set_permissions(&executable, permissions).unwrap();
    let mut environment = BTreeMap::from([("PATH".to_string(), "/usr/bin".to_string())]);

    append_fallback_executable_directories(&mut environment, home.path());
    let resolved = resolve_codex_executable("codex", &environment).unwrap();

    assert_eq!(resolved.executable, executable);
    assert!(resolved.prefix_arguments.is_empty());
}

#[cfg(unix)]
#[test]
fn provider_path_skips_programs_in_folders_any_user_can_write() {
    use std::os::unix::fs::PermissionsExt;

    let root = TestDirectory::new("provider-path-shared");
    let shared = root.path().join("shared");
    let private = root.path().join("private");
    for directory in [&shared, &private] {
        fs::create_dir_all(directory).unwrap();
        let executable = directory.join("codex");
        fs::write(&executable, "#!/bin/sh\nexit 0\n").unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).unwrap();
    }
    fs::set_permissions(&shared, fs::Permissions::from_mode(0o1777)).unwrap();
    let path = format!("relative::{}:{}", shared.display(), private.display());
    let environment = BTreeMap::from([("PATH".to_string(), path)]);

    let resolved = resolve_codex_executable("codex", &environment).unwrap();

    assert_eq!(resolved.executable, private.join("codex"));
    fs::set_permissions(&shared, fs::Permissions::from_mode(0o755)).unwrap();
}

fn fixture_endpoint(token: &str) -> ProviderInternalMcpConfig {
    ProviderInternalMcpConfig {
        name: "ganbaru-chat".to_string(),
        url: "http://127.0.0.1:41827/mcp".to_string(),
        bearer_token: token.to_string(),
        organizational_authority: false,
        pre_approved_tools: Vec::new(),
        conditional_tools: Vec::new(),
        organizational_scope: None,
    }
}

fn reload_count(fixture: &AppServerFixtureState) -> usize {
    fixture
        .received()
        .iter()
        .filter(|message| message["method"] == "config/mcpServer/reload")
        .count()
}

async fn start_default_reload_session(
    workspace: &Path,
    endpoint: Option<ProviderInternalMcpConfig>,
) -> (
    CodexProviderDriver,
    Arc<AppServerFixtureState>,
    ProviderSessionSnapshot,
) {
    let (mut driver, fixture) =
        fixture_driver_with(workspace, FixtureScenario::Healthy, |config| {
            config.provider_config.value["refreshMcpBeforeTurn"] = Value::Bool(false);
            config.internal_mcp = endpoint;
        });
    let sink: Arc<dyn ProviderEventSink> = Arc::new(RecordingSink::default());
    let snapshot = driver
        .start_session(start_request(workspace), sink, &context("start"))
        .await
        .unwrap();
    (driver, fixture, snapshot)
}

#[test]
fn turn_start_sends_detailed_summary() {
    crate::test_block_on(async {
        let workspace = TestDirectory::new("driver-summary");
        let (mut driver, fixture, snapshot) =
            start_default_reload_session(workspace.path(), None).await;
        driver
            .send_turn(
                fixture_turn(&snapshot.session_id, "build"),
                &context("send"),
            )
            .await
            .unwrap();
        let turn =
            wait_for_fixture_message(&fixture, |message| message["method"] == "turn/start").await;
        assert_eq!(turn["params"]["summary"], "detailed");
    });
}

#[test]
fn mcp_reload_skipped_when_endpoint_unchanged() {
    crate::test_block_on(async {
        let workspace = TestDirectory::new("driver-reload-skip");
        let (mut driver, fixture, snapshot) =
            start_default_reload_session(workspace.path(), Some(fixture_endpoint("token-a"))).await;
        driver
            .send_turn(
                fixture_turn(&snapshot.session_id, "build"),
                &context("send"),
            )
            .await
            .unwrap();
        wait_for_fixture_message(&fixture, |message| message["method"] == "turn/start").await;
        assert_eq!(reload_count(&fixture), 0);
    });
}

#[test]
fn mcp_reload_runs_when_token_changes() {
    crate::test_block_on(async {
        let workspace = TestDirectory::new("driver-reload-rotate");
        let (mut driver, fixture, snapshot) =
            start_default_reload_session(workspace.path(), Some(fixture_endpoint("token-a"))).await;
        driver.replace_internal_mcp(Some(fixture_endpoint("token-b")));
        driver
            .send_turn(
                fixture_turn(&snapshot.session_id, "build"),
                &context("send"),
            )
            .await
            .unwrap();
        wait_for_fixture_message(&fixture, |message| message["method"] == "turn/start").await;
        assert_eq!(reload_count(&fixture), 1);
        let received = fixture.received();
        let reload = received
            .iter()
            .position(|message| message["method"] == "config/mcpServer/reload")
            .unwrap();
        let turn = received
            .iter()
            .position(|message| message["method"] == "turn/start")
            .unwrap();
        assert!(reload < turn, "the reload precedes the turn it serves");
    });
}

#[test]
fn thread_admin_reuses_live_connection() {
    crate::test_block_on(async {
        let workspace = TestDirectory::new("driver-admin-live");
        let (mut driver, fixture, _snapshot) =
            start_default_reload_session(workspace.path(), None).await;
        let opened = fixture.connections.load(Ordering::Acquire);
        driver
            .rename_thread(
                ProviderThreadLifecycleRequest {
                    provider_thread_id: identifier("fixture-thread-other", ProviderThreadId::new),
                    title: Some("Renamed".to_string()),
                },
                &context("rename"),
            )
            .await
            .unwrap();
        assert_eq!(fixture.connections.load(Ordering::Acquire), opened);
        let rename =
            wait_for_fixture_message(&fixture, |message| message["method"] == "thread/name/set")
                .await;
        assert_eq!(rename["params"]["threadId"], "fixture-thread-other");

        driver
            .unsubscribe_thread(
                ProviderThreadLifecycleRequest {
                    provider_thread_id: identifier("fixture-thread-new", ProviderThreadId::new),
                    title: None,
                },
                &context("unsubscribe-own"),
            )
            .await
            .unwrap();
        assert_eq!(
            fixture.connections.load(Ordering::Acquire),
            opened + 1,
            "unsubscribing the live thread uses its own connection"
        );
    });
}

#[test]
fn a_turn_for_another_person_reads_the_account_again_and_needs_an_api_key() {
    crate::test_block_on(async {
        let workspace = TestDirectory::new("codex-account");
        let (mut driver, state) = fixture_driver(workspace.path(), FixtureScenario::Healthy);
        let sink: Arc<dyn ProviderEventSink> = Arc::new(RecordingSink::default());
        let snapshot = driver
            .start_session(start_request(workspace.path()), sink, &context("start"))
            .await
            .unwrap();
        let started_turns = || {
            state
                .received()
                .iter()
                .filter(|message| message["method"] == "turn/start")
                .count()
        };
        let mut request = fixture_turn(&snapshot.session_id, "build");
        request.for_another_person = true;

        let refused = driver
            .send_turn(request.clone(), &context("signed-in"))
            .await
            .unwrap_err();
        assert_eq!(refused.code, ChatErrorCode::Permission);
        assert_eq!(started_turns(), 0);

        state.api_key_account.store(true, Ordering::Release);
        driver
            .send_turn(request, &context("api-key"))
            .await
            .unwrap();
        assert_eq!(started_turns(), 1);
    });
}
