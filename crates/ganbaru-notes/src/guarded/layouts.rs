//! Changes of the table, board, gallery, list, calendar, and timeline layouts of a view.
//!
//! `people` reads the names of the people the space of the data source knows. It runs only when
//! the rows name someone.

use crate::data_sources::{self, people_property};
use crate::guard::{self, Item, NoteWrite};
use crate::models::*;
use crate::people::NotesPeopleIndex;
use crate::project_history::{NotesMutationResultDto, mutation_result};
use ganbaru_sync_contracts::SpaceId;
use sqlx::SqlitePool;

/// Changes the table layout of a view, and returns it with the names its People values show.
pub async fn update_data_source_table_view(
    pool: &SqlitePool,
    data_source_id: &str,
    database_id: Option<&str>,
    view_id: Option<&str>,
    update: NoteDataSourceTableViewUpdate,
    people: impl AsyncFnOnce(Option<SpaceId>) -> Result<NotesPeopleIndex, String>,
) -> Result<NotesMutationResultDto<NoteDataSourceTableViewDto>, String> {
    let rows = guard::view_rows(data_source_id, database_id, view_id);
    guard::require(pool, &rows, NoteWrite::Content).await?;
    let mut update = update;
    update.people_names = people_property::people_names(pool, data_source_id, people).await?;
    let value = data_sources::layouts::table::update_data_source_table_view(
        pool,
        data_source_id,
        database_id,
        view_id,
        update,
    )
    .await?;
    mutation_result(pool, value).await
}

/// Changes the board layout of a view, and returns it with the names its People values show.
pub async fn update_data_source_board_view(
    pool: &SqlitePool,
    data_source_id: &str,
    database_id: Option<&str>,
    view_id: Option<&str>,
    update: NoteDataSourceBoardViewUpdate,
    people: impl AsyncFnOnce(Option<SpaceId>) -> Result<NotesPeopleIndex, String>,
) -> Result<NotesMutationResultDto<NoteDataSourceBoardViewDto>, String> {
    let rows = guard::view_rows(data_source_id, database_id, view_id);
    guard::require(pool, &rows, NoteWrite::Content).await?;
    let mut update = update;
    update.people_names = people_property::people_names(pool, data_source_id, people).await?;
    let value = data_sources::layouts::board::update_data_source_board_view(
        pool,
        data_source_id,
        database_id,
        view_id,
        update,
    )
    .await?;
    mutation_result(pool, value).await
}

/// Changes the gallery layout of a view, and returns it with the names its People values show.
pub async fn update_data_source_gallery_view(
    pool: &SqlitePool,
    data_source_id: &str,
    database_id: Option<&str>,
    view_id: Option<&str>,
    update: NoteDataSourceGalleryViewUpdate,
    people: impl AsyncFnOnce(Option<SpaceId>) -> Result<NotesPeopleIndex, String>,
) -> Result<NotesMutationResultDto<NoteDataSourceGalleryViewDto>, String> {
    let rows = guard::view_rows(data_source_id, database_id, view_id);
    guard::require(pool, &rows, NoteWrite::Content).await?;
    let mut update = update;
    update.people_names = people_property::people_names(pool, data_source_id, people).await?;
    let value = data_sources::layouts::gallery::update_data_source_gallery_view(
        pool,
        data_source_id,
        database_id,
        view_id,
        update,
    )
    .await?;
    mutation_result(pool, value).await
}

/// Changes the list layout of a view, and returns it with the names its People values show.
pub async fn update_data_source_list_view(
    pool: &SqlitePool,
    data_source_id: &str,
    database_id: Option<&str>,
    view_id: Option<&str>,
    update: NoteDataSourceListViewUpdate,
    people: impl AsyncFnOnce(Option<SpaceId>) -> Result<NotesPeopleIndex, String>,
) -> Result<NotesMutationResultDto<NoteDataSourceListViewDto>, String> {
    let rows = guard::view_rows(data_source_id, database_id, view_id);
    guard::require(pool, &rows, NoteWrite::Content).await?;
    let mut update = update;
    update.people_names = people_property::people_names(pool, data_source_id, people).await?;
    let value = data_sources::layouts::list::update_data_source_list_view(
        pool,
        data_source_id,
        database_id,
        view_id,
        update,
    )
    .await?;
    mutation_result(pool, value).await
}

/// Changes the calendar layout of a view, and returns it with the names its People values show.
pub async fn update_data_source_calendar_view(
    pool: &SqlitePool,
    data_source_id: &str,
    database_id: Option<&str>,
    view_id: Option<&str>,
    update: NoteDataSourceCalendarViewUpdate,
    people: impl AsyncFnOnce(Option<SpaceId>) -> Result<NotesPeopleIndex, String>,
) -> Result<NotesMutationResultDto<NoteDataSourceCalendarViewDto>, String> {
    let rows = guard::view_rows(data_source_id, database_id, view_id);
    guard::require(pool, &rows, NoteWrite::Content).await?;
    let mut update = update;
    update.people_names = people_property::people_names(pool, data_source_id, people).await?;
    let value = data_sources::layouts::calendar::update_data_source_calendar_view(
        pool,
        data_source_id,
        database_id,
        view_id,
        update,
    )
    .await?;
    mutation_result(pool, value).await
}

/// Changes the timeline layout of a view, and returns it with the names its People values show.
pub async fn update_data_source_timeline_view(
    pool: &SqlitePool,
    data_source_id: &str,
    database_id: Option<&str>,
    view_id: Option<&str>,
    update: NoteDataSourceTimelineViewUpdate,
    people: impl AsyncFnOnce(Option<SpaceId>) -> Result<NotesPeopleIndex, String>,
) -> Result<NotesMutationResultDto<NoteDataSourceTimelineViewDto>, String> {
    let rows = guard::view_rows(data_source_id, database_id, view_id);
    guard::require(pool, &rows, NoteWrite::Content).await?;
    let mut update = update;
    update.people_names = people_property::people_names(pool, data_source_id, people).await?;
    let value = data_sources::layouts::timeline::update_data_source_timeline_view(
        pool,
        data_source_id,
        database_id,
        view_id,
        update,
    )
    .await?;
    mutation_result(pool, value).await
}

/// Moves a card to a place of a board column.
pub async fn move_data_source_board_row(
    pool: &SqlitePool,
    data_source_id: &str,
    database_id: Option<&str>,
    view_id: Option<&str>,
    request: NoteDataSourceBoardRowMove,
) -> Result<NotesMutationResultDto<NoteDataSourceBoardViewDto>, String> {
    let mut rows = guard::view_rows(data_source_id, database_id, view_id);
    rows.push(Item::page(&request.page_id));
    guard::require(pool, &rows, NoteWrite::Content).await?;
    let value = data_sources::layouts::board::move_data_source_board_row(
        pool,
        data_source_id,
        database_id,
        view_id,
        request,
    )
    .await?;
    mutation_result(pool, value).await
}
