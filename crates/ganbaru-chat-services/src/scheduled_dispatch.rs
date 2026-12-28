//! Sends due scheduled messages at their times.
//!
//! The timer of the [`ChatStore`](super::context::ChatStore) sleeps until the next message is
//! due. Every change of scheduled messages on this device wakes it. The host wakes it for changes
//! that sync applied and for a Focus phase that began or ended, because repeating messages wait
//! for a phase to end, and starts it when its views can follow the results.

use crate::context::{AgentRuns, ChatEvent, ChatStore};
use crate::organization::chat_dispatch_due_scheduled_messages;
use ganbaru_vault::job_timer::{PassResult, due_time_ms};

/// Starts the dispatch loop, which waits for the start of its timer.
pub(crate) fn start(runs: &AgentRuns) -> tokio::task::JoinHandle<()> {
    let timer = runs.store().scheduled_dispatch().clone();
    let loop_runs = runs.clone();
    runs.store().spawn(timer.run(move || {
        let runs = loop_runs.clone();
        async move { dispatch_due(&runs).await }
    }))
}

/// Runs a pass when sync applied a change of the messages of this device or of their series.
pub fn on_sync_changes(store: &ChatStore, tables: &[String]) {
    let scheduled = |table: &String| table.starts_with("chat_scheduled_message");
    if tables.iter().any(scheduled) {
        store.scheduled_dispatch().wake();
    }
}

/// Sends what is due in the active vault and reports the next due time.
async fn dispatch_due(runs: &AgentRuns) -> PassResult {
    let store = runs.store();
    if store.vault().vault_path().is_err() {
        return Ok(None);
    }
    let db_url = format!("sqlite:{}", ganbaru_vault::APP_SQLITE_FILE);
    let dispatch = chat_dispatch_due_scheduled_messages(runs, db_url)
        .await
        .map_err(|error| error.message)?;
    if dispatch.processed_count > 0
        && store
            .emit(ChatEvent::ScheduledMessagesDispatched(&dispatch))
            .is_err()
    {
        eprintln!("Chat scheduled message notification failed");
    }
    dispatch
        .next_dispatch_at
        .as_ref()
        .map(|due_at| due_time_ms(due_at.as_str()))
        .transpose()
}
