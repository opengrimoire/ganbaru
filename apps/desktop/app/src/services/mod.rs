//! The services as the interface uses them: reads, writes, notices, questions, and the exit.

mod bridge;
mod changes;
mod exit;
mod inbox;
mod load;
mod prompts;
mod signals;
#[cfg(test)]
mod tests;

pub use bridge::{Bridge, LastWrites, WorkError};
pub use changes::{ChangeFeed, ChangeSink};
pub use exit::{ExitCause, ExitOwner, Held};
pub use prompts::{PromptDesk, PromptReceiver, prompt_channel};

use crate::platform::{QuietShell, Receivers};
#[cfg(feature = "driver")]
use ganbaru_chat_services::context::NativePrompts;
use ganbaru_host::Host;
use gpui_kit::{App, AppContext, Entity, Global, Task};
use std::sync::Arc;

/// What the services send to the interface, before the interface runs.
pub struct Connections {
    changes: ChangeSink,
    prompts: PromptReceiver,
    /// The end that the services ask with, so that a probe can ask too.
    #[cfg(feature = "driver")]
    pub asker: Arc<dyn NativePrompts>,
}

/// Connects the services that start now with the interface that starts after them.
pub fn connect() -> (Receivers, Connections) {
    let changes = ChangeSink::default();
    let (sender, prompts) = prompt_channel();
    let sender = Arc::new(sender);
    let connections = Connections {
        changes: changes.clone(),
        prompts,
        #[cfg(feature = "driver")]
        asker: sender.clone(),
    };
    let quick_notes = changes.clone();
    let receivers = Receivers {
        chat_events: Arc::new(changes.clone()),
        peers_events: Arc::new(changes.clone()),
        peers_platform: Arc::new(QuietShell),
        prompts: sender,
        backup_documents: Arc::new(QuietShell),
        quick_notes_changed: Arc::new(move || {
            quick_notes.0.push(|changes| changes.quick_notes = true);
        }),
    };
    (receivers, connections)
}

/// The services of the open vault. Every view reaches them through [`Services::of`].
pub struct Services {
    bridge: Bridge,
    host: Arc<Host>,
    sink: ChangeSink,
    feed: Entity<ChangeFeed>,
    prompts: Entity<PromptDesk>,
    exit: Entity<ExitOwner>,
    _delivery: Task<()>,
    _signals: Task<()>,
}

impl Global for Services {}

impl Services {
    /// Makes the services available to every view.
    pub fn install(bridge: Bridge, host: Arc<Host>, connections: Connections, cx: &mut App) {
        let Connections {
            changes, prompts, ..
        } = connections;
        let feed = cx.new(|_| ChangeFeed);
        let delivery = changes.0.clone().deliver(cx, {
            let feed = feed.clone();
            move |batch, cx| feed.update(cx, |_, cx| cx.emit(batch))
        });
        let prompts = PromptDesk::new(prompts, cx);
        let exit = cx.new(|_| ExitOwner::new(bridge.clone(), prompts.clone(), |cx| cx.quit()));
        let signals = signals::follow(&bridge, exit.clone(), cx);
        cx.set_global(Self {
            bridge,
            host,
            sink: changes,
            feed,
            prompts,
            exit,
            _delivery: delivery,
            _signals: signals,
        });
    }

    /// The services of the running app.
    pub fn of(cx: &App) -> &Self {
        cx.global::<Self>()
    }

    pub fn bridge(&self) -> &Bridge {
        &self.bridge
    }

    pub fn host(&self) -> &Arc<Host> {
        &self.host
    }

    /// Emits [`Changes`] at most once for each frame.
    pub fn feed(&self) -> &Entity<ChangeFeed> {
        &self.feed
    }

    pub fn prompts(&self) -> &Entity<PromptDesk> {
        &self.prompts
    }

    pub fn exit(&self) -> &Entity<ExitOwner> {
        &self.exit
    }

    /// Tells the other views that this app wrote the page `page_id`. The Notes services report
    /// only what other devices wrote.
    pub fn page_written(&self, page_id: &str) {
        self.sink.0.push(|changes| {
            changes.note_pages.insert(page_id.to_owned());
        });
    }

    /// Asks the exit owner to end the app.
    pub fn request_exit(cause: ExitCause, cx: &mut App) {
        let exit = Self::of(cx).exit.clone();
        exit.update(cx, |exit, cx| exit.request(cause, cx));
    }
}
