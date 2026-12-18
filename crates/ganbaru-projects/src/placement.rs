//! Personal placement of projects in the sidebar.
//!
//! A project row carries only what everyone shares. Where a person puts it (group, order, hidden, pinned) lives in
//! that person's own `collaboration_placements` row, keyed by the project id, so arranging a shared project never reaches
//! another person. A project with no placement row sits outside every group, visible, unpinned, and after every
//! placed sibling; the first arrangement writes the row.

use sqlx::SqliteConnection;

use crate::order::{OrderGroup, OrderPlacement};

/// The columns of one project row as the interface reads it: the shared columns of `projects` joined with the
/// caller's placement. `status` folds the shared archived flag and the personal hidden flag into the one
/// lifecycle name the interface shows.
pub(crate) const PROJECT_ROW_SELECT: &str = "SELECT p.id, pl.group_id AS group_id, p.name, p.color, p.image_path, \
    p.image_center_x, p.image_center_y, p.image_zoom, p.image_enabled, p.icon_name, p.icon_enabled, \
    COALESCE(pl.order_key, '') AS order_key, pl.id IS NOT NULL AS placed, \
    CASE WHEN p.status = 'archived' THEN 'archived' \
         WHEN COALESCE(pl.hidden, 0) = 1 THEN 'hidden' \
         ELSE 'active' END AS status, \
    p.default_event_name, p.default_event_time_mode, p.default_event_duration_minutes, \
    p.default_pomodoro_mode, p.default_pomodoro_preset_key, p.default_pomodoro_focus_minutes, \
    p.default_pomodoro_short_break_minutes, p.default_pomodoro_long_break_minutes, \
    p.default_pomodoro_long_break_after_focus_count, p.default_idle_settings_source, \
    p.default_idle_pause_enabled, p.default_idle_threshold_minutes, p.focus_playlist_id, \
    p.break_playlist_id, p.work_environment_id, p.blocker_ruleset_id, p.notes_default_open_mode, \
    p.notes_history_retention_days, p.created_at, p.updated_at \
    FROM projects p LEFT JOIN collaboration_placements pl ON pl.id = p.id";

/// Sorts projects by group (none first), then by order, with unplaced projects after the placed ones.
pub(crate) const PROJECT_ROW_ORDER: &str =
    "ORDER BY pl.group_id ASC, pl.order_key IS NULL, pl.order_key ASC, p.id ASC";

/// The sibling order of the placed roots in `group_id`, or of the placed roots outside every group, restricted to
/// roots that are still projects.
pub(crate) fn project_order(group_id: Option<&str>) -> OrderGroup<'_> {
    OrderGroup::new("collaboration_placements", "order_key")
        .filter("group_id", group_id)
        .alive_in("projects")
}

/// Gives every project that has no placement row one, outside every group and after the placed siblings, in id
/// order, so a command that orders the group sees every sibling.
pub(crate) async fn materialize_missing(conn: &mut SqliteConnection) -> Result<(), String> {
    let missing: Vec<String> = sqlx::query_scalar(
        "SELECT p.id FROM projects p
         WHERE NOT EXISTS (SELECT 1 FROM collaboration_placements WHERE id = p.id)
         ORDER BY p.id",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|e| format!("load projects without placement: {e}"))?;
    for id in missing {
        let key = project_order(None)
            .place(conn, &id, &OrderPlacement::End)
            .await?;
        insert_placement(conn, &id, None, key.as_str()).await?;
    }
    Ok(())
}

/// Inserts the placement row of `id`.
pub(crate) async fn insert_placement(
    conn: &mut SqliteConnection,
    id: &str,
    group_id: Option<&str>,
    order_key: &str,
) -> Result<(), String> {
    sqlx::query(
        "INSERT INTO collaboration_placements (id, group_id, order_key, created_at, updated_at)
         VALUES (?, ?, ?, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
         ON CONFLICT (id) DO UPDATE SET
             group_id = excluded.group_id,
             order_key = excluded.order_key,
             updated_at = excluded.updated_at",
    )
    .bind(id)
    .bind(group_id)
    .bind(order_key)
    .execute(conn)
    .await
    .map_err(|e| format!("write project placement: {e}"))?;
    Ok(())
}

/// The current placement of `id` as `(group, order key)`, or `None` when the person never arranged it.
pub(crate) async fn load_placement(
    conn: &mut SqliteConnection,
    id: &str,
) -> Result<Option<(Option<String>, String)>, String> {
    sqlx::query_as("SELECT group_id, order_key FROM collaboration_placements WHERE id = ?")
        .bind(id)
        .fetch_optional(conn)
        .await
        .map_err(|e| format!("load project placement: {e}"))
}

/// Sets whether the person hides `id`, creating the placement row at the end of the ungrouped siblings when none
/// exists.
pub(crate) async fn set_hidden(
    conn: &mut SqliteConnection,
    id: &str,
    hidden: bool,
) -> Result<(), String> {
    if load_placement(conn, id).await?.is_none() {
        materialize_missing(conn).await?;
    }
    sqlx::query(
        "UPDATE collaboration_placements
         SET hidden = ?, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         WHERE id = ? AND hidden <> ?",
    )
    .bind(i64::from(hidden))
    .bind(id)
    .bind(i64::from(hidden))
    .execute(conn)
    .await
    .map_err(|e| format!("write project visibility: {e}"))?;
    Ok(())
}
