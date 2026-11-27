//! Personal planning around a shared project stays personal: a Calendar event linked to a shared
//! task, its alarm, a Focus run on it, and the device's managed folder location seal only into
//! the personal space, and nothing the shared space carries names them.

use ganbaru_sync_contracts::{Content, Envelope, VersionVector};

use super::block_on;
use super::calendar::{calendar_sql, event_sql};
use super::focus::{close_run_sql, open_run_sql};
use super::projects::{PROJECT, key, project_sql, task_sql};
use super::replica::{Replica, quoted};
use super::seal_firewall::Shared;
use crate::SpaceContext;
use crate::manifest::vault::calendar::TASK_EVENT_LINKS;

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

/// SQL for the person's own planning around shared task [`TASK`]: a linked event with private
/// details, a closed Focus run on it, and the device's location for the project's managed folder.
fn personal_planning_sql() -> String {
    format!(
        "{event}
         UPDATE calendar_events SET project_id = {project}, description = {description},
             location = {location} WHERE id = {event_id};
         INSERT INTO project_task_event_links (task_id, event_id, link_kind, sync_key)
         VALUES ({task}, {event_id}, 'scheduled', {link});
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
        task = quoted(TASK),
        link = quoted(&key(&TASK_EVENT_LINKS, &[TASK, EVENT])),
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

        // The personal rows name the shared project and task, so they seal once those rows have
        // reached their own space.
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
        for change in &shared_changes {
            for marker in [
                EVENT_TITLE,
                EVENT_DESCRIPTION,
                EVENT_LOCATION,
                RUN_TITLE,
                FOLDER_NAME,
                EVENT,
                RUN,
                "uid-private",
            ] {
                assert!(!change.contains(marker), "{marker} leaked into {change}");
            }
        }
        assert!(
            !personal_text.contains(FOLDER_NAME),
            "a folder location stays on the device"
        );
    });
}
