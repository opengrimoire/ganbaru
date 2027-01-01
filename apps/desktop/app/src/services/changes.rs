//! What changed in the vault, for the views that show it.

use super::inbox::Inbox;
use ganbaru_chat_contracts::models::ChatThreadId;
use ganbaru_chat_services::context::{ChatEvent, ChatEvents, EventNotDelivered};
use ganbaru_peers::host::{PeersEvent, PeersEvents};
use gpui_kit::EventEmitter;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// The events of one thread that a reader has not seen.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ThreadChange {
    /// The first event sequence that changed.
    pub since_sequence: u64,
    /// The newest event sequence that changed.
    pub sequence: u64,
}

/// Everything that changed since the previous delivery.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Changes {
    pub threads: BTreeMap<ChatThreadId, ThreadChange>,
    pub chat_organization: bool,
    pub providers: bool,
    pub quick_notes: bool,
    pub collaboration: bool,
    pub sync_status: bool,
    /// Tables whose rows another device changed.
    pub synced_tables: BTreeSet<String>,
    /// Notes pages that this app changed.
    pub note_pages: BTreeSet<String>,
}

impl Changes {
    fn add_thread(&mut self, thread: &ChatThreadId, since_sequence: u64, sequence: u64) {
        self.threads
            .entry(thread.clone())
            .and_modify(|change| {
                change.since_sequence = change.since_sequence.min(since_sequence);
                change.sequence = change.sequence.max(sequence);
            })
            .or_insert(ThreadChange {
                since_sequence,
                sequence,
            });
    }
}

/// Tells every view that subscribed to it what changed.
pub struct ChangeFeed;

impl EventEmitter<Changes> for ChangeFeed {}

/// Merges the reports of the services into the inbox of the interface.
#[derive(Clone, Default)]
pub struct ChangeSink(pub Arc<Inbox<Changes>>);

impl ChatEvents for ChangeSink {
    fn emit(&self, event: ChatEvent<'_>) -> Result<(), EventNotDelivered> {
        self.0.push(|changes| match event {
            ChatEvent::ThreadChanged(change) => {
                changes.add_thread(&change.thread_id, change.since_sequence, change.sequence);
            }
            ChatEvent::OrganizationChanged | ChatEvent::ScheduledMessagesDispatched(_) => {
                changes.chat_organization = true;
            }
            ChatEvent::ProviderActivity => changes.providers = true,
            // No view of this app shows terminals or the files of a working folder.
            ChatEvent::TerminalState(_) | ChatEvent::WorkspaceChanged(_) => {}
        });
        Ok(())
    }
}

impl PeersEvents for ChangeSink {
    fn emit(&self, event: PeersEvent<'_>) {
        self.0.push(|changes| match event {
            PeersEvent::SyncStatus(_) => changes.sync_status = true,
            PeersEvent::RowsApplied(tables) => changes.synced_tables.extend(tables.iter().cloned()),
            PeersEvent::CollaborationChanged => changes.collaboration = true,
        });
    }
}
