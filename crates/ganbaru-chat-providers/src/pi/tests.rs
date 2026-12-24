//! Launch arguments and session rules of the Pi driver. The replay scripts cover whole turns.

use super::PiProviderDriver;
#[cfg(unix)]
use super::cli::uses_api_key;
use super::cli::{
    PiLaunch, PiLaunchSession, continuation_group, extension_environment, launch_arguments,
};
use super::protocol::resume_cursor;
use super::transport::PiRpcConnection;
#[cfg(unix)]
use crate::acp::tests::support::{TestDirectory, write_program};
use crate::events::CanonicalRuntimeEvent;
use crate::models::*;
use crate::replay::runner::organizational_mcp;
use crate::{DriverCancellation, DriverOperationContext, ProviderDriver, ProviderEventSink};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

const NONCE: &str = "nonce-1";
const SESSION: &str = "01a293da-0000-7000-8000-000000000001";
const OTHER_SESSION: &str = "01a293da-0000-7000-8000-000000000002";

pub(super) fn configuration(home: &Path) -> ProviderInstanceConfig {
    serde_json::from_value(json!({
        "schemaVersion": 1,
        "instanceId": "pi-instance-1",
        "familyId": "pi",
        "label": "Pi",
        "enabled": true,
        "executable": "pi",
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

fn arguments(
    configuration: &ProviderInstanceConfig,
    access: ProjectConfigurationAccess,
    session: PiLaunchSession<'_>,
) -> ChatResult<Vec<String>> {
    launch_arguments(
        configuration,
        PiLaunch {
            workspace: Path::new("/work"),
            project_configuration: access,
            session,
            ready_nonce: NONCE,
        },
        Path::new("/private/ganbaru.js"),
    )
}

#[test]
fn arguments_that_change_the_mode_or_the_session_are_refused() {
    for refused in [
        "--mode",
        "--mode=json",
        "--print",
        "-p",
        "--continue",
        "-c",
        "--resume",
        "-r",
        "--session",
        "--session=x",
        "--session-dir",
        "--no-session",
        "--fork",
        "--approve",
        "-e",
        "--extension",
        "--no-extensions",
        "--tools",
        "--api-key",
        "--",
    ] {
        let mut configuration = configuration(Path::new("/home/person/.pi/agent"));
        configuration.launch_arguments = vec![refused.to_string()];
        let error = arguments(
            &configuration,
            ProjectConfigurationAccess::Trusted,
            PiLaunchSession::New,
        )
        .expect_err(refused);
        assert_eq!(error.code, ChatErrorCode::Validation, "{refused}");
    }
}

#[test]
fn a_direct_thread_keeps_the_arguments_of_the_person() {
    let mut configuration = configuration(Path::new("/home/person/.pi/agent"));
    configuration.launch_arguments = vec!["--no-skills".to_string()];
    let trusted = arguments(
        &configuration,
        ProjectConfigurationAccess::Trusted,
        PiLaunchSession::Resume(SESSION),
    )
    .unwrap();
    assert_eq!(
        trusted,
        [
            "--mode",
            "rpc",
            "-e",
            "/private/ganbaru.js",
            "--no-skills",
            "--session",
            SESSION
        ]
    );
    let restricted = arguments(
        &configuration,
        ProjectConfigurationAccess::Restricted,
        PiLaunchSession::Discarded,
    )
    .unwrap();
    assert!(restricted.ends_with(&["--no-approve".to_string(), "--no-session".to_string()]));
}

#[test]
fn a_session_id_cannot_become_an_option_or_a_path() {
    let configuration = configuration(Path::new("/home/person/.pi/agent"));
    for id in ["--approve", "../session.jsonl", "/tmp/session.jsonl", ""] {
        for session in [PiLaunchSession::Resume(id), PiLaunchSession::Fork(id)] {
            assert!(
                arguments(&configuration, ProjectConfigurationAccess::Trusted, session).is_err(),
                "{id}"
            );
        }
    }
}

#[test]
fn a_conversation_starts_without_tools_extensions_and_files_of_the_person() {
    let mut configuration = configuration(Path::new("/home/person/.pi/agent"));
    configuration.launch_arguments = vec!["--append-system-prompt=mine".to_string()];
    configuration.internal_mcp = Some(organizational_mcp());
    let arguments = arguments(
        &configuration,
        ProjectConfigurationAccess::Trusted,
        PiLaunchSession::New,
    )
    .unwrap();
    for flag in [
        "--no-mcp",
        "--no-builtin-tools",
        "--no-extensions",
        "--no-skills",
        "--no-prompt-templates",
        "--no-context-files",
        "--no-approve",
    ] {
        assert!(arguments.iter().any(|argument| argument == flag), "{flag}");
    }
    assert!(!arguments.iter().any(|argument| argument.contains("mine")));
}

#[test]
fn the_token_of_the_host_tools_never_goes_through_a_proxy() {
    let mut environment =
        BTreeMap::from([("NO_PROXY".to_string(), "internal.example".to_string())]);
    extension_environment(&mut environment, NONCE, Some(&organizational_mcp()));
    for name in ["no_proxy", "NO_PROXY"] {
        assert_eq!(environment[name], "internal.example,127.0.0.1");
    }
    assert_eq!(environment["GANBARU_PI_READY"], NONCE);
}

#[derive(Default)]
struct Events(Mutex<Vec<CanonicalRuntimeEvent>>);

impl ProviderEventSink for Events {
    fn emit<'a>(&'a self, event: CanonicalRuntimeEvent) -> crate::DriverFuture<'a, ()> {
        self.0.lock().unwrap().push(event);
        Box::pin(async { Ok(()) })
    }
}

/// What the in-memory Pi of a test does when it starts.
#[derive(Clone, Copy)]
struct Agent {
    nonce: &'static str,
    session: &'static str,
    has_models: bool,
}

const AGENT: Agent = Agent {
    nonce: NONCE,
    session: SESSION,
    has_models: true,
};

impl Agent {
    fn answer(self, command: &Value) -> Value {
        let model = json!({
            "id": "small", "name": "Small", "provider": "standin", "reasoning": true,
            "input": ["text"], "contextWindow": 128_000
        });
        match command["type"].as_str().unwrap() {
            "get_state" => json!({
                "model": model, "thinkingLevel": "medium", "isStreaming": false,
                "sessionId": self.session
            }),
            "get_available_models" if self.has_models => json!({ "models": [model] }),
            "get_available_models" => json!({ "models": [] }),
            "get_commands" => json!({ "commands": [] }),
            _ => json!({}),
        }
    }

    /// A connection to this agent, and the commands it receives.
    fn connection(self) -> (PiRpcConnection, Arc<Mutex<Vec<Value>>>) {
        let (application, server) = tokio::io::duplex(64 * 1024);
        let (reader, writer) = tokio::io::split(application);
        let (server_reader, mut server_writer) = tokio::io::split(server);
        let received = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&received);
        tokio::spawn(async move {
            let ready = json!({
                "type": "extension_ui_request", "id": "ready", "method": "setStatus",
                "statusKey": "ganbaru", "statusText": self.nonce
            });
            server_writer
                .write_all(format!("{ready}\n").as_bytes())
                .await
                .unwrap();
            let mut lines = BufReader::new(server_reader).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let command: Value = serde_json::from_str(&line).unwrap();
                let reply = json!({
                    "id": command["id"], "type": "response", "command": command["type"],
                    "success": true, "data": self.answer(&command)
                });
                log.lock().unwrap().push(command);
                if server_writer
                    .write_all(format!("{reply}\n").as_bytes())
                    .await
                    .is_err()
                {
                    return;
                }
            }
        });
        (PiRpcConnection::from_test_io(reader, writer), received)
    }

    /// A driver whose next process is this agent.
    fn driver(self, home: &Path) -> (PiProviderDriver, Arc<Mutex<Vec<Value>>>) {
        let (connection, received) = self.connection();
        let connection = Mutex::new(Some(connection));
        let mut driver = PiProviderDriver::new(configuration(home)).unwrap();
        driver.set_connection_factory(Arc::new(move |_| {
            let connection = connection.lock().unwrap().take().unwrap();
            Ok((connection, NONCE.to_string()))
        }));
        (driver, received)
    }
}

fn context() -> DriverOperationContext {
    DriverOperationContext {
        operation_id: "test".to_string(),
        deadline: Instant::now() + Duration::from_secs(2),
        cancellation: DriverCancellation::default(),
    }
}

fn workspace(path: &Path) -> Value {
    json!({
        "workingFolderId": "folder", "canonicalPath": path,
        "repositoryKind": "none", "repositoryIdentity": null
    })
}

fn start_request(path: &Path, model: Option<&str>, options: Value) -> StartSessionRequest {
    serde_json::from_value(json!({
        "threadId": "thread",
        "workspace": workspace(path),
        "providerInstanceId": "pi-instance-1",
        "modes": { "safetyMode": "ask_for_approval", "interactionMode": "build" },
        "modelId": model,
        "modelOptions": options
    }))
    .unwrap()
}

fn command_names(received: &Mutex<Vec<Value>>) -> Vec<String> {
    received
        .lock()
        .unwrap()
        .iter()
        .map(|command| command["type"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn a_session_fails_closed_when_the_approval_extension_is_not_loaded() {
    crate::test_block_on(async {
        let folder = std::env::temp_dir();
        let (mut driver, received) = Agent {
            nonce: "another-nonce",
            ..AGENT
        }
        .driver(&folder);
        let sink = Arc::new(Events::default());
        let started = driver
            .start_session(
                start_request(&folder, None, json!([])),
                sink.clone(),
                &DriverOperationContext {
                    deadline: Instant::now() + Duration::from_millis(200),
                    ..context()
                },
            )
            .await;
        assert!(started.is_err());
        assert!(command_names(&received).is_empty());
        assert!(sink.0.lock().unwrap().is_empty());
    });
}

#[test]
fn a_pi_without_models_asks_for_a_sign_in() {
    crate::test_block_on(async {
        let folder = std::env::temp_dir();
        let (mut driver, _received) = Agent {
            has_models: false,
            ..AGENT
        }
        .driver(&folder);
        let error = driver
            .start_session(
                start_request(&folder, None, json!([])),
                Arc::new(Events::default()),
                &context(),
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, ChatErrorCode::AuthenticationRequired);
    });
}

#[test]
fn only_a_changed_model_and_thinking_level_are_set() {
    crate::test_block_on(async {
        let folder = std::env::temp_dir();
        for (level, expected) in [("medium", None), ("high", Some("set_thinking_level"))] {
            let (mut driver, received) = AGENT.driver(&folder);
            driver
                .start_session(
                    start_request(
                        &folder,
                        Some("standin/small"),
                        json!([{ "key": "effort", "value": { "kind": "choice", "value": level } }]),
                    ),
                    Arc::new(Events::default()),
                    &context(),
                )
                .await
                .unwrap();
            let names = command_names(&received);
            assert_eq!(names.get(3).map(String::as_str), expected, "{names:?}");
        }
    });
}

#[test]
fn a_resume_that_opens_another_session_is_refused() {
    crate::test_block_on(async {
        let folder = std::env::temp_dir();
        let (mut driver, _received) = Agent {
            session: OTHER_SESSION,
            ..AGENT
        }
        .driver(&folder);
        let group = continuation_group(&configuration(&folder)).unwrap();
        let request: ResumeSessionRequest = serde_json::from_value(json!({
            "threadId": "thread",
            "workspace": workspace(&folder),
            "providerInstanceId": "pi-instance-1",
            "providerThreadId": SESSION,
            "continuationGroupId": group,
            "resumeCursor": resume_cursor(SESSION),
            "modes": { "safetyMode": "ask_for_approval", "interactionMode": "build" }
        }))
        .unwrap();
        assert!(
            driver
                .resume_session(request, Arc::new(Events::default()), &context())
                .await
                .is_err()
        );
    });
}

#[test]
fn a_fork_is_a_new_session_from_the_latest_turn() {
    crate::test_block_on(async {
        let folder = std::env::temp_dir();
        let request = |turn: Option<&str>| -> ProviderForkThreadRequest {
            serde_json::from_value(json!({
                "providerThreadId": SESSION,
                "workspace": workspace(&folder),
                "lastProviderTurnId": turn
            }))
            .unwrap()
        };
        let forked = |session| Agent { session, ..AGENT }.driver(&folder).0;
        assert_eq!(
            forked(OTHER_SESSION)
                .fork_thread(request(None), &context())
                .await
                .unwrap()
                .as_str(),
            OTHER_SESSION
        );
        assert!(
            forked(SESSION)
                .fork_thread(request(None), &context())
                .await
                .is_err()
        );
        assert_eq!(
            forked(OTHER_SESSION)
                .fork_thread(request(Some("turn")), &context())
                .await
                .unwrap_err()
                .code,
            ChatErrorCode::CapabilityUnsupported
        );
    });
}

#[cfg(unix)]
#[test]
fn a_provider_runs_on_an_api_key_only_when_pi_says_so() {
    crate::test_block_on(async {
        let ready = r#"{"status":"ready","provider":"openai","authType":"api_key"}"#;
        for (answer, exit, expected) in [
            (ready, 0, true),
            (ready, 1, false),
            (
                r#"{"status":"ready","provider":"openai","authType":"oauth"}"#,
                0,
                false,
            ),
            (
                r#"{"status":"ready","provider":"xai","authType":"api_key"}"#,
                0,
                false,
            ),
            (r#"{"status":"not_ready","provider":"openai"}"#, 1, false),
            ("Unknown command", 0, false),
        ] {
            let home = TestDirectory::new("pi-account");
            let program = home.path().join("pi");
            write_program(
                &program,
                &format!(
                    "#!/bin/sh\n[ \"$*\" = \"auth check --provider openai --json --no-refresh\" ] || exit 3\nprintf '%s' '{answer}'\nexit {exit}\n"
                ),
            );
            let mut configuration = configuration(home.path());
            configuration.executable = program.to_string_lossy().into_owned();
            assert_eq!(
                uses_api_key(&configuration, "openai").await.unwrap(),
                expected,
                "{answer} {exit}"
            );
        }
    });
}
