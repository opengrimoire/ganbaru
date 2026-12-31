//! Resolutions of sync conflicts of a page.

use crate::conflicts::{
    NotesBlockTextChange, NotesBlockTextOutcome, NotesConflictError, NotesConflictResolution,
    NotesConflictTarget,
};
use crate::guard::{self, Item, NoteWrite};
use crate::models::NoteBlockUpdate;
use crate::writes::NoteTrashRoot;
use sqlx::SqlitePool;

/// The row a resolution writes and the write it makes there: a discussion status is a comment
/// write on the thread, a comment body one on the comment, whose author the domain also checks,
/// and every other field changes the page's content.
fn resolution_write(resolution: &NotesConflictResolution) -> (Item, NoteWrite) {
    match resolution.target {
        NotesConflictTarget::ThreadStatus => (Item::thread(&resolution.id), NoteWrite::Comment),
        NotesConflictTarget::CommentBody => (Item::comment(&resolution.id), NoteWrite::Comment),
        NotesConflictTarget::PageTitle => (Item::page(&resolution.page_id), NoteWrite::Content),
        NotesConflictTarget::BlockText => (Item::block(&resolution.id), NoteWrite::Content),
        NotesConflictTarget::PropertyValue => (Item::page(&resolution.page_id), NoteWrite::Content),
    }
}

/// Converts a row value stored under another type than the current type of its property, or
/// discards it.
pub async fn settle_mismatched_value(
    pool: &SqlitePool,
    page_id: &str,
    property_id: &str,
    convert: bool,
) -> Result<(), String> {
    let page = [Item::page(page_id)];
    guard::require(pool, &page, NoteWrite::Content).await?;
    crate::data_sources::settle_mismatched_value(pool, page_id, property_id, convert).await
}

/// Resolves a field in conflict by keeping the displayed version, using another one, or keeping
/// every version of a block's text; a block text resolution returns what it did for undo.
pub async fn resolve_conflict(
    pool: &SqlitePool,
    resolution: NotesConflictResolution,
    now_ms: u64,
) -> Result<Option<NotesBlockTextOutcome>, NotesConflictError> {
    let (item, write) = resolution_write(&resolution);
    guard::require(pool, &[item], write).await?;
    crate::conflicts::resolve_from_pool(pool, resolution, now_ms).await
}

/// Changes a block's text after a block text resolution, to undo it or choose again; it changes
/// the block's content and trashes blocks the resolution added, which needs placement rights on
/// every row that trash reaches, as trashing those blocks directly does.
pub async fn change_block_text(
    pool: &SqlitePool,
    change: NotesBlockTextChange,
) -> Result<NotesBlockTextOutcome, NotesConflictError> {
    guard::require(pool, &[Item::block(&change.block_id)], NoteWrite::Content).await?;
    let roots: Vec<NoteTrashRoot> = change
        .trash
        .iter()
        .map(|added| NoteTrashRoot::Block(added.block_id.clone()))
        .collect();
    guard::require_trash(pool, &roots, true).await?;
    crate::conflicts::change_block_text_from_pool(pool, change).await
}

/// Records unsaved local text a held edit sets aside in the page's history, so it stays
/// restorable; returns the snapshot id, or none when nothing was recorded.
pub async fn record_set_aside_edit(
    pool: &SqlitePool,
    page_id: &str,
    block_id: &str,
    update: NoteBlockUpdate,
) -> Result<Option<String>, NotesConflictError> {
    guard::require(pool, &[Item::block(block_id)], NoteWrite::Content).await?;
    crate::conflicts::record_set_aside_edit_from_pool(pool, page_id, block_id, update).await
}
