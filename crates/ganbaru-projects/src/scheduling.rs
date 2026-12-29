//! Canonical Project inputs and task-only writes for Calendar scheduling.

use serde::{Deserialize, Serialize};
use sqlx::{Sqlite, Transaction};
use std::collections::BTreeSet;

use super::ProjectTaskEventLinkCreate;
use super::history::insert_task_change_event;
use super::relationship_commands::link_task_event_with_project_assignment;
use super::space::task_project_is_shared;
use super::validation::PALETTE_SIZE;

pub const MAX_SCHEDULE_TASKS: usize = 1_000;
const MAX_SNAPSHOT_BYTES: i64 = 64 * 1024;
const MAX_TASK_BYTES: i64 = 8 * 1024;
/// Prefix of the portable preference rows that hold the event color a person chose for a project, keyed by
/// project id. A chosen color wins over the color of the project, which every person of the project shares.
const PERSONAL_EVENT_COLOR_KEY_PREFIX: &str = "calendar.eventColorByPlace.";
/// Prefix of the portable preference rows that say whether the events of a project take the default music of its
/// group, keyed by project id.
const GROUP_MUSIC_KEY_PREFIX: &str = "calendar.groupMusicByProject.";

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScheduleTaskSelection {
    pub id: String,
    pub revision: i64,
}

#[derive(Deserialize, Serialize)]
pub struct ScheduleDefaults {
    pub time_mode: String,
    pub color: Option<i64>,
    pub environment: Option<String>,
    pub playlist: Option<String>,
    pub pomodoro_mode: String,
    pub preset: Option<String>,
    pub focus: Option<i64>,
    pub short_break: Option<i64>,
    pub long_break: Option<i64>,
    pub cycle: Option<i64>,
    pub idle_source: String,
    pub idle_enabled: bool,
    pub idle_threshold: i64,
}

#[derive(Deserialize, Serialize)]
pub struct ScheduleTask {
    pub id: String,
    pub revision: i64,
    pub title: String,
    pub start_date: Option<String>,
    pub target_end_date: Option<String>,
    pub due_date: Option<String>,
}

#[derive(Serialize)]
pub struct ScheduleSnapshot {
    pub project_id: String,
    pub defaults: ScheduleDefaults,
    pub tasks: Vec<ScheduleTask>,
    pub music: Vec<ganbaru_music::assignments::MusicContextAssignmentDraft>,
}

/// Bound canonical selection reads independently of the Calendar command adapter.
pub fn validate_selection(
    project_id: &str,
    selected: &[ScheduleTaskSelection],
) -> Result<(), String> {
    let is_valid_id =
        |id: &str| !id.trim().is_empty() && id.len() <= 1_024 && !id.chars().any(char::is_control);
    let mut ids = BTreeSet::new();
    if selected.is_empty()
        || selected.len() > MAX_SCHEDULE_TASKS
        || !is_valid_id(project_id)
        || selected.iter().any(|task| {
            !is_valid_id(&task.id)
                || !(0..=9_007_199_254_740_991).contains(&task.revision)
                || !ids.insert(&task.id)
        })
    {
        return Err(
            "Task scheduling contains an invalid, repeated or excessive task selection".into(),
        );
    }
    Ok(())
}

/// Copy only scheduling inputs, with bounded returned bytes, in one read snapshot.
pub async fn read(
    tx: &mut Transaction<'_, Sqlite>,
    project_id: &str,
    selected: &[ScheduleTaskSelection],
) -> Result<ScheduleSnapshot, String> {
    validate_selection(project_id, selected)?;
    let defaults: Option<Option<String>> = sqlx::query_scalar(
        "SELECT CASE WHEN length(CAST(payload AS BLOB)) <= ?2 THEN payload END FROM
         (SELECT json_object('time_mode', default_event_time_mode,
          'color', COALESCE((SELECT CAST(value AS INTEGER) FROM vault_preferences
            WHERE key = ?3 || ?1 AND json_type(value) = 'integer' AND CAST(value AS INTEGER) BETWEEN 0 AND ?4), color),
          'environment', work_environment_id, 'playlist', focus_playlist_id,
          'pomodoro_mode', default_pomodoro_mode, 'preset', default_pomodoro_preset_key,
          'focus', default_pomodoro_focus_minutes, 'short_break', default_pomodoro_short_break_minutes,
          'long_break', default_pomodoro_long_break_minutes, 'cycle', default_pomodoro_long_break_after_focus_count,
          'idle_source', default_idle_settings_source, 'idle_enabled', json(CASE default_idle_pause_enabled WHEN 1 THEN 'true' ELSE 'false' END),
          'idle_threshold', default_idle_threshold_minutes) AS payload FROM projects WHERE id = ?1)",
    ).bind(project_id).bind(MAX_SNAPSHOT_BYTES).bind(PERSONAL_EVENT_COLOR_KEY_PREFIX).bind(PALETTE_SIZE - 1)
        .fetch_optional(&mut **tx).await
        .map_err(|error| format!("read scheduling project: {error}"))?;
    let defaults = serde_json::from_str(
        &defaults
            .ok_or("Scheduling project is missing")?
            .ok_or("Project scheduling defaults exceed their byte budget")?,
    )
    .map_err(|error| format!("decode scheduling defaults: {error}"))?;
    let ids = serde_json::to_string(&selected.iter().map(|task| &task.id).collect::<Vec<_>>())
        .map_err(|error| format!("encode scheduled task selection: {error}"))?;
    let rows: Vec<Option<String>> = sqlx::query_scalar(
        "SELECT CASE WHEN length(CAST(payload AS BLOB)) <= ?3 THEN payload END FROM
         (SELECT json_object('id', t.id, 'revision', t.revision, 'title', t.title,
          'start_date', t.start_date, 'target_end_date', t.target_end_date, 'due_date', t.due_date) AS payload,
          CAST(chosen.key AS INTEGER) AS ordinal
          FROM json_each(?1) chosen JOIN project_tasks t ON t.id = chosen.value
          WHERE t.project_id = ?2 AND t.archived_at IS NULL) ORDER BY ordinal",
    ).bind(ids).bind(project_id).bind(MAX_TASK_BYTES).fetch_all(&mut **tx).await
        .map_err(|error| format!("read scheduled tasks: {error}"))?;
    if rows.len() != selected.len() {
        return Err("A scheduled task is missing, archived or belongs to another project".into());
    }
    let tasks: Vec<ScheduleTask> = rows
        .into_iter()
        .map(|row| {
            serde_json::from_str(&row.ok_or("Scheduled task exceeds its byte budget")?)
                .map_err(|error| format!("decode scheduled task: {error}"))
        })
        .collect::<Result<_, _>>()?;
    if tasks
        .iter()
        .zip(selected)
        .any(|(task, expected)| task.id != expected.id || task.revision != expected.revision)
    {
        return Err("A scheduled task changed; refresh the selection before scheduling".into());
    }
    let (music_owner_kind, music_owner_id) = music_owner(tx, project_id).await?;
    let music: Vec<Option<String>> = sqlx::query_scalar(
        "SELECT CASE WHEN length(CAST(payload AS BLOB)) <= ?2 THEN payload END FROM
         (SELECT json_object('phase', phase, 'behavior', behavior, 'playlistId', playlist_id,
          'soundscapePresetId', soundscape_preset_id,
          'soundscapeBehavior', soundscape_behavior,
          'provenanceKind', 'copied-project', 'provenanceId', owner_id) AS payload
          FROM music_context_assignments WHERE owner_kind = ?3 AND owner_id = ?1
          ORDER BY phase LIMIT 4)",
    )
    .bind(&music_owner_id)
    .bind(MAX_SNAPSHOT_BYTES)
    .bind(music_owner_kind)
    .fetch_all(&mut **tx)
    .await
    .map_err(|error| format!("read scheduling soundtrack: {error}"))?;
    if music.len() > 3 {
        return Err("Project soundtrack exceeds its phase budget".into());
    }
    let music = music
        .into_iter()
        .map(|row| {
            serde_json::from_str(&row.ok_or("Project soundtrack exceeds its byte budget")?)
                .map_err(|error| format!("decode project soundtrack: {error}"))
        })
        .collect::<Result<_, _>>()?;
    Ok(ScheduleSnapshot {
        project_id: project_id.into(),
        defaults,
        tasks,
        music,
    })
}

/// The owner of the default music that a new event of the project copies: the group the person keeps the project in,
/// or the project itself.
///
/// The person chooses between both in the event defaults of the project. Until then a project with no music of its
/// own takes the music of its group.
async fn music_owner(
    tx: &mut Transaction<'_, Sqlite>,
    project_id: &str,
) -> Result<(&'static str, String), String> {
    let group_id: Option<String> = sqlx::query_scalar(
        "SELECT group_id FROM collaboration_placements
         WHERE id = ?1 AND group_id IS NOT NULL AND COALESCE(
           (SELECT CASE value WHEN 'true' THEN 1 WHEN 'false' THEN 0 END FROM vault_preferences WHERE key = ?2 || ?1),
           NOT EXISTS (SELECT 1 FROM music_context_assignments
                       WHERE owner_kind = 'project-default' AND owner_id = ?1))",
    )
    .bind(project_id)
    .bind(GROUP_MUSIC_KEY_PREFIX)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| format!("read scheduling soundtrack owner: {error}"))?;
    Ok(match group_id {
        Some(group_id) => ("event-default", group_id),
        None => ("project-default", project_id.to_owned()),
    })
}

pub struct ScheduledTaskWrite {
    pub task: ScheduleTask,
    pub event_id: String,
    pub date: String,
}

/// Called inside the same owner transaction as Calendar rows and its receipt.
///
/// A task of a personal project takes the scheduled day as its dates, with their history. A task
/// of a shared project keeps its dates and activity, since scheduling is the person's own
/// planning: only the personal link is written, after the same check that the task is unchanged.
pub async fn write(
    tx: &mut Transaction<'_, Sqlite>,
    tasks: Vec<ScheduledTaskWrite>,
) -> Result<(), String> {
    for scheduled in tasks {
        let task = scheduled.task;
        if task_project_is_shared(tx, &task.id).await? {
            require_unchanged_task(tx, &task).await?;
            link_scheduled_event(tx, task.id, scheduled.event_id).await?;
            continue;
        }
        let result = sqlx::query(
            "UPDATE project_tasks SET start_date = ?1, target_end_date = ?1,
             due_date = COALESCE(due_date, ?1), revision = revision + 1, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
             WHERE id = ?2 AND revision = ?3 AND archived_at IS NULL",
        )
        .bind(&scheduled.date)
        .bind(&task.id)
        .bind(task.revision)
        .execute(&mut **tx)
        .await
        .map_err(|error| format!("write scheduled task dates: {error}"))?;
        if result.rows_affected() != 1 {
            return Err("Scheduled task changed before writing".into());
        }
        for (field, old) in [
            ("start_date", task.start_date),
            ("target_end_date", task.target_end_date),
            ("due_date", task.due_date),
        ] {
            if (field != "due_date" || old.is_none()) && old.as_ref() != Some(&scheduled.date) {
                insert_task_change_event(
                    tx,
                    &task.id,
                    "updated",
                    Some(field),
                    old.as_deref(),
                    Some(&scheduled.date),
                )
                .await?;
            }
        }
        link_scheduled_event(tx, task.id, scheduled.event_id).await?;
    }
    Ok(())
}

/// Refuses a task whose revision moved, or that was archived, since the snapshot was read.
async fn require_unchanged_task(
    tx: &mut Transaction<'_, Sqlite>,
    task: &ScheduleTask,
) -> Result<(), String> {
    let unchanged: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM project_tasks
         WHERE id = ?1 AND revision = ?2 AND archived_at IS NULL)",
    )
    .bind(&task.id)
    .bind(task.revision)
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| format!("check scheduled task revision: {error}"))?;
    if !unchanged {
        return Err("Scheduled task changed before writing".into());
    }
    Ok(())
}

async fn link_scheduled_event(
    tx: &mut Transaction<'_, Sqlite>,
    task_id: String,
    event_id: String,
) -> Result<(), String> {
    link_task_event_with_project_assignment(
        tx,
        &ProjectTaskEventLinkCreate {
            task_id,
            event_id,
            link_kind: "scheduled".into(),
        },
    )
    .await
}
