//! Chat work run by a [`Host`] beside every other service, without a user interface runtime.

#![cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]

mod focus_phases;
mod platform;
mod support;

use focus_phases::wait_for_phase;
use ganbaru_chat::coordination::contracts::{
    AddChatChannelAgentCommand, CreateChatAgentCommand, PostChatMessageCommand,
    ScheduleChatMessageCommand,
};
use ganbaru_chat::fake_driver::{FakeDriverControl, fake_driver_for};
use ganbaru_chat_contracts::models::{
    ChatChannelId, ChatParticipantId, ChatResult, ChatThreadId, ProviderInstanceConfig,
    ProviderInstanceId, ProviderInternalMcpConfig,
};
use ganbaru_chat_providers::{ProviderDriver, ProviderDriverFactory};
use ganbaru_chat_services::channels::{self, CreateChatChannelCommand};
use ganbaru_chat_services::context::{
    ChatEvent, ChatEvents, Choice, ChoicePrompt, ConfirmPrompt, EventNotDelivered, NativePrompts,
    PickKind, Picked, PromptAnswer,
};
use ganbaru_chat_services::settings::ProviderRuntimePrompt;
use ganbaru_chat_services::settings_commands::{self, SaveProviderInstanceRequest};
use ganbaru_chat_services::{organization, threads, workspace};
use ganbaru_focus_services::FocusClock;
use ganbaru_focus_services::test_support::{RecordingSurroundings, pass, seed_short_rhythm_event};
use ganbaru_host::{DistractionsPlatform, FocusPlatform, Host, HostPlatform, MusicPlatform};
use ganbaru_music_services::test_support::{RecordingPlayback, SilentSurroundings};
use ganbaru_notes::{NotePageCreate, NoteParent, guarded, reads};
use ganbaru_pomodoro::FocusPhase;
use ganbaru_vault::quiescence::RunningTerminals;
use serde_json::{Value, json};
use sqlx::SqlitePool;
use std::sync::Arc;
use std::time::Duration;
use support::{DATABASE_URL, TemporaryDevice};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::runtime::Handle;
use tokio::sync::{Mutex, mpsc};

const PROJECT_ID: &str = "project-headless";
const PROVIDER: &str = "codex";
const REPLY: &str = "Streaming response";
const MCP_VERSION: &str = "2025-06-18";
const WAIT_LIMIT: Duration = Duration::from_secs(20);

/// Runs every provider instance on a scripted driver.
struct FakeProviders(Arc<FakeDriverControl>);

impl ProviderDriverFactory for FakeProviders {
    fn create_driver(
        &self,
        configuration: ProviderInstanceConfig,
    ) -> ChatResult<Box<dyn ProviderDriver>> {
        if let Some(tools) = configuration.internal_mcp.clone() {
            tokio::spawn(connect_host_tools(tools));
        }
        Ok(fake_driver_for(configuration, Arc::clone(&self.0)))
    }
}

/// Opens the session of the host tools as a provider process does before its first turn.
async fn connect_host_tools(tools: ProviderInternalMcpConfig) {
    let opened = post_to_host_tools(
        &tools,
        "",
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": MCP_VERSION,
                "capabilities": {},
                "clientInfo": { "name": "scripted-provider", "version": "1" }
            }
        }),
    )
    .await;
    let session = opened
        .lines()
        .take_while(|line| !line.is_empty())
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("mcp-session-id"))
        .map(|(_, value)| value.trim().to_string())
        .unwrap_or_else(|| panic!("the host tools opened no session: {opened}"));
    let accepted = post_to_host_tools(
        &tools,
        &format!("Mcp-Session-Id: {session}\r\nMCP-Protocol-Version: {MCP_VERSION}\r\n"),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
    )
    .await;
    assert!(accepted.starts_with("HTTP/1.1 202"), "{accepted}");
}

/// Sends one message to the loopback endpoint of the host tools and returns the raw response.
async fn post_to_host_tools(
    tools: &ProviderInternalMcpConfig,
    session_headers: &str,
    message: Value,
) -> String {
    let (address, path) = tools
        .url
        .strip_prefix("http://")
        .and_then(|rest| rest.split_once('/'))
        .expect("a loopback endpoint address");
    let body = message.to_string();
    let request = format!(
        "POST /{path} HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {}\r\n\
         Content-Type: application/json\r\nAccept: application/json, text/event-stream\r\n\
         {session_headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        tools.bearer_token,
        body.len()
    );
    let mut stream = TcpStream::connect(address)
        .await
        .expect("connect to the host tools");
    stream
        .write_all(request.as_bytes())
        .await
        .expect("send to the host tools");
    let mut response = String::new();
    stream
        .read_to_string(&mut response)
        .await
        .expect("read from the host tools");
    response
}

/// A person who allows everything.
struct Allow;

impl NativePrompts for Allow {
    fn confirm(&self, _prompt: ConfirmPrompt) -> PromptAnswer<'_, Option<bool>> {
        Box::pin(async { Some(true) })
    }

    fn choose(&self, _prompt: ChoicePrompt) -> PromptAnswer<'_, Option<Choice>> {
        Box::pin(async { Some(Choice::Cancel) })
    }

    fn pick(&self, _title: String, _kind: PickKind) -> PromptAnswer<'_, Picked> {
        Box::pin(async { Picked::Canceled })
    }
}

/// Held by each test, because one process runs one vault transition at a time.
static VAULT_TRANSITIONS: Mutex<()> = Mutex::const_new(());

/// Forwards the channels that received scheduled messages.
struct DispatchedChannels(mpsc::UnboundedSender<Vec<ChatChannelId>>);

impl ChatEvents for DispatchedChannels {
    fn emit(&self, event: ChatEvent<'_>) -> Result<(), EventNotDelivered> {
        if let ChatEvent::ScheduledMessagesDispatched(dispatch) = event {
            self.0
                .send(dispatch.dispatched_channel_ids.clone())
                .map_err(|_| EventNotDelivered)?;
        }
        Ok(())
    }
}

fn start_host(
    device: &TemporaryDevice,
    provider: &Arc<FakeDriverControl>,
    events: Arc<dyn ChatEvents>,
) -> Host {
    Host::new(HostPlatform {
        chat_drivers: Arc::new(FakeProviders(Arc::clone(provider))),
        chat_events: events,
        prompts: Arc::new(Allow),
        ..platform::platform(device)
    })
}

fn request<T: serde::de::DeserializeOwned>(value: Value) -> T {
    serde_json::from_value(value).expect("a valid request")
}

async fn create_project(pool: &SqlitePool, host: &Host) {
    let vault_root = host.vault().vault_path().expect("the active vault");
    ganbaru_projects::project_commands::create_project(
        pool,
        &vault_root,
        request(json!({
            "id": PROJECT_ID,
            "groupId": null,
            "name": "Headless project",
            "color": null,
            "defaultEventName": null,
            "defaultEventTimeMode": "timed",
            "defaultEventDurationMinutes": null,
            "defaultPomodoroMode": "none",
            "defaultPomodoroPresetKey": null,
            "defaultPomodoroFocusMinutes": null,
            "defaultPomodoroShortBreakMinutes": null,
            "defaultPomodoroLongBreakMinutes": null,
            "defaultPomodoroLongBreakAfterFocusCount": null,
            "defaultIdleSettingsSource": "global",
            "defaultIdlePauseEnabled": true,
            "defaultIdleThresholdMinutes": 5
        })),
    )
    .await
    .expect("create the project");
    // Listing binds the managed folder on this device, as opening Chat does.
    workspace::commands::projects_list_working_folders(
        host.chat().store(),
        DATABASE_URL.to_string(),
    )
    .await
    .expect("list the working folders");
}

/// Sets up the provider on this device and an agent that runs on it, and returns the agent.
async fn set_up_agent(host: &Host) -> ChatParticipantId {
    let providers = host.chat().providers();
    settings_commands::chat_save_provider(
        providers,
        request::<SaveProviderInstanceRequest>(json!({
            "configuration": {
                "schemaVersion": 1,
                "instanceId": PROVIDER,
                "familyId": PROVIDER,
                "label": "Test provider",
                "enabled": true,
                "executable": "/fake/provider",
                "providerHome": null,
                "launchArguments": [],
                "environment": {},
                "credentialReferences": {},
                "providerConfig": { "schemaVersion": 1, "value": {} }
            }
        })),
        ProviderRuntimePrompt {
            title: "Allow".to_string(),
            message: "Allow the program?".to_string(),
            allow_label: "Allow".to_string(),
            cancel_label: "Cancel".to_string(),
            more_label: "{count} more".to_string(),
            shared_program_label: "Shared".to_string(),
        },
    )
    .await
    .expect("save the provider")
    .expect("the person allowed the provider");
    settings_commands::chat_probe_provider(
        providers.store(),
        ProviderInstanceId::new(PROVIDER).expect("a valid id"),
    )
    .await
    .expect("probe the provider");
    organization::chat_create_agent(
        host.chat().store(),
        DATABASE_URL.to_string(),
        request::<CreateChatAgentCommand>(json!({
            "displayName": "Helper",
            "providerFamilyId": PROVIDER,
            "policy": {
                "providerManagedModel": true,
                "modelId": null,
                "modelOptions": [],
                "providerOptions": { "schemaVersion": 1, "value": {} }
            }
        })),
    )
    .await
    .expect("create the agent")
    .participant
    .id
}

/// Posts a message that asks `agent` something in `channel`.
async fn ask(host: &Host, channel: &ChatChannelId, agent: &ChatParticipantId, command: &str) {
    let text = "@Helper Say hello.";
    organization::chat_post_message(
        host.chat(),
        DATABASE_URL.to_string(),
        request::<PostChatMessageCommand>(json!({
            "clientCommandId": command,
            "channelId": channel,
            "replyThreadId": null,
            "normalizedMarkdown": text,
            "richContent": { "schemaVersion": 1, "value": { "text": text } },
            "references": [{
                "kind": "participant",
                "metadata": {
                    "referenceId": format!("reference:{command}"),
                    "labelSnapshot": "Helper",
                    "startOffset": 0,
                    "endOffset": 7,
                    "plainTextProjection": "@Helper"
                },
                "participantId": agent,
                "participantKind": "ai_agent"
            }]
        })),
    )
    .await
    .expect("post the message");
}

/// The provider threads whose turn completed and whose work is settled, in the order they were
/// created.
async fn completed_threads(pool: &SqlitePool) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT thread.id FROM chat_threads thread
         WHERE EXISTS (SELECT 1 FROM chat_turns turn
                       WHERE turn.thread_id = thread.id AND turn.state = 'completed')
           AND NOT EXISTS (SELECT 1 FROM chat_assignment_dispatch_jobs
                           WHERE state IN ('queued', 'claimed'))
           AND NOT EXISTS (SELECT 1 FROM chat_agent_runs
                           WHERE state IN ('queued', 'starting', 'working', 'waiting'))
         ORDER BY thread.created_at, thread.id",
    )
    .fetch_all(pool)
    .await
    .expect("read the threads")
}

/// Lets the provider end its turn once the run is working, and waits until `count` provider threads
/// completed one.
async fn wait_for_replies(
    pool: &SqlitePool,
    provider: &FakeDriverControl,
    count: usize,
) -> Vec<String> {
    let replies = tokio::time::timeout(WAIT_LIMIT, async {
        loop {
            let working: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM chat_agent_runs WHERE state = 'working')",
            )
            .fetch_one(pool)
            .await
            .expect("read the runs");
            if working {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        provider.finish_held_turn().await.expect("end the turn");
        loop {
            let threads = completed_threads(pool).await;
            if threads.len() >= count {
                return threads;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    match replies {
        Ok(threads) => threads,
        Err(_) => {
            let jobs: Vec<(String, Option<String>)> =
                sqlx::query_as("SELECT state, last_error FROM chat_assignment_dispatch_jobs")
                    .fetch_all(pool)
                    .await
                    .unwrap_or_default();
            panic!("the agent did not answer: {jobs:?}");
        }
    }
}

/// Waits until the sync service sealed the page as an operation for the other devices.
async fn wait_until_the_page_is_sealed(pool: &SqlitePool, page_id: &str, sealed_before: i64) {
    tokio::time::timeout(WAIT_LIMIT, async {
        loop {
            let (waiting, sealed): (i64, i64) = sqlx::query_as(
                "SELECT (SELECT COUNT(*) FROM sync_capture WHERE row_key = ?1),
                        (SELECT COUNT(*) FROM sync_ops)",
            )
            .bind(page_id)
            .fetch_one(pool)
            .await
            .expect("read the state of sync");
            if waiting == 0 && sealed > sealed_before {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the page is sealed");
}

/// Reads the timeline of `thread` one item at a time, newest page first.
async fn timeline_pages(host: &Host, thread: &str) -> Vec<Value> {
    let mut items = Vec::new();
    let mut cursor = None;
    loop {
        let page = threads::chat_read_timeline_page(
            host.chat().store(),
            DATABASE_URL.to_string(),
            ChatThreadId::new(thread).expect("a stored thread id"),
            cursor,
            1,
        )
        .await
        .expect("read a timeline page");
        assert!(page.items.len() <= 1);
        items.extend(
            page.items
                .iter()
                .map(|item| serde_json::to_value(item).expect("a serializable item")),
        );
        cursor = page.previous_cursor;
        if cursor.is_none() {
            return items;
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_service_works_through_a_vault_transition_and_a_stop_leaves_no_task() {
    let idle_tasks = Handle::current().metrics().num_alive_tasks();
    let _transitions = VAULT_TRANSITIONS.lock().await;
    let device = TemporaryDevice::new();
    let provider = Arc::new(FakeDriverControl::default());
    provider.finish_turns_without_approval();
    let clock = FocusClock::default();
    let host = Host::new(HostPlatform {
        chat_drivers: Arc::new(FakeProviders(Arc::clone(&provider))),
        prompts: Arc::new(Allow),
        focus: Some(FocusPlatform {
            surroundings: Arc::new(RecordingSurroundings::default()),
            clock: clock.clone(),
        }),
        music: Some(MusicPlatform {
            backend: Arc::new(RecordingPlayback::default()),
            primary_window: "main".to_string(),
            surroundings: Arc::new(SilentSurroundings),
        }),
        distractions: Some(DistractionsPlatform {
            closed_app: Box::new(|_notice| panic!("a vault without rules closes no app")),
        }),
        ..platform::platform(&device)
    });
    host.recover().expect("nothing was interrupted");
    let vault_id = host.vault().vault_id().expect("the active vault");
    host.vault()
        .sync_files(&vault_id)
        .and_then(|files| files.mark_server_sync())
        .expect("turn sync on for the vault");
    let pool = host
        .person()
        .connect(DATABASE_URL)
        .await
        .expect("open the vault");
    seed_short_rhythm_event(&pool, "focus-event", chrono::Utc::now().timestamp_millis())
        .await
        .expect("seed the event");
    host.start();
    host.start_timers();
    wait_for_phase(&host, FocusPhase::Focus).await;

    create_project(&pool, &host).await;
    let agent = set_up_agent(&host).await;
    ganbaru_projects::agents::add_project_agent(&pool, PROJECT_ID, agent.as_str(), None)
        .await
        .expect("add the agent to the project");
    let channel = channels::chat_create_channel(
        host.chat().store(),
        DATABASE_URL.to_string(),
        request::<CreateChatChannelCommand>(json!({
            "id": "channel:headless",
            "projectId": PROJECT_ID,
            "name": "headless"
        })),
    )
    .await
    .expect("create the channel")
    .id;
    organization::access::chat_add_channel_agent(
        host.chat().store(),
        DATABASE_URL.to_string(),
        request::<AddChatChannelAgentCommand>(json!({
            "channelId": channel,
            "agentId": agent
        })),
    )
    .await
    .expect("add the agent to the channel");
    ask(&host, &channel, &agent, "command:first").await;
    let answered = wait_for_replies(&pool, &provider, 1).await;
    let timeline = timeline_pages(&host, &answered[0]).await;
    assert!(timeline.len() > 1, "the timeline spans pages: {timeline:?}");
    assert!(
        timeline.iter().any(|item| item.to_string().contains(REPLY)),
        "the streamed reply is stored: {timeline:?}"
    );
    let transition = host
        .begin_vault_transition(RunningTerminals::Block)
        .await
        .expect("pause the services with a live provider session");
    assert!(
        tokio::time::timeout(Duration::from_millis(200), host.vault().connect())
            .await
            .is_err(),
        "a connection waits for the end of the transition"
    );
    transition.finish().expect("resume the services");
    let pool = host
        .person()
        .connect(DATABASE_URL)
        .await
        .expect("open the vault again");
    ask(&host, &channel, &agent, "command:second").await;
    wait_for_replies(&pool, &provider, 2).await;
    wait_for_phase(&host, FocusPhase::Focus).await;
    pass(&clock, Duration::from_secs(60)).await;
    wait_for_phase(&host, FocusPhase::ShortBreak).await;

    let page_id = "0f6e1c1a-5b0e-4a53-9f0c-2d1f6a7b8c11".to_string();
    let sealed_before = sqlx::query_scalar("SELECT COUNT(*) FROM sync_ops")
        .fetch_one(&pool)
        .await
        .expect("count the sealed operations");
    guarded::create_page(
        &pool,
        NotePageCreate {
            id: page_id.clone(),
            title: "Headless page".to_string(),
            parent: NoteParent::Workspace { workspace: true },
            folder_id: None,
            project_id: Some(PROJECT_ID.to_string()),
            first_block_id: "0f6e1c1a-5b0e-4a53-9f0c-2d1f6a7b8c12".to_string(),
            after_block_id: None,
            properties: None,
        },
    )
    .await
    .expect("create the page");
    reads::load_page(&pool, &page_id)
        .await
        .expect("read the page back");
    wait_until_the_page_is_sealed(&pool, &page_id, sealed_before).await;
    drop(pool);
    assert!(
        host.stop(Duration::from_secs(5))
            .await
            .expect("stop the host"),
        "every task ended"
    );
    drop(host);
    let left = tokio::time::timeout(Duration::from_secs(5), async {
        while Handle::current().metrics().num_alive_tasks() > idle_tasks {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    assert!(
        left.is_ok(),
        "{} tasks outlive the host",
        Handle::current().metrics().num_alive_tasks()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_message_that_became_due_during_a_vault_transition_is_sent_after_it() {
    let _transitions = VAULT_TRANSITIONS.lock().await;
    let device = TemporaryDevice::new();
    let provider = Arc::new(FakeDriverControl::default());
    let (sent, mut dispatched) = mpsc::unbounded_channel();
    let host = start_host(&device, &provider, Arc::new(DispatchedChannels(sent)));
    let pool = host
        .person()
        .connect(DATABASE_URL)
        .await
        .expect("open the vault");
    host.start();
    host.start_timers();
    create_project(&pool, &host).await;
    let channel = channels::chat_create_channel(
        host.chat().store(),
        DATABASE_URL.to_string(),
        request::<CreateChatChannelCommand>(json!({
            "id": "channel:scheduled",
            "projectId": PROJECT_ID,
            "name": "scheduled"
        })),
    )
    .await
    .expect("create the channel")
    .id;
    let in_an_hour: String =
        sqlx::query_scalar("SELECT strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '+1 hour')")
            .fetch_one(&pool)
            .await
            .expect("read the clock");
    organization::chat_schedule_message(
        host.chat().store(),
        DATABASE_URL.to_string(),
        request::<ScheduleChatMessageCommand>(json!({
            "scheduledMessageId": "scheduled:later",
            "scheduledFor": in_an_hour,
            "message": {
                "clientCommandId": "command:later",
                "channelId": channel,
                "replyThreadId": null,
                "normalizedMarkdown": "Good morning",
                "richContent": { "schemaVersion": 1, "value": { "text": "Good morning" } },
                "references": []
            }
        })),
    )
    .await
    .expect("schedule the message");

    let transition = host
        .begin_vault_transition(RunningTerminals::Block)
        .await
        .expect("pause the services");
    transition
        .finish()
        .expect("resume the services with nothing due");
    let pool = host
        .person()
        .connect(DATABASE_URL)
        .await
        .expect("open the vault again");
    assert!(
        tokio::time::timeout(Duration::from_millis(300), dispatched.recv())
            .await
            .is_err(),
        "a message that is not due stays scheduled"
    );
    sqlx::query(
        "UPDATE chat_scheduled_messages
         SET scheduled_for = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-1 second')",
    )
    .execute(&pool)
    .await
    .expect("make the message due");
    drop(pool);
    let transition = host
        .begin_vault_transition(RunningTerminals::Block)
        .await
        .expect("pause the services again");
    transition.finish().expect("resume the services");
    let channels = tokio::time::timeout(WAIT_LIMIT, dispatched.recv())
        .await
        .expect("the message is sent")
        .expect("the host reports the message");
    assert_eq!(channels, [channel]);
    assert!(
        host.stop(Duration::from_secs(5))
            .await
            .expect("stop the host"),
        "every task ended"
    );
}
