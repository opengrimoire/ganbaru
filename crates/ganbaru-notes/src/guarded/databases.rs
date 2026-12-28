//! Writes of databases, their views, and their data sources.

use crate::data_sources;
use crate::databases;
use crate::guard::{self, Item, NoteWrite};
use crate::models::*;
use crate::project_history::{NotesMutationResultDto, mutation_result};
use sqlx::SqlitePool;

/// Creates a database on a page.
pub async fn create_database(
    pool: &SqlitePool,
    request: NoteDatabaseCreate,
) -> Result<NotesMutationResultDto<NoteCreatedDatabaseDto>, String> {
    let placement = guard::database_placement(
        request.parent.as_ref(),
        request.after_block_id.as_deref(),
        request.replace_block_id.as_deref(),
    );
    guard::require(pool, &placement, NoteWrite::Content).await?;
    let value = databases::create_database(pool, request).await?;
    mutation_result(pool, value).await
}

/// Copies the database of a block.
pub async fn duplicate_database(
    pool: &SqlitePool,
    request: NoteDatabaseDuplicate,
) -> Result<NotesMutationResultDto<NoteCreatedDatabaseDto>, String> {
    let mut placement = guard::database_placement(
        request.parent.as_ref(),
        request.after_block_id.as_deref(),
        request.replace_block_id.as_deref(),
    );
    placement.push(Item::block(&request.source_block_id));
    guard::require(pool, &placement, NoteWrite::Content).await?;
    let value = databases::duplicate_database(pool, request).await?;
    mutation_result(pool, value).await
}

/// Adds a block that shows a data source of another database.
pub async fn create_linked_database_view(
    pool: &SqlitePool,
    request: NoteLinkedDatabaseCreate,
) -> Result<NotesMutationResultDto<NoteCreatedDatabaseDto>, String> {
    let rows = guard::linked_database_rows(pool, &request).await?;
    guard::require(pool, &rows, NoteWrite::Content).await?;
    let value = databases::create_linked_database_view(pool, request).await?;
    mutation_result(pool, value).await
}

/// Renames a database.
pub async fn rename_database(
    pool: &SqlitePool,
    database_id: &str,
    update: NoteDatabaseRename,
) -> Result<NotesMutationResultDto<String>, String> {
    let database = [Item::database(database_id)];
    guard::require(pool, &database, NoteWrite::Content).await?;
    let value = databases::rename_database(pool, database_id, update).await?;
    mutation_result(pool, value).await
}

/// Copies a view of a database.
pub async fn duplicate_database_view(
    pool: &SqlitePool,
    request: NoteDatabaseViewDuplicate,
) -> Result<NotesMutationResultDto<NoteDatabaseViewDto>, String> {
    let database = [Item::database(&request.database_id)];
    guard::require(pool, &database, NoteWrite::Content).await?;
    let value = databases::view_management::duplicate_database_view(pool, request).await?;
    mutation_result(pool, value).await
}

/// Renames a view of a database.
pub async fn rename_database_view(
    pool: &SqlitePool,
    database_id: &str,
    view_id: &str,
    update: NoteDatabaseViewRename,
) -> Result<NotesMutationResultDto<NoteDatabaseViewDto>, String> {
    let database = [Item::database(database_id)];
    guard::require(pool, &database, NoteWrite::Content).await?;
    let value =
        databases::view_management::rename_database_view(pool, database_id, view_id, update)
            .await?;
    mutation_result(pool, value).await
}

/// Orders the views of a database.
pub async fn reorder_database_views(
    pool: &SqlitePool,
    database_id: &str,
    view_ids: &[String],
) -> Result<NotesMutationResultDto<Vec<NoteDatabaseViewDto>>, String> {
    let database = [Item::database(database_id)];
    guard::require(pool, &database, NoteWrite::Content).await?;
    let value =
        databases::view_management::reorder_database_views(pool, database_id, view_ids).await?;
    mutation_result(pool, value).await
}

/// Deletes a view of a database, and returns its id.
pub async fn delete_database_view(
    pool: &SqlitePool,
    database_id: &str,
    view_id: &str,
) -> Result<NotesMutationResultDto<String>, String> {
    let database = [Item::database(database_id)];
    guard::require(pool, &database, NoteWrite::Content).await?;
    let value =
        databases::view_management::delete_database_view(pool, database_id, view_id).await?;
    mutation_result(pool, value).await
}

/// Locks the structure of a database, or unlocks it.
pub async fn set_database_editing_lock(
    pool: &SqlitePool,
    database_id: &str,
    locked: bool,
) -> Result<NotesMutationResultDto<NoteDatabaseReferenceDto>, String> {
    guard::require(pool, &[Item::database(database_id)], NoteWrite::Content).await?;
    let value =
        crate::databases::editing_lock::set_database_editing_lock(pool, database_id, locked)
            .await?;
    mutation_result(pool, value).await
}

/// Adds a data source to a database.
pub async fn create_data_source(
    pool: &SqlitePool,
    request: NoteDataSourceCreate,
) -> Result<NotesMutationResultDto<NoteDataSourceSchemaDto>, String> {
    guard::require(
        pool,
        &[Item::database(&request.database_id)],
        NoteWrite::Content,
    )
    .await?;
    let value = crate::data_sources::management::create_data_source(pool, request).await?;
    mutation_result(pool, value).await
}

/// Shows an existing data source in another database.
pub async fn attach_data_source(
    pool: &SqlitePool,
    request: NoteDataSourceAttach,
) -> Result<NotesMutationResultDto<NoteDataSourceSchemaDto>, String> {
    let rows = [
        Item::database(&request.database_id),
        Item::data_source(&request.data_source_id),
    ];
    guard::require(pool, &rows, NoteWrite::Content).await?;
    let value = crate::data_sources::management::attach_data_source(pool, request).await?;
    mutation_result(pool, value).await
}

/// Changes one property from its column menu.
pub async fn apply_data_source_property_action(
    pool: &SqlitePool,
    data_source_id: &str,
    database_id: &str,
    view_id: &str,
    action: NoteDataSourcePropertyAction,
) -> Result<
    NotesMutationResultDto<crate::data_sources::property_actions::NoteDataSourcePropertyActionDto>,
    String,
> {
    let rows = [
        Item::data_source(data_source_id),
        Item::database(database_id),
    ];
    guard::require(pool, &rows, NoteWrite::Content).await?;
    let value = crate::data_sources::property_actions::apply_property_action(
        pool,
        data_source_id,
        database_id,
        view_id,
        action,
    )
    .await?;
    mutation_result(pool, value).await
}

/// Changes the properties of a data source.
pub async fn update_data_source_schema(
    pool: &SqlitePool,
    data_source_id: &str,
    database_id: Option<&str>,
    view_id: Option<&str>,
    update: NoteDataSourceSchemaUpdate,
) -> Result<NotesMutationResultDto<NoteDataSourceSchemaDto>, String> {
    let source = [Item::data_source(data_source_id)];
    guard::require(pool, &source, NoteWrite::Content).await?;
    let value = data_sources::schema::update_data_source_schema(
        pool,
        data_source_id,
        database_id,
        view_id,
        update,
    )
    .await?;
    mutation_result(pool, value).await
}
