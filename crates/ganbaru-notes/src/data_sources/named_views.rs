//! Windows of the layouts of a view, sorted, filtered, and grouped by the names its People values
//! show.
//!
//! `people` reads the names of the people the space of the data source knows. It runs only when
//! the rows name someone.

use crate::data_sources::{self, people_property};
use crate::models::*;
use crate::people::NotesPeopleIndex;
use ganbaru_sync_contracts::SpaceId;
use sqlx::SqlitePool;

/// Reads a window of the table layout of a view.
pub async fn data_source_table_view(
    pool: &SqlitePool,
    data_source_id: &str,
    database_id: Option<&str>,
    view_id: Option<&str>,
    window: Option<NoteDataSourceViewWindowRequest>,
    people: impl AsyncFnOnce(Option<SpaceId>) -> Result<NotesPeopleIndex, String>,
) -> Result<NoteDataSourceTableViewDto, String> {
    data_sources::layouts::table::data_source_table_view_window(
        pool,
        data_source_id,
        database_id,
        view_id,
        people_property::named_window(pool, data_source_id, window, people).await?,
    )
    .await
}

/// Reads a window of the board layout of a view.
pub async fn data_source_board_view(
    pool: &SqlitePool,
    data_source_id: &str,
    database_id: Option<&str>,
    view_id: Option<&str>,
    window: Option<NoteDataSourceViewWindowRequest>,
    people: impl AsyncFnOnce(Option<SpaceId>) -> Result<NotesPeopleIndex, String>,
) -> Result<NoteDataSourceBoardViewDto, String> {
    data_sources::layouts::board::data_source_board_view_window(
        pool,
        data_source_id,
        database_id,
        view_id,
        people_property::named_window(pool, data_source_id, window, people).await?,
    )
    .await
}

/// Reads a window of the gallery layout of a view.
pub async fn data_source_gallery_view(
    pool: &SqlitePool,
    data_source_id: &str,
    database_id: Option<&str>,
    view_id: Option<&str>,
    window: Option<NoteDataSourceViewWindowRequest>,
    people: impl AsyncFnOnce(Option<SpaceId>) -> Result<NotesPeopleIndex, String>,
) -> Result<NoteDataSourceGalleryViewDto, String> {
    data_sources::layouts::gallery::data_source_gallery_view_window(
        pool,
        data_source_id,
        database_id,
        view_id,
        people_property::named_window(pool, data_source_id, window, people).await?,
    )
    .await
}

/// Reads a window of the list layout of a view.
pub async fn data_source_list_view(
    pool: &SqlitePool,
    data_source_id: &str,
    database_id: Option<&str>,
    view_id: Option<&str>,
    window: Option<NoteDataSourceViewWindowRequest>,
    people: impl AsyncFnOnce(Option<SpaceId>) -> Result<NotesPeopleIndex, String>,
) -> Result<NoteDataSourceListViewDto, String> {
    data_sources::layouts::list::data_source_list_view_window(
        pool,
        data_source_id,
        database_id,
        view_id,
        people_property::named_window(pool, data_source_id, window, people).await?,
    )
    .await
}

/// Reads a window of the calendar layout of a view.
pub async fn data_source_calendar_view(
    pool: &SqlitePool,
    data_source_id: &str,
    database_id: Option<&str>,
    view_id: Option<&str>,
    window: Option<NoteDataSourceViewWindowRequest>,
    people: impl AsyncFnOnce(Option<SpaceId>) -> Result<NotesPeopleIndex, String>,
) -> Result<NoteDataSourceCalendarViewDto, String> {
    data_sources::layouts::calendar::data_source_calendar_view_window(
        pool,
        data_source_id,
        database_id,
        view_id,
        people_property::named_window(pool, data_source_id, window, people).await?,
    )
    .await
}

/// Reads a window of the timeline layout of a view.
pub async fn data_source_timeline_view(
    pool: &SqlitePool,
    data_source_id: &str,
    database_id: Option<&str>,
    view_id: Option<&str>,
    window: Option<NoteDataSourceViewWindowRequest>,
    people: impl AsyncFnOnce(Option<SpaceId>) -> Result<NotesPeopleIndex, String>,
) -> Result<NoteDataSourceTimelineViewDto, String> {
    data_sources::layouts::timeline::data_source_timeline_view_window(
        pool,
        data_source_id,
        database_id,
        view_id,
        people_property::named_window(pool, data_source_id, window, people).await?,
    )
    .await
}
