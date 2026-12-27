//! Event defaults of project groups and of events outside every project. A project keeps its own
//! defaults on its row; these two owners share one table, and a missing row means no defaults.

use ganbaru_music::assignments::{MusicAssignmentOwnerKind, replace_assignments_in_transaction};
use ganbaru_sync::manifest::vault::projects::NO_PROJECT_DEFAULTS_KEY;
use sqlx::{Sqlite, SqlitePool, Transaction};

use super::models::{EventDefaultsRow, EventDefaultsSave, ProjectsMutationRows};
use super::validation::validate_event_defaults_save;

/// Loads the defaults of every existing group and of events without a project. A row whose group
/// is gone, which a concurrent deletion on another device can leave, is skipped.
pub(super) async fn load_event_defaults(
    pool: &SqlitePool,
) -> Result<Vec<EventDefaultsRow>, String> {
    sqlx::query_as::<_, EventDefaultsRow>(
        "SELECT * FROM event_defaults
         WHERE id = ? OR EXISTS (SELECT 1 FROM project_groups WHERE id = event_defaults.id)
         ORDER BY id",
    )
    .bind(NO_PROJECT_DEFAULTS_KEY)
    .fetch_all(pool)
    .await
    .map_err(|error| format!("load event defaults: {error}"))
}

/// Saves the defaults of one owner with its music. Without a group the defaults apply to events
/// without a project.
pub async fn save_event_defaults(
    pool: &SqlitePool,
    save: EventDefaultsSave,
) -> Result<ProjectsMutationRows, String> {
    validate_event_defaults_save(&save)?;
    let id = save.group_id.as_deref().unwrap_or(NO_PROJECT_DEFAULTS_KEY);
    let mut transaction = pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|error| format!("begin event defaults save: {error}"))?;
    if save.group_id.is_some() {
        let group_exists: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM project_groups WHERE id = ?)")
                .bind(id)
                .fetch_one(&mut *transaction)
                .await
                .map_err(|error| format!("load project group of event defaults: {error}"))?;
        if !group_exists {
            return Err("project group not found".to_string());
        }
    }
    let row = sqlx::query_as::<_, EventDefaultsRow>(
        "INSERT INTO event_defaults (
             id, default_event_name, default_event_time_mode, default_event_duration_minutes,
             default_pomodoro_mode, default_pomodoro_preset_key, default_pomodoro_focus_minutes,
             default_pomodoro_short_break_minutes, default_pomodoro_long_break_minutes,
             default_pomodoro_long_break_after_focus_count, default_idle_settings_source,
             default_idle_pause_enabled, default_idle_threshold_minutes)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (id) DO UPDATE SET
             default_event_name = excluded.default_event_name,
             default_event_time_mode = excluded.default_event_time_mode,
             default_event_duration_minutes = excluded.default_event_duration_minutes,
             default_pomodoro_mode = excluded.default_pomodoro_mode,
             default_pomodoro_preset_key = excluded.default_pomodoro_preset_key,
             default_pomodoro_focus_minutes = excluded.default_pomodoro_focus_minutes,
             default_pomodoro_short_break_minutes = excluded.default_pomodoro_short_break_minutes,
             default_pomodoro_long_break_minutes = excluded.default_pomodoro_long_break_minutes,
             default_pomodoro_long_break_after_focus_count =
                 excluded.default_pomodoro_long_break_after_focus_count,
             default_idle_settings_source = excluded.default_idle_settings_source,
             default_idle_pause_enabled = excluded.default_idle_pause_enabled,
             default_idle_threshold_minutes = excluded.default_idle_threshold_minutes,
             updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         RETURNING *",
    )
    .bind(id)
    .bind(&save.default_event_name)
    .bind(&save.default_event_time_mode)
    .bind(save.default_event_duration_minutes)
    .bind(&save.default_pomodoro_mode)
    .bind(&save.default_pomodoro_preset_key)
    .bind(save.default_pomodoro_focus_minutes)
    .bind(save.default_pomodoro_short_break_minutes)
    .bind(save.default_pomodoro_long_break_minutes)
    .bind(save.default_pomodoro_long_break_after_focus_count)
    .bind(&save.default_idle_settings_source)
    .bind(i64::from(save.default_idle_pause_enabled))
    .bind(save.default_idle_threshold_minutes)
    .fetch_one(&mut *transaction)
    .await
    .map_err(|error| format!("save event defaults: {error}"))?;
    if let (Some(assignments), Some(updated_at)) =
        (save.music_assignments, save.music_assignments_updated_at)
    {
        replace_assignments_in_transaction(
            &mut transaction,
            MusicAssignmentOwnerKind::EventDefault,
            id,
            assignments,
            updated_at,
        )
        .await
        .map_err(|error| error.to_string())?;
    }
    transaction
        .commit()
        .await
        .map_err(|error| format!("commit event defaults save: {error}"))?;
    Ok(ProjectsMutationRows {
        event_defaults: vec![row],
        ..ProjectsMutationRows::default()
    })
}

/// Removes the defaults and default music of a deleted group.
pub(super) async fn delete_group_event_defaults(
    transaction: &mut Transaction<'_, Sqlite>,
    group_id: &str,
) -> Result<(), String> {
    sqlx::query("DELETE FROM event_defaults WHERE id = ?")
        .bind(group_id)
        .execute(&mut **transaction)
        .await
        .map_err(|error| format!("delete event defaults of the project group: {error}"))?;
    sqlx::query(
        "DELETE FROM music_context_assignments WHERE owner_kind = 'event-default' AND owner_id = ?",
    )
    .bind(group_id)
    .execute(&mut **transaction)
    .await
    .map_err(|error| format!("delete default music of the project group: {error}"))?;
    Ok(())
}
