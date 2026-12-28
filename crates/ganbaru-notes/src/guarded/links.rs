//! Writes of page aliases and unresolved links.

use crate::guard::{self, Item, NoteWrite};
use crate::links;
use crate::models::*;
use crate::project_history::{
    NotesMutationResultDto, ensure_page_baseline_for_mutation, mutation_result,
};
use sqlx::SqlitePool;

/// Adds another name a page is found by, refused when a page of the same space holds it.
pub async fn add_page_alias(
    pool: &SqlitePool,
    page_id: &str,
    request: NotePageAliasCreate,
) -> Result<NotesMutationResultDto<Vec<NotePageAliasDto>>, String> {
    let page = Item::page(page_id);
    guard::require(pool, std::slice::from_ref(&page), NoteWrite::Content).await?;
    ensure_page_baseline_for_mutation(pool, page_id).await?;
    let value = links::add_page_alias(pool, page_id, request, async |conn, holders| {
        let holders: Vec<Item> = holders.iter().map(|id| Item::page(id)).collect();
        guard::shares_space_with(conn, &page, &holders).await
    })
    .await?;
    mutation_result(pool, value).await
}

/// Removes a name a page is found by.
pub async fn delete_page_alias(
    pool: &SqlitePool,
    page_id: &str,
    alias_id: &str,
) -> Result<NotesMutationResultDto<Vec<NotePageAliasDto>>, String> {
    guard::require(pool, &[Item::page(page_id)], NoteWrite::Content).await?;
    ensure_page_baseline_for_mutation(pool, page_id).await?;
    let value = links::delete_page_alias(pool, page_id, alias_id).await?;
    mutation_result(pool, value).await
}

/// Points a link that names no page at one.
pub async fn resolve_unresolved_link(
    pool: &SqlitePool,
    link_id: &str,
    request: NoteUnresolvedLinkResolve,
) -> Result<NotesMutationResultDto<Vec<NoteUnresolvedLinkDto>>, String> {
    let source_page_id = links::unresolved_link_source_page(pool, link_id).await?;
    guard::require(pool, &[Item::page(&source_page_id)], NoteWrite::Content).await?;
    ensure_page_baseline_for_mutation(pool, &source_page_id).await?;
    let value = links::resolve_unresolved_link(pool, link_id, request).await?;
    mutation_result(pool, value).await
}
