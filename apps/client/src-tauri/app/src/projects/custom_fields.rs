use ganbaru_projects::custom_fields;
use ganbaru_projects::shared_writes::SharedWrite;
use ganbaru_projects::{
    ProjectCustomFieldCreate, ProjectCustomFieldOptionCreate, ProjectCustomFieldOptionUpdate,
    ProjectCustomFieldUpdate, ProjectCustomFieldValueUpdate, ProjectsMutationRows,
};
use ganbaru_sync::manifest::vault::projects::{
    CHANGE_EVENTS_TABLE, FIELDS_TABLE, OPTIONS_TABLE, VALUES_TABLE,
};
use tauri::{AppHandle, Runtime};

use super::guard;
use crate::db::connect_sqlite;

#[tauri::command]
pub async fn projects_create_custom_field<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    field: ProjectCustomFieldCreate,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app, db_url).await?;
    guard::require_request(&pool, &field).await?;
    custom_fields::create_custom_field(&pool, field).await
}

#[tauri::command]
pub async fn projects_update_custom_field<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    field: ProjectCustomFieldUpdate,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app, db_url).await?;
    guard::require_request(&pool, &field).await?;
    custom_fields::update_custom_field(&pool, field).await
}

#[tauri::command]
pub async fn projects_delete_custom_field<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    field_id: String,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app, db_url).await?;
    guard::require(
        &pool,
        &[
            SharedWrite::row(FIELDS_TABLE, &field_id),
            SharedWrite::under(VALUES_TABLE, FIELDS_TABLE, &field_id),
            SharedWrite::under(CHANGE_EVENTS_TABLE, FIELDS_TABLE, &field_id),
        ],
    )
    .await?;
    custom_fields::delete_custom_field(&pool, field_id).await
}

#[tauri::command]
pub async fn projects_create_custom_field_option<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    option: ProjectCustomFieldOptionCreate,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app, db_url).await?;
    guard::require_request(&pool, &option).await?;
    custom_fields::create_custom_field_option(&pool, option).await
}

#[tauri::command]
pub async fn projects_update_custom_field_option<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    option: ProjectCustomFieldOptionUpdate,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app, db_url).await?;
    guard::require_request(&pool, &option).await?;
    custom_fields::update_custom_field_option(&pool, option).await
}

#[tauri::command]
pub async fn projects_delete_custom_field_option<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    option_id: String,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app, db_url).await?;
    guard::require(
        &pool,
        &[
            SharedWrite::row(OPTIONS_TABLE, &option_id),
            SharedWrite::under(VALUES_TABLE, OPTIONS_TABLE, &option_id),
            SharedWrite::under(CHANGE_EVENTS_TABLE, OPTIONS_TABLE, &option_id),
        ],
    )
    .await?;
    custom_fields::delete_custom_field_option(&pool, option_id).await
}

#[tauri::command]
pub async fn projects_update_custom_field_value<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    value: ProjectCustomFieldValueUpdate,
) -> Result<ProjectsMutationRows, String> {
    let pool = connect_sqlite(app, db_url).await?;
    guard::require_request(&pool, &value).await?;
    custom_fields::update_custom_field_value(&pool, value).await
}
