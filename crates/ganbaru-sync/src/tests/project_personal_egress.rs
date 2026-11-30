//! Personal planning around a shared project stays personal: a Calendar event linked to a shared
//! task, its alarm, a Focus run on it, and the device's managed folder location seal only into
//! the personal space, and nothing the shared space carries names them.

use ganbaru_projects::scheduling::{ScheduleTask, ScheduledTaskWrite};
use ganbaru_sync_contracts::{Content, Envelope, VersionVector, creator_key};
use sqlx::Connection;

use super::block_on;
use super::calendar::{calendar_sql, event_sql};
use super::focus::{close_run_sql, open_run_sql};
use super::projects::{PROJECT, project_sql, task_sql};
use super::replica::{Replica, quoted};
use super::seal_firewall::Shared;
use crate::SpaceContext;

const TASK: &str = "task-a";
const EVENT: &str = "event-private";
const RUN: &str = "run-private";
const FOLDER: &str = "working-folder:project-shared";
/// Text only the person's own rows hold.
const EVENT_TITLE: &str = "Marker event title 7c1f";
const EVENT_DESCRIPTION: &str = "Marker event description 7c1f";
const EVENT_LOCATION: &str = "Marker event location 7c1f";
const RUN_TITLE: &str = "Marker run title 7c1f";
const FOLDER_NAME: &str = "Marker folder name 7c1f";
/// The day the person schedules the task on, which no shared row may take as a task date.
const SCHEDULED_DATE: &str = "2031-03-17";
/// Everything only the person's own rows may name.
const SHARED_MARKERS: [&str; 9] = [
    EVENT_TITLE,
    EVENT_DESCRIPTION,
    EVENT_LOCATION,
    RUN_TITLE,
    FOLDER_NAME,
    EVENT,
    RUN,
    "uid-private",
    SCHEDULED_DATE,
];

/// The decoded changes every operation of `ctx`'s space carries, one debug rendering each.
async fn sealed_changes(replica: &mut Replica, ctx: &SpaceContext) -> Vec<String> {
    let page = replica
        .engine
        .ops_after(&mut replica.conn, ctx, &VersionVector::new(), 1024 * 1024)
        .await
        .unwrap();
    assert!(!page.more);
    page.ops
        .iter()
        .filter_map(|bytes| {
            match Envelope::decode(bytes)
                .unwrap()
                .operation()
                .unwrap()
                .content
            {
                Content::Changes(changes) => Some(changes),
                _ => None,
            }
        })
        .flatten()
        .map(|change| format!("{change:?}"))
        .collect()
}

/// Schedules shared task [`TASK`] on event [`EVENT`] for [`SCHEDULED_DATE`] through the Projects
/// writer the Calendar commit calls, which links the event and, on a personal project, would move
/// the task's dates and record the event in its activity.
async fn schedule_task_on_event(replica: &mut Replica) {
    let (revision, title): (i64, String) =
        sqlx::query_as("SELECT revision, title FROM project_tasks WHERE id = ?")
            .bind(TASK)
            .fetch_one(&mut replica.conn)
            .await
            .unwrap();
    let mut tx = replica.conn.begin().await.unwrap();
    ganbaru_projects::scheduling::write(
        &mut tx,
        vec![ScheduledTaskWrite {
            task: ScheduleTask {
                id: TASK.into(),
                revision,
                title,
                start_date: None,
                target_end_date: None,
                due_date: None,
            },
            event_id: EVENT.into(),
            date: SCHEDULED_DATE.into(),
        }],
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// The markers among [`SHARED_MARKERS`] that any of `changes` names.
fn leaked_markers(changes: &[String]) -> Vec<&'static str> {
    SHARED_MARKERS
        .into_iter()
        .filter(|marker| changes.iter().any(|change| change.contains(marker)))
        .collect()
}

/// A shared project with task [`TASK`] and the person's own planning around it, sealed shared
/// space first, since the personal rows name the shared project and task and seal once those rows
/// have reached their own space. The SQL `extra_sql` builds from the replica runs after the
/// planning, before sealing.
async fn sealed_planning(extra_sql: impl FnOnce(&Replica) -> String) -> (Replica, Shared) {
    let mut replica = Replica::new(0, 431).await;
    let mut shared = Shared::found(&mut replica, PROJECT, 60).await;
    shared.root(&mut replica, PROJECT, "active").await;
    replica
        .exec(&format!(
            "{}{}{}{}",
            project_sql(),
            task_sql(TASK, "Write the launch post", 1),
            calendar_sql(),
            personal_planning_sql()
        ))
        .await;
    schedule_task_on_event(&mut replica).await;
    let extra_sql = extra_sql(&replica);
    if !extra_sql.is_empty() {
        replica.exec(&extra_sql).await;
    }
    let sealed = shared.seal(&mut replica).await;
    assert!(sealed.invalid_rows.is_empty(), "{sealed:?}");
    let personal = replica.seal().await.unwrap();
    assert!(personal.invalid_rows.is_empty(), "{personal:?}");
    let left: Vec<(i64, String)> =
        sqlx::query_as("SELECT table_id, row_key FROM sync_capture ORDER BY 1, 2")
            .fetch_all(&mut replica.conn)
            .await
            .unwrap();
    assert!(left.is_empty(), "{left:?} {personal:?} {sealed:?}");
    (replica, shared)
}

/// SQL for the person's own planning around shared task [`TASK`]: an event with private details,
/// a closed Focus run on it, and the device's location for the project's managed folder.
fn personal_planning_sql() -> String {
    format!(
        "{event}
         UPDATE calendar_events SET project_id = {project}, description = {description},
             location = {location} WHERE id = {event_id};
         {open}
         UPDATE pomodoro_runs SET event_title_snapshot = {run_title},
             current_event_title = {run_title} WHERE id = {run};
         {close}
         INSERT INTO project_working_folders
             (id, project_id, display_name, kind, managed_relative_path, created_at, updated_at)
         VALUES ({folder}, {project}, 'Launch', 'managed', 'projects/project-shared',
                 '2027-01-01T00:00:00.000Z', '2027-01-01T00:00:00.000Z');
         INSERT INTO project_managed_folder_locations (working_folder_id, folder_name, folder_key)
         VALUES ({folder}, {folder_name}, lower({folder_name}));",
        event = event_sql(EVENT, "uid-private", EVENT_TITLE),
        project = quoted(PROJECT),
        description = quoted(EVENT_DESCRIPTION),
        location = quoted(EVENT_LOCATION),
        event_id = quoted(EVENT),
        open = open_run_sql(RUN, EVENT, 1, 1),
        run_title = quoted(RUN_TITLE),
        run = quoted(RUN),
        close = close_run_sql(RUN, 1),
        folder = quoted(FOLDER),
        folder_name = quoted(FOLDER_NAME),
    )
}

#[test]
fn personal_calendar_and_focus_rows_around_a_shared_task_never_reach_its_space() {
    block_on(async {
        let (mut replica, shared) = sealed_planning(|_| String::new()).await;
        let personal_ctx = replica.ctx.clone();
        let personal_changes = sealed_changes(&mut replica, &personal_ctx).await;
        let shared_changes = sealed_changes(&mut replica, &shared.ctx).await;
        let personal_text = personal_changes.join("\n");
        for marker in [
            EVENT_TITLE,
            EVENT_DESCRIPTION,
            EVENT_LOCATION,
            RUN_TITLE,
            EVENT,
        ] {
            assert!(
                personal_text.contains(marker),
                "personal space holds {marker}"
            );
        }
        assert!(
            shared_changes
                .iter()
                .any(|change| change.contains("Write the launch post")),
            "the shared space carries the task"
        );
        assert_eq!(leaked_markers(&shared_changes), Vec::<&str>::new());
        assert!(
            !personal_text.contains(FOLDER_NAME),
            "a folder location stays on the device"
        );
    });
}

/// The quoted key of a history row `replica`'s person records, with the unique part `unique`.
fn history_key(replica: &Replica, unique: &str) -> String {
    let person = replica.person.public_key().contact_id();
    quoted(
        creator_key("task-change", &person, unique)
            .unwrap()
            .as_str(),
    )
}

#[test]
fn the_egress_scan_reports_task_activity_that_names_a_personal_day() {
    block_on(async {
        // Task activity is shared; a row naming the scheduled day is the leak the scheduling
        // writer must never produce on a shared project.
        // Shared history names its author, so the planted row names the replica's person.
        let leak = |replica: &Replica| {
            format!(
                "INSERT INTO project_task_change_events
                     (id, task_id, event_type, field_name, new_value, actor_person_id)
                 VALUES ({leak}, {task}, 'updated', 'start_date', {date}, {actor});",
                task = quoted(TASK),
                date = quoted(SCHEDULED_DATE),
                actor = quoted(&replica.person.public_key().contact_id()),
                leak = history_key(replica, "leak-date"),
            )
        };
        let (mut replica, shared) = sealed_planning(leak).await;
        let shared_changes = sealed_changes(&mut replica, &shared.ctx).await;
        assert_eq!(
            leaked_markers(&shared_changes),
            [SCHEDULED_DATE],
            "the scan sees a planted leak"
        );
    });
}

#[test]
fn activity_naming_a_personal_event_written_after_the_share_starts_enters_no_space() {
    block_on(async {
        // A device that has not yet learned the project is shared records the event a task was
        // scheduled on or unlinked from, as it does for a personal project.
        let activity = |replica: &Replica| {
            format!(
                "INSERT INTO project_task_change_events
                     (id, task_id, event_type, field_name, new_value, old_value, actor_person_id)
                 VALUES ({scheduled}, {task}, 'scheduled', 'event_id', {event}, NULL,
                         {actor}),
                        ({unlinked}, {task}, 'event_unlinked', 'event_id', NULL, {event},
                         {actor}),
                        ({renamed}, {task}, 'updated', 'title', 'Renamed', NULL, {actor});",
                task = quoted(TASK),
                event = quoted(EVENT),
                actor = quoted(&replica.person.public_key().contact_id()),
                scheduled = history_key(replica, "late-scheduled"),
                unlinked = history_key(replica, "late-unlinked"),
                renamed = history_key(replica, "late-renamed"),
            )
        };
        let (mut replica, shared) = sealed_planning(activity).await;
        let shared_changes = sealed_changes(&mut replica, &shared.ctx).await;
        let personal_ctx = replica.ctx.clone();
        let personal_changes = sealed_changes(&mut replica, &personal_ctx).await;
        assert!(
            shared_changes
                .iter()
                .any(|change| change.contains("late-renamed")),
            "other activity reaches the shared space"
        );
        for changes in [&shared_changes, &personal_changes] {
            assert!(
                !changes
                    .iter()
                    .any(|change| change.contains("late-scheduled")
                        || change.contains("late-unlinked")),
                "event activity is sealed into no space"
            );
        }
        assert_eq!(leaked_markers(&shared_changes), Vec::<&str>::new());
        let kept: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM project_task_change_events
             WHERE event_type IN ('scheduled', 'event_unlinked')",
        )
        .fetch_one(&mut replica.conn)
        .await
        .unwrap();
        assert_eq!(kept, 2, "the writing device keeps its own activity");
    });
}
