//! Writes of custom fields, their options, and their values.

use crate::custom_fields;
use crate::guard;
use crate::models::*;
use crate::shared_writes::SharedWrite;
use ganbaru_sync::manifest::vault::projects::{
    CHANGE_EVENTS_TABLE, FIELDS_TABLE, OPTIONS_TABLE, VALUES_TABLE,
};
use sqlx::SqlitePool;

/// Adds a custom field to a project.
pub async fn create_custom_field(
    pool: &SqlitePool,
    field: ProjectCustomFieldCreate,
) -> Result<ProjectsMutationRows, String> {
    guard::require_request(pool, &field).await?;
    custom_fields::create_custom_field(pool, field).await
}

/// Changes a custom field.
pub async fn update_custom_field(
    pool: &SqlitePool,
    field: ProjectCustomFieldUpdate,
) -> Result<ProjectsMutationRows, String> {
    guard::require_request(pool, &field).await?;
    custom_fields::update_custom_field(pool, field).await
}

/// Deletes a custom field with its values and their history.
pub async fn delete_custom_field(
    pool: &SqlitePool,
    field_id: String,
) -> Result<ProjectsMutationRows, String> {
    guard::require(
        pool,
        &[
            SharedWrite::row(FIELDS_TABLE, &field_id),
            SharedWrite::under(VALUES_TABLE, FIELDS_TABLE, &field_id),
            SharedWrite::under(CHANGE_EVENTS_TABLE, FIELDS_TABLE, &field_id),
        ],
    )
    .await?;
    custom_fields::delete_custom_field(pool, field_id).await
}

/// Adds an option to a custom field.
pub async fn create_custom_field_option(
    pool: &SqlitePool,
    option: ProjectCustomFieldOptionCreate,
) -> Result<ProjectsMutationRows, String> {
    guard::require_request(pool, &option).await?;
    custom_fields::create_custom_field_option(pool, option).await
}

/// Changes an option of a custom field.
pub async fn update_custom_field_option(
    pool: &SqlitePool,
    option: ProjectCustomFieldOptionUpdate,
) -> Result<ProjectsMutationRows, String> {
    guard::require_request(pool, &option).await?;
    custom_fields::update_custom_field_option(pool, option).await
}

/// Deletes an option of a custom field with the values that name it.
pub async fn delete_custom_field_option(
    pool: &SqlitePool,
    option_id: String,
) -> Result<ProjectsMutationRows, String> {
    guard::require(
        pool,
        &[
            SharedWrite::row(OPTIONS_TABLE, &option_id),
            SharedWrite::under(VALUES_TABLE, OPTIONS_TABLE, &option_id),
            SharedWrite::under(CHANGE_EVENTS_TABLE, OPTIONS_TABLE, &option_id),
        ],
    )
    .await?;
    custom_fields::delete_custom_field_option(pool, option_id).await
}

/// Sets a task's value for a custom field. A person field may name only people who hold access
/// to the task's project and agents it can use, see [`guard::require_all_assignable`], apart
/// from entries it already names, so a former member or a removed agent stays until taken off.
pub async fn update_custom_field_value(
    pool: &SqlitePool,
    value: ProjectCustomFieldValueUpdate,
) -> Result<ProjectsMutationRows, String> {
    guard::require_request(pool, &value).await?;
    let added = custom_fields::added_person_entry_ids(pool, &value).await?;
    let added = added.iter().map(String::as_str).collect::<Vec<_>>();
    guard::require_all_assignable(pool, value.task_id(), &added).await?;
    custom_fields::update_custom_field_value(pool, value).await
}
