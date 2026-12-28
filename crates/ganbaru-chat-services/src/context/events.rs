//! Change events Chat services hand to the host.

use crate::terminal::ChatTerminalRead;
use crate::workspace::observer::ChatWorkspaceChangeBatch;
use ganbaru_chat_contracts::models::{ChatChangeNotification, ChatScheduledMessageDispatchRead};

/// A committed change that views follow.
#[derive(Clone, Copy, Debug)]
pub enum ChatEvent<'a> {
    /// Rows of one thread changed.
    ThreadChanged(&'a ChatChangeNotification),
    /// Organizational rows changed for work without a thread.
    OrganizationChanged,
    /// Scheduled messages were sent, skipped, or failed.
    ScheduledMessagesDispatched(&'a ChatScheduledMessageDispatchRead),
    /// The recorded use, limits, or readiness of a provider changed.
    ProviderActivity,
    /// A terminal exited.
    TerminalState(&'a ChatTerminalRead),
    /// Files of the watched working folder changed.
    WorkspaceChanged(&'a ChatWorkspaceChangeBatch),
}

/// The host could not deliver an event. The change it reports stays committed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EventNotDelivered;

/// Delivers Chat events to the views of a host.
pub trait ChatEvents: Send + Sync {
    /// Delivers `event`.
    ///
    /// # Errors
    ///
    /// Fails when the event could not reach the views.
    fn emit(&self, event: ChatEvent<'_>) -> Result<(), EventNotDelivered>;
}

/// The events of a host without views.
pub struct NoChatEvents;

impl ChatEvents for NoChatEvents {
    fn emit(&self, _event: ChatEvent<'_>) -> Result<(), EventNotDelivered> {
        Ok(())
    }
}
