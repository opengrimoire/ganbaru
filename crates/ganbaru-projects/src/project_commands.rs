use sqlx::{SqliteConnection, SqlitePool};
use std::path::Path;

use super::defaults::insert_default_project_graph;
use super::managed_folders::insert_managed_working_folder;
use super::models::{
    ProjectCreate, ProjectMutationRemoval, ProjectPriorityRow, ProjectSectionRow, ProjectStatusRow,
    ProjectUpdate, ProjectsMutationRows,
};
use super::mutations::{
    normalized_optional_identifier, normalized_optional_text, project_mutation,
};
use super::validation::{
    require_non_empty, validate_enum, validate_project_create, validate_project_update,
};
use super::views::load_project_views;
use crate::icons::stored_image_byte_size;
use crate::order::OrderPlacement;
use crate::placement::{insert_placement, load_placement, materialize_missing, project_order};

const NOTES_PAGE_OPEN_MODES: &[&str] = &["center", "side", "full"];
const NOTES_HISTORY_RETENTION_DAYS: &[i64] = &[0, 7, 30, 90, 180, 365];

/// Message prefix of the error a project name another project of the same group already uses
/// gets, so callers can tell it apart from other refusals.
pub const PROJECT_NAME_TAKEN_PREFIX: &str = "Project name taken:";

/// Refuses `name` when another project of `group_id` already uses it, ignoring case and the
/// surrounding white space. Projects in different groups may share a name, and the projects
/// outside every group form one more scope of their own.
async fn require_free_project_name(
    conn: &mut SqliteConnection,
    group_id: Option<&str>,
    project_id: &str,
    name: &str,
) -> Result<(), String> {
    let key = project_name_key(name);
    let names: Vec<String> = sqlx::query_scalar(
        "SELECT p.name FROM projects p LEFT JOIN collaboration_placements pl ON pl.id = p.id
         WHERE pl.group_id IS ? AND p.id <> ?",
    )
    .bind(group_id)
    .bind(project_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(|e| format!("load project names: {e}"))?;
    if names.iter().any(|other| project_name_key(other) == key) {
        return Err(format!(
            "{PROJECT_NAME_TAKEN_PREFIX} another project in this group is already named {:?}",
            name.trim()
        ));
    }
    Ok(())
}

/// The key two project names collide under within a group.
fn project_name_key(name: &str) -> String {
    name.trim().to_lowercase()
}

/// Creates a project with its default rows, its managed working folder under `vault_root`, and
/// that folder as its stored primary folder. The managed folder is named after the project. An image file under
/// `vault_root` is sized.
///
/// # Errors
///
/// Returns a message starting with [`PROJECT_NAME_TAKEN_PREFIX`] when another project of the
/// group already uses the name, and other messages when the project cannot be stored.
pub async fn create_project(
    pool: &SqlitePool,
    vault_root: &Path,
    project: ProjectCreate,
) -> Result<ProjectsMutationRows, String> {
    validate_project_create(&project)?;
    let mut tx = pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|e| format!("begin: {e}"))?;
    let group_id = project.group_id.as_deref();
    require_free_project_name(&mut tx, group_id, &project.id, &project.name).await?;
    materialize_missing(&mut tx).await?;
    let order_key = project_order(group_id)
        .place(&mut tx, &project.id, &project.placement)
        .await?;
    let image_byte_size =
        stored_image_byte_size(&mut tx, "projects", &project.id, vault_root, &project.image)
            .await?;
    sqlx::query(
        "INSERT INTO projects (
            id, name, color,
            image_path, image_byte_size, image_center_x, image_center_y, image_zoom, image_enabled,
            icon_name, icon_enabled,
            default_event_name, default_event_time_mode,
            default_event_duration_minutes,
            default_pomodoro_mode, default_pomodoro_preset_key,
            default_pomodoro_focus_minutes, default_pomodoro_short_break_minutes,
            default_pomodoro_long_break_minutes, default_pomodoro_long_break_after_focus_count,
            default_idle_settings_source, default_idle_pause_enabled, default_idle_threshold_minutes
         )
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&project.id)
    .bind(project.name.trim())
    .bind(project.color)
    .bind(&project.image.path)
    .bind(image_byte_size)
    .bind(project.image.center_x)
    .bind(project.image.center_y)
    .bind(project.image.zoom)
    .bind(i64::from(project.image.enabled))
    .bind(&project.icon.name)
    .bind(i64::from(project.icon.enabled))
    .bind(normalized_optional_text(
        project.default_event_name.as_deref(),
    ))
    .bind(&project.default_event_time_mode)
    .bind(project.default_event_duration_minutes)
    .bind(&project.default_pomodoro_mode)
    .bind(&project.default_pomodoro_preset_key)
    .bind(project.default_pomodoro_focus_minutes)
    .bind(project.default_pomodoro_short_break_minutes)
    .bind(project.default_pomodoro_long_break_minutes)
    .bind(project.default_pomodoro_long_break_after_focus_count)
    .bind(&project.default_idle_settings_source)
    .bind(if project.default_idle_pause_enabled {
        1_i64
    } else {
        0_i64
    })
    .bind(project.default_idle_threshold_minutes)
    .execute(&mut *tx)
    .await
    .map_err(|e| format!("create project: {e}"))?;
    insert_placement(&mut tx, &project.id, group_id, order_key.as_str()).await?;

    let folder_name =
        insert_managed_working_folder(&mut tx, Some(vault_root), &project.id, project.name.trim())
            .await?;

    insert_default_project_graph(&mut tx, &project.id).await?;

    ganbaru_working_folders::resolve_managed_project_folder(vault_root, &folder_name)
        .map_err(|e| format!("create managed project working folder: {e}"))?;
    tx.commit().await.map_err(|e| format!("commit: {e}"))?;
    let mut mutation = project_mutation(pool, &project.id).await?;
    mutation.sections = sqlx::query_as::<_, ProjectSectionRow>(
        "SELECT * FROM project_sections WHERE project_id = ? ORDER BY order_key, id",
    )
    .bind(&project.id)
    .fetch_all(pool)
    .await
    .map_err(|e| format!("load created project sections: {e}"))?;
    mutation.statuses = sqlx::query_as::<_, ProjectStatusRow>(
        "SELECT * FROM project_statuses WHERE project_id = ? ORDER BY order_key, id",
    )
    .bind(&project.id)
    .fetch_all(pool)
    .await
    .map_err(|e| format!("load created project statuses: {e}"))?;
    mutation.priorities = sqlx::query_as::<_, ProjectPriorityRow>(
        "SELECT * FROM project_priorities WHERE project_id = ? ORDER BY order_key, id",
    )
    .bind(&project.id)
    .fetch_all(pool)
    .await
    .map_err(|e| format!("load created project priorities: {e}"))?;
    mutation.views = load_project_views(pool, &project.id).await?;
    Ok(mutation)
}

/// Updates a project. A project moved to another group goes to the end of that group unless a placement names a
/// sibling there; an image file under `vault_root` is sized. The managed working folder keeps its name when the project is renamed.
///
/// # Errors
///
/// Returns a message starting with [`PROJECT_NAME_TAKEN_PREFIX`] when a rename or move would give
/// the project the name of another project in its group. Names that already collide, such as two
/// projects named alike on different devices before they synced, may still be edited otherwise.
pub async fn update_project(
    pool: &SqlitePool,
    vault_root: &Path,
    project: ProjectUpdate,
) -> Result<ProjectsMutationRows, String> {
    validate_project_update(&project)?;
    let group_id = project.group_id.as_deref();
    let name = project.name.trim();
    let mut transaction = pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|e| format!("begin project update: {e}"))?;
    let image_byte_size = stored_image_byte_size(
        &mut transaction,
        "projects",
        &project.id,
        vault_root,
        &project.image,
    )
    .await?;
    let current_name: Option<String> = sqlx::query_scalar("SELECT name FROM projects WHERE id = ?")
        .bind(&project.id)
        .fetch_optional(&mut *transaction)
        .await
        .map_err(|e| format!("load project: {e}"))?;
    let Some(current_name) = current_name else {
        return Err("project not found".to_string());
    };
    materialize_missing(&mut transaction).await?;
    let (current_group_id, current_order_key) = load_placement(&mut transaction, &project.id)
        .await?
        .ok_or_else(|| "project placement not found".to_string())?;
    let same_group = current_group_id.as_deref() == group_id;
    if !same_group || project_name_key(&current_name) != project_name_key(name) {
        require_free_project_name(&mut transaction, group_id, &project.id, name).await?;
    }
    let placement = match (&project.placement, same_group) {
        (Some(placement), _) => Some(placement.clone()),
        (None, true) => None,
        (None, false) => Some(OrderPlacement::End),
    };
    let order_key = match placement {
        Some(placement) => project_order(group_id)
            .place(&mut transaction, &project.id, &placement)
            .await?
            .into_string(),
        None => current_order_key.clone(),
    };
    let result = sqlx::query(
        "UPDATE projects
         SET name = ?,
             color = ?,
             image_path = ?,
             image_byte_size = ?,
             image_center_x = ?,
             image_center_y = ?,
             image_zoom = ?,
             image_enabled = ?,
             icon_name = ?,
             icon_enabled = ?,
             default_event_name = ?,
             default_event_time_mode = ?,
             default_event_duration_minutes = ?,
             default_pomodoro_mode = ?,
             default_pomodoro_preset_key = ?,
             default_pomodoro_focus_minutes = ?,
             default_pomodoro_short_break_minutes = ?,
             default_pomodoro_long_break_minutes = ?,
             default_pomodoro_long_break_after_focus_count = ?,
             default_idle_settings_source = ?,
             default_idle_pause_enabled = ?,
             default_idle_threshold_minutes = ?,
             focus_playlist_id = ?,
             break_playlist_id = ?,
             work_environment_id = ?,
             blocker_ruleset_id = ?,
             updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         WHERE id = ?",
    )
    .bind(name)
    .bind(project.color)
    .bind(&project.image.path)
    .bind(image_byte_size)
    .bind(project.image.center_x)
    .bind(project.image.center_y)
    .bind(project.image.zoom)
    .bind(i64::from(project.image.enabled))
    .bind(&project.icon.name)
    .bind(i64::from(project.icon.enabled))
    .bind(normalized_optional_text(
        project.default_event_name.as_deref(),
    ))
    .bind(&project.default_event_time_mode)
    .bind(project.default_event_duration_minutes)
    .bind(&project.default_pomodoro_mode)
    .bind(&project.default_pomodoro_preset_key)
    .bind(project.default_pomodoro_focus_minutes)
    .bind(project.default_pomodoro_short_break_minutes)
    .bind(project.default_pomodoro_long_break_minutes)
    .bind(project.default_pomodoro_long_break_after_focus_count)
    .bind(&project.default_idle_settings_source)
    .bind(if project.default_idle_pause_enabled {
        1_i64
    } else {
        0_i64
    })
    .bind(project.default_idle_threshold_minutes)
    .bind(normalized_optional_identifier(
        project.focus_playlist_id.as_deref(),
    ))
    .bind(normalized_optional_identifier(
        project.break_playlist_id.as_deref(),
    ))
    .bind(normalized_optional_identifier(
        project.work_environment_id.as_deref(),
    ))
    .bind(normalized_optional_identifier(
        project.blocker_ruleset_id.as_deref(),
    ))
    .bind(&project.id)
    .execute(&mut *transaction)
    .await
    .map_err(|e| format!("update project: {e}"))?;
    if result.rows_affected() == 0 {
        return Err("project not found".to_string());
    }
    if group_id != current_group_id.as_deref() || order_key != current_order_key {
        insert_placement(&mut transaction, &project.id, group_id, &order_key).await?;
    }
    if let (Some(assignments), Some(updated_at)) = (
        project.music_assignments,
        project.music_assignments_updated_at,
    ) {
        ganbaru_music::assignments::replace_assignments_in_transaction(
            &mut transaction,
            ganbaru_music::assignments::MusicAssignmentOwnerKind::ProjectDefault,
            &project.id,
            assignments,
            updated_at,
        )
        .await
        .map_err(|error| error.to_string())?;
    }
    transaction
        .commit()
        .await
        .map_err(|e| format!("commit project update: {e}"))?;
    project_mutation(pool, &project.id).await
}

pub async fn update_notes_settings(
    pool: &SqlitePool,
    project_id: String,
    notes_default_open_mode: Option<String>,
    notes_history_retention_days: Option<i64>,
) -> Result<ProjectsMutationRows, String> {
    let project_id = project_id.trim();
    require_non_empty(project_id, "project_id")?;
    if let Some(value) = notes_default_open_mode.as_deref() {
        validate_enum(value, "notes_default_open_mode", NOTES_PAGE_OPEN_MODES)?;
    }
    if let Some(days) = notes_history_retention_days {
        if !NOTES_HISTORY_RETENTION_DAYS.contains(&days) {
            return Err(
                "notes_history_retention_days must be 0, 7, 30, 90, 180, 365, or null".to_string(),
            );
        }
    }
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| format!("begin project Notes settings update: {e}"))?;
    let result = sqlx::query(
        "UPDATE projects
         SET notes_default_open_mode = ?,
             notes_history_retention_days = ?,
             updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         WHERE id = ?",
    )
    .bind(notes_default_open_mode)
    .bind(notes_history_retention_days)
    .bind(project_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| format!("update project Notes settings: {e}"))?;
    if result.rows_affected() == 0 {
        return Err("project not found".to_string());
    }
    tx.commit()
        .await
        .map_err(|e| format!("commit project Notes settings update: {e}"))?;
    project_mutation(pool, project_id).await
}

/// Deletes a project. Cascading foreign keys remove its tasks, structure, working folders, Notes
/// pages, and Chat rows, while its Calendar events stay without a project. Files those rows
/// name, including the managed working folder, are left to the caller.
///
/// # Errors
///
/// Reports a project that does not exist.
pub async fn delete_project(
    pool: &SqlitePool,
    project_id: String,
) -> Result<ProjectsMutationRows, String> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| format!("begin project delete: {e}"))?;
    let mutation = delete_project_tx(&mut tx, &project_id).await?;
    tx.commit()
        .await
        .map_err(|e| format!("commit project delete: {e}"))?;
    Ok(mutation)
}

/// [`delete_project`] inside the caller's transaction.
///
/// # Errors
///
/// Reports a project that does not exist.
pub async fn delete_project_tx(
    conn: &mut SqliteConnection,
    project_id: &str,
) -> Result<ProjectsMutationRows, String> {
    let project_id = project_id.trim();
    require_non_empty(project_id, "project_id")?;
    let result = sqlx::query("DELETE FROM projects WHERE id = ?")
        .bind(project_id)
        .execute(&mut *conn)
        .await
        .map_err(|e| format!("delete project: {e}"))?;
    if result.rows_affected() == 0 {
        return Err("project not found".to_string());
    }
    let mut mutation = ProjectsMutationRows::default();
    mutation.removals.push(ProjectMutationRemoval::Project {
        id: project_id.to_string(),
    });
    Ok(mutation)
}
