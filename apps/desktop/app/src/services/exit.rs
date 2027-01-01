//! The one owner of every way to end the app.

use super::bridge::{Bridge, WRITE_LIMIT};
use super::prompts::PromptDesk;
use gpui_kit::{App, Context, Entity, SharedString, Subscription, Task};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

/// Who ends the app.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExitCause {
    /// The person, who can be asked to finish an edit first.
    Person,
    /// The system, which does not wait for an answer.
    System,
}

/// What a surface says when the app is about to end.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PendingSave {
    /// Nothing is left, or the last write has started.
    Started,
    /// An edit cannot be saved yet, for the reason in this message.
    Held(SharedString),
}

type Surface = Rc<dyn Fn(&mut App) -> PendingSave>;

#[derive(Default)]
struct Surfaces {
    next: u64,
    by_id: BTreeMap<u64, Surface>,
}

enum Phase {
    Running,
    Ending { _wait: Task<()> },
}

/// Saves what is pending, and then ends the app.
pub struct ExitOwner {
    bridge: Bridge,
    prompts: Entity<PromptDesk>,
    surfaces: Rc<RefCell<Surfaces>>,
    phase: Phase,
    held: Option<SharedString>,
    quit: fn(&mut App),
}

impl ExitOwner {
    /// `quit` ends the event loop of the application.
    pub fn new(bridge: Bridge, prompts: Entity<PromptDesk>, quit: fn(&mut App)) -> Self {
        Self {
            bridge,
            prompts,
            surfaces: Rc::default(),
            phase: Phase::Running,
            held: None,
            quit,
        }
    }

    /// Asks `save` to start the last write of a surface at the exit, until the subscription is
    /// dropped.
    pub fn save_before(&self, save: impl Fn(&mut App) -> PendingSave + 'static) -> Subscription {
        let mut surfaces = self.surfaces.borrow_mut();
        let id = surfaces.next;
        surfaces.next += 1;
        surfaces.by_id.insert(id, Rc::new(save));
        let registry = Rc::downgrade(&self.surfaces);
        Subscription::new(move || {
            if let Some(surfaces) = registry.upgrade() {
                surfaces.borrow_mut().by_id.remove(&id);
            }
        })
    }

    /// Whether the app waits for the last writes before it ends.
    #[cfg(test)]
    pub fn is_ending(&self) -> bool {
        matches!(self.phase, Phase::Ending { .. })
    }

    /// Why the last request of the person did not end the app.
    pub fn held(&self) -> Option<&SharedString> {
        self.held.as_ref()
    }

    /// Forgets the message of [`Self::held`], because the person read it.
    pub fn dismiss_held(&mut self, cx: &mut Context<Self>) {
        self.held = None;
        cx.notify();
    }

    /// Ends the app after the pending saves. A held edit stops a request of the person, and the
    /// app continues.
    pub fn request(&mut self, cause: ExitCause, cx: &mut Context<Self>) {
        if matches!(self.phase, Phase::Ending { .. }) {
            return;
        }
        let surfaces: Vec<Surface> = self.surfaces.borrow().by_id.values().cloned().collect();
        let mut held = None;
        for surface in surfaces {
            if let PendingSave::Held(reason) = surface(cx) {
                held.get_or_insert(reason);
            }
        }
        self.held = held.filter(|_| cause == ExitCause::Person);
        cx.notify();
        if self.held.is_some() {
            return;
        }
        self.prompts.update(cx, |prompts, cx| prompts.close(cx));
        let finished = self.bridge.finish_writes();
        let quit = self.quit;
        self.phase = Phase::Ending {
            _wait: cx.spawn(async move |_, cx| {
                if !finished.await {
                    eprintln!("a write still runs after {WRITE_LIMIT:?}, and the app ends");
                }
                cx.update(quit);
            }),
        };
    }
}
