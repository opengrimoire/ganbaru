//! Deletes expired trash when the oldest trashed note reaches its retention.

use ganbaru_vault::job_timer::{JobTimer, PassResult, due_time_ms};
use serde_json::json;
use tauri::{AppHandle, Emitter, Manager, Runtime};

/// The event every window follows for Quick notes changes made elsewhere.
const CHANGED_EVENT: &str = "quick-notes-window-sync";

/// The source of changes made without a window, which no window has as its own.
const NATIVE_SOURCE: &str = "native";

struct TrashPurgeTimer(JobTimer);

/// Registers the timer, which waits for its start.
pub(crate) fn register<R: Runtime>(app: &AppHandle<R>) {
    let timer = JobTimer::new("Quick notes trash purge");
    app.manage(TrashPurgeTimer(timer.clone()));
    let app = app.clone();
    tauri::async_runtime::spawn(timer.run(move || {
        let app = app.clone();
        async move { purge(&app).await }
    }));
}

/// The timer of this app, or `None` where setup did not register it.
pub(crate) fn timer<R: Runtime>(app: &AppHandle<R>) -> Option<JobTimer> {
    app.try_state::<TrashPurgeTimer>()
        .map(|timer| timer.0.clone())
}

/// Runs a pass after a change of the trash, which can move the next expiry.
pub(crate) fn trash_changed<R: Runtime>(app: &AppHandle<R>) {
    if let Some(timer) = timer(app) {
        timer.wake();
    }
}

/// Runs a pass when sync applied a change of notes.
pub(crate) fn on_sync_changes<R: Runtime>(app: &AppHandle<R>, tables: &[String]) {
    if tables.iter().any(|table| table == "quick_notes") {
        trash_changed(app);
    }
}

async fn purge<R: Runtime>(app: &AppHandle<R>) -> PassResult {
    let vault = crate::vault::access(app)?;
    if vault.vault_path().is_err() {
        return Ok(None);
    }
    let pool = vault.connect().await?;
    let purge = ganbaru_quick_notes::purge_expired_trash(&pool).await?;
    if purge.purged > 0
        && let Err(error) = app.emit(
            CHANGED_EVENT,
            json!({ "sourceId": NATIVE_SOURCE, "payload": { "kind": "data-changed" } }),
        )
    {
        eprintln!("Quick notes trash purge notification failed: {error}");
    }
    purge.next_purge_at.as_deref().map(due_time_ms).transpose()
}
