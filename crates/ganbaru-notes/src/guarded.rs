//! The page and block writes every host calls: each checks what the local person may change in
//! the spaces the rows live in, commits, and reports the project history the change marked.
//!
//! The pool must come from a connection that ensured the identity of the local person. The
//! functions of [`crate::writes`] check nothing, so only code that holds an answer of
//! [`crate::guard`] calls them.

use crate::guard::{self, Item, NoteWrite, purge_expired_trashed_pages};
use crate::models::*;
use crate::project_history::{
    NotesMutationResultDto, create_safety_checkpoint_for_page, mutation_result,
};
use crate::writes::{self, compound};
use sqlx::SqlitePool;

/// Commits one bounded editor operation with its durable retry receipt.
pub async fn apply_compound_edit(
    pool: &SqlitePool,
    request: compound::NoteCompoundEdit,
) -> Result<NotesMutationResultDto<compound::NoteCompoundEditResult>, String> {
    let rows = compound_edit_rows(pool, &request).await?;
    guard::require(pool, &rows, NoteWrite::Content).await?;
    for operation in &request.operations {
        if let compound::NoteEditOperation::MoveBetweenPages {
            block_id,
            destination_page_id,
            ..
        } = operation
            && guard::block_move_crosses_spaces(pool, block_id, destination_page_id).await?
        {
            return Err(guard::ACROSS_SPACES.to_string());
        }
    }
    let value = compound::apply_compound_edit(pool, request).await?;
    mutation_result(pool, value).await
}

/// The rows a compound edit writes under: its own page, both ends of each move between pages,
/// the source block of each copied database, and for a linked database the source block and the
/// data source its new view lives with. The edit refuses any other block that lies outside these
/// pages.
async fn compound_edit_rows(
    pool: &SqlitePool,
    request: &compound::NoteCompoundEdit,
) -> Result<Vec<Item>, String> {
    let mut rows = vec![Item::page(&request.page_id)];
    for operation in &request.operations {
        match operation {
            compound::NoteEditOperation::MoveBetweenPages {
                source_page_id,
                destination_page_id,
                ..
            } => {
                rows.push(Item::page(source_page_id));
                rows.push(Item::page(destination_page_id));
            }
            compound::NoteEditOperation::CopyDatabase { request } => {
                rows.push(Item::block(&request.source_block_id));
            }
            compound::NoteEditOperation::LinkDatabase { request } => {
                rows.extend(guard::linked_database_rows(pool, request).await?);
            }
            _ => {}
        }
    }
    Ok(rows)
}

/// Creates a page under its requested parent.
pub async fn create_page(
    pool: &SqlitePool,
    page: NotePageCreate,
) -> Result<NotesMutationResultDto<NoteLoadedPage>, String> {
    let under = guard::under(
        Some(&page.parent),
        page.folder_id.as_deref(),
        page.project_id.as_deref(),
    );
    guard::require(pool, &under, NoteWrite::Content).await?;
    let value = writes::create_page(pool, page).await?;
    mutation_result(pool, value).await
}

/// Turns a block into a child page of its page.
pub async fn create_child_page_from_block(
    pool: &SqlitePool,
    block_id: &str,
    request: NoteChildPageFromBlockCreate,
) -> Result<NotesMutationResultDto<NoteLoadedPage>, String> {
    guard::require(pool, &[Item::block(block_id)], NoteWrite::Content).await?;
    let value = writes::create_child_page_from_block(pool, block_id, request).await?;
    mutation_result(pool, value).await
}

/// Copies a page next to itself or to `request.destination`.
pub async fn duplicate_page(
    pool: &SqlitePool,
    page_id: &str,
    request: NoteDuplicatePage,
) -> Result<NotesMutationResultDto<NoteLoadedPage>, String> {
    let mut sources = guard::page_container(pool, page_id).await?;
    sources.push(Item::page(page_id));
    guard::require(pool, &sources, NoteWrite::Content).await?;
    if let Some(destination) = request.destination.as_ref() {
        let under = guard::page_destination(
            pool,
            page_id,
            &destination.parent,
            destination.folder_id.as_deref(),
        )
        .await?;
        guard::require(pool, &under, NoteWrite::Content).await?;
        guard::refuse_copy_over_shared_subpages(pool, page_id, &under).await?;
    }
    let value = writes::duplicate_page(pool, page_id, request).await?;
    mutation_result(pool, value).await
}

/// Moves a page after a safety checkpoint of its project history.
pub async fn move_page(
    pool: &SqlitePool,
    page_id: &str,
    request: NoteMovePage,
) -> Result<NotesMutationResultDto<NoteLoadedPage>, String> {
    guard::require(pool, &[Item::page(page_id)], NoteWrite::Placement).await?;
    let under =
        guard::page_destination(pool, page_id, &request.parent, request.folder_id.as_deref())
            .await?;
    guard::require(pool, &under, NoteWrite::Content).await?;
    guard::refuse_move_across_spaces(pool, &Item::page(page_id), &under).await?;
    create_safety_checkpoint_for_page(pool, page_id, "before_move").await?;
    let value = writes::move_page(pool, page_id, request).await?;
    mutation_result(pool, value).await
}

/// Changes the title, properties, appearance, or parent of a page.
pub async fn update_page(
    pool: &SqlitePool,
    page_id: &str,
    update: NotePageUpdate,
) -> Result<NotesMutationResultDto<NotePageDto>, String> {
    guard_page_update(pool, page_id, &update).await?;
    let value = writes::update_page(pool, page_id, update).await?;
    mutation_result(pool, value).await
}

/// A title, property, or appearance change is content, also at the root of a space; a new
/// parent moves the page and writes under that parent too.
async fn guard_page_update(
    pool: &SqlitePool,
    page_id: &str,
    update: &NotePageUpdate,
) -> Result<(), String> {
    let page = [Item::page(page_id)];
    let Some(parent) = update.parent.as_ref() else {
        return guard::require(pool, &page, NoteWrite::Content).await;
    };
    guard::require(pool, &page, NoteWrite::Placement).await?;
    let under = guard::page_destination(pool, page_id, parent, None).await?;
    guard::require(pool, &under, NoteWrite::Content).await?;
    guard::refuse_move_across_spaces(pool, &page[0], &under).await?;
    if update.title.is_some() || update.properties.is_some() {
        guard::require(pool, &page, NoteWrite::Content).await?;
    }
    Ok(())
}

/// Moves a page to the trash or back, after a safety checkpoint of its project history.
pub async fn trash_page(
    pool: &SqlitePool,
    page_id: &str,
    in_trash: Option<bool>,
) -> Result<NotesMutationResultDto<NotePageDto>, String> {
    let in_trash = in_trash.unwrap_or(true);
    guard::require_trash(
        pool,
        &[writes::NoteTrashRoot::Page(page_id.to_string())],
        in_trash,
    )
    .await?;
    create_safety_checkpoint_for_page(pool, page_id, "before_trash").await?;
    purge_expired_trashed_pages(pool).await?;
    let value = writes::trash_page(pool, page_id, in_trash).await?;
    mutation_result(pool, value).await
}

/// Archives a page or brings it back, after a safety checkpoint of its project history.
pub async fn archive_page(
    pool: &SqlitePool,
    page_id: &str,
    archived: Option<bool>,
) -> Result<NotesMutationResultDto<NotePageDto>, String> {
    guard::require(pool, &[Item::page(page_id)], NoteWrite::Placement).await?;
    create_safety_checkpoint_for_page(pool, page_id, "before_archive").await?;
    let value = writes::archive_page(pool, page_id, archived.unwrap_or(true)).await?;
    mutation_result(pool, value).await
}

/// Deletes a page of the trash, and returns the ids of the deleted pages.
pub async fn permanently_delete_page(
    pool: &SqlitePool,
    page_id: &str,
) -> Result<NotesMutationResultDto<Vec<String>>, String> {
    guard::require_permanent_delete(pool, page_id).await?;
    create_safety_checkpoint_for_page(pool, page_id, "before_permanent_delete").await?;
    purge_expired_trashed_pages(pool).await?;
    let value = writes::permanently_delete_page(pool, page_id).await?;
    mutation_result(pool, value).await
}

/// Adds blocks under a page or block.
pub async fn append_block_children(
    pool: &SqlitePool,
    request: NoteAppendBlockChildren,
) -> Result<NotesMutationResultDto<NotePaginatedBlockList>, String> {
    let under = guard::under(Some(&request.parent), None, None);
    guard::require(pool, &under, NoteWrite::Content).await?;
    let value = writes::append_block_children(pool, request).await?;
    mutation_result(pool, value).await
}

/// Changes the content of a block, unless it moved on from
/// `expected_content_revision`.
pub async fn update_block(
    pool: &SqlitePool,
    block_id: &str,
    update: NoteBlockUpdate,
    expected_content_revision: Option<&str>,
) -> Result<NotesMutationResultDto<NoteBlockDto>, String> {
    guard::require(pool, &[Item::block(block_id)], NoteWrite::Content).await?;
    let value =
        writes::update_block_if_unchanged(pool, block_id, update, expected_content_revision)
            .await?;
    mutation_result(pool, value).await
}

/// Moves a block to the trash or back.
pub async fn trash_block(
    pool: &SqlitePool,
    block_id: &str,
    in_trash: Option<bool>,
) -> Result<NotesMutationResultDto<NoteBlockDto>, String> {
    let in_trash = in_trash.unwrap_or(true);
    guard::require_trash(
        pool,
        &[writes::NoteTrashRoot::Block(block_id.to_string())],
        in_trash,
    )
    .await?;
    let value = writes::trash_block(pool, block_id, in_trash).await?;
    mutation_result(pool, value).await
}

/// Moves several blocks to the trash or back.
pub async fn trash_blocks(
    pool: &SqlitePool,
    request: NoteTrashBlocks,
) -> Result<NotesMutationResultDto<NotePaginatedBlockList>, String> {
    let roots: Vec<writes::NoteTrashRoot> = request
        .block_ids
        .iter()
        .map(|id| writes::NoteTrashRoot::Block(id.clone()))
        .collect();
    guard::require_trash(pool, &roots, request.in_trash.unwrap_or(true)).await?;
    let value = writes::trash_blocks(pool, request).await?;
    mutation_result(pool, value).await
}

/// Moves a block within the space it lives in.
pub async fn move_block(
    pool: &SqlitePool,
    block_id: &str,
    request: NoteMoveBlock,
) -> Result<NotesMutationResultDto<NoteBlockDto>, String> {
    guard::require(pool, &[Item::block(block_id)], NoteWrite::Placement).await?;
    let under = guard::under(Some(&request.parent), None, None);
    guard::require(pool, &under, NoteWrite::Content).await?;
    let moved = guard::moved_block_item(pool, block_id).await?;
    guard::refuse_move_across_spaces(pool, &moved, &under).await?;
    let value = writes::move_block(pool, block_id, request).await?;
    mutation_result(pool, value).await
}

#[cfg(test)]
mod tests {
    /// Calls that check a write.
    const GUARD_CALLS: [&str; 4] = [
        "guard::require(",
        "guard::require_trash(",
        "guard::require_permanent_delete(",
        "guard_page_update(",
    ];

    #[test]
    fn every_write_checks_the_guard_before_it_changes_a_row() {
        let source = include_str!("guarded.rs");
        let functions: Vec<&str> = source.split("\npub async fn ").skip(1).collect();
        assert_eq!(functions.len(), 14);
        for function in functions {
            let name = function.split('(').next().unwrap_or_default();
            let body = function.split("\n}\n").next().unwrap_or(function);
            let checked = GUARD_CALLS
                .iter()
                .filter_map(|call| body.find(call))
                .min()
                .unwrap_or_else(|| panic!("{name} runs no guard"));
            let written = ["let value =", "purge_expired_trashed_pages("]
                .iter()
                .filter_map(|call| body.find(call))
                .min()
                .unwrap_or_else(|| panic!("{name} names no write"));
            assert!(checked < written, "{name} writes before its guard");
        }
    }
}
