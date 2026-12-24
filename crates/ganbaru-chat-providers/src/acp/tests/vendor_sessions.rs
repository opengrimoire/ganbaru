//! How a session of a vendor CLI starts: its approvals, its mode, and the session it resumes.

use super::*;
use crate::acp::profile::AcpProfile;
use crate::acp::session::{
    AcpRequestedConfiguration, AcpSessionInitialization, AcpSessionPurpose, AcpStartedSession,
    initialize_provider_session,
};
use crate::acp::transport::AcpRpcConnection;
use std::sync::Mutex;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

/// What the agent of a test holds before the session starts.
#[derive(Clone)]
struct Agent {
    options: Value,
    modes: Value,
    /// The pages `session/list` answers with, each as its session ids.
    listed: Vec<Vec<&'static str>>,
}

impl Agent {
    /// An agent whose approvals are the option `id`, now at `current`.
    fn asking(id: &str, current: &str) -> Self {
        Self {
            options: json!([{
                "id": id, "name": "Approvals", "type": "select", "currentValue": current,
                "options": [{ "value": "on", "name": "On" }, { "value": "off", "name": "Off" }]
            }]),
            modes: Value::Null,
            listed: Vec::new(),
        }
    }

    fn answer(&self, method: &str, params: &Value) -> Value {
        match method {
            "initialize" => json!({
                "protocolVersion": 1,
                "agentCapabilities": {
                    "loadSession": true,
                    "mcpCapabilities": { "http": true }
                },
                "agentInfo": { "name": "agent", "version": "1.0.0" }
            }),
            "session/list" => {
                let page = params["cursor"]
                    .as_str()
                    .map_or(0, |cursor| cursor.parse::<usize>().unwrap());
                let sessions = self.listed[page]
                    .iter()
                    .map(|id| json!({ "sessionId": id }))
                    .collect::<Vec<_>>();
                let next = (page + 1 < self.listed.len()).then(|| (page + 1).to_string());
                json!({ "sessions": sessions, "nextCursor": next })
            }
            "session/new" | "session/load" => json!({
                "sessionId": "session", "configOptions": self.options, "modes": self.modes
            }),
            "session/set_config_option" => {
                let mut options = self.options.clone();
                for option in options.as_array_mut().unwrap() {
                    if option["id"] == params["configId"] {
                        option["currentValue"] = params["value"].clone();
                    }
                }
                json!({ "configOptions": options })
            }
            _ => json!({}),
        }
    }
}

/// Starts a session of `profile` with `agent` and returns the requests it received.
fn start(
    profile: &'static AcpProfile,
    agent: Agent,
    purpose: AcpSessionPurpose,
    safety: SafetyMode,
    resume: Option<&str>,
) -> (ChatResult<AcpStartedSession>, Vec<Value>) {
    crate::test_block_on(async {
        let (application, server) = tokio::io::duplex(64 * 1024);
        let (reader, writer) = tokio::io::split(application);
        let (server_reader, mut server_writer) = tokio::io::split(server);
        let received = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&received);
        tokio::spawn(async move {
            let mut lines = BufReader::new(server_reader).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let request: Value = serde_json::from_str(&line).unwrap();
                let result = agent.answer(
                    request["method"].as_str().unwrap_or_default(),
                    &request["params"],
                );
                let reply = json!({ "jsonrpc": "2.0", "id": request["id"], "result": result });
                log.lock().unwrap().push(request);
                server_writer
                    .write_all(format!("{reply}\n").as_bytes())
                    .await
                    .unwrap();
            }
        });
        let mut connection = AcpRpcConnection::from_test_io(reader, writer);
        let mut inbound = AcpInboundQueue::new(connection.take_inbound().unwrap());
        let started = initialize_provider_session(AcpSessionInitialization {
            profile,
            auth: AcpAuthPreference::SavedAccount,
            connection: &connection,
            inbound: &mut inbound,
            workspace: "/workspace",
            resume_session_id: resume,
            requested: AcpRequestedConfiguration {
                purpose,
                modes: modes(safety, InteractionMode::Build),
                model_id: None,
                model_options: &[],
            },
            internal_mcp: None,
            callbacks: profile.session.callbacks,
            context: &context("start"),
        })
        .await;
        let requests = received.lock().unwrap().clone();
        (started, requests)
    })
}

/// The value the session gave the config option `id`, when it changed it.
fn changed_to(requests: &[Value], id: &str) -> Option<String> {
    requests
        .iter()
        .filter(|request| request["method"] == "session/set_config_option")
        .find(|request| request["params"]["configId"] == id)
        .and_then(|request| request["params"]["value"].as_str().map(str::to_string))
}

#[test]
fn a_session_acts_alone_only_in_a_direct_thread_with_full_access() {
    use AcpSessionPurpose::{Conversation, Direct};
    use SafetyMode::{AskForApproval, FullAccess};
    for (current, purpose, safety, expected) in [
        ("on", Direct, AskForApproval, Some("off")),
        ("off", Direct, AskForApproval, None),
        ("off", Direct, FullAccess, Some("on")),
        ("on", Direct, FullAccess, None),
        ("on", Conversation, FullAccess, Some("off")),
    ] {
        let agent = Agent::asking("allow_all", current);
        let (started, requests) = start(&GITHUB_PROFILE, agent, purpose, safety, None);
        started.unwrap();
        assert_eq!(
            changed_to(&requests, "allow_all").as_deref(),
            expected,
            "{current} {purpose:?} {safety:?}"
        );
    }
}

#[test]
fn a_session_that_cannot_be_made_to_ask_does_not_start() {
    let without = |id: &str| Agent {
        options: json!([]),
        ..Agent::asking(id, "on")
    };
    let begin = |profile, agent| {
        start(
            profile,
            agent,
            AcpSessionPurpose::Direct,
            SafetyMode::AskForApproval,
            None,
        )
        .0
    };
    // Kiro runs every tool unless the option says otherwise.
    let refused = begin(&KIRO_PROFILE, without("autopilot")).unwrap_err();
    assert_eq!(refused.code, ChatErrorCode::CapabilityUnsupported);
    // Copilot asks by itself, and leaves the option out when a policy forbids anything else.
    assert!(begin(&GITHUB_PROFILE, without("allow_all")).is_ok());
    let mut unknown = Agent::asking("allow_all", "on");
    unknown.options[0]["options"] = json!([{ "value": "on", "name": "On" }]);
    assert!(begin(&GITHUB_PROFILE, unknown).is_err());
}

#[test]
fn a_kiro_conversation_runs_only_in_its_own_mode() {
    let mode = |id: &str| json!({ "id": id, "name": id });
    let mut agent = Agent::asking("autopilot", "off");
    agent.modes = json!({
        "currentModeId": "vibe",
        "availableModes": [mode("vibe"), mode("plan"), mode("ganbaru-conversation")]
    });
    let begin = |agent: Agent| {
        start(
            &KIRO_PROFILE,
            agent,
            AcpSessionPurpose::Conversation,
            SafetyMode::AskForApproval,
            None,
        )
    };
    let (started, requests) = begin(agent.clone());
    started.unwrap();
    let switched = requests
        .iter()
        .find(|request| request["method"] == "session/set_mode")
        .unwrap();
    assert_eq!(switched["params"]["modeId"], "ganbaru-conversation");
    agent.modes["availableModes"] = json!([mode("vibe"), mode("plan")]);
    assert_eq!(begin(agent).0.unwrap_err().code, ChatErrorCode::Permission);
}

#[test]
fn kiro_loads_only_a_session_it_lists() {
    let resume = |id: &str| {
        let mut agent = Agent::asking("autopilot", "off");
        agent.listed = vec![vec!["first", "second"], vec!["third"]];
        let (started, requests) = start(
            &KIRO_PROFILE,
            agent,
            AcpSessionPurpose::Direct,
            SafetyMode::AskForApproval,
            Some(id),
        );
        let loaded = request_methods(&requests).contains(&"session/load");
        (started.map(|started| started.session_id), loaded)
    };
    assert_eq!(resume("third"), (Ok("third".to_string()), true));
    let (started, loaded) = resume("gone");
    assert_eq!(started.unwrap_err().code, ChatErrorCode::ResumeNotFound);
    assert!(!loaded);
}

#[test]
fn copilot_hears_of_a_person_only_where_one_drives_the_thread() {
    use AcpSessionPurpose::{Conversation, Direct, Probe};
    for (purpose, interactive) in [(Direct, true), (Conversation, false), (Probe, false)] {
        let (_, requests) = start(
            &GITHUB_PROFILE,
            Agent::asking("allow_all", "off"),
            purpose,
            SafetyMode::AskForApproval,
            None,
        );
        let metadata = &requests[0]["params"]["clientCapabilities"]["_meta"];
        assert_eq!(
            metadata["github.com/copilot"]["interactive"] == json!(true),
            interactive,
            "{purpose:?}"
        );
    }
}
