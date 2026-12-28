//! Host change delivery for the core Chat event ingestor.

use crate::chat::context::{ChatEvent, ChatStore};
use ganbaru_chat_contracts::models::{
    ChatChangeNotification, ChatError, ChatErrorCode, ChatProjectionKey, ChatResult,
};

pub use ganbaru_chat::ingestion::*;

/// Wakes the background readers of Chat rows, then tells the host.
pub struct StoreChangeEmitter {
    store: ChatStore,
}

impl StoreChangeEmitter {
    pub fn new(store: &ChatStore) -> Self {
        Self {
            store: store.clone(),
        }
    }
}

impl ChatChangeEmitter for StoreChangeEmitter {
    fn emit(&self, notification: &ChatChangeNotification) -> ChatResult<()> {
        if notification
            .changed_projection_keys
            .contains(&ChatProjectionKey::Organizational)
        {
            super::usage_summaries::wake(&self.store);
        }
        super::live_execution::wake(&self.store);
        self.store
            .emit(ChatEvent::ThreadChanged(notification))
            .map_err(|_| {
                ChatError::new(
                    ChatErrorCode::Internal,
                    "Chat change notification delivery failed",
                    true,
                )
            })
    }
}

/// Tells views that a committed write changed a thread's rows without an event. Delivery is best
/// effort: the write already committed, and the next change or reload shows it.
pub(crate) async fn notify_rows_changed(
    store: &ChatStore,
    pool: &sqlx::SqlitePool,
    thread_id: &ganbaru_chat_contracts::models::ChatThreadId,
    keys: &[ganbaru_chat_contracts::models::ChatProjectionKey],
) {
    let notification =
        ganbaru_chat::repository::reads::read_change_notification(pool, thread_id, keys.to_vec())
            .await;
    let delivered =
        notification.and_then(|notification| StoreChangeEmitter::new(store).emit(&notification));
    if let Err(error) = delivered {
        eprintln!("Chat change notification failed with code {:?}", error.code);
    }
}

/// Event that tells views organizational Chat rows changed for work without a thread.
pub(crate) const CHAT_ORGANIZATION_CHANGE_EVENT: &str = "chat://organization-change";

/// Tells views that a committed write changed organizational rows of work that has no thread to
/// name, such as work a limit stopped before its provider thread started. Delivery is best
/// effort: the write already committed, and the next change or reload shows it.
pub(crate) fn notify_organization_changed(store: &ChatStore) {
    super::usage_summaries::wake(store);
    super::live_execution::wake(store);
    if store.emit(ChatEvent::OrganizationChanged).is_err() {
        eprintln!("Chat organization change notification failed");
    }
}
