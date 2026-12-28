//! The Music owner as the rest of the app reaches it: requests, controls, and vault transitions.

use super::*;
use crate::music::{session::backend::PlaybackBackend, soundscape::Soundscape};
#[cfg(desktop)]
use crate::music::{
    surroundings::MusicSurroundings, sync::RootRefreshScheduler, youtube_tab::YoutubeTab,
};
use crate::vault::{access::VaultAccess, preferences::Preferences};

/// What Music needs from the app around it.
pub(crate) struct MusicHost {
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
}

/// The Music owner of this process. Clones reach the same session.
#[derive(Clone)]
pub(crate) struct MusicService(Arc<ServiceState>);

struct ServiceState {
    host: Arc<MusicHost>,
    session: MusicSessionState,
    #[cfg(desktop)]
    tab_player: TabPlayback,
    #[cfg(desktop)]
    root_refreshes: RootRefreshScheduler,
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
    pub(crate) fn start(host: MusicHost) -> Self {
        let host = Arc::new(host);
        let runtime = host.vault.runtime().clone();
        let (sender, receiver) = mpsc::channel::<Message>(MESSAGE_CAPACITY);
        let lifecycle = LifecycleControl::new();
        #[cfg(desktop)]
        let (tab_player, tab) = {
            let (tab, events) = YoutubeTab::new(host.vault.config_dir().to_path_buf());
            let player = TabPlayback::new(tab, runtime.clone(), Arc::clone(&host.surroundings));
            player.remove_stale_in_background();
            let driver = tab::follow(&player, events, &runtime, sender.clone());
            (player, driver)
        };
        let owner = Owner::new(
            Arc::clone(&host),
            lifecycle.clone(),
            #[cfg(desktop)]
            tab_player.clone(),
            #[cfg(desktop)]
            tab,
        );
        runtime.spawn(owner.run(receiver));
        Self(Arc::new(ServiceState {
            host,
            session: MusicSessionState { sender, lifecycle },
            #[cfg(desktop)]
            tab_player,
            #[cfg(desktop)]
            root_refreshes: RootRefreshScheduler::default(),
        }))
    }

    /// The active vault that this owner plays from.
    pub(crate) fn vault(&self) -> &VaultAccess {
        &self.0.host.vault
    }

    /// The background sounds under the music.
    pub(crate) fn soundscape(&self) -> &Soundscape {
        &self.0.host.soundscape
    }

    /// The browser tabs that play for Music.
    #[cfg(desktop)]
    pub(crate) fn tab_player(&self) -> &TabPlayback {
        &self.0.tab_player
    }

    /// The host around this owner.
    #[cfg(desktop)]
    pub(crate) fn surroundings(&self) -> &Arc<dyn MusicSurroundings> {
        &self.0.host.surroundings
    }

    /// The roots that wait for a refresh after sync.
    #[cfg(desktop)]
    pub(crate) fn root_refreshes(&self) -> &RootRefreshScheduler {
        &self.0.root_refreshes
    }

    /// Fences manual background starts and recovery against the current native vault lifecycle.
    pub(crate) fn background_output_guard(&self) -> Result<Box<dyn Fn() -> bool + Send>, String> {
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
    pub(crate) async fn renew_host(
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
    pub(crate) async fn subscribe(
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
    pub(crate) async fn read_frame(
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
    pub(crate) async fn acknowledge(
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
    pub(crate) async fn unsubscribe(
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
    pub(crate) async fn start_queue(
        &self,
        request: SessionStart,
    ) -> MusicLibraryResult<SessionProjection> {
        queue::validate_action_id(&request.action_id)?;
        self.request(Request::Start(request)).await
    }

    /// Applies one command of the user to the session.
    pub(crate) async fn command(
        &self,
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
        self.request(Request::Command(request)).await
    }

    /// The session as it is now.
    pub(crate) async fn snapshot(&self) -> MusicLibraryResult<SessionProjection> {
        self.request(Request::Snapshot).await
    }

    /// Records what the player in a window reports about the current source.
    pub(crate) async fn observe(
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
    pub(crate) fn dispatch_control(&self, intent: SessionIntent) -> Result<(), String> {
        self.post(Request::Control(intent), "enqueue music control")
    }

    /// Drops the Music subscription of a closed window, which never unsubscribes itself.
    #[cfg(desktop)]
    pub(crate) fn release_window_subscription(&self, window_label: &str) {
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
    pub(crate) async fn stop_for_vault_replacement(&self) -> Result<(), String> {
        freeze_owner(&self.0.session, FREEZE_REQUEST_TIMEOUT).await
    }

    /// Re-enables playback only after the vault coordinator finishes activation or recovery.
    pub(crate) fn resume_after_vault_replacement(&self) -> Result<(), String> {
        resume_owner(&self.0.session)
    }

    /// Enqueues accepted Focus state; duplicate revisions only renew its bounded lease.
    pub(crate) fn reconcile_committed_focus(
        &self,
        effect: ganbaru_pomodoro::CommittedFocusEffect,
    ) -> Result<(), String> {
        self.post(Request::Focus(effect), "enqueue committed Focus music")
    }

    /// Wakes the Calendar soundtrack check on the next observation tick after a Calendar or
    /// soundtrack assignment change, and makes it read again whether any assignment exists.
    #[cfg(desktop)]
    pub(crate) fn calendar_changed(&self) -> Result<(), String> {
        self.post(
            Request::CalendarChanged,
            "enqueue Calendar change for Music",
        )
    }

    /// Service loss is an interruption, never a synthetic manual command or failed-track advance.
    #[cfg(target_os = "android")]
    pub(crate) fn native_backend_unavailable(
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
    pub(crate) fn native_observation(&self, observation: SessionObservation) -> Result<(), String> {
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
    pub(crate) async fn play_focus_completion(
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
    pub(crate) async fn show_tab(&self, service: TabService) -> MusicLibraryResult<()> {
        self.request(Request::ShowTab(service)).await.map(|_| ())
    }

    /// Closes the managed browser tabs and their endpoint before the app exits, within a short
    /// time.
    #[cfg(desktop)]
    pub(crate) async fn finish_tabs(&self) {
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
