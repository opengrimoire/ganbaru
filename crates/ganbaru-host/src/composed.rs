//! The services of a host, for the parts that exist before them: transition participants and the
//! reactions to synced rows.

use crate::job_timers::JobTimers;
use ganbaru_chat_services::context::AgentRuns;
#[cfg(not(target_os = "ios"))]
use ganbaru_distractions_services::service::DistractionsService;
use ganbaru_focus_services::FocusService;
#[cfg(not(target_os = "ios"))]
use ganbaru_music_services::session::MusicService;
use ganbaru_peers::{Collaboration, SyncServices};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
#[cfg(desktop)]
use tokio::runtime::Handle;

/// The services composed so far. Clones share them.
///
/// Sync keeps the participants and the reactions, and both reach sync through this value. The
/// services therefore live as long as the process, and [`Host::stop`](crate::Host::stop) ends
/// their work instead of a drop.
#[derive(Clone)]
pub(crate) struct Composed(Arc<Services>);

struct Services {
    #[cfg(desktop)]
    runtime: Handle,
    peers: OnceLock<Collaboration>,
    chat: OnceLock<AgentRuns>,
    timers: OnceLock<JobTimers>,
    focus: OnceLock<FocusService>,
    #[cfg(not(target_os = "ios"))]
    music: OnceLock<MusicService>,
    #[cfg(not(target_os = "ios"))]
    distractions: OnceLock<DistractionsService>,
    /// Whether the background work runs, so that a transition resumes nothing that never started.
    started: AtomicBool,
    /// Whether this host accepts connections from other devices.
    #[cfg(desktop)]
    listens: bool,
}

impl Composed {
    /// No services yet. Their work will run on `runtime`, and `listens` tells whether this host
    /// accepts connections from other devices.
    #[cfg(desktop)]
    pub(crate) fn new(runtime: Handle, listens: bool) -> Self {
        Self(Arc::new(Services {
            runtime,
            peers: OnceLock::new(),
            chat: OnceLock::new(),
            timers: OnceLock::new(),
            focus: OnceLock::new(),
            #[cfg(not(target_os = "ios"))]
            music: OnceLock::new(),
            #[cfg(not(target_os = "ios"))]
            distractions: OnceLock::new(),
            started: AtomicBool::new(false),
            listens,
        }))
    }

    /// No services yet.
    #[cfg(mobile)]
    pub(crate) fn new() -> Self {
        Self(Arc::new(Services {
            peers: OnceLock::new(),
            chat: OnceLock::new(),
            timers: OnceLock::new(),
            focus: OnceLock::new(),
            #[cfg(not(target_os = "ios"))]
            music: OnceLock::new(),
            #[cfg(not(target_os = "ios"))]
            distractions: OnceLock::new(),
            started: AtomicBool::new(false),
        }))
    }

    /// Keeps the services. Only the first call counts.
    pub(crate) fn set(&self, peers: Collaboration, chat: AgentRuns, timers: JobTimers) {
        let _ = self.0.peers.set(peers);
        let _ = self.0.chat.set(chat);
        let _ = self.0.timers.set(timers);
    }

    pub(crate) fn peers(&self) -> Option<&Collaboration> {
        self.0.peers.get()
    }

    pub(crate) fn sync(&self) -> Option<&SyncServices> {
        self.peers().map(Collaboration::sync)
    }

    pub(crate) fn chat(&self) -> Option<&AgentRuns> {
        self.0.chat.get()
    }

    pub(crate) fn timers(&self) -> Option<&JobTimers> {
        self.0.timers.get()
    }

    /// Keeps the Focus owner. Only the first call counts, as for the two below.
    pub(crate) fn set_focus(&self, focus: FocusService) {
        let _ = self.0.focus.set(focus);
    }

    #[cfg(not(target_os = "ios"))]
    pub(crate) fn set_music(&self, music: MusicService) {
        let _ = self.0.music.set(music);
    }

    #[cfg(not(target_os = "ios"))]
    pub(crate) fn set_distractions(&self, distractions: DistractionsService) {
        let _ = self.0.distractions.set(distractions);
    }

    pub(crate) fn focus(&self) -> Option<&FocusService> {
        self.0.focus.get()
    }

    #[cfg(not(target_os = "ios"))]
    pub(crate) fn music(&self) -> Option<&MusicService> {
        self.0.music.get()
    }

    #[cfg(not(target_os = "ios"))]
    pub(crate) fn distractions(&self) -> Option<&DistractionsService> {
        self.0.distractions.get()
    }

    pub(crate) fn started(&self) -> bool {
        self.0.started.load(Ordering::Acquire)
    }

    pub(crate) fn set_started(&self, started: bool) {
        self.0.started.store(started, Ordering::Release);
    }

    /// Listens again for the devices of the vault that is active now.
    #[cfg(desktop)]
    pub(crate) fn resume_coordinator(&self) {
        if !self.started() || !self.0.listens {
            return;
        }
        let Some(peers) = self.sync().cloned() else {
            return;
        };
        self.0.runtime.spawn(async move {
            if let Err(error) = ganbaru_peers::sync::lan::start_desktop_when_reachable(&peers).await
            {
                eprintln!("sync coordinator is unavailable: {error}");
            }
        });
    }

    /// Stops the timers of the services until [`resume_timers`](Self::resume_timers).
    pub(crate) async fn pause_timers(&self) {
        if let Some(timers) = self.timers() {
            timers.pause().await;
        }
    }

    pub(crate) fn resume_timers(&self) {
        if let Some(timers) = self.timers() {
            timers.resume();
        }
    }
}
