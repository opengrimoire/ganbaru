//! Serialized application owner for queue intent, observations, and committed effects.

use super::{
    backend,
    models::*,
    persistence,
    policy::{SessionPolicy, Transition},
    queue,
    subscriptions::{SessionFrame, SessionNotice, Subscriptions},
};
use crate::vault::runtime_lifecycle::{LifecycleControl, LifecycleIntent};
use ganbaru_music_library::{MusicLibraryError, MusicLibraryResult};
use sqlx::SqlitePool;
use std::{
    collections::BTreeMap,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tauri::{Manager, Runtime, ipc::Channel};
use tokio::sync::{mpsc, oneshot};
#[cfg(desktop)]
mod automatic_start;
#[cfg(desktop)]
mod completion;
mod context;
#[cfg(all(test, desktop))]
pub(crate) use context::{quiet_check_vault_work, read_snapshot as read_calendar_snapshot};
#[cfg(not(target_os = "ios"))]
mod context_soundscape;
mod delivery;
mod focus;
#[cfg(desktop)]
mod tab;
#[cfg(desktop)]
pub(crate) use tab::{release_tabs, show_tab};
#[cfg(test)]
mod tests;

const MESSAGE_CAPACITY: usize = 64;
const OBSERVATION_INTERVAL: Duration = Duration::from_millis(250);
const CHECKPOINT_INTERVAL_MS: i64 = 5_000;
const FREEZE_REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
static SESSION_NONCE: AtomicU64 = AtomicU64::new(0);

#[derive(Clone)]
pub(crate) struct MusicSessionState {
    sender: mpsc::Sender<Message>,
    lifecycle: LifecycleControl,
}

enum Request {
    Start(SessionStart),
    Command(SessionCommand),
    Snapshot,
    Observe {
        observation: SessionObservation,
        browser: Option<(String, String)>,
    },
    Subscribe {
        window: String,
        id: String,
        channel: Channel<SessionNotice>,
    },
    Acknowledge {
        window: String,
        id: String,
        sequence: u64,
    },
    ReadFrame {
        window: String,
        id: String,
        sequence: u64,
        reply: oneshot::Sender<MusicLibraryResult<SessionFrame>>,
    },
    Unsubscribe {
        window: String,
        id: String,
    },
    /// A closed window drops its subscription whatever its id.
    #[cfg(desktop)]
    ReleaseWindow {
        window: String,
    },
    Host {
        window: String,
        id: String,
        available: bool,
    },
    Control(SessionIntent),
    Focus(ganbaru_pomodoro::CommittedFocusEffect),
    #[cfg(desktop)]
    CalendarChanged,
    #[cfg(desktop)]
    Tab(crate::music::youtube_tab::LinkEvent),
    #[cfg(desktop)]
    ShowTab(TabService),
    #[cfg(desktop)]
    CloseTabs,
    #[cfg(target_os = "android")]
    BackendUnavailable {
        session_id: String,
        generation: u64,
        reason: AndroidInterruption,
    },
    #[cfg(desktop)]
    Completion {
        scope: (u64, i64),
        sound: crate::sound_effects::AppSound,
    },
    ResumeVault {
        revision: u64,
    },
    Freeze {
        revision: u64,
    },
}

struct Message {
    request: Request,
    expected_vault: Option<String>,
    reply: Option<oneshot::Sender<MusicLibraryResult<SessionProjection>>>,
}

struct Owner {
    app: tauri::AppHandle,
    state: SessionPolicy,
    pool: Option<SqlitePool>,
    vault_id: Option<String>,
    device_id: String,
    roots: BTreeMap<String, String>,
    subscriptions: Subscriptions,
    checkpoint_at: i64,
    frozen: bool,
    backend_error_pending: Option<SessionObservation>,
    #[cfg(not(target_os = "ios"))]
    native_drain_generation: Option<u64>,
    focus: Option<focus::FocusLease>,
    #[cfg(desktop)]
    calendar: context::CalendarActivationState,
    lifecycle: LifecycleControl,
    #[cfg(desktop)]
    completion_duck: Option<completion::CompletionDuck>,
    #[cfg(desktop)]
    automatic_start: automatic_start::AutomaticStart,
    #[cfg(desktop)]
    tab: tab::TabDriver,
    /// Music volume setting last pushed to the soundscape engine, which plays relative to it.
    #[cfg(not(target_os = "ios"))]
    soundscape_master: Option<f64>,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(i64::MAX as u128) as i64
}

/// Fence manual background starts and recovery against the current native vault lifecycle.
#[cfg(not(target_os = "ios"))]
pub(crate) fn background_output_guard(
    app: &tauri::AppHandle,
) -> Result<Box<dyn Fn() -> bool + Send>, String> {
    let runtime = app
        .try_state::<MusicSessionState>()
        .ok_or_else(|| "The native Music owner is unavailable".to_string())?;
    let lifecycle = runtime.lifecycle.clone();
    let current = lifecycle.current();
    if current.intent != LifecycleIntent::Active {
        return Err("Background playback is quiesced while the vault is changing".into());
    }
    Ok(Box::new(move || {
        lifecycle.matches(current.revision, LifecycleIntent::Active)
    }))
}

fn new_policy() -> SessionPolicy {
    let nonce = SESSION_NONCE.fetch_add(1, Ordering::Relaxed);
    let now = now_ms() as u64;
    SessionPolicy::new(
        format!("music-{now:x}-{nonce:x}"),
        now ^ nonce.wrapping_add(1),
    )
}

/// Resolves only native device bindings. These values never enter a checkpoint.
fn root_bindings(app: &tauri::AppHandle) -> MusicLibraryResult<BTreeMap<String, String>> {
    let vault_id = crate::vault::active_vault_id(app)
        .map_err(|error| MusicLibraryError::runtime("resolve music session vault", error))?;
    let state = crate::vault::read_app_state(app)
        .map_err(|error| MusicLibraryError::runtime("read music session bindings", error))?;
    Ok(state
        .music_root_bindings
        .get(&vault_id)
        .cloned()
        .unwrap_or_default())
}

/// Uses the same configured host for browser delivery and initial platform bridge capture.
pub(super) fn primary_window_label<R: Runtime>(app: &tauri::AppHandle<R>) -> String {
    app.config()
        .app
        .windows
        .first()
        .map(|window| window.label.clone())
        .unwrap_or_else(|| tauri::utils::config::WindowConfig::default().label)
}

/// Installs the single native owner. Recovery waits until an active vault is available.
pub(crate) fn setup(app: &tauri::AppHandle) {
    if app.try_state::<MusicSessionState>().is_some() {
        return;
    }
    let (sender, mut receiver) = mpsc::channel::<Message>(MESSAGE_CAPACITY);
    let lifecycle = LifecycleControl::new();
    let mut lifecycle_receiver = lifecycle.subscribe();
    #[cfg(desktop)]
    let tab = tab::setup(app, sender.clone());
    app.manage(MusicSessionState {
        sender,
        lifecycle: lifecycle.clone(),
    });
    let primary_window = primary_window_label(app);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut owner = Owner {
            app,
            state: new_policy(),
            pool: None,
            vault_id: None,
            device_id: String::new(),
            roots: BTreeMap::new(),
            subscriptions: Subscriptions::new(primary_window),
            checkpoint_at: 0,
            frozen: false,
            backend_error_pending: None,
            #[cfg(not(target_os = "ios"))]
            native_drain_generation: None,
            focus: None,
            #[cfg(desktop)]
            calendar: context::CalendarActivationState::default(),
            lifecycle,
            #[cfg(desktop)]
            completion_duck: None,
            #[cfg(desktop)]
            automatic_start: automatic_start::AutomaticStart::default(),
            #[cfg(desktop)]
            tab,
            #[cfg(not(target_os = "ios"))]
            soundscape_master: None,
        };
        let mut interval = tokio::time::interval(OBSERVATION_INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                biased;
                changed = lifecycle_receiver.changed() => {
                    if changed.is_err() { break; }
                    let pending = *lifecycle_receiver.borrow_and_update();
                    if pending.intent == LifecycleIntent::Resume
                        && let Err(error) = owner.handle(Request::ResumeVault { revision: pending.revision }, None).await
                    {
                        owner.failed(error.to_string()).await;
                    }
                }
                Some(message) = receiver.recv() => {
                    let result = owner.handle(message.request, message.expected_vault).await;
                    if let Some(reply) = message.reply { let _ = reply.send(result); }
                    else if let Err(error) = result { eprintln!("music session: {error}"); }
                }
                _ = interval.tick() => {
                    if let Err(error) = owner.tick().await { owner.failed(error.to_string()).await; }
                }
                else => break,
            }
        }
    });
}

async fn request<R: Runtime>(
    app: &tauri::AppHandle<R>,
    request: Request,
) -> MusicLibraryResult<SessionProjection> {
    let expected_vault = if matches!(
        request,
        Request::Freeze { .. }
            | Request::ResumeVault { .. }
            | Request::Acknowledge { .. }
            | Request::Unsubscribe { .. }
    ) {
        None
    } else {
        let app = app.clone();
        Some(
            tauri::async_runtime::spawn_blocking(move || crate::vault::active_vault_id(&app))
                .await
                .map_err(|error| MusicLibraryError::runtime("capture music request vault", error))?
                .map_err(|error| {
                    MusicLibraryError::runtime("capture music request vault", error)
                })?,
        )
    };
    let runtime = app.try_state::<MusicSessionState>().ok_or_else(|| {
        MusicLibraryError::runtime("music session", "native owner is not initialized")
    })?;
    let (reply, response) = oneshot::channel();
    runtime
        .sender
        .try_send(Message {
            request,
            expected_vault,
            reply: Some(reply),
        })
        .map_err(|error| MusicLibraryError::runtime("enqueue music intent", error))?;
    response
        .await
        .map_err(|error| MusicLibraryError::runtime("receive music result", error))?
}

/// Hardware and tray controls enter the same serialized owner without frontend listeners.
pub(crate) fn dispatch_control(
    app: &tauri::AppHandle,
    intent: SessionIntent,
) -> Result<(), String> {
    let runtime = app
        .try_state::<MusicSessionState>()
        .ok_or_else(|| "Music owner is not initialized".to_string())?;
    runtime
        .sender
        .try_send(Message {
            request: Request::Control(intent),
            expected_vault: None,
            reply: None,
        })
        .map_err(|error| format!("enqueue music control: {error}"))
}

/// Drops the Music subscription of a closed window, which never unsubscribes itself.
#[cfg(desktop)]
pub(crate) fn release_window_subscription<R: Runtime>(
    app: &tauri::AppHandle<R>,
    window_label: &str,
) {
    let Some(runtime) = app.try_state::<MusicSessionState>() else {
        return;
    };
    let message = Message {
        request: Request::ReleaseWindow {
            window: window_label.into(),
        },
        expected_vault: None,
        reply: None,
    };
    if runtime.sender.try_send(message).is_err() {
        eprintln!("Release the Music subscription of a closed window: the owner queue is full");
    }
}

/// Stops the owner before a vault pool can close or another device can become writer.
pub(crate) async fn stop_for_vault_replacement<R: Runtime>(
    app: &tauri::AppHandle<R>,
) -> Result<(), String> {
    let Some(runtime) = app.try_state::<MusicSessionState>() else {
        return Ok(());
    };
    freeze_owner(&runtime, FREEZE_REQUEST_TIMEOUT).await
}

async fn freeze_owner(runtime: &MusicSessionState, timeout: Duration) -> Result<(), String> {
    let revision = runtime.lifecycle.request(LifecycleIntent::Freeze)?;
    let (reply, response) = oneshot::channel();
    runtime
        .sender
        .try_send(Message {
            request: Request::Freeze { revision },
            expected_vault: None,
            reply: Some(reply),
        })
        .map_err(|error| format!("enqueue Music quiescence: {error}"))?;
    tokio::time::timeout(timeout, response)
        .await
        .map_err(|_| "Native Music owner did not acknowledge vault quiescence in time".to_string())?
        .map_err(|error| format!("receive Music quiescence: {error}"))?
        .map(|_| ())
        .map_err(|error| error.to_string())
}

fn resume_owner(runtime: &MusicSessionState) -> Result<(), String> {
    if runtime.sender.is_closed() {
        return Err("Resume native Music owner: command owner stopped".into());
    }
    runtime
        .lifecycle
        .request(LifecycleIntent::Resume)
        .map(|_| ())
}

/// Re-enables playback only after the vault coordinator finishes activation or recovery.
pub(crate) fn resume_after_vault_replacement<R: Runtime>(
    app: &tauri::AppHandle<R>,
) -> Result<(), String> {
    let Some(runtime) = app.try_state::<MusicSessionState>() else {
        return Ok(());
    };
    resume_owner(&runtime)
}

/// Enqueues accepted Focus state; duplicate revisions only renew its bounded lease.
pub(crate) fn reconcile_committed_focus(
    app: &tauri::AppHandle,
    effect: ganbaru_pomodoro::CommittedFocusEffect,
) -> Result<(), String> {
    let runtime = app
        .try_state::<MusicSessionState>()
        .ok_or_else(|| "Music owner is not initialized".to_string())?;
    runtime
        .sender
        .try_send(Message {
            request: Request::Focus(effect),
            expected_vault: None,
            reply: None,
        })
        .map_err(|error| format!("enqueue committed Focus music: {error}"))
}

/// Wakes the Calendar soundtrack check on the next observation tick after a Calendar or soundtrack
/// assignment change, and makes it read again whether any assignment exists.
#[cfg(desktop)]
pub(crate) fn calendar_changed<R: Runtime>(app: &tauri::AppHandle<R>) -> Result<(), String> {
    let runtime = app
        .try_state::<MusicSessionState>()
        .ok_or_else(|| "Music owner is not initialized".to_string())?;
    runtime
        .sender
        .try_send(Message {
            request: Request::CalendarChanged,
            expected_vault: None,
            reply: None,
        })
        .map_err(|error| format!("enqueue Calendar change for Music: {error}"))
}

/// Service loss is an interruption, never a synthetic manual command or failed-track advance.
#[cfg(target_os = "android")]
pub(crate) fn native_backend_unavailable(
    app: &tauri::AppHandle,
    session_id: String,
    generation: u64,
    reason: AndroidInterruption,
) -> Result<(), String> {
    let runtime = app
        .try_state::<MusicSessionState>()
        .ok_or_else(|| "Music owner is not initialized".to_string())?;
    runtime
        .sender
        .try_send(Message {
            request: Request::BackendUnavailable {
                session_id,
                generation,
                reason,
            },
            expected_vault: None,
            reply: None,
        })
        .map_err(|error| format!("enqueue Android Music interruption: {error}"))
}

/// Attenuates the current Music generation and queues a scoped native completion sound.
#[cfg(desktop)]
pub(crate) async fn play_focus_completion(
    app: &tauri::AppHandle,
    scope: (u64, i64),
    sound: crate::sound_effects::AppSound,
) -> Result<(), String> {
    tokio::time::timeout(
        Duration::from_secs(5),
        request(app, Request::Completion { scope, sound }),
    )
    .await
    .map_err(|_| "Native Music did not acknowledge Focus completion audio in time".to_string())?
    .map(|_| ())
    .map_err(|error| error.to_string())
}

#[tauri::command]
pub(crate) async fn music_session_host(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    subscription_id: String,
    available: bool,
) -> MusicLibraryResult<()> {
    queue::validate_action_id(&subscription_id)?;
    request(
        &app,
        Request::Host {
            window: window.label().to_string(),
            id: subscription_id,
            available,
        },
    )
    .await
    .map(|_| ())
}

/// Registers one bounded projection stream for the calling WebView.
#[tauri::command]
pub(crate) async fn music_session_subscribe(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    subscription_id: String,
    channel: Channel<SessionNotice>,
) -> MusicLibraryResult<()> {
    queue::validate_action_id(&subscription_id)?;
    request(
        &app,
        Request::Subscribe {
            window: window.label().to_string(),
            id: subscription_id,
            channel,
        },
    )
    .await
    .map(|_| ())
}

/// Reads only a retained frame belonging to the calling WebView.
#[tauri::command]
pub(crate) async fn music_session_read_frame(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    subscription_id: String,
    sequence: u64,
) -> MusicLibraryResult<SessionFrame> {
    queue::validate_action_id(&subscription_id)?;
    let runtime = app.try_state::<MusicSessionState>().ok_or_else(|| {
        MusicLibraryError::runtime("music session", "native owner is not initialized")
    })?;
    let (reply, response) = oneshot::channel();
    runtime
        .sender
        .try_send(Message {
            request: Request::ReadFrame {
                window: window.label().to_string(),
                id: subscription_id,
                sequence,
                reply,
            },
            expected_vault: None,
            reply: None,
        })
        .map_err(|error| MusicLibraryError::runtime("enqueue music frame read", error))?;
    response
        .await
        .map_err(|error| MusicLibraryError::runtime("receive music frame", error))?
}

/// Repeated acknowledgements cannot release a later in-flight frame.
#[tauri::command]
pub(crate) async fn music_session_acknowledge(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    subscription_id: String,
    sequence: u64,
) -> MusicLibraryResult<()> {
    queue::validate_action_id(&subscription_id)?;
    request(
        &app,
        Request::Acknowledge {
            window: window.label().to_string(),
            id: subscription_id,
            sequence,
        },
    )
    .await
    .map(|_| ())
}

/// Drops only the calling WebView's matching subscription, even during vault quiescence.
#[tauri::command]
pub(crate) async fn music_session_unsubscribe(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    subscription_id: String,
) -> MusicLibraryResult<()> {
    queue::validate_action_id(&subscription_id)?;
    request(
        &app,
        Request::Unsubscribe {
            window: window.label().to_string(),
            id: subscription_id,
        },
    )
    .await
    .map(|_| ())
}

#[tauri::command]
pub(crate) async fn music_session_start(
    app: tauri::AppHandle,
    request: SessionStart,
) -> MusicLibraryResult<SessionProjection> {
    queue::validate_action_id(&request.action_id)?;
    self::request(&app, Request::Start(request)).await
}

#[tauri::command]
pub(crate) async fn music_session_command(
    app: tauri::AppHandle,
    request: SessionCommand,
) -> MusicLibraryResult<SessionProjection> {
    queue::validate_action_id(&request.action_id)?;
    if matches!(
        request.intent,
        SessionIntent::Observe { .. }
            | SessionIntent::BrowserHost { .. }
            | SessionIntent::TabPlayer { .. }
    ) {
        return Err(MusicLibraryError::validation(
            "intent",
            "use the bounded observation adapter",
        ));
    }
    self::request(&app, Request::Command(request)).await
}

#[tauri::command]
pub(crate) async fn music_session_snapshot(
    app: tauri::AppHandle,
) -> MusicLibraryResult<SessionProjection> {
    request(&app, Request::Snapshot).await
}

#[tauri::command]
pub(crate) async fn music_session_observe(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    subscription_id: String,
    observation: SessionObservation,
) -> MusicLibraryResult<()> {
    queue::validate_action_id(&subscription_id)?;
    if observation.source_identity.len() > 16_384
        || observation
            .error
            .as_ref()
            .is_some_and(|error| error.len() > 4_096)
    {
        return Err(MusicLibraryError::validation(
            "observation",
            "media observation exceeds its size limit",
        ));
    }
    request(
        &app,
        Request::Observe {
            observation,
            browser: Some((window.label().to_string(), subscription_id)),
        },
    )
    .await
    .map(|_| ())
}

#[cfg(target_os = "android")]
pub(super) fn native_observation(
    app: &tauri::AppHandle,
    observation: SessionObservation,
) -> Result<(), String> {
    let runtime = app
        .try_state::<MusicSessionState>()
        .ok_or_else(|| "Music owner is not initialized".to_string())?;
    runtime
        .sender
        .try_send(Message {
            request: Request::Observe {
                observation,
                browser: None,
            },
            expected_vault: None,
            reply: None,
        })
        .map_err(|error| format!("enqueue Android music observation: {error}"))
}

impl Owner {
    async fn ensure_context(&mut self) -> MusicLibraryResult<()> {
        let app = self.app.clone();
        let (vault_id, device_id, roots) = tauri::async_runtime::spawn_blocking(move || {
            let vault_id = crate::vault::active_vault_id(&app)
                .map_err(|error| MusicLibraryError::runtime("resolve music vault", error))?;
            let device_id = crate::vault::ensure_device_id(&app)
                .map_err(|error| MusicLibraryError::runtime("resolve music device", error))?;
            Ok::<_, MusicLibraryError>((vault_id, device_id, root_bindings(&app)?))
        })
        .await
        .map_err(|error| MusicLibraryError::runtime("read music device state", error))??;
        self.roots = roots;
        if self.frozen {
            return Err(MusicLibraryError::conflict(
                "Music is quiesced while this vault is handed off",
            ));
        }
        if self.vault_id.as_deref() == Some(&vault_id) && self.pool.is_some() {
            return Ok(());
        }
        if self.state.current.is_some() {
            self.apply_effect(SessionEffect::Stop {
                generation: self.state.generation + 1,
            })
            .await
            .map_err(|error| MusicLibraryError::runtime("stop prior music vault", error))?;
        }
        self.subscriptions.invalidate_context();
        // Only the first context of this process is a new launch; later contexts reopen
        // a vault this process already played, such as after a snapshot copy or a vault switch.
        let selection = if self.vault_id.is_none() {
            persistence::RestoreSelection::Next
        } else {
            persistence::RestoreSelection::Saved
        };
        self.pool = Some(
            crate::db::connect_vault(&self.app)
                .await
                .map_err(|error| MusicLibraryError::runtime("connect music session", error))?,
        );
        self.vault_id = Some(vault_id);
        self.device_id = device_id;
        self.frozen = false;
        let generation = self.state.generation.saturating_add(1);
        let tab_players = self.state.tab_players;
        #[cfg(desktop)]
        let tab_players = self.tab.players().unwrap_or(tab_players);
        self.state = new_policy();
        self.state.generation = generation;
        self.state.tab_players = tab_players;
        self.focus = None;
        #[cfg(desktop)]
        {
            self.calendar = context::CalendarActivationState::default();
        }
        #[cfg(desktop)]
        {
            self.completion_duck = None;
        }
        #[cfg(target_os = "android")]
        backend::attach(&self.app)
            .await
            .map_err(|error| MusicLibraryError::runtime("attach Android music service", error))?;
        let pool = self.pool.as_ref().expect("session pool initialized");
        // Bindings live in app state, so links they imply may be missing from a vault opened
        // after a restore, a snapshot copy, or an app that stopped before recording them.
        let bound: Vec<String> = self.roots.keys().cloned().collect();
        if let Err(error) = ganbaru_music_library::root_links::reconcile_root_links(
            pool,
            &self.device_id,
            &bound,
            now_ms(),
        )
        .await
        {
            eprintln!("music root links: {error}");
        }
        if let Some(saved) = persistence::load_checkpoint(pool, &self.device_id).await?
            && let Some(definition) = &saved.queue
        {
            let mut restored = self.state.clone();
            let mut transaction = pool.begin().await.map_err(|error| {
                MusicLibraryError::database("read recovered music queue", error)
            })?;
            queue::load_queue(
                &mut transaction,
                &self.roots,
                definition,
                &mut restored,
                now_ms(),
            )
            .await?;
            transaction.commit().await.map_err(|error| {
                MusicLibraryError::database("finish recovered music queue", error)
            })?;
            let transition = persistence::restore(&mut restored, &saved, selection, now_ms());
            self.commit(restored, transition, None, true).await?;
        }
        #[cfg(desktop)]
        self.open_tab_for_library().await;
        self.publish(true)?;
        Ok(())
    }

    /// Marks the browser host gone once its window left, outside vault quiescence.
    async fn release_lost_browser_host(&mut self) -> MusicLibraryResult<()> {
        if self.state.browser_host
            && !self.subscriptions.browser_available(now_ms())
            && self.pool.is_some()
            && !self.frozen
        {
            self.intent(SessionIntent::BrowserHost { available: false }, None)
                .await?;
        }
        Ok(())
    }

    async fn handle(
        &mut self,
        request: Request,
        expected_vault: Option<String>,
    ) -> MusicLibraryResult<SessionProjection> {
        let request = match request {
            Request::ReadFrame {
                window,
                id,
                sequence,
                reply,
            } => {
                let result = self.subscriptions.read(&window, &id, sequence);
                let _ = reply.send(result);
                return Ok(self.state.projection(false, now_ms()));
            }
            Request::Acknowledge {
                window,
                id,
                sequence,
            } => {
                self.subscriptions.acknowledge(&window, &id, sequence)?;
                self.subscriptions.flush(now_ms());
                return Ok(self.state.projection(false, now_ms()));
            }
            Request::Unsubscribe { window, id } => {
                self.subscriptions.unsubscribe(&window, &id);
                self.release_lost_browser_host().await?;
                return Ok(self.state.projection(false, now_ms()));
            }
            #[cfg(desktop)]
            Request::ReleaseWindow { window } => {
                self.subscriptions.release_window(&window);
                self.release_lost_browser_host().await?;
                return Ok(self.state.projection(false, now_ms()));
            }
            #[cfg(desktop)]
            Request::CalendarChanged => {
                self.calendar.poll_now();
                return Ok(self.state.projection(false, now_ms()));
            }
            #[cfg(desktop)]
            Request::Tab(event) => {
                self.receive_tab_event(event).await?;
                return Ok(self.state.projection(false, now_ms()));
            }
            #[cfg(desktop)]
            Request::ShowTab(service) => {
                self.show_tab(service)?;
                return Ok(self.state.projection(false, now_ms()));
            }
            #[cfg(desktop)]
            Request::CloseTabs => {
                self.close_tabs();
                return Ok(self.state.projection(false, now_ms()));
            }
            request => request,
        };
        if let Request::ResumeVault { revision } = request {
            if !self.lifecycle.complete_resume(revision) {
                return Ok(self.state.projection(false, now_ms()));
            }
            self.frozen = false;
            self.pool = None;
            self.focus = None;
            return Ok(self.state.projection(false, now_ms()));
        }
        let include_queue = matches!(
            &request,
            Request::Snapshot
                | Request::Start(_)
                | Request::Command(SessionCommand {
                    intent: SessionIntent::Refresh
                        | SessionIntent::RetryContext
                        | SessionIntent::RestoreReview { .. },
                    ..
                })
        );
        if let Request::Freeze { revision } = request {
            if !self.lifecycle.matches(revision, LifecycleIntent::Freeze) {
                return Err(MusicLibraryError::conflict(
                    "Music quiescence was superseded",
                ));
            }
            // Quiescence fails closed: the owner drops its pool and refuses work even when a
            // stop step fails, and the vault coordinator's resume reopens it.
            let stopped = self.stop_for_freeze().await;
            self.pool = None;
            self.frozen = true;
            #[cfg(desktop)]
            {
                self.completion_duck = None;
            }
            self.subscriptions.invalidate_context();
            stopped?;
            return Ok(self.state.projection(true, now_ms()));
        }
        if self.frozen || self.lifecycle.is_revoked() {
            return Err(MusicLibraryError::conflict(
                "Music is suspended while this vault is changing",
            ));
        }
        // Host renewals arrive every second while a browser source plays. When they already
        // belong to the established vault context, revalidating device state and bindings adds nothing.
        let renews_established_host = matches!(request, Request::Host { .. })
            && self.pool.is_some()
            && expected_vault.is_some()
            && expected_vault == self.vault_id;
        if !renews_established_host {
            self.ensure_context().await?;
        }
        if expected_vault.is_some() && expected_vault != self.vault_id {
            return Err(MusicLibraryError::conflict(
                "Music request belongs to the previous vault",
            ));
        }
        if self.state.browser_host && !self.subscriptions.browser_available(now_ms()) {
            self.intent(SessionIntent::BrowserHost { available: false }, None)
                .await?;
        }
        match request {
            Request::Subscribe {
                window,
                id,
                channel,
            } => {
                self.subscriptions
                    .subscribe(window, id, channel, now_ms())?;
                if self.state.browser_host && !self.subscriptions.browser_available(now_ms()) {
                    self.intent(SessionIntent::BrowserHost { available: false }, None)
                        .await?;
                }
                self.publish(true)?;
            }
            Request::Host {
                window,
                id,
                available,
            } => {
                let available = self
                    .subscriptions
                    .renew_host(&window, &id, available, now_ms())?;
                if available != self.state.browser_host {
                    self.intent(SessionIntent::BrowserHost { available }, None)
                        .await?;
                }
                // A window shown again gets the position it missed while hidden at once.
                self.subscriptions.flush(now_ms());
            }
            Request::Start(start) => self.start(start).await?,
            Request::Command(command) => {
                let hash = persistence::request_hash(&command)?;
                // Receipt lookup precedes generation validation so lost replies remain retryable.
                let mut connection = self
                    .pool
                    .as_ref()
                    .expect("initialized pool")
                    .acquire()
                    .await
                    .map_err(|error| {
                        MusicLibraryError::database("read music action receipt", error)
                    })?;
                if persistence::receipt(&mut connection, &self.device_id, &command.action_id, &hash)
                    .await?
                {
                    return Ok(self.state.projection(true, now_ms()));
                }
                drop(connection);
                if command
                    .session_id
                    .as_ref()
                    .is_some_and(|id| id != &self.state.session_id)
                {
                    return Err(MusicLibraryError::stale(
                        "music session",
                        command.session_id.as_deref().unwrap_or_default(),
                    ));
                }
                self.intent(command.intent, Some((&command.action_id, &hash)))
                    .await?;
            }
            Request::Control(intent) => self.intent(intent, None).await?,
            Request::Focus(effect) => self.reconcile_focus(effect).await?,
            #[cfg(target_os = "android")]
            Request::BackendUnavailable {
                session_id,
                generation,
                reason,
            } => {
                if self.state.session_id == session_id
                    && self.state.generation == generation
                    && self
                        .state
                        .current_entry()
                        .is_some_and(|entry| entry.backend == SessionBackend::NativeAudio)
                {
                    let mut next = self.state.clone();
                    let transition = next.interrupt_backend();
                    next.error = Some(reason.message().into());
                    self.commit(next, transition, None, true).await?;
                }
            }
            #[cfg(desktop)]
            Request::Completion { scope, sound } => self.begin_completion(scope, sound).await?,
            Request::Observe {
                observation,
                browser,
            } => {
                if browser.is_some()
                    && self
                        .state
                        .current_entry()
                        .is_none_or(|entry| entry.backend != SessionBackend::Browser)
                {
                    return Ok(self.state.projection(false, now_ms()));
                }
                if let Some((window, id)) = browser
                    && !self.subscriptions.is_host(&window, &id, now_ms())
                {
                    return Err(MusicLibraryError::conflict(
                        "Music observation is not from the active browser host",
                    ));
                }
                self.observation(observation).await?;
            }
            Request::Snapshot
            | Request::Freeze { .. }
            | Request::ResumeVault { .. }
            | Request::Acknowledge { .. }
            | Request::ReadFrame { .. }
            | Request::Unsubscribe { .. } => (),
            #[cfg(desktop)]
            Request::ReleaseWindow { .. } => (),
            #[cfg(desktop)]
            Request::CalendarChanged
            | Request::Tab(_)
            | Request::ShowTab(_)
            | Request::CloseTabs => (),
        }
        Ok(self.state.projection(include_queue, now_ms()))
    }

    async fn start(&mut self, start: SessionStart) -> MusicLibraryResult<()> {
        #[cfg(target_os = "android")]
        backend::attach(&self.app).await.map_err(|error| {
            MusicLibraryError::runtime("reconnect Android Music service", error)
        })?;
        let _permit = self.write_permit().await?;
        if !start.volume.is_finite()
            || !(0.0..=1.0).contains(&start.volume)
            || !start.rate.is_finite()
            || !(0.25..=2.0).contains(&start.rate)
        {
            return Err(MusicLibraryError::validation(
                "settings",
                "volume or rate is outside its range",
            ));
        }
        let hash = persistence::request_hash(&start)?;
        let mut next = if matches!(start.queue, SessionQueueIntent::ReviewItem { .. }) {
            self.state.clone()
        } else {
            new_policy()
        };
        next.generation = self.state.generation + 1;
        next.revision = self.state.revision;
        next.queue_revision = self.state.queue_revision;
        next.browser_host = self.state.browser_host;
        next.tab_players = self.state.tab_players;
        next.online = self.state.online;
        next.order = start.order;
        next.volume = start.volume;
        next.muted = start.muted;
        next.rate = start.rate;
        next.manual_revision = self.state.manual_revision + 1;
        next.current = None;
        next.playlist_id = None;
        next.history.clear();
        next.shuffle.clear();
        next.failed.clear();
        let pool = self.pool.as_ref().expect("initialized pool").clone();
        let mut transaction = pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(|error| MusicLibraryError::database("read new music queue", error))?;
        if persistence::receipt(&mut transaction, &self.device_id, &start.action_id, &hash).await? {
            return Ok(());
        }
        let selected = queue::load_queue(
            &mut transaction,
            &self.roots,
            &start.queue,
            &mut next,
            now_ms(),
        )
        .await?;
        let avoid = if let SessionQueueIntent::SavedPlaylist { avoid_item_id, .. } = &start.queue {
            avoid_item_id.as_deref()
        } else {
            None
        };
        let mut transition = next.initial(selected.as_deref(), avoid, start.autoplay, now_ms());
        #[cfg(desktop)]
        if self.state.current.is_some()
            && let Some(issue) = next.start_waits_for_tab_player(selected.as_deref(), now_ms())
        {
            // What plays now is worth more than a queue that cannot start.
            let mut kept = self.state.clone();
            let transition = kept.refuse_start(issue);
            persistence::commit_in_transaction(
                &mut transaction,
                &self.device_id,
                &kept,
                &transition,
                Some((&start.action_id, &hash)),
                now_ms(),
            )
            .await?;
            transaction
                .commit()
                .await
                .map_err(|error| MusicLibraryError::database("keep music queue", error))?;
            crate::music::youtube_tab::open_or_log(&self.app).await;
            return self.install(kept, transition).await;
        }
        if start.resume
            && self.state.definition == next.definition
            && self.state.current == next.current
        {
            let seek = next.apply(
                SessionIntent::Seek {
                    position_ms: self.state.position_ms,
                },
                now_ms(),
            );
            for effect in &mut transition.effects {
                if let SessionEffect::Load { position_ms, .. } = effect {
                    *position_ms = next.position_ms;
                }
            }
            // The load already carries the clamped resume position.
            drop(seek);
        }
        if self.state.owner != SessionOwner::Review {
            let mut prior = self.state.clone();
            transition
                .listening
                .extend(prior.apply(SessionIntent::Stop, now_ms()).listening);
        }
        persistence::commit_in_transaction(
            &mut transaction,
            &self.device_id,
            &next,
            &transition,
            Some((&start.action_id, &hash)),
            now_ms(),
        )
        .await?;
        transaction
            .commit()
            .await
            .map_err(|error| MusicLibraryError::database("commit new music queue", error))?;
        self.install(next, transition).await
    }

    async fn intent(
        &mut self,
        intent: SessionIntent,
        action: Option<(&str, &str)>,
    ) -> MusicLibraryResult<()> {
        if matches!(intent, SessionIntent::RetryContext) {
            return self.retry_context(action).await;
        }
        if matches!(intent, SessionIntent::Refresh) {
            return self.refresh(action).await;
        }
        let mut next = self.state.clone();
        if matches!(intent, SessionIntent::BrowserHost { available: true }) {
            if self.state.browser_host {
                return Ok(());
            }
        }
        if !matches!(
            intent,
            SessionIntent::Online { .. }
                | SessionIntent::BrowserHost { .. }
                | SessionIntent::TabPlayer { .. }
                | SessionIntent::Refresh
                | SessionIntent::Observe { .. }
        ) {
            next.manual_revision += 1;
            if next.owner != SessionOwner::Review {
                next.owner = SessionOwner::Manual;
            }
            if let Some(context) = &mut next.context {
                context.state = "overridden".into();
            }
        }
        #[cfg(target_os = "android")]
        let reconnect = (matches!(intent, SessionIntent::Play)
            || (matches!(intent, SessionIntent::Toggle)
                && !matches!(
                    self.state.status,
                    SessionStatus::Playing | SessionStatus::Loading
                )))
            && self
                .state
                .current_entry()
                .is_some_and(|entry| entry.backend == SessionBackend::NativeAudio)
            && backend::restart_for_play(&self.app)
                .await
                .map_err(|error| {
                    MusicLibraryError::runtime("restart Android Music service", error)
                })?;
        #[cfg(desktop)]
        let reconnect = false;
        #[cfg(not(target_os = "ios"))]
        let mut prepared = if reconnect
            || (matches!(intent, SessionIntent::Play | SessionIntent::Toggle)
                && self
                    .state
                    .current_entry()
                    .is_some_and(|entry| match entry.backend {
                        SessionBackend::NativeAudio => matches!(
                            self.state.issue,
                            Some(SessionIssue::Interrupted | SessionIssue::Restored)
                        ),
                        SessionBackend::YoutubeTab | SessionBackend::SpotifyTab => {
                            self.state.issue == Some(SessionIssue::Interrupted)
                        }
                        SessionBackend::Browser => false,
                    })) {
            next.reconnect_backend()
        } else {
            Transition::default()
        };
        let transition = next.apply(intent, now_ms());
        #[cfg(not(target_os = "ios"))]
        let transition = {
            prepared.changed |= transition.changed;
            prepared.effects.extend(transition.effects);
            prepared.listening.extend(transition.listening);
            prepared
        };
        self.commit(next, transition, action, true).await
    }

    async fn refresh(&mut self, action: Option<(&str, &str)>) -> MusicLibraryResult<()> {
        let Some(definition) = self.state.definition.clone() else {
            return Ok(());
        };
        let _permit = self.write_permit().await?;
        let mut next = self.state.clone();
        let pool = self.pool.as_ref().expect("initialized pool").clone();
        let mut transaction = pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(|error| MusicLibraryError::database("refresh music queue", error))?;
        if let Some((id, hash)) = action
            && persistence::receipt(&mut transaction, &self.device_id, id, hash).await?
        {
            return Ok(());
        }
        if let Err(error) = queue::load_queue(
            &mut transaction,
            &self.roots,
            &definition,
            &mut next,
            now_ms(),
        )
        .await
        {
            if matches!(definition, SessionQueueIntent::SavedPlaylist { .. })
                && error.code == ganbaru_music::error::MusicLibraryErrorCode::NotFound
            {
                let detached = SessionQueueIntent::LibraryItems {
                    item_ids: self
                        .state
                        .queue
                        .iter()
                        .filter_map(|entry| entry.item_id.clone())
                        .collect(),
                    selected_item_id: self
                        .state
                        .current_entry()
                        .and_then(|entry| entry.item_id.clone()),
                    name: self.state.queue_name.clone(),
                };
                queue::load_queue(
                    &mut transaction,
                    &self.roots,
                    &detached,
                    &mut next,
                    now_ms(),
                )
                .await?;
                next.context = None;
                next.owner = SessionOwner::Manual;
            } else {
                return Err(error);
            }
        }
        let transition = next.reconcile_queue(&self.state, now_ms());
        persistence::commit_in_transaction(
            &mut transaction,
            &self.device_id,
            &next,
            &transition,
            action,
            now_ms(),
        )
        .await?;
        transaction
            .commit()
            .await
            .map_err(|error| MusicLibraryError::database("finish music queue refresh", error))?;
        self.install(next, transition).await
    }

    async fn observation(&mut self, observation: SessionObservation) -> MusicLibraryResult<()> {
        let prior_status = self.state.status;
        let mut next = self.state.clone();
        let transition = next.apply(SessionIntent::Observe { observation }, now_ms());
        if !transition.changed {
            return Ok(());
        }
        let durable = !transition.listening.is_empty()
            || !transition.effects.is_empty()
            || next.status != prior_status
            || now_ms() - self.checkpoint_at >= CHECKPOINT_INTERVAL_MS;
        self.commit(next, transition, None, durable).await
    }

    /// Pauses and stops playback and background output before vault quiescence. Every step
    /// runs even when an earlier one fails, and the first failure is returned.
    async fn stop_for_freeze(&mut self) -> MusicLibraryResult<()> {
        let mut result = Ok(());
        if self.pool.is_some() {
            let mut next = self.state.clone();
            let transition = next.apply(SessionIntent::Pause, now_ms());
            result = self.commit(next, transition, None, true).await;
            let stopped = self
                .apply_effect(SessionEffect::Stop {
                    generation: self.state.generation + 1,
                })
                .await
                .map_err(|error| {
                    MusicLibraryError::runtime("stop music before vault replacement", error)
                });
            result = result.and(stopped);
        }
        #[cfg(not(target_os = "ios"))]
        {
            result = result.and(self.stop_context_soundscape().await);
        }
        result
    }

    async fn commit(
        &mut self,
        next: SessionPolicy,
        transition: Transition,
        action: Option<(&str, &str)>,
        durable: bool,
    ) -> MusicLibraryResult<()> {
        // Non-durable observations carry no effects and write nothing, so the
        // serialized owner does not need the vault write permit for them.
        let _permit = if durable {
            Some(self.write_permit().await?)
        } else {
            None
        };
        if durable {
            if !persistence::commit(
                self.pool.as_ref().expect("initialized pool"),
                &self.device_id,
                &next,
                &transition,
                action,
                now_ms(),
            )
            .await?
            {
                return Ok(());
            }
            self.checkpoint_at = now_ms();
        }
        self.install(next, transition).await
    }

    async fn write_permit(
        &self,
    ) -> MusicLibraryResult<crate::vault::write_fence::ManagedVaultWritePermit> {
        let app = self.app.clone();
        let vault_id = self
            .vault_id
            .clone()
            .ok_or_else(|| MusicLibraryError::conflict("Music vault is not active"))?;
        tauri::async_runtime::spawn_blocking(move || {
            let permit = app
                .state::<crate::vault::write_fence::VaultWriteFence>()
                .acquire_managed_write()
                .map_err(|error| MusicLibraryError::runtime("authorize music transition", error))?;
            let active_id = crate::vault::active_vault_id(&app)
                .map_err(|error| MusicLibraryError::runtime("verify music vault", error))?;
            if active_id != vault_id {
                return Err(MusicLibraryError::conflict(
                    "Music vault changed before the transition",
                ));
            }
            Ok(permit)
        })
        .await
        .map_err(|error| MusicLibraryError::runtime("authorize music transition", error))?
    }

    fn publish(&mut self, include_queue: bool) -> MusicLibraryResult<()> {
        let snapshot = self.state.projection(include_queue, now_ms());
        #[cfg(desktop)]
        {
            crate::music::media_controls::publish_session(&snapshot).map_err(|error| {
                MusicLibraryError::runtime("publish native media controls", error)
            })?;
            if let Some(host) = crate::music::surroundings::of(&self.app) {
                host.show_session(&snapshot)
                    .map_err(|error| MusicLibraryError::runtime("publish Music tray", error))?;
            }
        }
        #[cfg(not(target_os = "ios"))]
        self.push_soundscape_master();
        self.subscriptions.lease_browser(
            snapshot.backend == Some(SessionBackend::Browser)
                && matches!(
                    snapshot.status,
                    SessionStatus::Playing | SessionStatus::Loading
                ),
            now_ms(),
        );
        self.subscriptions.publish(snapshot);
        self.subscriptions.flush(now_ms());
        Ok(())
    }

    /// Keeps the soundscape at its preset level relative to the Music volume setting, which applies
    /// even while Music is paused or empty; mute silences both.
    #[cfg(not(target_os = "ios"))]
    fn push_soundscape_master(&mut self) {
        let master = if self.state.muted {
            0.0
        } else {
            self.state.volume
        };
        if self.soundscape_master != Some(master) {
            self.soundscape_master = Some(master);
            crate::music::soundscape::set_master(&self.app, master);
        }
    }

    /// Reads an on-by-default Music preference, named by its registry path, from the vault
    /// preference view.
    async fn music_preference(&self, path: &'static str) -> MusicLibraryResult<bool> {
        let preferences = crate::vault::preference_service(&self.app)
            .map_err(|error| MusicLibraryError::runtime("read music preference", error))?;
        let view = preferences
            .effective_view()
            .await
            .map_err(|error| MusicLibraryError::runtime("read music preference", error))?;
        Ok(crate::vault::preferences::value_at(&view, path)
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true))
    }

    /// Pauses the soundscape with Music when the listener wants that, and resumes one that a
    /// Music pause paused. Music running out, failing, or stopping is not a pause.
    ///
    /// The Music state is already installed here, so an unreadable preference leaves the
    /// soundscape alone instead of failing the Music change.
    #[cfg(not(target_os = "ios"))]
    async fn follow_music_with_soundscape(&self, prior: SessionStatus) {
        let playing = |status| matches!(status, SessionStatus::Playing | SessionStatus::Loading);
        if playing(prior) && self.state.status == SessionStatus::Paused {
            match self
                .music_preference("preferences.musicPauseSoundscapeWithMusic")
                .await
            {
                Ok(true) => crate::music::soundscape::pause_with_music(&self.app),
                Ok(false) => {}
                Err(error) => eprintln!("soundscape follows Music: {error}"),
            }
        } else if prior == SessionStatus::Paused && playing(self.state.status) {
            // A vault change quiesces background output; nothing resumes until it is active again.
            if let Ok(guard) = background_output_guard(&self.app) {
                crate::music::soundscape::resume_with_music(&self.app, guard);
            }
        }
    }

    async fn tick(&mut self) -> MusicLibraryResult<()> {
        self.subscriptions.expire(now_ms());
        self.subscriptions.flush(now_ms());
        if self.frozen || self.lifecycle.is_revoked() {
            // An unused tab still closes on time. What it reports belongs to a vault that is leaving.
            #[cfg(desktop)]
            self.tab
                .tick(std::time::Instant::now(), self.session_plays());
            return Ok(());
        }
        #[cfg(not(target_os = "ios"))]
        if let Err(error) = self.drain_native_delivery().await {
            // Transport recovery is not a persistence failure or a failed track.
            self.state.error = Some(format!("Stop uncertain native Music delivery: {error}"));
            self.publish(false)?;
            return Ok(());
        }
        if self.pool.is_none() {
            #[cfg(mobile)]
            return Ok(());
            #[cfg(desktop)]
            {
                if !self.calendar.admit_context_load() {
                    return Ok(());
                }
                self.ensure_context().await?;
            }
        }
        #[cfg(desktop)]
        let tab_events = self
            .tab
            .tick(std::time::Instant::now(), self.session_plays());
        #[cfg(desktop)]
        self.follow_tab(tab_events).await?;
        #[cfg(desktop)]
        self.poll_completion().await?;
        self.expire_focus().await?;
        #[cfg(desktop)]
        {
            match self.reconcile_calendar_assignment(None).await {
                Ok(()) => {}
                Err(error) => {
                    self.state.context_error =
                        Some(super::policy::ContextFailure::Calendar(error.to_string()));
                    self.publish(false)?;
                }
            }
            self.retry_automatic_start().await?;
        }
        #[cfg(target_os = "android")]
        if self
            .state
            .current_entry()
            .is_some_and(|entry| entry.backend == SessionBackend::NativeAudio)
            && matches!(
                self.state.status,
                SessionStatus::Playing | SessionStatus::Loading | SessionStatus::Ready
            )
            && !backend::is_active().await.map_err(|error| {
                MusicLibraryError::runtime("observe Android Music service", error)
            })?
        {
            let mut next = self.state.clone();
            let transition = next.interrupt_backend();
            self.commit(next, transition, None, true).await?;
        }
        if let Some(observation) = self.backend_error_pending.take() {
            self.observation(observation).await?;
        }
        if self.state.issue == Some(SessionIssue::NoEligibleItems)
            && self.state.autoplay_requested
            && !self.state.eligible(now_ms()).is_empty()
        {
            let mut next = self.state.clone();
            let transition = next.apply(SessionIntent::Play, now_ms());
            self.commit(next, transition, None, true).await?;
        }
        if self.state.browser_host && !self.subscriptions.browser_available(now_ms()) {
            self.intent(SessionIntent::BrowserHost { available: false }, None)
                .await?;
        }
        if self
            .state
            .current_entry()
            .is_some_and(|entry| entry.backend == SessionBackend::NativeAudio)
            && matches!(
                self.state.status,
                SessionStatus::Playing | SessionStatus::Loading | SessionStatus::Ready
            )
        {
            match backend::observe(
                &self.app,
                &self.state.session_id,
                self.state.generation,
                self.state.last_sequence + 1,
            )
            .await
            {
                Ok(Some(observation)) => self.observation(observation).await?,
                Ok(None) => (),
                Err(error) => {
                    #[cfg(not(target_os = "ios"))]
                    {
                        self.state.interrupt_backend();
                        self.native_drain_generation = Some(self.state.generation);
                    }
                    self.state.error = Some(format!("Observe native playback: {error}"));
                    self.publish(false)?;
                }
            }
        }
        Ok(())
    }

    async fn failed(&mut self, error: String) {
        self.state.issue = Some(SessionIssue::PersistenceFailure);
        self.state.error = Some(error);
        self.state.status = SessionStatus::Paused;
        self.state.autoplay_requested = false;
        if let Err(error) = self
            .apply_effect(SessionEffect::Pause {
                generation: self.state.generation,
            })
            .await
        {
            eprintln!("pause failed music session: {error}");
        }
        if let Err(error) = self.publish(false) {
            eprintln!("publish failed music session: {error}");
        }
    }
}
