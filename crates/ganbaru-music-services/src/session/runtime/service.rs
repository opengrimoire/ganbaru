//! The Music owner as the rest of the app reaches it: requests, controls, and vault transitions.

use super::*;
use crate::{session::backend::PlaybackBackend, soundscape::Soundscape};
use crate::{surroundings::MusicNeighbors, track_files::TrackFileScheduler};
#[cfg(desktop)]
use crate::{surroundings::MusicSurroundings, sync::RootRefreshScheduler, youtube_tab::YoutubeTab};
use ganbaru_vault::{access::VaultAccess, preferences::Preferences};
use tokio::task::AbortHandle;

/// What Music needs from the app around it.
pub struct MusicHost {
    /// The active vault and the device state beside it.
    pub vault: VaultAccess,
    /// The preferences of the active vault.
    pub preferences: Preferences,
    /// The Focus phase that background output follows.
    pub phases: SharedFocusPhases,
    /// The native player of this device.
    pub backend: Arc<dyn PlaybackBackend>,
    /// The background sounds under the music.
    pub soundscape: Soundscape,
    /// The window that hosts browser playback.
    pub primary_window: String,
    /// The windows, tray, and media controls that show the session.
    #[cfg(desktop)]
    pub surroundings: Arc<dyn MusicSurroundings>,
    /// Copies a document of this device into the private storage of the app.
    #[cfg(target_os = "android")]
    pub track_copier: crate::track_files::TrackCopier,
    /// The domains that hear about the library and tell about the browser extension.
    pub neighbors: Arc<dyn MusicNeighbors>,
}

/// The Music owner of this process. Clones reach the same session.
#[derive(Clone)]
pub struct MusicService(Arc<ServiceState>);

struct ServiceState {
    host: Arc<MusicHost>,
    session: MusicSessionState,
    #[cfg(desktop)]
    tab_player: TabPlayback,
    #[cfg(desktop)]
    root_refreshes: RootRefreshScheduler,
    track_files: TrackFileScheduler,
    /// The owner and what feeds it.
    tasks: Vec<AbortHandle>,
}

/// Allows background output while the vault lifecycle that is current now stays active.
pub(super) fn background_output_guard(
    lifecycle: &LifecycleControl,
) -> Result<Box<dyn Fn() -> bool + Send>, String> {
    let lifecycle = lifecycle.clone();
    let current = lifecycle.current();
    if current.intent != LifecycleIntent::Active {
        return Err("Background playback is quiesced while the vault is changing".into());
    }
    Ok(Box::new(move || {
        lifecycle.matches(current.revision, LifecycleIntent::Active)
    }))
}

impl MusicService {
    /// Starts the single native owner on the runtime of the vault. Recovery waits until an active
    /// vault is available.
    pub fn start(host: MusicHost) -> Self {
        let host = Arc::new(host);
        let runtime = host.vault.runtime().clone();
        let (sender, receiver) = mpsc::channel::<Message>(MESSAGE_CAPACITY);
        let lifecycle = LifecycleControl::new();
        #[cfg(desktop)]
        let (tab_player, tab, tab_events) = {
            let (tab, events) = YoutubeTab::new(host.vault.config_dir().to_path_buf());
            let player = TabPlayback::new(tab, runtime.clone(), Arc::clone(&host.neighbors));
            player.remove_stale_in_background();
            let (driver, events) = tab::follow(&player, events, &runtime, sender.clone());
            (player, driver, events)
        };
        let owner = Owner::new(
            Arc::clone(&host),
            lifecycle.clone(),
            #[cfg(desktop)]
            tab_player.clone(),
            #[cfg(desktop)]
            tab,
        );
        let owner = runtime.spawn(owner.run(receiver)).abort_handle();
        Self(Arc::new(ServiceState {
            host,
            session: MusicSessionState { sender, lifecycle },
            #[cfg(desktop)]
            tab_player,
            #[cfg(desktop)]
            root_refreshes: RootRefreshScheduler::default(),
            track_files: TrackFileScheduler::default(),
            tasks: vec![
                owner,
                #[cfg(desktop)]
                tab_events,
            ],
        }))
    }

    /// The active vault that this owner plays from.
    pub fn vault(&self) -> &VaultAccess {
        &self.0.host.vault
    }

    /// The background sounds under the music.
    pub fn soundscape(&self) -> &Soundscape {
        &self.0.host.soundscape
    }

    /// The browser tabs that play for Music.
    #[cfg(desktop)]
    pub fn tab_player(&self) -> &TabPlayback {
        &self.0.tab_player
    }

    /// The domains beside this owner.
    pub(crate) fn neighbors(&self) -> &Arc<dyn MusicNeighbors> {
        &self.0.host.neighbors
    }

    /// The roots that wait for a refresh after sync.
    #[cfg(desktop)]
    pub fn root_refreshes(&self) -> &RootRefreshScheduler {
        &self.0.root_refreshes
    }

    /// The pass over synced files that waits or runs.
    pub(crate) fn track_files(&self) -> &TrackFileScheduler {
        &self.0.track_files
    }

    /// Copies the media at `locator` to `target` in the private storage of the app.
    #[cfg(target_os = "android")]
    pub(crate) async fn copy_track(
        &self,
        locator: String,
        target: std::path::PathBuf,
    ) -> Result<(), String> {
        let limit = u64::from(ganbaru_sync::domains::music::MAX_TRACK_BYTES);
        (self.0.host.track_copier)(locator, target, limit).await
    }

    /// Fences manual background starts and recovery against the current native vault lifecycle.
    pub fn background_output_guard(&self) -> Result<Box<dyn Fn() -> bool + Send>, String> {
        background_output_guard(&self.0.session.lifecycle)
    }

    async fn request(&self, request: Request) -> MusicLibraryResult<SessionProjection> {
        let expected_vault = if matches!(
            request,
            Request::Freeze { .. }
                | Request::ResumeVault { .. }
                | Request::Acknowledge { .. }
                | Request::Unsubscribe { .. }
        ) {
            None
        } else {
            let vault = self.0.host.vault.clone();
            Some(
                tokio::task::spawn_blocking(move || vault.vault_id())
                    .await
                    .map_err(|error| {
                        MusicLibraryError::runtime("capture music request vault", error)
                    })?
                    .map_err(|error| {
                        MusicLibraryError::runtime("capture music request vault", error)
                    })?,
            )
        };
        let (reply, response) = oneshot::channel();
        self.enqueue(Message {
            request,
            expected_vault,
            reply: Some(reply),
        })
        .map_err(|error| MusicLibraryError::runtime("enqueue music intent", error))?;
        response
            .await
            .map_err(|error| MusicLibraryError::runtime("receive music result", error))?
    }

    fn enqueue(&self, message: Message) -> Result<(), String> {
        self.0
            .session
            .sender
            .try_send(message)
            .map_err(|error| error.to_string())
    }

    /// Queues work whose result only the log needs.
    fn post(&self, request: Request, label: &str) -> Result<(), String> {
        self.enqueue(Message {
            request,
            expected_vault: None,
            reply: None,
        })
        .map_err(|error| format!("{label}: {error}"))
    }

    /// Marks the browser host of a window as available or gone.
    pub async fn renew_host(
        &self,
        window: &str,
        subscription_id: String,
        available: bool,
    ) -> MusicLibraryResult<()> {
        queue::validate_action_id(&subscription_id)?;
        self.request(Request::Host {
            window: window.to_string(),
            id: subscription_id,
            available,
        })
        .await
        .map(|_| ())
    }

    /// Registers one bounded projection stream for a window.
    pub async fn subscribe(
        &self,
        window: &str,
        subscription_id: String,
        sink: NoticeSink,
    ) -> MusicLibraryResult<()> {
        queue::validate_action_id(&subscription_id)?;
        self.request(Request::Subscribe {
            window: window.to_string(),
            id: subscription_id,
            sink,
        })
        .await
        .map(|_| ())
    }

    /// Reads only a retained frame belonging to the window.
    pub async fn read_frame(
        &self,
        window: &str,
        subscription_id: String,
        sequence: u64,
    ) -> MusicLibraryResult<SessionFrame> {
        queue::validate_action_id(&subscription_id)?;
        let (reply, response) = oneshot::channel();
        self.enqueue(Message {
            request: Request::ReadFrame {
                window: window.to_string(),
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

    /// Releases a read frame. Repeated acknowledgements cannot release a later in-flight frame.
    pub async fn acknowledge(
        &self,
        window: &str,
        subscription_id: String,
        sequence: u64,
    ) -> MusicLibraryResult<()> {
        queue::validate_action_id(&subscription_id)?;
        self.request(Request::Acknowledge {
            window: window.to_string(),
            id: subscription_id,
            sequence,
        })
        .await
        .map(|_| ())
    }

    /// Drops only the window's matching subscription, even during vault quiescence.
    pub async fn unsubscribe(
        &self,
        window: &str,
        subscription_id: String,
    ) -> MusicLibraryResult<()> {
        queue::validate_action_id(&subscription_id)?;
        self.request(Request::Unsubscribe {
            window: window.to_string(),
            id: subscription_id,
        })
        .await
        .map(|_| ())
    }

    /// Starts a new queue.
    pub async fn start_queue(
        &self,
        request: SessionStart,
    ) -> MusicLibraryResult<SessionProjection> {
        queue::validate_action_id(&request.action_id)?;
        self.request(Request::Start(request)).await
    }

    /// Applies one command of the user to the session.
    pub async fn command(&self, request: SessionCommand) -> MusicLibraryResult<SessionProjection> {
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
        self.request(Request::Command(request)).await
    }

    /// The session as it is now.
    pub async fn snapshot(&self) -> MusicLibraryResult<SessionProjection> {
        self.request(Request::Snapshot).await
    }

    /// Records what the player in a window reports about the current source.
    pub async fn observe(
        &self,
        window: &str,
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
        self.request(Request::Observe {
            observation,
            browser: Some((window.to_string(), subscription_id)),
        })
        .await
        .map(|_| ())
    }

    /// Hardware and tray controls enter the same serialized owner without frontend listeners.
    pub fn dispatch_control(&self, intent: SessionIntent) -> Result<(), String> {
        self.post(Request::Control(intent), "enqueue music control")
    }

    /// Drops the Music subscription of a closed window, which never unsubscribes itself.
    #[cfg(desktop)]
    pub fn release_window_subscription(&self, window_label: &str) {
        let released = self.enqueue(Message {
            request: Request::ReleaseWindow {
                window: window_label.into(),
            },
            expected_vault: None,
            reply: None,
        });
        if released.is_err() {
            eprintln!("Release the Music subscription of a closed window: the owner queue is full");
        }
    }

    /// Stops the owner before a vault pool can close or another device can become writer.
    pub async fn stop_for_vault_replacement(&self) -> Result<(), String> {
        freeze_owner(&self.0.session, FREEZE_REQUEST_TIMEOUT).await
    }

    /// Re-enables playback only after the vault coordinator finishes activation or recovery.
    pub fn resume_after_vault_replacement(&self) -> Result<(), String> {
        resume_owner(&self.0.session)
    }

    /// Closes the browser tabs, silences the session, and ends the owner for good.
    ///
    /// # Errors
    ///
    /// Fails when the owner did not drain in time. It ends then too.
    pub async fn stop(&self) -> Result<(), String> {
        #[cfg(desktop)]
        self.finish_tabs().await;
        let drained = self.stop_for_vault_replacement().await;
        for task in &self.0.tasks {
            task.abort();
        }
        drained
    }

    /// Enqueues accepted Focus state; duplicate revisions only renew its bounded lease.
    pub fn reconcile_committed_focus(
        &self,
        effect: ganbaru_pomodoro::CommittedFocusEffect,
    ) -> Result<(), String> {
        self.post(Request::Focus(effect), "enqueue committed Focus music")
    }

    /// Follows a Focus phase that another device runs: applies the soundtrack of its event under the
    /// same rules as a phase of this device, so music starts only on the kind of device that the
    /// event chose, and any other device selects the playlist when it plays nothing.
    ///
    /// - Repeating the followed phase changes nothing.
    /// - A Focus run of this device has priority. It refuses a new followed phase and ends the
    ///   current one.
    /// - The Calendar soundtrack check waits while a phase is followed.
    /// - Music that this service started pauses and resumes with the followed phase, under the same
    ///   preference as a run of this device. A command of the listener stays above it.
    /// - `None` ends the followed run. Its automatic soundscape and the music it started stop.
    ///
    /// The caller owns the liveness of the followed run. It must send `None` when the run stops or
    /// its device goes silent.
    pub fn follow_focus_phase(&self, followed: Option<FollowedFocusPhase>) -> Result<(), String> {
        self.post(
            Request::FollowFocus(followed),
            "enqueue followed Focus music",
        )
    }

    /// Makes the running session, and a session that review set aside, use the saved skip ranges of
    /// a track. The track keeps playing.
    pub fn skip_ranges_changed(&self, item_id: String) -> Result<(), String> {
        self.post(
            Request::SkipRangesChanged { item_id },
            "enqueue changed skip ranges",
        )
    }

    /// Wakes the Calendar soundtrack check on the next observation tick after a Calendar or
    /// soundtrack assignment change, and makes it read again whether any assignment exists.
    #[cfg(desktop)]
    pub fn calendar_changed(&self) -> Result<(), String> {
        self.post(
            Request::CalendarChanged,
            "enqueue Calendar change for Music",
        )
    }

    /// Service loss is an interruption, never a synthetic manual command or failed-track advance.
    #[cfg(target_os = "android")]
    pub fn native_backend_unavailable(
        &self,
        session_id: String,
        generation: u64,
        reason: AndroidInterruption,
    ) -> Result<(), String> {
        self.post(
            Request::BackendUnavailable {
                session_id,
                generation,
                reason,
            },
            "enqueue Android Music interruption",
        )
    }

    /// Records what the platform service reports about the current source.
    #[cfg(target_os = "android")]
    pub fn native_observation(&self, observation: SessionObservation) -> Result<(), String> {
        self.post(
            Request::Observe {
                observation,
                browser: None,
            },
            "enqueue Android music observation",
        )
    }

    /// Attenuates the current Music generation and queues a scoped native completion sound.
    #[cfg(desktop)]
    pub async fn play_focus_completion(
        &self,
        scope: (u64, i64),
        sound: CompletionSound,
    ) -> Result<(), String> {
        tokio::time::timeout(
            Duration::from_secs(5),
            self.request(Request::Completion { scope, sound }),
        )
        .await
        .map_err(|_| "Native Music did not acknowledge Focus completion audio in time".to_string())?
        .map(|_| ())
        .map_err(|error| error.to_string())
    }

    /// Brings the managed browser tab of a service to the front.
    #[cfg(desktop)]
    pub async fn show_tab(&self, service: TabService) -> MusicLibraryResult<()> {
        self.request(Request::ShowTab(service)).await.map(|_| ())
    }

    /// Closes the managed browser tabs and their endpoint before the app exits, within a short
    /// time.
    #[cfg(desktop)]
    pub async fn finish_tabs(&self) {
        self.0.tab_player.finish(self.release_tabs()).await;
    }

    #[cfg(desktop)]
    async fn release_tabs(&self) {
        let (reply, response) = oneshot::channel();
        let message = Message {
            request: Request::CloseTabs,
            expected_vault: None,
            reply: Some(reply),
        };
        if self.0.session.sender.send(message).await.is_ok() {
            // The connection reports the end, so an owner that is gone changes nothing here.
            let _ = response.await;
        }
    }
}
