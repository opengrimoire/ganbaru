//! Serialized application owner for queue intent, observations, and committed effects.

use super::{
    backend,
    models::*,
    persistence,
    policy::{SessionPolicy, Transition},
    queue,
    subscriptions::{NoticeSink, SessionFrame, Subscriptions},
};
#[cfg(desktop)]
use crate::youtube_tab::TabPlayback;
use ganbaru_music_library::{MusicLibraryError, MusicLibraryResult};
use ganbaru_pomodoro::SharedFocusPhases;
use ganbaru_vault::runtime_lifecycle::{LifecycleControl, LifecycleIntent};
use sqlx::SqlitePool;
use std::{
    collections::BTreeMap,
    sync::Arc,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::sync::{mpsc, oneshot};
#[cfg(desktop)]
mod automatic_start;
#[cfg(desktop)]
mod completion;
mod context;
#[cfg(all(desktop, any(test, feature = "test-support")))]
pub use context::{quiet_check_vault_work, read_snapshot as read_calendar_snapshot};
mod context_soundscape;
mod delivery;
mod focus;
mod followed;
mod service;
#[cfg(desktop)]
mod tab;
#[cfg(desktop)]
pub use completion::CompletionSound;
pub use followed::{FollowedFocusPhase, FollowedFocusState};
pub use service::{MusicHost, MusicService};
#[cfg(test)]
mod tests;

const MESSAGE_CAPACITY: usize = 64;
const OBSERVATION_INTERVAL: Duration = Duration::from_millis(250);
const CHECKPOINT_INTERVAL_MS: i64 = 5_000;
const FREEZE_REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
static SESSION_NONCE: AtomicU64 = AtomicU64::new(0);

#[derive(Clone)]
pub struct MusicSessionState {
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
        sink: NoticeSink,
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
    FollowFocus(Option<FollowedFocusPhase>),
    /// The saved skip ranges of a track changed.
    SkipRangesChanged {
        item_id: String,
    },
    #[cfg(desktop)]
    CalendarChanged,
    #[cfg(desktop)]
    Tab(crate::youtube_tab::LinkEvent),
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
        sound: CompletionSound,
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
    host: Arc<MusicHost>,
    #[cfg(desktop)]
    tab_player: TabPlayback,
    state: SessionPolicy,
    pool: Option<SqlitePool>,
    vault_id: Option<String>,
    device_id: String,
    files: queue::DeviceFiles,
    subscriptions: Subscriptions,
    checkpoint_at: i64,
    frozen: bool,
    backend_error_pending: Option<SessionObservation>,
    native_drain_generation: Option<u64>,
    focus: Option<focus::FocusLease>,
    /// The accepted Focus phase of another device, which holds back the Calendar soundtrack.
    followed: Option<followed::FollowedLease>,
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
    soundscape_master: Option<f64>,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(i64::MAX as u128) as i64
}

fn new_policy() -> SessionPolicy {
    let nonce = SESSION_NONCE.fetch_add(1, Ordering::Relaxed);
    let now = now_ms() as u64;
    SessionPolicy::new(
        format!("music-{now:x}-{nonce:x}"),
        now ^ nonce.wrapping_add(1),
    )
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

/// Resolves only where this device keeps local files. These values never enter a checkpoint.
fn device_files(
    vault: &ganbaru_vault::access::VaultAccess,
) -> MusicLibraryResult<queue::DeviceFiles> {
    let vault_id = vault
        .vault_id()
        .map_err(|error| MusicLibraryError::runtime("resolve music session vault", error))?;
    let state = vault
        .app_state()
        .map_err(|error| MusicLibraryError::runtime("read music session bindings", error))?;
    let vault_root = vault
        .vault_path()
        .map_err(|error| MusicLibraryError::runtime("resolve music session vault", error))?;
    Ok(queue::DeviceFiles {
        roots: state
            .music_root_bindings
            .get(&vault_id)
            .cloned()
            .unwrap_or_default(),
        vault_root: Some(vault_root),
    })
}

impl Owner {
    fn new(
        host: Arc<MusicHost>,
        lifecycle: LifecycleControl,
        #[cfg(desktop)] tab_player: TabPlayback,
        #[cfg(desktop)] tab: tab::TabDriver,
    ) -> Self {
        let subscriptions = Subscriptions::new(host.primary_window.clone());
        Self {
            host,
            #[cfg(desktop)]
            tab_player,
            state: new_policy(),
            pool: None,
            vault_id: None,
            device_id: String::new(),
            files: queue::DeviceFiles::default(),
            subscriptions,
            checkpoint_at: 0,
            frozen: false,
            backend_error_pending: None,
            native_drain_generation: None,
            focus: None,
            followed: None,
            #[cfg(desktop)]
            calendar: context::CalendarActivationState::default(),
            lifecycle,
            #[cfg(desktop)]
            completion_duck: None,
            #[cfg(desktop)]
            automatic_start: automatic_start::AutomaticStart::default(),
            #[cfg(desktop)]
            tab,
            soundscape_master: None,
        }
    }

    /// Serves requests, lifecycle changes, and observation ticks until every sender is gone.
    async fn run(mut self, mut receiver: mpsc::Receiver<Message>) {
        let mut lifecycle = self.lifecycle.subscribe();
        let mut interval = tokio::time::interval(OBSERVATION_INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                biased;
                changed = lifecycle.changed() => {
                    if changed.is_err() { break; }
                    let pending = *lifecycle.borrow_and_update();
                    if pending.intent == LifecycleIntent::Resume
                        && let Err(error) = self.handle(Request::ResumeVault { revision: pending.revision }, None).await
                    {
                        self.failed(error.to_string()).await;
                    }
                }
                Some(message) = receiver.recv() => {
                    let result = self.handle(message.request, message.expected_vault).await;
                    if let Some(reply) = message.reply { let _ = reply.send(result); }
                    else if let Err(error) = result { eprintln!("music session: {error}"); }
                }
                _ = interval.tick() => {
                    if let Err(error) = self.tick().await { self.failed(error.to_string()).await; }
                }
                else => break,
            }
        }
    }

    async fn ensure_context(&mut self) -> MusicLibraryResult<()> {
        let vault = self.host.vault.clone();
        let (vault_id, device_id, files) = tokio::task::spawn_blocking(move || {
            let vault_id = vault
                .vault_id()
                .map_err(|error| MusicLibraryError::runtime("resolve music vault", error))?;
            let device_id = vault
                .device_id()
                .map_err(|error| MusicLibraryError::runtime("resolve music device", error))?;
            Ok::<_, MusicLibraryError>((vault_id, device_id, device_files(&vault)?))
        })
        .await
        .map_err(|error| MusicLibraryError::runtime("read music device state", error))??;
        self.files = files;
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
            self.host
                .vault
                .connect()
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
        self.followed = None;
        #[cfg(desktop)]
        {
            self.calendar = context::CalendarActivationState::default();
        }
        #[cfg(desktop)]
        {
            self.completion_duck = None;
        }
        // The session keeps its selection without the service, and a later load attaches it again.
        #[cfg(target_os = "android")]
        if let Err(error) = self.host.backend.attach().await {
            eprintln!("music session: attach Android music service: {error}");
        }
        let pool = self.pool.as_ref().expect("session pool initialized");
        // Bindings live in app state, so links they imply may be missing from a vault opened
        // after a restore, a snapshot copy, or an app that stopped before recording them.
        let bound: Vec<String> = self.files.roots.keys().cloned().collect();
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
            && definition.is_resumable()
        {
            let mut restored = self.state.clone();
            let mut transaction = pool.begin().await.map_err(|error| {
                MusicLibraryError::database("read recovered music queue", error)
            })?;
            match queue::load_queue(
                &mut transaction,
                &self.files,
                definition,
                &mut restored,
                now_ms(),
            )
            .await
            {
                Ok(_) => {
                    transaction.commit().await.map_err(|error| {
                        MusicLibraryError::database("finish recovered music queue", error)
                    })?;
                    let transition =
                        persistence::restore(&mut restored, &saved, selection, now_ms());
                    self.commit(restored, transition, None, true).await?;
                }
                // A saved queue whose source is gone must not refuse the request that opened the
                // session, such as a Focus phase with its own playlist.
                Err(error)
                    if matches!(
                        error.code,
                        ganbaru_music::error::MusicLibraryErrorCode::NotFound
                            | ganbaru_music::error::MusicLibraryErrorCode::Validation
                    ) =>
                {
                    eprintln!("music session: saved queue is gone: {error}");
                }
                Err(error) => return Err(error),
            }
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
            self.followed = None;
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
            Request::Subscribe { window, id, sink } => {
                self.subscriptions.subscribe(window, id, sink, now_ms())?;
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
            Request::FollowFocus(followed) => self.follow_focus(followed).await?,
            Request::SkipRangesChanged { item_id } => self.reload_skip_ranges(&item_id).await?,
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
        self.host.backend.attach().await.map_err(|error| {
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
            &self.files,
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
            self.tab_player.open_or_log().await;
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

    /// Applies the saved skip ranges of a track to the queues that hold it, without a new load.
    async fn reload_skip_ranges(&mut self, item_id: &str) -> MusicLibraryResult<()> {
        if !self.state.holds_item(item_id) {
            return Ok(());
        }
        let mut connection = self
            .pool
            .as_ref()
            .expect("initialized pool")
            .acquire()
            .await
            .map_err(|error| MusicLibraryError::database("reload skip ranges", error))?;
        let ranges = queue::load_skip_ranges(&mut connection, &[item_id])
            .await?
            .remove(item_id)
            .unwrap_or_default();
        drop(connection);
        let mut next = self.state.clone();
        let transition = next.set_item_skip_ranges(item_id, &ranges);
        // A checkpoint holds no skip ranges, so there is nothing to write.
        self.commit(next, transition, None, false).await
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
            && self
                .host
                .backend
                .restart_for_play()
                .await
                .map_err(|error| {
                    MusicLibraryError::runtime("restart Android Music service", error)
                })?;
        #[cfg(desktop)]
        let reconnect = false;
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
            &self.files,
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
                    &self.files,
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
    ) -> MusicLibraryResult<ganbaru_vault::write_fence::ManagedVaultWritePermit> {
        let vault = self.host.vault.clone();
        let vault_id = self
            .vault_id
            .clone()
            .ok_or_else(|| MusicLibraryError::conflict("Music vault is not active"))?;
        tokio::task::spawn_blocking(move || {
            let permit = vault
                .write_fence()
                .acquire_managed_write()
                .map_err(|error| MusicLibraryError::runtime("authorize music transition", error))?;
            let active_id = vault
                .vault_id()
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
            let surroundings = &self.host.surroundings;
            surroundings
                .show_media_controls(&snapshot)
                .map_err(|error| {
                    MusicLibraryError::runtime("publish native media controls", error)
                })?;
            surroundings
                .show_session(&snapshot)
                .map_err(|error| MusicLibraryError::runtime("publish Music tray", error))?;
        }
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
    fn push_soundscape_master(&mut self) {
        let master = if self.state.muted {
            0.0
        } else {
            self.state.volume
        };
        if self.soundscape_master != Some(master) {
            self.soundscape_master = Some(master);
            self.host.soundscape.set_master(master);
        }
    }

    /// Reads an on-by-default Music preference, named by its registry path, from the vault
    /// preference view.
    async fn music_preference(&self, path: &'static str) -> MusicLibraryResult<bool> {
        let view = self
            .host
            .preferences
            .effective_view()
            .await
            .map_err(|error| MusicLibraryError::runtime("read music preference", error))?;
        Ok(ganbaru_vault::preferences::value_at(&view, path)
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true))
    }

    /// Pauses the soundscape with Music when the listener wants that, and resumes one that a
    /// Music pause paused. Music running out, failing, or stopping is not a pause.
    ///
    /// The Music state is already installed here, so an unreadable preference leaves the
    /// soundscape alone instead of failing the Music change.
    async fn follow_music_with_soundscape(&self, prior: SessionStatus) {
        let playing = |status| matches!(status, SessionStatus::Playing | SessionStatus::Loading);
        if playing(prior) && self.state.status == SessionStatus::Paused {
            match self
                .music_preference("preferences.musicPauseSoundscapeWithMusic")
                .await
            {
                Ok(true) => self.host.soundscape.pause_with_music(),
                Ok(false) => {}
                Err(error) => eprintln!("soundscape follows Music: {error}"),
            }
        } else if prior == SessionStatus::Paused && playing(self.state.status) {
            // A vault change quiesces background output; nothing resumes until it is active again.
            if let Ok(guard) = service::background_output_guard(&self.lifecycle) {
                self.host.soundscape.resume_with_music(guard);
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
            && !self.host.backend.is_active().await.map_err(|error| {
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
            match self
                .host
                .backend
                .observe(
                    &self.state.session_id,
                    self.state.generation,
                    self.state.last_sequence + 1,
                )
                .await
            {
                Ok(Some(observation)) => self.observation(observation).await?,
                Ok(None) => (),
                Err(error) => {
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
