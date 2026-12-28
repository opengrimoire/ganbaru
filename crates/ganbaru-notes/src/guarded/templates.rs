//! Writes of page templates and data source templates.

use crate::data_sources;
use crate::guard::{self, Item, NoteWrite};
use crate::models::*;
use crate::project_history::{NotesMutationResultDto, mutation_result};
use crate::templates;
use sqlx::SqlitePool;

/// Saves a page as a template.
pub async fn create_page_template_from_page(
    pool: &SqlitePool,
    request: NotePageTemplateCreateFromPage,
) -> Result<NotePageTemplateDto, String> {
    let source = [Item::page(&request.source_page_id)];
    guard::require(pool, &source, NoteWrite::Content).await?;
    templates::create_page_template_from_page(pool, request).await
}

/// Creates a page from a template.
pub async fn apply_page_template(
    pool: &SqlitePool,
    template_id: &str,
    request: NotePageTemplateApply,
) -> Result<NoteLoadedPage, String> {
    let under = guard::under(Some(&request.parent), None, request.project_id.as_deref());
    guard::require(pool, &under, NoteWrite::Content).await?;
    templates::apply_page_template(pool, template_id, request).await
}

/// Changes the name or look of a page template.
pub async fn update_page_template(
    pool: &SqlitePool,
    template_id: &str,
    update: NotePageTemplateUpdate,
) -> Result<NotePageTemplateDto, String> {
    let template = [Item::page_template(template_id)];
    guard::require(pool, &template, NoteWrite::Content).await?;
    templates::update_page_template(pool, template_id, update).await
}

/// Copies a page template.
pub async fn duplicate_page_template(
    pool: &SqlitePool,
    template_id: &str,
    request: NotePageTemplateDuplicate,
) -> Result<NotePageTemplateDto, String> {
    let template = [Item::page_template(template_id)];
    guard::require(pool, &template, NoteWrite::Content).await?;
    templates::duplicate_page_template(pool, template_id, request).await
}

/// Deletes a page template, and returns its id.
pub async fn delete_page_template(pool: &SqlitePool, template_id: &str) -> Result<String, String> {
    let template = [Item::page_template(template_id)];
    guard::require(pool, &template, NoteWrite::Placement).await?;
    templates::delete_page_template(pool, template_id).await
}

/// Saves a row as a template of its data source.
pub async fn create_data_source_template_from_row(
    pool: &SqlitePool,
    data_source_id: &str,
    request: NoteDataSourceTemplateCreateFromRow,
) -> Result<NotesMutationResultDto<NoteDataSourceTemplateDto>, String> {
    let source = [
        Item::data_source(data_source_id),
        Item::page(&request.source_page_id),
    ];
    guard::require(pool, &source, NoteWrite::Content).await?;
    let value = data_sources::templates::create_data_source_template_from_row(
        pool,
        data_source_id,
        request,
    )
    .await?;
    mutation_result(pool, value).await
}

/// Adds a row from a template.
pub async fn apply_data_source_template(
    pool: &SqlitePool,
    data_source_id: &str,
    template_id: &str,
    request: NoteDataSourceTemplateApply,
) -> Result<NotesMutationResultDto<NoteLoadedPage>, String> {
    let source = [Item::data_source(data_source_id)];
    guard::require(pool, &source, NoteWrite::Content).await?;
    let value = data_sources::templates::apply_data_source_template(
        pool,
        data_source_id,
        template_id,
        request,
    )
    .await?;
    mutation_result(pool, value).await
}

/// Deletes a template of a data source, and returns its id.
pub async fn delete_data_source_template(
    pool: &SqlitePool,
    data_source_id: &str,
    template_id: &str,
) -> Result<NotesMutationResultDto<String>, String> {
    let template = [Item::data_source_template(template_id)];
    guard::require(pool, &template, NoteWrite::Placement).await?;
    let value =
        data_sources::templates::delete_data_source_template(pool, data_source_id, template_id)
            .await?;
    mutation_result(pool, value).await
}
