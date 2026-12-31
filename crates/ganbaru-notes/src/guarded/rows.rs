//! Writes of data source rows and their values.

use crate::data_sources::row_hierarchy::{self, NoteDataSourceRowParentUpdate};
use crate::data_sources::{self, people_property};
use crate::guard::{self, Item, NoteWrite};
use crate::models::*;
use crate::project_history::{NotesMutationResultDto, mutation_result};
use sqlx::SqlitePool;

/// Adds a row, whose People values may name only people and agents the database can name.
pub async fn create_data_source_row_page(
    pool: &SqlitePool,
    data_source_id: &str,
    request: NoteDataSourceRowPageCreate,
) -> Result<NotesMutationResultDto<NoteLoadedPage>, String> {
    let source = [Item::data_source(data_source_id)];
    guard::require(pool, &source, NoteWrite::Content).await?;
    people_property::require_nameable_new_row(pool, data_source_id, request.properties.as_ref())
        .await?;
    let value =
        data_sources::rows::create_data_source_row_page(pool, data_source_id, request).await?;
    mutation_result(pool, value).await
}

/// Adds the rows of a CSV document to a data source.
pub async fn import_data_source_csv(
    pool: &SqlitePool,
    data_source_id: &str,
    request: NoteDataSourceCsvImportRequest,
) -> Result<NotesMutationResultDto<NoteDataSourceCsvImportDto>, String> {
    let source = [Item::data_source(data_source_id)];
    guard::require(pool, &source, NoteWrite::Content).await?;
    let value = data_sources::csv_import::import_csv(pool, data_source_id, request).await?;
    mutation_result(pool, value).await
}

/// Create a sub-item without changing its canonical data-source ownership.
pub async fn create_data_source_subitem(
    pool: &SqlitePool,
    data_source_id: &str,
    parent_row_page_id: &str,
    request: NoteDataSourceRowPageCreate,
) -> Result<NotesMutationResultDto<NoteLoadedPage>, String> {
    let rows = [
        Item::data_source(data_source_id),
        Item::page(parent_row_page_id),
    ];
    guard::require(pool, &rows, NoteWrite::Content).await?;
    let value =
        row_hierarchy::create_subitem(pool, data_source_id, parent_row_page_id, request).await?;
    mutation_result(pool, value).await
}

/// Persist one source-scoped parent relationship after native cycle and depth validation.
pub async fn update_data_source_row_parent(
    pool: &SqlitePool,
    data_source_id: &str,
    row_page_id: &str,
    update: NoteDataSourceRowParentUpdate,
) -> Result<NotesMutationResultDto<()>, String> {
    let rows: Vec<Item> = [Item::data_source(data_source_id), Item::page(row_page_id)]
        .into_iter()
        .chain(update.parent_row_page_id.as_deref().map(Item::page))
        .collect();
    guard::require(pool, &rows, NoteWrite::Content).await?;
    row_hierarchy::set_row_parent(pool, data_source_id, row_page_id, update).await?;
    mutation_result(pool, ()).await
}

/// Changes one value of a row; a People value may gain only people and agents the database can
/// name.
pub async fn update_data_source_row_property(
    pool: &SqlitePool,
    data_source_id: &str,
    page_id: &str,
    update: NoteDataSourceRowPropertyUpdate,
) -> Result<NotesMutationResultDto<NotePageDto>, String> {
    let rows = [Item::data_source(data_source_id), Item::page(page_id)];
    guard::require(pool, &rows, NoteWrite::Content).await?;
    people_property::require_nameable(
        pool,
        data_source_id,
        page_id,
        &update.property_id,
        &update.value,
    )
    .await?;
    let value = data_sources::layouts::table::update_data_source_row_property(
        pool,
        data_source_id,
        page_id,
        update,
    )
    .await?;
    mutation_result(pool, value).await
}

/// Changes the same value of several rows, and returns the ids of the changed ones.
pub async fn update_data_source_rows_property(
    pool: &SqlitePool,
    data_source_id: &str,
    page_ids: &[String],
    update: NoteDataSourceRowPropertyUpdate,
) -> Result<NotesMutationResultDto<Vec<String>>, String> {
    let rows: Vec<Item> = std::iter::once(Item::data_source(data_source_id))
        .chain(page_ids.iter().map(|id| Item::page(id)))
        .collect();
    guard::require(pool, &rows, NoteWrite::Content).await?;
    let value = data_sources::layouts::table::update_data_source_rows_property(
        pool,
        data_source_id,
        page_ids,
        update,
    )
    .await?;
    mutation_result(pool, value).await
}

/// Runs the action of a button value of a row.
pub async fn click_data_source_button(
    pool: &SqlitePool,
    data_source_id: &str,
    page_id: &str,
    request: NoteDataSourceButtonClick,
) -> Result<NotesMutationResultDto<NotePageDto>, String> {
    let rows = [Item::data_source(data_source_id), Item::page(page_id)];
    guard::require(pool, &rows, NoteWrite::Content).await?;
    let value =
        data_sources::buttons::click_data_source_button(pool, data_source_id, page_id, request)
            .await?;
    mutation_result(pool, value).await
}
