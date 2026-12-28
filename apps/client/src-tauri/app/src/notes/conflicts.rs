//! Notes conflict commands: reading a page's sync conflicts, resolving one, and merging an unsaved
//! edit's text with text saved meanwhile.

use ganbaru_notes::conflicts::{
    NotesBlockTextChange, NotesBlockTextOutcome, NotesConflictError, NotesConflictRead,
    NotesConflictResolution,
};
use ganbaru_notes::guarded;
use ganbaru_notes::models::NoteBlockUpdate;
use tauri::{AppHandle, Runtime};

use super::connect_notes;

/// The conflicts of a page: its title, block text, property values, discussion status, and
/// comment bodies, each with the devices that wrote the versions and the people behind them.
#[tauri::command]
pub async fn notes_conflicts<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    page_id: String,
) -> Result<NotesConflictRead, NotesConflictError> {
    let devices = crate::vault::devices::read(&app)?;
    let pool = connect_notes(app.clone(), db_url).await?;
    let people = super::people::for_page(&app, &pool, &page_id).await?;
    let label = |contact_id: &str| people.label(contact_id);
    ganbaru_notes::conflicts::conflicts_from_pool(&pool, &devices, &label, &page_id).await
}

/// Reads whether converting a row value stored under another type than its property's drops data.
#[tauri::command]
pub async fn notes_preview_mismatched_value<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    page_id: String,
    property_id: String,
) -> Result<ganbaru_notes::data_sources::MismatchedValuePreview, String> {
    let pool = connect_notes(app, db_url).await?;
    ganbaru_notes::data_sources::preview_mismatched_value(&pool, &page_id, &property_id).await
}

/// Converts a row value stored under another type than its property's current type, or discards it.
#[tauri::command]
pub async fn notes_settle_mismatched_value<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    page_id: String,
    property_id: String,
    convert: bool,
) -> Result<(), String> {
    let pool = connect_notes(app, db_url).await?;
    guarded::conflicts::settle_mismatched_value(&pool, &page_id, &property_id, convert).await
}

/// Resolves a field in conflict by keeping the displayed version, using another one, or keeping
/// every version of a block's text; a block text resolution returns what it did for undo.
#[tauri::command]
pub async fn notes_resolve_conflict<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    resolution: NotesConflictResolution,
) -> Result<Option<NotesBlockTextOutcome>, NotesConflictError> {
    let now_ms = ganbaru_sync_replica::now_ms()?;
    let pool = connect_notes(app, db_url).await?;
    guarded::conflicts::resolve_conflict(&pool, resolution, now_ms).await
}

/// Changes a block's text after a block text resolution, to undo it or choose again; it changes
/// the block's content and trashes blocks the resolution added, which needs placement rights on
/// every row that trash reaches, as trashing those blocks directly does.
#[tauri::command]
pub async fn notes_change_block_text<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    change: NotesBlockTextChange,
) -> Result<NotesBlockTextOutcome, NotesConflictError> {
    let pool = connect_notes(app, db_url).await?;
    guarded::conflicts::change_block_text(&pool, change).await
}

/// Records unsaved local text a held edit sets aside in the page's history, so it stays
/// restorable; returns the snapshot id, or none when nothing was recorded.
#[tauri::command]
pub async fn notes_record_set_aside_edit<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    page_id: String,
    block_id: String,
    update: NoteBlockUpdate,
) -> Result<Option<String>, NotesConflictError> {
    let pool = connect_notes(app, db_url).await?;
    guarded::conflicts::record_set_aside_edit(&pool, &page_id, &block_id, update).await
}

/// Merges two edits of one encoded block text group, or returns none when they need the user's
/// choice.
///
/// It reads and writes nothing, so it needs no vault access: saving the merged text is an ordinary
/// edit with its own checks.
#[tauri::command]
pub async fn notes_merge_block_text(
    base: String,
    left: String,
    right: String,
) -> Result<Option<String>, String> {
    ganbaru_notes::text_merge::merge_bounded_block_text(base, left, right).await
}
