//! Notes conflict commands: reading a page's sync conflicts, resolving one, and merging an unsaved
//! edit's text with text saved meanwhile.

use ganbaru_notes::block_storage::MAX_BLOCK_TEXT_BYTES;
use ganbaru_notes::blocking::run_blocking;
use ganbaru_notes::conflicts::{
    NotesBlockTextChange, NotesBlockTextOutcome, NotesConflictError, NotesConflictRead,
    NotesConflictResolution, NotesConflictTarget,
};
use ganbaru_notes::models::NoteBlockUpdate;
use ganbaru_notes::text_merge::{MergeOutcome, merge_block_text};
use ganbaru_notes::writes::NoteTrashRoot;
use tauri::{AppHandle, Runtime};

use super::connect_notes;
use super::guard::{self, Item, NoteWrite};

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
    let page = [Item::page(&page_id)];
    guard::require(&pool, &page, NoteWrite::Content).await?;
    ganbaru_notes::data_sources::settle_mismatched_value(&pool, &page_id, &property_id, convert)
        .await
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
    let (item, write) = resolution_write(&resolution);
    guard::require(&pool, &[item], write).await?;
    ganbaru_notes::conflicts::resolve_from_pool(&pool, resolution, now_ms).await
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
    guard::require(&pool, &[Item::block(&change.block_id)], NoteWrite::Content).await?;
    let roots: Vec<NoteTrashRoot> = change
        .trash
        .iter()
        .map(|added| NoteTrashRoot::Block(added.block_id.clone()))
        .collect();
    super::guard::require_trash(&pool, &roots, true).await?;
    ganbaru_notes::conflicts::change_block_text_from_pool(&pool, change).await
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
    guard::require(&pool, &[Item::block(&block_id)], NoteWrite::Content).await?;
    ganbaru_notes::conflicts::record_set_aside_edit_from_pool(&pool, &page_id, &block_id, update)
        .await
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
    let bounded = |text: &String| text.len() <= MAX_BLOCK_TEXT_BYTES;
    if ![&base, &left, &right].into_iter().all(bounded) {
        return Ok(None);
    }
    run_blocking(move || {
        Ok(match merge_block_text(&base, &left, &right) {
            MergeOutcome::Merged(merged) => Some(merged),
            MergeOutcome::Abstained(_) => None,
        })
    })
    .await
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn text(content: &str) -> String {
        json!({ "rich_text": [{
            "type": "text",
            "text": { "content": content, "link": null },
            "annotations": {
                "bold": false, "italic": false, "strikethrough": false,
                "underline": false, "code": false, "color": "default",
            },
            "plain_text": content,
            "href": null,
        }] })
        .to_string()
    }

    async fn merge(base: &str, left: &str, right: &str) -> Option<Value> {
        notes_merge_block_text(base.to_owned(), left.to_owned(), right.to_owned())
            .await
            .expect("the merge runs")
            .map(|merged| serde_json::from_str(&merged).expect("merged JSON"))
    }

    #[tokio::test]
    async fn edits_to_different_words_merge() {
        let merged = merge(
            &text("one two three"),
            &text("1 two three"),
            &text("one two 3"),
        )
        .await;
        let expected: Value = serde_json::from_str(&text("1 two 3")).expect("expected JSON");
        assert_eq!(merged, Some(expected));
    }

    #[tokio::test]
    async fn edits_that_need_a_choice_return_none() {
        assert_eq!(
            merge(&text("one"), &text("mine"), &text("theirs")).await,
            None
        );
        assert_eq!(
            merge("not json", &text("mine"), &text("theirs")).await,
            None
        );
    }

    #[tokio::test]
    async fn an_input_above_the_block_bound_returns_none_in_every_position() {
        let large = text(&"a".repeat(MAX_BLOCK_TEXT_BYTES));
        let small = text("one");
        assert_eq!(merge(&large, &small, &small).await, None);
        assert_eq!(merge(&small, &large, &small).await, None);
        assert_eq!(merge(&small, &small, &large).await, None);
    }
}
