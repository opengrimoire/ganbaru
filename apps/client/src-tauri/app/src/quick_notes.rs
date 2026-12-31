//! Quick notes command adapters. Persistence, images, recordings, ordering, tags, and conflicts
//! live in `ganbaru-quick-notes`; these commands authorize the database a webview names before
//! calling it.

use ganbaru_quick_notes::{
    QuickNoteChecklistItem, QuickNoteChecklistSave, QuickNoteConflictError, QuickNoteConflictRead,
    QuickNoteConflictResolution, QuickNoteConflictResolved, QuickNotePinRequest, QuickNoteRead,
    QuickNoteReminderChange, QuickNoteReorderRequest, QuickNoteRevisionRequest, QuickNoteTagError,
    QuickNoteTagRead, QuickNoteTagReorder, QuickNoteTagWrite, QuickNoteUpcomingReminder,
    QuickNoteUpdate, QuickNoteWrite, QuickNoteWriteError, QuickNotesListRequest, QuickNotesWindow,
    tags,
};
use tauri::{AppHandle, Runtime};

use crate::db::connect_sqlite;

mod images;
mod recordings;
mod request_body;
#[cfg(target_os = "linux")]
mod voice_capture;

#[cfg(test)]
mod vault_replacement_tests;

pub use images::*;
pub use recordings::*;
#[cfg(target_os = "linux")]
pub use voice_capture::*;

/// Tells the trash timer about a change that can move the next expiry.
fn trash_changed<R: Runtime>(app: &AppHandle<R>) {
    if let Some(host) = crate::runtime::try_host(app) {
        host.quick_notes_trash_changed();
    }
}

#[tauri::command]
pub async fn quick_notes_list<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: QuickNotesListRequest,
) -> Result<QuickNotesWindow, String> {
    let pool = connect_sqlite(app, db_url).await?;
    ganbaru_quick_notes::list_window_from_pool(&pool, request).await
}

#[tauri::command]
pub async fn quick_notes_load<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    id: String,
) -> Result<QuickNoteRead, String> {
    let pool = connect_sqlite(app, db_url).await?;
    ganbaru_quick_notes::load_note_from_pool(&pool, &id).await
}

#[tauri::command]
pub async fn quick_notes_create<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    note: QuickNoteWrite,
) -> Result<QuickNoteRead, String> {
    let pool = connect_sqlite(app, db_url).await?;
    ganbaru_quick_notes::create_from_pool(&pool, note).await
}

#[tauri::command]
pub async fn quick_notes_update<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    note: QuickNoteUpdate,
) -> Result<QuickNoteRead, QuickNoteWriteError> {
    let pool = connect_sqlite(app, db_url).await?;
    ganbaru_quick_notes::update_from_pool(&pool, note).await
}

/// Merges an editor's checklist change into the stored items and returns them.
#[tauri::command]
pub async fn quick_notes_save_checklist<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: QuickNoteChecklistSave,
) -> Result<Vec<QuickNoteChecklistItem>, String> {
    let pool = connect_sqlite(app, db_url).await?;
    ganbaru_quick_notes::save_checklist_from_pool(&pool, request).await
}

/// Adds a reminder to a note and returns the note's reminder times.
#[tauri::command]
pub async fn quick_notes_add_reminder<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    change: QuickNoteReminderChange,
) -> Result<Vec<i64>, String> {
    let pool = connect_sqlite(app, db_url).await?;
    ganbaru_quick_notes::add_reminder_from_pool(&pool, change).await
}

/// Removes a note's reminder at one time and returns the note's remaining reminder times.
#[tauri::command]
pub async fn quick_notes_remove_reminder<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    change: QuickNoteReminderChange,
) -> Result<Vec<i64>, String> {
    let pool = connect_sqlite(app, db_url).await?;
    ganbaru_quick_notes::remove_reminder_from_pool(&pool, change).await
}

/// Reminders at or after `from_ms` of notes outside the Trash, for notification schedulers.
#[tauri::command]
pub async fn quick_notes_upcoming_reminders<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    from_ms: i64,
) -> Result<Vec<QuickNoteUpcomingReminder>, String> {
    let pool = connect_sqlite(app, db_url).await?;
    ganbaru_quick_notes::list_upcoming_reminders_from_pool(&pool, from_ms).await
}

#[tauri::command]
pub async fn quick_notes_set_pinned<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: QuickNotePinRequest,
) -> Result<QuickNoteRead, QuickNoteWriteError> {
    let pool = connect_sqlite(app, db_url).await?;
    ganbaru_quick_notes::set_pinned_from_pool(&pool, request).await
}

#[tauri::command]
pub async fn quick_notes_reorder<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: QuickNoteReorderRequest,
) -> Result<(), String> {
    let pool = connect_sqlite(app, db_url).await?;
    ganbaru_quick_notes::reorder_from_pool(&pool, request).await
}

#[tauri::command]
pub async fn quick_notes_archive<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: QuickNoteRevisionRequest,
) -> Result<QuickNoteRead, QuickNoteWriteError> {
    let pool = connect_sqlite(app, db_url).await?;
    ganbaru_quick_notes::archive_from_pool(&pool, &request).await
}

#[tauri::command]
pub async fn quick_notes_unarchive<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: QuickNoteRevisionRequest,
) -> Result<QuickNoteRead, QuickNoteWriteError> {
    let pool = connect_sqlite(app, db_url).await?;
    ganbaru_quick_notes::unarchive_from_pool(&pool, &request).await
}

#[tauri::command]
pub async fn quick_notes_trash<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: QuickNoteRevisionRequest,
) -> Result<QuickNoteRead, QuickNoteWriteError> {
    let pool = connect_sqlite(app.clone(), db_url).await?;
    let result = ganbaru_quick_notes::trash_from_pool(&pool, &request).await;
    trash_changed(&app);
    result
}

#[tauri::command]
pub async fn quick_notes_restore<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: QuickNoteRevisionRequest,
) -> Result<QuickNoteRead, QuickNoteWriteError> {
    let pool = connect_sqlite(app.clone(), db_url).await?;
    let result = ganbaru_quick_notes::restore_from_pool(&pool, &request).await;
    trash_changed(&app);
    result
}

#[tauri::command]
pub async fn quick_notes_delete_permanently<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    id: String,
) -> Result<(), String> {
    let pool = connect_sqlite(app.clone(), db_url).await?;
    let result = ganbaru_quick_notes::delete_permanently_from_pool(&pool, &id).await;
    trash_changed(&app);
    result
}

#[tauri::command]
pub async fn quick_notes_empty_trash<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
) -> Result<u64, String> {
    let pool = connect_sqlite(app.clone(), db_url).await?;
    let result = ganbaru_quick_notes::empty_trash_from_pool(&pool).await;
    trash_changed(&app);
    result
}

#[tauri::command]
pub async fn quick_notes_list_tags<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
) -> Result<Vec<QuickNoteTagRead>, String> {
    let pool = connect_sqlite(app, db_url).await?;
    tags::list_from_pool(&pool).await
}

#[tauri::command]
pub async fn quick_notes_create_tag<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    tag: QuickNoteTagWrite,
) -> Result<QuickNoteTagRead, QuickNoteTagError> {
    let pool = connect_sqlite(app, db_url).await?;
    tags::create_from_pool(&pool, tag).await
}

#[tauri::command]
pub async fn quick_notes_update_tag<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    tag: QuickNoteTagWrite,
) -> Result<QuickNoteTagRead, QuickNoteTagError> {
    let pool = connect_sqlite(app, db_url).await?;
    tags::update_from_pool(&pool, tag).await
}

#[tauri::command]
pub async fn quick_notes_reorder_tag<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: QuickNoteTagReorder,
) -> Result<(), QuickNoteTagError> {
    let pool = connect_sqlite(app, db_url).await?;
    tags::reorder_from_pool(&pool, request).await
}

#[tauri::command]
pub async fn quick_notes_delete_tag<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    id: String,
) -> Result<(), QuickNoteTagError> {
    let pool = connect_sqlite(app, db_url).await?;
    tags::delete_from_pool(&pool, &id).await
}

/// The conflicts of a note, with every version and the device that wrote it.
#[tauri::command]
pub async fn quick_notes_conflict<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    id: String,
) -> Result<QuickNoteConflictRead, QuickNoteConflictError> {
    let vault = crate::vault::access(&app)?;
    let database = vault.authorize(&db_url)?;
    let vault_id = vault.vault_id()?;
    let devices = crate::vault::devices::read(&app)?;
    let pool = vault.open(database).await?;
    ganbaru_quick_notes::conflict_from_pool(&pool, &vault_id, &devices, &id).await
}

/// Resolves a title or body conflict by keeping the displayed version, using another one, or
/// keeping both in separate notes.
#[tauri::command]
pub async fn quick_notes_resolve_conflict<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    resolution: QuickNoteConflictResolution,
) -> Result<QuickNoteConflictResolved, QuickNoteConflictError> {
    let vault = crate::vault::access(&app)?;
    let database = vault.authorize(&db_url)?;
    let vault_id = vault.vault_id()?;
    let now_ms = ganbaru_sync_replica::now_ms()?;
    let pool = vault.open(database).await?;
    let result = ganbaru_quick_notes::resolve_from_pool(&pool, &vault_id, resolution, now_ms).await;
    trash_changed(&app);
    result
}
