//! Whether a project, or the project of a task, is shared.
//!
//! A project roots its own space once a share records it in `sync_scopes`. A root still binding
//! counts as shared, since its rows move to the space when the bind applies. Stop sharing keeps
//! the space and its scope, so a project that was ever shared stays shared here: a later share
//! admits people to the space history, which must not hold planning written in between.
//!
//! Scheduling a task on the Calendar is each person's own planning: on a shared project it writes
//! only personal rows (the event and the task to event link), never the task's dates or its
//! activity, which every member of the space reads. For the same reason the personal links never
//! protect a shared task from a dependency cascade.

use std::collections::HashMap;

use sqlx::{Connection, SqliteConnection};

use crate::agents::AgentCarry;

/// Whether project `project_id` roots a shared space, binding or bound. A missing project reads
/// as not shared, so the caller's own lookup reports it.
///
/// # Errors
///
/// Returns a message when the scope read fails.
pub(crate) async fn project_is_shared(
    conn: &mut SqliteConnection,
    project_id: &str,
) -> Result<bool, String> {
    sqlx::query_scalar(
        "SELECT EXISTS(
             SELECT 1 FROM sync_scopes WHERE scope_kind = 'project' AND root_key = ?)",
    )
    .bind(project_id)
    .fetch_one(conn)
    .await
    .map_err(|e| format!("load project space: {e}"))
}

/// Whether the project of task `task_id` roots a shared space, binding or bound. A missing task
/// reads as not shared, so the caller's own lookup reports it.
///
/// # Errors
///
/// Returns a message when the task or scope read fails.
pub(crate) async fn task_project_is_shared(
    conn: &mut SqliteConnection,
    task_id: &str,
) -> Result<bool, String> {
    let project_id: Option<String> =
        sqlx::query_scalar("SELECT project_id FROM project_tasks WHERE id = ?")
            .bind(task_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(|e| format!("load project task space: {e}"))?;
    match project_id {
        Some(project_id) => project_is_shared(conn, &project_id).await,
        None => Ok(false),
    }
}

/// Deletes the task activity that names Calendar events in project `project_id`: the `scheduled`
/// and `event_unlinked` rows a personal project records when a task is linked to or unlinked from
/// an event. Sharing a project calls it before the share and again once the space is founded, so
/// the space baseline never restates a person's event ids. Deleting is safe in either order
/// against the bind: a row deleted before the bind is never restated, and a device of the
/// founder deleting a restated row seals the deletion at once. Returns the number of rows
/// deleted.
///
/// The dates a scheduled task took on a personal project stay: they are the task's own visible
/// planning fields, which the person edits like any other date before or after the share.
///
/// # Errors
///
/// Returns a message when the delete fails.
pub async fn forget_event_activity(
    conn: &mut SqliteConnection,
    project_id: &str,
) -> Result<u64, String> {
    sqlx::query(
        "DELETE FROM project_task_change_events
         WHERE event_type IN ('scheduled', 'event_unlinked')
           AND field_name = 'event_id'
           AND task_id IN (SELECT id FROM project_tasks WHERE project_id = ?)",
    )
    .bind(project_id)
    .execute(conn)
    .await
    .map(|done| done.rows_affected())
    .map_err(|e| format!("forget project event activity: {e}"))
}

/// Records the person with contact id `person_id` as the actor of every task change event in
/// project `project_id` that names no actor, or names that person under a key that does not
/// commit to them, under a key that does, and returns the number of rows adopted. Sharing a
/// project calls it before the share is asked.
///
/// A history row names no actor when it was written before the vault had a person identity. A
/// project outside every shared space holds only its own person's writes, so the sharer is the
/// author of such a row. Without this the space baseline could not restate the row, since a
/// shared space accepts a history row only from the person its actor and its key name, and the
/// whole share would be refused. History rows are immutable, so each row is deleted and
/// inserted again, keeping its values, its time, and its rowid. The new key derives from the
/// old one, see [`crate::keys::adopted_change_event_key`], so devices of the person that adopt
/// the same row before they exchange converge on one row.
///
/// # Errors
///
/// Returns a message when `person_id` is not a person id or a read or write fails; no row is
/// adopted then.
pub async fn adopt_unattributed_activity(
    conn: &mut SqliteConnection,
    project_id: &str,
    person_id: &str,
) -> Result<u64, String> {
    let person_id = crate::person::validate_person_id(person_id, "person_id")?;
    let mut tx = conn
        .begin()
        .await
        .map_err(|e| format!("begin adopting project activity: {e}"))?;
    let rows: Vec<UnattributedEvent> = sqlx::query_as(
        "SELECT rowid, id, task_id, event_type, field_name, old_value, new_value, reason,
                actor_person_id, occurred_at
         FROM project_task_change_events
         WHERE (actor_person_id IS NULL OR actor_person_id = ?)
           AND task_id IN (SELECT id FROM project_tasks WHERE project_id = ?)
         ORDER BY rowid",
    )
    .bind(person_id)
    .bind(project_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| format!("load unattributed project activity: {e}"))?;
    let rows: Vec<UnattributedEvent> = rows
        .into_iter()
        .filter(|row| {
            row.actor_person_id.is_none()
                || !ganbaru_sync_contracts::key_commits_to(&row.id, person_id)
        })
        .collect();
    for row in &rows {
        let key = crate::keys::adopted_change_event_key(person_id, &row.id)?;
        sqlx::query("DELETE FROM project_task_change_events WHERE rowid = ?")
            .bind(row.rowid)
            .execute(&mut *tx)
            .await
            .map_err(|e| format!("delete unattributed project activity: {e}"))?;
        sqlx::query(
            "INSERT INTO project_task_change_events
                 (rowid, id, task_id, event_type, field_name, old_value, new_value, reason,
                  actor_person_id, occurred_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(row.rowid)
        .bind(&key)
        .bind(&row.task_id)
        .bind(&row.event_type)
        .bind(&row.field_name)
        .bind(&row.old_value)
        .bind(&row.new_value)
        .bind(&row.reason)
        .bind(person_id)
        .bind(&row.occurred_at)
        .execute(&mut *tx)
        .await
        .map_err(|e| format!("insert adopted project activity {}: {e}", row.id))?;
    }
    tx.commit()
        .await
        .map_err(|e| format!("commit adopted project activity: {e}"))?;
    Ok(rows.len() as u64)
}

/// Carries the Chat agents of project `project_id` into the space a share founds, and returns how
/// many task people and person value entries it took off. Sharing a project calls it before the
/// share is asked, once person `sharer` has chosen which of their own agents to publish.
///
/// A personal project names the person's own agents, which no other member can resolve; a space
/// accepts only people and agents published into it, so the baseline would restate rows every
/// member's replica refuses. Each local agent in `published` is renamed, on the roster, the task
/// people, and the person values, to the id under which `sharer` publishes it, so the project
/// keeps naming it; the caller publishes those agents into the space before its baseline is
/// sealed. Agents already published into a space stay. Every other agent is taken off: each
/// task person and person value entry removed is recorded in the task's history and counted,
/// and the roster drops the agent without counting it. Roster rows left without a person who
/// added them record `sharer`. The whole carry is one transaction.
///
/// # Errors
///
/// Returns a message when `sharer` is not a person id, an agent in `published` has no published
/// id, or a read or write fails; nothing changes then.
pub async fn carry_agents_into_space(
    conn: &mut SqliteConnection,
    project_id: &str,
    sharer: &str,
    published: &[String],
) -> Result<u64, String> {
    let sharer = crate::person::validate_person_id(sharer, "sharer")?;
    let renamed = published
        .iter()
        .map(|local| {
            ganbaru_sync_contracts::chat_agents::published_agent_key(sharer, local)
                .map(|published| (local.as_str(), published))
                .ok_or_else(|| format!("agent {local} has no published id"))
        })
        .collect::<Result<HashMap<&str, String>, String>>()?;
    let carry = |agent_id: &str| {
        if ganbaru_sync_contracts::chat_agents::published_agent_owner(agent_id).is_some() {
            AgentCarry::Keep
        } else if let Some(published) = renamed.get(agent_id) {
            AgentCarry::Publish(published.clone())
        } else {
            AgentCarry::Drop
        }
    };
    let mut tx = conn
        .begin()
        .await
        .map_err(|e| format!("begin carrying project agents: {e}"))?;
    let task_people = crate::task_people::carry_task_agents(&mut tx, project_id, carry).await?;
    let field_entries =
        crate::custom_fields::carry_person_field_agents(&mut tx, project_id, carry).await?;
    crate::agents::carry_project_agents(&mut tx, project_id, sharer, carry).await?;
    tx.commit()
        .await
        .map_err(|e| format!("commit carrying project agents: {e}"))?;
    Ok(task_people + field_entries)
}

/// A task change event [`adopt_unattributed_activity`] may adopt.
#[derive(sqlx::FromRow)]
struct UnattributedEvent {
    rowid: i64,
    id: String,
    task_id: String,
    event_type: String,
    field_name: Option<String>,
    old_value: Option<String>,
    new_value: Option<String>,
    reason: Option<String>,
    actor_person_id: Option<String>,
    occurred_at: String,
}
