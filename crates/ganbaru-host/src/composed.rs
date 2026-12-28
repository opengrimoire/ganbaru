//! The services of a host, for the parts that exist before them: transition participants and the
//! reactions to synced rows.

use ganbaru_chat_services::context::AgentRuns;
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
            started: AtomicBool::new(false),
        }))
    }

    /// Keeps the services. Only the first call counts.
    pub(crate) fn set(&self, peers: Collaboration, chat: AgentRuns) {
        let _ = self.0.peers.set(peers);
        let _ = self.0.chat.set(chat);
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
        #[cfg(desktop)]
        if let Some(runs) = self.chat() {
            runs.store().scheduled_dispatch().pause().await;
        }
    }

    pub(crate) fn resume_timers(&self) {
        #[cfg(desktop)]
        if let Some(runs) = self.chat() {
            runs.store().scheduled_dispatch().resume();
        }
    }
}
