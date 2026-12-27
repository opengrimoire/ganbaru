//! Projects across replicas: concurrent moves settle on one whole move, a merge that nests
//! tasks too deep or closes a dependency cycle is repaired the same way everywhere, soft
//! deleted statuses keep the tasks moved into them, deleted options drop the selections that
//! named them, a value cleared while edited follows the newest existence write, concurrent
//! views stay separate, a primary folder survives its archiving, and a deletion that missed a
//! concurrent edit or insert is offered for recovery.

use ganbaru_sync_contracts::{
    Cause, Change, ChangeAction, Content, Field, GroupId, GroupMask, GroupValue, Hlc, RowKey,
    TableId, Value, VersionVector, derived_key,
};

use super::authorization::{seal_at, view};
use super::block_on;
use super::chat::{CHANNEL, folder_approval_sql, seed_owner};
use super::engine::with_group;
use super::replica::{
    Replica, converge, forge_change, forge_changes, pair, quoted, rank, sealed_change,
};
use crate::manifest::TableSpec;
use crate::manifest::vault::chat::CHANNELS_TABLE;
use crate::manifest::vault::projects::{
    DEPENDENCIES, DEPENDENCIES_TABLE, FOLDERS, FOLDERS_TABLE, PRIMARY_FOLDERS_TABLE, PROJECTS,
    PROJECTS_TABLE, TASKS, VALUES, dependency_group, folder_group, value_group,
};
use crate::{ChangeNotice, ConflictRow, HoldReason, StoreOutcome, merge};

pub(super) const CREATED: &str = "2027-01-01T00:00:00.000Z";
const EDITED: &str = "2027-01-02T00:00:00.000Z";
const GROUP: &str = "group-shared";
pub(super) const PROJECT: &str = "project-shared";
const SECTION_A: &str = "section-a";
const SECTION_B: &str = "section-b";
const OPEN: &str = "status-open";
const DONE: &str = "status-done";
const EXTERNAL_FOLDER: &str = "folder-external";
pub(super) const MANAGED_FOLDER: &str = "working-folder:project-shared";

async fn replicas(count: usize) -> Vec<Replica> {
    let mut replicas = Vec::with_capacity(count);
    for index in 0..count {
        let mut replica = Replica::new(index, 96).await;
        seed_owner(&mut replica).await;
        replicas.push(replica);
    }
    replicas
}

/// The derived row key of `table` for `parts`, in its key input order.
pub(super) fn key(table: &TableSpec, parts: &[&str]) -> String {
    let derived = table
        .derived_key
        .as_ref()
        .expect("table should have a derived key");
    let prefix = derived.prefix.expect("derived key should have a prefix");
    derived_key(prefix, parts)
        .expect("derived key parts should be valid")
        .into_string()
}

/// A group holding one project with two sections and an open and a done status.
pub(super) fn project_sql() -> String {
    let created = quoted(CREATED);
    format!(
        "INSERT INTO project_groups (id, name, created_at, updated_at, order_key)
         VALUES ({group}, 'Shared', {created}, {created}, {first});
         INSERT INTO projects (id, name, created_at, updated_at) VALUES ({project}, 'Launch', {created}, {created}); INSERT INTO collaboration_placements (id, group_id, order_key) VALUES ({project}, {group}, {first});
         INSERT INTO project_sections (id, project_id, name, created_at, updated_at, order_key)
         VALUES ({section_a}, {project}, 'Backlog', {created}, {created}, {first}),
                ({section_b}, {project}, 'Next', {created}, {created}, {second});
         INSERT INTO project_statuses
             (id, project_id, name, category, terminal, created_at, updated_at, order_key)
         VALUES ({open}, {project}, 'Open', 'not_started', 0, {created}, {created}, {first}),
                ({done}, {project}, 'Done', 'done', 1, {created}, {created}, {second});",
        group = quoted(GROUP),
        project = quoted(PROJECT),
        section_a = quoted(SECTION_A),
        section_b = quoted(SECTION_B),
        open = quoted(OPEN),
        done = quoted(DONE),
        first = quoted(&rank(1)),
        second = quoted(&rank(2)),
    )
}

/// SQL adding an open root task in the first section at `position`.
pub(super) fn task_sql(id: &str, title: &str, position: u32) -> String {
    let created = quoted(CREATED);
    let order = quoted(&rank(position));
    format!(
        "INSERT INTO project_tasks
             (id, project_id, section_id, status_id, title, section_order_key, status_order_key,
              created_at, updated_at)
         VALUES ({}, {}, {}, {}, {}, {order}, {order}, {created}, {created});",
        quoted(id),
        quoted(PROJECT),
        quoted(SECTION_A),
        quoted(OPEN),
        quoted(title),
    )
}

/// Every replica holding the shared project and `sql`, with operations exchanged.
async fn shared(count: usize, sql: &str) -> Vec<Replica> {
    let mut replicas = replicas(count).await;
    replicas[0].exec(&format!("{}{sql}", project_sql())).await;
    converge(&mut replicas).await;
    replicas
}

async fn texts(replica: &mut Replica, sql: &str) -> Vec<String> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .fetch_all(&mut replica.conn)
        .await
        .unwrap_or_else(|error| panic!("{sql}: {error}"))
}

async fn assert_converged(replicas: &mut [Replica]) {
    let first = replicas[0].domain_dump().await;
    for replica in replicas.iter_mut().skip(1) {
        assert_eq!(
            replica.domain_dump().await,
            first,
            "replica {} diverged",
            replica.index
        );
    }
}

/// Every task of the shared project as `id>parent`, with `-` for a root task.
async fn task_parents(replica: &mut Replica) -> Vec<String> {
    texts(
        replica,
        "SELECT id || '>' || coalesce(parent_task_id, '-') FROM project_tasks
         WHERE project_id = 'project-shared' ORDER BY id",
    )
    .await
}

/// Open conflicts and recovery offers on `replica`.
async fn surfaced(replica: &mut Replica) -> (i64, usize) {
    let conflicts = replica
        .count("SELECT count(*) FROM sync_rows WHERE conflict_mask <> 0")
        .await;
    let offers = replica
        .engine
        .recovery_entries(&mut replica.conn, &replica.ctx)
        .await
        .unwrap()
        .len();
    (conflicts, offers)
}

#[test]
fn projects_concurrent_moves_of_one_task_settle_on_one_whole_move() {
    block_on(async {
        let mut replicas = shared(2, &task_sql("task-a", "Draft", 1)).await;
        let moves = [(SECTION_B, rank(5), OPEN), (SECTION_A, rank(9), DONE)];
        for (replica, (section, order, status)) in replicas.iter_mut().zip(&moves) {
            replica
                .exec(&format!(
                    "UPDATE project_tasks
                     SET section_id = {}, section_order_key = {}, status_id = {},
                         status_order_key = {}, updated_at = {}
                     WHERE id = 'task-a'",
                    quoted(section),
                    quoted(order),
                    quoted(status),
                    quoted(order),
                    quoted(EDITED),
                ))
                .await;
            replica.seal().await.unwrap();
        }
        converge(&mut replicas).await;
        assert_converged(&mut replicas).await;
        let placed = texts(
            &mut replicas[0],
            "SELECT section_id || ':' || section_order_key || ':' || status_id || ':'
                 || status_order_key FROM project_tasks WHERE id = 'task-a'",
        )
        .await;
        let whole: Vec<String> = moves
            .iter()
            .map(|(section, order, status)| format!("{section}:{order}:{status}:{order}"))
            .collect();
        assert!(
            whole.contains(&placed[0]),
            "a move should win whole: {placed:?}"
        );
    });
}

#[test]
fn projects_concurrent_subtask_moves_beyond_depth_one_move_the_deepest_task_to_the_root() {
    block_on(async {
        let sql = format!(
            "{}{}{}",
            task_sql("task-t", "T", 1),
            task_sql("task-u", "U", 2),
            task_sql("task-v", "V", 3),
        );
        let mut replicas = shared(2, &sql).await;
        // Each move alone keeps every task within one level of nesting.
        replicas[0]
            .exec("UPDATE project_tasks SET parent_task_id = 'task-u' WHERE id = 'task-t'")
            .await;
        replicas[1]
            .exec("UPDATE project_tasks SET parent_task_id = 'task-v' WHERE id = 'task-u'")
            .await;
        replicas[0].seal().await.unwrap();
        replicas[1].seal().await.unwrap();
        converge(&mut replicas).await;
        assert_converged(&mut replicas).await;
        for replica in &mut replicas {
            assert_eq!(
                task_parents(replica).await,
                ["task-t>-", "task-u>task-v", "task-v>-"]
            );
        }
    });
}

#[test]
fn projects_a_large_seal_that_moves_a_parent_and_nests_under_it_applies_without_repairs() {
    block_on(async {
        let fillers: Vec<String> = (0..2 * crate::MAX_CHANGES_PER_APPLY)
            .map(|index| format!("task-m{index:03}"))
            .collect();
        let mut sql = format!(
            "{}{}",
            task_sql("task-a", "A", 1),
            task_sql("task-c", "C", 2)
        );
        for (index, id) in fillers.iter().enumerate() {
            sql.push_str(&task_sql(id, "Filler", 3 + index as u32));
        }
        sql.push_str(&task_sql("task-z", "B", 1000));
        sql.push_str("UPDATE project_tasks SET parent_task_id = 'task-c' WHERE id = 'task-z';");
        let mut replicas = shared(2, &sql).await;
        // Alone, A under B nests two levels while B is still under C. The task writes outnumber
        // what one apply transaction takes, and A's write orders before B's.
        replicas[0]
            .exec(&format!(
                "UPDATE project_tasks SET parent_task_id = NULL WHERE id = 'task-z';
                 UPDATE project_tasks SET parent_task_id = 'task-z' WHERE id = 'task-a';
                 UPDATE project_tasks SET title = 'Edited', updated_at = {}
                 WHERE id LIKE 'task-m%';",
                quoted(EDITED),
            ))
            .await;
        let sealed = replicas[0].seal().await.unwrap();
        assert!(sealed.changes > crate::MAX_CHANGES_PER_APPLY);
        let known = replicas[1].stored_vector().await;
        let ops = replicas[0].ops_since(&known).await;
        replicas[1].receive(&ops).await;
        for report in replicas[1].apply_all().await.unwrap() {
            assert!(
                report.seal.is_none(),
                "a receiver should seal no repair: {:?}",
                report.seal
            );
        }
        converge(&mut replicas).await;
        assert_converged(&mut replicas).await;
        for replica in &mut replicas {
            let parents = task_parents(replica).await;
            assert!(
                parents.contains(&"task-a>task-z".to_string()),
                "{parents:?}"
            );
            assert!(parents.contains(&"task-z>-".to_string()), "{parents:?}");
        }
    });
}

#[test]
fn projects_a_large_cascaded_deletion_applies_without_repairs() {
    block_on(cascaded_deletion_applies_without_repairs(
        Children::ChecklistItems,
        2 * crate::MAX_CHANGES_PER_APPLY,
        1,
    ));
}

#[test]
fn projects_a_cascaded_deletion_past_one_operation_applies_without_repairs() {
    // Subtasks seal after their parent in key order, so the operation that ends the seal holds
    // deletions the root's operation already implies.
    block_on(cascaded_deletion_applies_without_repairs(
        Children::Subtasks,
        ganbaru_sync_contracts::bounds::MAX_CHANGES_PER_OPERATION,
        2,
    ));
}

/// Rows that cascade from a deleted task.
enum Children {
    ChecklistItems,
    Subtasks,
}

/// Deletes a task with `count` children and checks that a receiver applies the seal of `ops`
/// operations without sealing a cascade tombstone of its own. The deleted root and the
/// deletions naming it as their cause must apply together.
async fn cascaded_deletion_applies_without_repairs(children: Children, count: usize, ops: usize) {
    let mut sql = task_sql("task-a", "A", 1);
    for index in 0..count {
        sql.push_str(&match children {
            Children::ChecklistItems => format!(
                "INSERT INTO project_checklist_items (id, task_id, title, order_key)
                 VALUES ('item-{index:04}', 'task-a', 'Step', {});",
                quoted(&rank(index as u32 + 1)),
            ),
            Children::Subtasks => task_sql(&format!("task-s{index:04}"), "Step", index as u32 + 2),
        });
    }
    sql.push_str("UPDATE project_tasks SET parent_task_id = 'task-a' WHERE id LIKE 'task-s%';");
    let mut replicas = shared(2, &sql).await;
    replicas[0]
        .exec("DELETE FROM project_tasks WHERE id = 'task-a'")
        .await;
    let sealed = replicas[0].seal().await.unwrap();
    assert_eq!((sealed.sealed_ops, sealed.changes), (ops, count + 1));
    let known = replicas[1].stored_vector().await;
    let ops = replicas[0].ops_since(&known).await;
    replicas[1].receive(&ops).await;
    for report in replicas[1].apply_all().await.unwrap() {
        assert!(
            report.seal.is_none(),
            "a receiver should seal no cascade tombstone: {:?}",
            report.seal
        );
    }
    converge(&mut replicas).await;
    assert_converged(&mut replicas).await;
    for replica in &mut replicas {
        assert_eq!(
            replica
                .count(
                    "SELECT (SELECT count(*) FROM project_checklist_items)
                         + (SELECT count(*) FROM project_tasks)"
                )
                .await,
            0
        );
    }
}

#[test]
fn projects_concurrent_dependencies_that_close_a_cycle_hide_the_newest_as_a_conflict() {
    block_on(async {
        let sql = format!(
            "{}{}",
            task_sql("task-t", "T", 1),
            task_sql("task-u", "U", 2)
        );
        let mut replicas = shared(2, &sql).await;
        let added = [("task-t", "task-u"), ("task-u", "task-t")];
        let mut ranks = Vec::new();
        for (replica, (blocking, blocked)) in replicas.iter_mut().zip(added) {
            let id = key(&DEPENDENCIES, &[blocking, blocked]);
            replica
                .exec(&format!(
                    "INSERT INTO project_task_dependencies
                         (id, blocking_task_id, blocked_task_id, created_at, sync_key)
                     VALUES ({id}, {}, {}, {}, {id});",
                    quoted(blocking),
                    quoted(blocked),
                    quoted(CREATED),
                    id = quoted(&id),
                ))
                .await;
            replica.seal().await.unwrap();
            let clock = replica
                .count(&format!(
                    "SELECT max(clock) FROM sync_register_versions
                     WHERE table_id = {} AND row_key = {} AND group_id = {}",
                    DEPENDENCIES_TABLE.0,
                    quoted(&id),
                    dependency_group::EXISTS.get()
                ))
                .await;
            ranks.push((clock, replica.writer(), id));
        }
        let hidden = ranks.iter().max().map(|(_, _, id)| id.clone()).unwrap();
        let kept = ranks.iter().min().map(|(_, _, id)| id.clone()).unwrap();
        converge(&mut replicas).await;
        assert_converged(&mut replicas).await;
        for replica in &mut replicas {
            assert_eq!(
                texts(replica, "SELECT id FROM project_task_dependencies").await,
                std::slice::from_ref(&kept)
            );
            assert_eq!(
                replica
                    .engine
                    .conflicts(&mut replica.conn, DEPENDENCIES_TABLE)
                    .await
                    .unwrap(),
                vec![ConflictRow {
                    table: DEPENDENCIES_TABLE,
                    row_key: hidden.clone(),
                    groups: GroupMask::of(dependency_group::EXISTS),
                }]
            );
        }
    });
}

#[test]
fn projects_keeping_a_cycle_hidden_dependency_removed_closes_its_conflict_everywhere() {
    block_on(async {
        let sql = format!(
            "{}{}",
            task_sql("task-t", "T", 1),
            task_sql("task-u", "U", 2)
        );
        let mut replicas = shared(2, &sql).await;
        let added = [("task-t", "task-u"), ("task-u", "task-t")];
        let mut ranks = Vec::new();
        for (replica, (blocking, blocked)) in replicas.iter_mut().zip(added) {
            let id = key(&DEPENDENCIES, &[blocking, blocked]);
            replica
                .exec(&format!(
                    "INSERT INTO project_task_dependencies
                         (id, blocking_task_id, blocked_task_id, created_at, sync_key)
                     VALUES ({id}, {}, {}, {}, {id});",
                    quoted(blocking),
                    quoted(blocked),
                    quoted(CREATED),
                    id = quoted(&id),
                ))
                .await;
            replica.seal().await.unwrap();
            let clock = replica
                .count(&format!(
                    "SELECT max(clock) FROM sync_register_versions
                     WHERE table_id = {} AND row_key = {} AND group_id = {}",
                    DEPENDENCIES_TABLE.0,
                    quoted(&id),
                    dependency_group::EXISTS.get()
                ))
                .await;
            ranks.push((clock, replica.writer(), id, blocking, blocked));
        }
        let (_, _, hidden, blocking, blocked) = ranks.iter().max().unwrap().clone();
        converge(&mut replicas).await;
        // The hidden edge's tasks stay readable from its retained identity, which a domain
        // needs to present the conflict.
        for replica in &mut replicas {
            let identities = crate::local::retained_group_values(
                &replica.engine,
                &mut replica.conn,
                DEPENDENCIES_TABLE,
                dependency_group::IDENTITY,
            )
            .await
            .unwrap();
            assert!(identities.iter().any(|value| {
                value
                    == &ganbaru_sync_contracts::Value::new(vec![
                        ganbaru_sync_contracts::Field::Text(blocking.to_string()),
                        ganbaru_sync_contracts::Field::Text(blocked.to_string()),
                    ])
                    .unwrap()
            }));
        }
        // The hidden edge is absent from the domain table; inserting and deleting it again
        // seals an existence write of zero.
        replicas[0]
            .exec(&format!(
                "INSERT INTO project_task_dependencies
                     (id, blocking_task_id, blocked_task_id, created_at, sync_key)
                 VALUES ({id}, {}, {}, {}, {id});
                 DELETE FROM project_task_dependencies WHERE id = {id};",
                quoted(blocking),
                quoted(blocked),
                quoted(CREATED),
                id = quoted(&hidden),
            ))
            .await;
        replicas[0].seal().await.unwrap();
        converge(&mut replicas).await;
        assert_converged(&mut replicas).await;
        for replica in &mut replicas {
            assert!(
                replica
                    .engine
                    .conflicts(&mut replica.conn, DEPENDENCIES_TABLE)
                    .await
                    .unwrap()
                    .is_empty()
            );
            assert_eq!(
                replica
                    .count("SELECT count(*) FROM project_task_dependencies")
                    .await,
                1
            );
        }
    });
}

#[test]
fn projects_concurrent_status_kind_edits_settle_on_one_whole_category_and_terminal_pair() {
    block_on(async {
        let mut replicas = shared(2, &task_sql("task-a", "Draft", 1)).await;
        replicas[0]
            .exec(&format!(
                "UPDATE project_statuses SET category = 'done', terminal = 1, updated_at = {}
                 WHERE id = 'status-open'",
                quoted(EDITED)
            ))
            .await;
        replicas[1]
            .exec(&format!(
                "UPDATE project_statuses SET name = 'Blocked', category = 'blocked', updated_at = {}
                 WHERE id = 'status-open'",
                quoted(EDITED)
            ))
            .await;
        converge(&mut replicas).await;
        assert_converged(&mut replicas).await;
        for replica in &mut replicas {
            let kinds = texts(
                replica,
                "SELECT category || ':' || terminal FROM project_statuses WHERE id = 'status-open'",
            )
            .await;
            assert!(
                kinds == ["done:1"] || kinds == ["blocked:0"],
                "status kind split: {kinds:?}"
            );
            assert_eq!(
                texts(
                    replica,
                    "SELECT name FROM project_statuses WHERE id = 'status-open'"
                )
                .await,
                ["Blocked"]
            );
            assert_eq!(surfaced(replica).await, (0, 0));
        }
    });
}

#[test]
fn projects_a_task_moved_into_a_concurrently_deleted_status_stays_there() {
    block_on(async {
        let mut replicas = shared(2, &task_sql("task-a", "Draft", 1)).await;
        replicas[0]
            .exec(&format!(
                "UPDATE project_statuses SET deleted_at = {} WHERE id = 'status-done'",
                quoted(EDITED)
            ))
            .await;
        replicas[1]
            .exec(&format!(
                "UPDATE project_tasks SET status_id = 'status-done', completed_at = {edited},
                     status_order_key = {}, updated_at = {edited}
                 WHERE id = 'task-a'",
                quoted(&rank(1)),
                edited = quoted(EDITED),
            ))
            .await;
        converge(&mut replicas).await;
        assert_converged(&mut replicas).await;
        for replica in &mut replicas {
            assert_eq!(
                texts(
                    replica,
                    "SELECT t.status_id || ':' || s.deleted_at FROM project_tasks t
                     JOIN project_statuses s ON s.id = t.status_id WHERE t.id = 'task-a'"
                )
                .await,
                [format!("{DONE}:{EDITED}")]
            );
            assert_eq!(surfaced(replica).await, (0, 0));
        }
    });
}

#[test]
fn projects_a_deleted_group_leaves_its_projects_and_a_concurrent_task_edit_in_place() {
    block_on(async {
        let mut replicas = shared(2, &task_sql("task-a", "Draft", 1)).await;
        replicas[0]
            .exec(&format!(
                "DELETE FROM project_groups WHERE id = {}",
                quoted(GROUP)
            ))
            .await;
        replicas[1]
            .exec(&format!(
                "UPDATE project_tasks SET title = 'Final', updated_at = {} WHERE id = 'task-a'",
                quoted(EDITED)
            ))
            .await;
        converge(&mut replicas).await;
        assert_converged(&mut replicas).await;
        for replica in &mut replicas {
            assert_eq!(
                replica
                    .count(&format!(
                        "SELECT count(*) FROM project_groups WHERE id = {}",
                        quoted(GROUP)
                    ))
                    .await,
                0
            );
            assert_eq!(
                texts(
                    replica,
                    "SELECT coalesce(pl.group_id, 'none') || ':' || t.title FROM projects p
                     LEFT JOIN collaboration_placements pl ON pl.id = p.id
                     JOIN project_tasks t ON t.project_id = p.id WHERE t.id = 'task-a'"
                )
                .await,
                ["none:Final"]
            );
            assert_eq!(surfaced(replica).await, (0, 0));
        }
    });
}

#[test]
fn projects_a_project_created_in_a_concurrently_deleted_group_ends_outside_every_group() {
    block_on(async {
        let mut replicas = shared(2, "").await;
        replicas[0]
            .exec(&format!(
                "DELETE FROM project_groups WHERE id = {}",
                quoted(GROUP)
            ))
            .await;
        replicas[1]
            .exec(&format!(
                "INSERT INTO projects (id, name, created_at, updated_at) VALUES ('project-late', 'Late', {created}, {created}); INSERT INTO collaboration_placements (id, group_id, order_key) VALUES ('project-late', {}, {});",
                quoted(GROUP),
                quoted(&rank(2)),
                created = quoted(EDITED),
            ))
            .await;
        converge(&mut replicas).await;
        assert_converged(&mut replicas).await;
        for replica in &mut replicas {
            assert_eq!(
                texts(
                    replica,
                    "SELECT p.id || ':' || coalesce(pl.group_id, 'none') FROM projects p LEFT JOIN collaboration_placements pl ON pl.id = p.id
                     WHERE p.id IN ('project-late', 'project-shared') ORDER BY p.id"
                )
                .await,
                ["project-late:none", "project-shared:none"]
            );
            assert_eq!(surfaced(replica).await, (0, 0));
        }
    });
}

#[test]
fn projects_events_of_a_concurrently_deleted_group_end_outside_every_group() {
    block_on(async {
        let event = |id: &str| {
            format!(
                "{} UPDATE calendar_events SET project_group_id = {} WHERE id = {};",
                super::calendar::event_sql(id, id, "Class"),
                quoted(GROUP),
                quoted(id),
            )
        };
        let sql = format!("{}{}", super::calendar::calendar_sql(), event("event-old"));
        let mut replicas = shared(2, &sql).await;
        replicas[0]
            .exec(&format!(
                "DELETE FROM project_groups WHERE id = {}",
                quoted(GROUP)
            ))
            .await;
        replicas[1].exec(&event("event-late")).await;
        converge(&mut replicas).await;
        assert_converged(&mut replicas).await;
        for replica in &mut replicas {
            assert_eq!(
                texts(
                    replica,
                    "SELECT id || ':' || coalesce(project_group_id, 'none') FROM calendar_events
                     ORDER BY id"
                )
                .await,
                ["event-late:none", "event-old:none"]
            );
            assert_eq!(surfaced(replica).await, (0, 0));
        }
    });
}

#[test]
fn projects_event_defaults_first_saved_on_two_devices_settle_on_one_row() {
    block_on(async {
        let mut replicas = shared(2, "").await;
        for (replica, name, minutes) in [(0, "Errand", 30), (1, "Chore", 45)] {
            replicas[replica]
                .exec(&format!(
                    "INSERT INTO event_defaults
                         (id, default_event_name, default_event_duration_minutes,
                          default_event_time_mode, default_pomodoro_mode,
                          default_idle_settings_source, default_idle_pause_enabled,
                          default_idle_threshold_minutes, created_at, updated_at)
                     VALUES ('no-project', '{name}', {minutes}, 'timed', 'none', 'global', 1, 5,
                             {at}, {at});",
                    at = quoted(EDITED),
                ))
                .await;
        }
        converge(&mut replicas).await;
        assert_converged(&mut replicas).await;
        for replica in &mut replicas {
            let rows = texts(
                replica,
                "SELECT default_event_name || ':' || default_event_duration_minutes
                 FROM event_defaults",
            )
            .await;
            assert!(
                rows == ["Errand:30"] || rows == ["Chore:45"],
                "the name and duration must come from one device: {rows:?}"
            );
        }
    });
}
#[test]
fn projects_a_project_deleted_while_a_task_is_added_to_it_is_offered_for_recovery() {
    block_on(async {
        let mut replicas = shared(2, "").await;
        replicas[0]
            .exec(&format!(
                "DELETE FROM projects WHERE id = {}",
                quoted(PROJECT)
            ))
            .await;
        replicas[1].exec(&task_sql("task-new", "Added", 1)).await;
        converge(&mut replicas).await;
        assert_converged(&mut replicas).await;
        for replica in &mut replicas {
            assert_eq!(
                replica
                    .count("SELECT count(*) FROM project_tasks WHERE id = 'task-new'")
                    .await,
                0
            );
            assert_eq!(
                replica
                    .count(
                        "SELECT count(*) FROM project_sections WHERE project_id = 'project-shared'"
                    )
                    .await,
                0
            );
            let entries = replica
                .engine
                .recovery_entries(&mut replica.conn, &replica.ctx)
                .await
                .unwrap();
            assert_eq!(entries.len(), 1, "{entries:?}");
            assert_eq!(
                (entries[0].table, entries[0].row_key.as_str()),
                (PROJECTS_TABLE, PROJECT)
            );
            assert_eq!(entries[0].presentation.title, "Launch");
        }
    });
}

#[test]
fn projects_a_primary_folder_set_in_a_concurrently_deleted_project_leaves_with_it() {
    block_on(async {
        let mut replicas = shared(2, "").await;
        replicas[0]
            .exec(&format!(
                "DELETE FROM projects WHERE id = {}",
                quoted(PROJECT)
            ))
            .await;
        replicas[1]
            .exec(&format!(
                "INSERT INTO project_primary_working_folders
                     (project_id, working_folder_id, created_at, updated_at)
                 VALUES ({}, 'folder-external', {created}, {created})",
                quoted(PROJECT),
                created = quoted(CREATED),
            ))
            .await;
        converge(&mut replicas).await;
        assert_converged(&mut replicas).await;
        for replica in &mut replicas {
            // The binding is deleted with the project it is keyed by, naming it as the cause.
            let causes: Vec<(Option<i64>, Option<String>)> = sqlx::query_as(
                "SELECT cause_table, cause_row FROM sync_tombstones
                 WHERE table_id = ? AND row_key = ?",
            )
            .bind(i64::from(PRIMARY_FOLDERS_TABLE.0))
            .bind(PROJECT)
            .fetch_all(&mut replica.conn)
            .await
            .unwrap();
            assert_eq!(
                causes,
                vec![(Some(i64::from(PROJECTS_TABLE.0)), Some(PROJECT.to_string()))]
            );
            assert_eq!(
                replica
                    .count(&format!(
                        "SELECT count(*) FROM project_primary_working_folders WHERE project_id = {}",
                        quoted(PROJECT)
                    ))
                    .await,
                0
            );
            // A binding holds no recoverable group, so the deletion offers nothing to recover.
            let entries = replica
                .engine
                .recovery_entries(&mut replica.conn, &replica.ctx)
                .await
                .unwrap();
            assert!(entries.is_empty(), "{entries:?}");
        }
    });
}

/// A select field with two options and a task whose value selects the first.
fn select_sql() -> String {
    let created = quoted(CREATED);
    let value = quoted(&key(&VALUES, &["task-a", "field-stage"]));
    format!(
        "{task}
         INSERT INTO project_custom_fields
             (id, project_id, name, field_type, created_at, updated_at, order_key)
         VALUES ('field-stage', {project}, 'Stage', 'select', {created}, {created}, {first});
         INSERT INTO project_custom_field_options
             (id, field_id, name, created_at, updated_at, order_key)
         VALUES ('option-alpha', 'field-stage', 'Alpha', {created}, {created}, {first}),
                ('option-beta', 'field-stage', 'Beta', {created}, {created}, {second});
         INSERT INTO project_custom_field_values (task_id, field_id, sync_key, updated_at)
         VALUES ('task-a', 'field-stage', {value}, {created});
         INSERT INTO project_custom_field_option_values (value_key, ordinal, option_id)
         VALUES ({value}, 0, 'option-alpha');",
        task = task_sql("task-a", "Draft", 1),
        project = quoted(PROJECT),
        first = quoted(&rank(1)),
        second = quoted(&rank(2)),
    )
}

#[test]
fn projects_a_selection_of_a_concurrently_deleted_option_leaves_no_orphan() {
    block_on(async {
        let mut replicas = shared(2, &select_sql()).await;
        replicas[0]
            .exec("DELETE FROM project_custom_field_options WHERE id = 'option-beta'")
            .await;
        replicas[1]
            .exec(&format!(
                "UPDATE project_custom_field_option_values SET option_id = 'option-beta';
                 UPDATE project_custom_field_values SET updated_at = {};",
                quoted(EDITED)
            ))
            .await;
        converge(&mut replicas).await;
        assert_converged(&mut replicas).await;
        for replica in &mut replicas {
            assert_eq!(
                replica
                    .count(
                        "SELECT count(*) FROM project_custom_field_option_values v
                         LEFT JOIN project_custom_field_options o ON o.id = v.option_id
                         WHERE o.id IS NULL"
                    )
                    .await,
                0
            );
            assert_eq!(
                texts(replica, "SELECT id FROM project_custom_field_options").await,
                ["option-alpha"]
            );
        }
    });
}

#[test]
fn projects_a_value_cleared_while_another_device_edits_it_follows_the_newest_existence() {
    block_on(async {
        let value = key(&VALUES, &["task-a", "field-note"]);
        let created = quoted(CREATED);
        let sql = format!(
            "{task}
             INSERT INTO project_custom_fields
                 (id, project_id, name, field_type, created_at, updated_at, order_key)
             VALUES ('field-note', {project}, 'Note', 'text', {created}, {created}, {first});
             INSERT INTO project_custom_field_values
                 (task_id, field_id, sync_key, text_value, updated_at)
             VALUES ('task-a', 'field-note', {value}, 'first', {created});",
            task = task_sql("task-a", "Draft", 1),
            project = quoted(PROJECT),
            first = quoted(&rank(1)),
            value = quoted(&value),
        );
        let mut replicas = shared(2, &sql).await;
        let edits = [
            (
                "DELETE FROM project_custom_field_values WHERE field_id = 'field-note'".to_string(),
                None,
            ),
            (
                format!(
                    "UPDATE project_custom_field_values SET text_value = 'second', updated_at = {}
                     WHERE field_id = 'field-note'",
                    quoted(EDITED)
                ),
                Some("second"),
            ),
        ];
        let mut ranks = Vec::new();
        for (replica, (sql, outcome)) in replicas.iter_mut().zip(&edits) {
            replica.exec(sql).await;
            replica.seal().await.unwrap();
            // An edit seals existence with its value, so both writes are existence versions.
            let clock = replica
                .count(&format!(
                    "SELECT max(clock) FROM sync_register_versions
                     WHERE table_id = {} AND row_key = {} AND group_id = {}",
                    VALUES.id.0,
                    quoted(&value),
                    value_group::EXISTS.get()
                ))
                .await;
            ranks.push((clock, replica.writer(), *outcome));
        }
        let expected: Vec<String> = ranks
            .iter()
            .max()
            .and_then(|(_, _, outcome)| *outcome)
            .map(str::to_string)
            .into_iter()
            .collect();
        converge(&mut replicas).await;
        assert_converged(&mut replicas).await;
        for replica in &mut replicas {
            assert_eq!(
                texts(
                    replica,
                    "SELECT text_value FROM project_custom_field_values"
                )
                .await,
                expected
            );
        }
    });
}

#[test]
fn projects_notes_views_added_concurrently_keep_two_views() {
    block_on(async {
        let mut replicas = shared(2, "").await;
        for (index, replica) in replicas.iter_mut().enumerate() {
            replica
                .exec(&format!(
                    "INSERT INTO project_views
                         (id, project_id, view_type, created_at, updated_at, order_key)
                     VALUES ('view-notes-{index}', {}, 'notes', {}, {}, {});",
                    quoted(PROJECT),
                    quoted(CREATED),
                    quoted(CREATED),
                    quoted(&rank(1)),
                ))
                .await;
        }
        converge(&mut replicas).await;
        assert_converged(&mut replicas).await;
        for replica in &mut replicas {
            assert_eq!(
                texts(
                    replica,
                    "SELECT id FROM project_views WHERE project_id = 'project-shared' AND view_type = 'notes' ORDER BY order_key, id"
                )
                .await,
                ["view-notes-0", "view-notes-1"]
            );
        }
    });
}

#[test]
fn projects_a_folder_made_primary_while_archived_converges_without_a_failure() {
    block_on(primary_made_while_archived(false));
}

/// The same race in a vault that holds a shared space, so seal and apply take the full path
/// through the firewall and containment instead of the open path of a personal vault.
#[test]
fn projects_a_folder_made_primary_while_archived_converges_on_the_full_path() {
    block_on(primary_made_while_archived(true));
}

/// One replica archives a folder while the other makes it the primary folder of its project.
async fn primary_made_while_archived(full: bool) {
    let created = quoted(CREATED);
    let sql = format!(
        "INSERT INTO project_working_folders
                 (id, project_id, display_name, kind, managed_relative_path, created_at, updated_at)
             VALUES ('working-folder:project-shared', {project}, 'Launch', 'managed',
                     'projects/project-shared', {created}, {created}),
                    ('folder-external', {project}, 'Repository', 'external', NULL,
                     {created}, {created});
             INSERT INTO project_primary_working_folders
                 (project_id, working_folder_id, created_at, updated_at)
             VALUES ({project}, 'working-folder:project-shared', {created}, {created});",
        project = quoted(PROJECT),
    );
    let mut replicas = shared(2, &sql).await;
    for replica in replicas.iter_mut() {
        if full {
            super::seal_firewall::Shared::found(replica, "project-unrelated", 0x5d).await;
        }
        assert_eq!(
            crate::scope::all_personal(&mut replica.conn).await.unwrap(),
            !full
        );
    }
    replicas[0]
        .exec(&format!(
            "UPDATE project_working_folders SET archived_at = {edited}, updated_at = {edited}
                 WHERE id = 'folder-external'",
            edited = quoted(EDITED)
        ))
        .await;
    replicas[1]
        .exec(&format!(
            "UPDATE project_primary_working_folders
                 SET working_folder_id = 'folder-external', updated_at = {}
                 WHERE project_id = 'project-shared'",
            quoted(EDITED)
        ))
        .await;
    converge(&mut replicas).await;
    assert_converged(&mut replicas).await;
    for replica in &mut replicas {
        assert_eq!(
            texts(
                replica,
                "SELECT p.working_folder_id || ':' || f.archived_at
                     FROM project_primary_working_folders p
                     JOIN project_working_folders f ON f.id = p.working_folder_id
                     WHERE p.project_id = 'project-shared'"
            )
            .await,
            [format!("folder-external:{EDITED}")]
        );
    }
}

/// A write of one timestamp group of `folder` alone.
fn folder_timestamp_write(folder: &str, group: GroupId, timestamp: &str) -> Change {
    Change {
        table: FOLDERS_TABLE,
        row: RowKey::new(folder).unwrap(),
        action: ChangeAction::Write,
        groups: vec![GroupValue::new(
            FOLDERS_TABLE,
            group,
            Value::new(vec![Field::Text(timestamp.to_string())]).unwrap(),
        )],
        replaced_by: None,
        cause: None,
    }
}

#[test]
fn folder_timestamps_must_be_rfc3339_utc() {
    block_on(async {
        let created = quoted(CREATED);
        let sql = format!(
            "INSERT INTO project_working_folders
                 (id, project_id, display_name, kind, managed_relative_path, created_at, updated_at)
             VALUES ({folder}, {project}, 'Repository', 'external', NULL, {created}, {created});",
            folder = quoted(EXTERNAL_FOLDER),
            project = quoted(PROJECT),
        );
        let refused: Vec<_> = [
            "not a timestamp at all",
            "2027-01-02T00:00:00.000+01:00",
            "2027-01-02 00:00:00.000Z",
            "2027-01-02t00:00:00.000Z",
            "2027-01-02T00:00:00.000z",
            "2027-01-02T23:59:60.000Z",
        ]
        .into_iter()
        .flat_map(|timestamp| {
            [
                (folder_group::ARCHIVED, timestamp),
                (folder_group::UPDATED, timestamp),
            ]
        })
        .collect();
        let mut replicas = shared(refused.len() + 2, &sql).await;
        let stored_timestamps = "SELECT updated_at || '|' || coalesce(archived_at, '-')
                                 FROM project_working_folders WHERE id = 'folder-external'";

        for (index, (group, timestamp)) in refused.into_iter().enumerate() {
            let forged = forge_change(
                &mut replicas[0],
                folder_timestamp_write(EXTERNAL_FOLDER, group, timestamp),
            )
            .await;
            let receiver = &mut replicas[index + 1];
            assert_eq!(
                receiver.receive(&[forged]).await,
                vec![StoreOutcome::Stored {
                    held: Some(HoldReason::Invalid)
                }],
                "{timestamp}"
            );
            receiver.apply_all().await.unwrap();
            assert_eq!(
                texts(receiver, stored_timestamps).await,
                [format!("{CREATED}|-")],
                "{timestamp}"
            );
        }

        let valid = forge_change(
            &mut replicas[0],
            folder_timestamp_write(EXTERNAL_FOLDER, folder_group::ARCHIVED, EDITED),
        )
        .await;
        let receiver = replicas.last_mut().unwrap();
        assert_eq!(
            receiver.receive(&[valid]).await,
            vec![StoreOutcome::Stored { held: None }]
        );
        receiver.apply_all().await.unwrap();
        assert_eq!(
            texts(receiver, stored_timestamps).await,
            [format!("{CREATED}|{EDITED}")]
        );
    });
}

/// The project's managed folder and an external folder.
fn folders_sql() -> String {
    let created = quoted(CREATED);
    format!(
        "INSERT INTO project_working_folders
             (id, project_id, display_name, kind, managed_relative_path, created_at, updated_at)
         VALUES ({managed}, {project}, 'Launch', 'managed', 'projects/project-shared',
                 {created}, {created}),
                ({external}, {project}, 'Repository', 'external', NULL, {created}, {created});",
        managed = quoted(MANAGED_FOLDER),
        external = quoted(EXTERNAL_FOLDER),
        project = quoted(PROJECT),
    )
}

/// The stored `archived_at` of `folder`, with `-` for null.
async fn stored_archive(replica: &mut Replica, folder: &str) -> Vec<String> {
    texts(
        replica,
        &format!(
            "SELECT coalesce(archived_at, '-') FROM project_working_folders WHERE id = {}",
            quoted(folder)
        ),
    )
    .await
}

/// The merge winner of the archive group of `folder`.
async fn archive_winner(replica: &mut Replica, folder: &str) -> Field {
    let versions = merge::versions(&replica.engine, &mut replica.conn, FOLDERS_TABLE, folder)
        .await
        .unwrap();
    let winners = merge::winners(&replica.engine, &FOLDERS, &versions);
    match winners[&folder_group::ARCHIVED].value.fields() {
        [field] => field.clone(),
        other => panic!("unexpected archive value {other:?}"),
    }
}

/// Every operation `replica` stores.
async fn stored_ops(replica: &mut Replica) -> usize {
    replica.ops_since(&VersionVector::new()).await.len()
}

#[test]
fn replicated_archive_of_a_managed_folder_materializes_unarchived() {
    block_on(async {
        let mut replicas = shared(3, &folders_sql()).await;
        let before = stored_ops(&mut replicas[1]).await;
        let forged = forge_change(
            &mut replicas[0],
            folder_timestamp_write(MANAGED_FOLDER, folder_group::ARCHIVED, EDITED),
        )
        .await;

        // The override needs no seal: a replica that only receives and applies holds it too.
        for receiver in &mut replicas[1..] {
            assert_eq!(
                receiver.receive(std::slice::from_ref(&forged)).await,
                vec![StoreOutcome::Stored { held: None }]
            );
            receiver.apply_all().await.unwrap();
            assert_eq!(stored_archive(receiver, MANAGED_FOLDER).await, ["-"]);
            assert_eq!(
                archive_winner(receiver, MANAGED_FOLDER).await,
                Field::Text(EDITED.to_string())
            );
            assert_eq!(receiver.seal().await.unwrap().sealed_ops, 0);
        }

        // An unrelated edit materializes the row again and restates nothing.
        replicas[2]
            .exec(&format!(
                "UPDATE project_working_folders SET display_name = 'Renamed' WHERE id = {}",
                quoted(MANAGED_FOLDER)
            ))
            .await;
        converge(&mut replicas).await;
        assert_converged(&mut replicas).await;
        for replica in &mut replicas {
            assert_eq!(stored_archive(replica, MANAGED_FOLDER).await, ["-"]);
            assert_eq!(
                archive_winner(replica, MANAGED_FOLDER).await,
                Field::Text(EDITED.to_string())
            );
        }
        assert_eq!(stored_ops(&mut replicas[1]).await, before + 2);
    });
}

#[test]
fn local_restore_of_an_archived_managed_folder_seals_a_null_archive() {
    block_on(async {
        let mut replicas = shared(2, &folders_sql()).await;
        let forged = forge_change(
            &mut replicas[1],
            folder_timestamp_write(MANAGED_FOLDER, folder_group::ARCHIVED, EDITED),
        )
        .await;
        replicas[0].receive(std::slice::from_ref(&forged)).await;
        replicas[0].apply_all().await.unwrap();

        // Applying materializes null, so the row only holds the timestamp if it is written past
        // the gated triggers and capture.
        replicas[0]
            .exec(&format!(
                "UPDATE sync_apply_state SET applying = 1 WHERE singleton = 1;
                 UPDATE project_working_folders SET archived_at = {} WHERE id = {};
                 UPDATE sync_apply_state SET applying = 0 WHERE singleton = 1;",
                quoted(EDITED),
                quoted(MANAGED_FOLDER)
            ))
            .await;
        assert_eq!(
            stored_archive(&mut replicas[0], MANAGED_FOLDER).await,
            [EDITED]
        );

        replicas[0]
            .exec(&format!(
                "UPDATE project_working_folders SET archived_at = NULL WHERE id = {}",
                quoted(MANAGED_FOLDER)
            ))
            .await;
        assert_eq!(replicas[0].seal().await.unwrap().sealed_ops, 1);
        converge(&mut replicas).await;
        assert_converged(&mut replicas).await;
        for replica in &mut replicas {
            assert_eq!(stored_archive(replica, MANAGED_FOLDER).await, ["-"]);
            assert_eq!(archive_winner(replica, MANAGED_FOLDER).await, Field::Null);
        }
    });
}

#[test]
fn replicated_archive_of_an_external_folder_stays_archived() {
    block_on(async {
        let mut replicas = shared(2, &folders_sql()).await;
        replicas[0]
            .exec(&format!(
                "UPDATE project_working_folders SET archived_at = {} WHERE id = {}",
                quoted(EDITED),
                quoted(EXTERNAL_FOLDER)
            ))
            .await;
        converge(&mut replicas).await;
        assert_converged(&mut replicas).await;
        for replica in &mut replicas {
            assert_eq!(stored_archive(replica, EXTERNAL_FOLDER).await, [EDITED]);
            assert_eq!(
                archive_winner(replica, EXTERNAL_FOLDER).await,
                Field::Text(EDITED.to_string())
            );
        }
    });
}

#[test]
fn projects_applied_rows_are_reported_under_their_table_names() {
    block_on(async {
        let mut replicas = shared(2, "").await;
        replicas[0].exec(&task_sql("task-a", "Draft", 1)).await;
        replicas[0].seal().await.unwrap();
        let (to, from) = pair(&mut replicas, 1, 0);
        let known = to.stored_vector().await;
        let ops = from.ops_since(&known).await;
        to.receive(&ops).await;
        let notices: Vec<ChangeNotice> = to
            .apply_all()
            .await
            .unwrap()
            .into_iter()
            .flat_map(|report| report.notices)
            .collect();
        assert!(
            notices.contains(&ChangeNotice {
                topic: TASKS.name,
                key: "task-a".to_string(),
            }),
            "{notices:?}"
        );
        assert!(
            !notices.iter().any(|notice| notice.topic == PROJECTS.name),
            "{notices:?}"
        );
    });
}

/// A tombstone of `folder` alone, which the engine never seals for a folder of a live project.
pub(super) fn folder_tombstone(folder: &str) -> Change {
    Change {
        table: FOLDERS_TABLE,
        row: RowKey::new(folder).unwrap(),
        action: ChangeAction::Tombstone,
        groups: Vec::new(),
        replaced_by: None,
        cause: None,
    }
}

/// SQL adding the shared project's folders and a Chat push approval on its managed folder.
pub(super) fn managed_folder_sql() -> String {
    format!(
        "{}{}",
        folders_sql(),
        folder_approval_sql(PROJECT, MANAGED_FOLDER)
    )
}

/// Every replica holding the shared project, its folders, and a Chat push approval on the
/// managed one.
pub(super) async fn shared_managed_folder(count: usize) -> Vec<Replica> {
    shared(count, &managed_folder_sql()).await
}

/// The folders of the shared project and the folders Chat push approvals in it name.
pub(super) async fn folders_and_approvals(replica: &mut Replica) -> (Vec<String>, Vec<String>) {
    let folders = texts(
        replica,
        "SELECT id FROM project_working_folders WHERE project_id = 'project-shared' ORDER BY id",
    )
    .await;
    let approvals = texts(
        replica,
        "SELECT approval.working_folder_id FROM chat_push_approvals approval
         JOIN chat_conversations conversation ON conversation.id = approval.conversation_id
         WHERE conversation.project_id = 'project-shared'",
    )
    .await;
    (folders, approvals)
}

/// The result of [`folders_and_approvals`] with both folders of the shared project kept.
pub(super) fn every_folder_and_approval() -> (Vec<String>, Vec<String>) {
    (
        vec![EXTERNAL_FOLDER.to_owned(), MANAGED_FOLDER.to_owned()],
        vec![MANAGED_FOLDER.to_owned()],
    )
}

/// `author`'s sealed operations with `forged` at their end.
async fn delivery_with(author: &mut Replica, forged: Vec<u8>) -> Vec<Vec<u8>> {
    let mut delivery = author.own_ops().await;
    delivery.push(forged);
    delivery
}

/// Receives and applies `ops` on `replica`.
async fn deliver(replica: &mut Replica, ops: &[Vec<u8>]) {
    replica.receive(ops).await;
    replica.apply_all().await.unwrap();
}

/// Pulls and applies everything `replicas[source]` holds on `replicas[target]`.
async fn pull_all(replicas: &mut [Replica], target: usize, source: usize) {
    let (target, source) = pair(replicas, target, source);
    target.pull(source).await;
    target.apply_all().await.unwrap();
}

#[test]
fn tombstone_of_a_managed_folder_keeps_it_while_the_project_lives() {
    block_on(async {
        // The second replica deletes the folder without having seen it, so its tombstone can
        // arrive on either side of the Create.
        let mut replicas = shared(4, "").await;
        replicas[0].exec(&managed_folder_sql()).await;
        replicas[0].seal().await.unwrap();
        replicas[1]
            .exec(&format!(
                "UPDATE projects SET name = 'Unrelated' WHERE id = {}",
                quoted(PROJECT)
            ))
            .await;
        replicas[1].seal().await.unwrap();
        let forged = forge_change(&mut replicas[1], folder_tombstone(MANAGED_FOLDER)).await;
        let delivery = delivery_with(&mut replicas[1], forged).await;

        // Neither replica seals, so the row stays with no repair write behind it.
        deliver(&mut replicas[2], &delivery).await;
        pull_all(&mut replicas, 2, 0).await;
        pull_all(&mut replicas, 3, 0).await;
        deliver(&mut replicas[3], &delivery).await;
        for replica in &mut replicas[2..] {
            assert_eq!(
                folders_and_approvals(replica).await,
                every_folder_and_approval(),
                "replica {} lost the folder",
                replica.index
            );
            replica.check_invariants().await;
        }

        converge(&mut replicas).await;
        assert_converged(&mut replicas).await;
        for replica in &mut replicas {
            assert_eq!(
                folders_and_approvals(replica).await,
                every_folder_and_approval()
            );
            assert_eq!(surfaced(replica).await, (0, 0));
        }

        // A kept row stays editable, and the edit replicates.
        replicas[2]
            .exec(&format!(
                "UPDATE project_working_folders
                 SET repository_kind = 'git', repository_identity = 'origin',
                     revision = revision + 1, updated_at = {}
                 WHERE id = {}",
                quoted(EDITED),
                quoted(MANAGED_FOLDER)
            ))
            .await;
        let report = replicas[2].seal().await.unwrap();
        assert!(report.invalid_rows.is_empty(), "{:?}", report.invalid_rows);
        assert!(report.sealed_ops > 0);
        converge(&mut replicas).await;
        assert_converged(&mut replicas).await;
        for replica in &mut replicas {
            assert_eq!(
                texts(
                    replica,
                    &format!(
                        "SELECT repository_identity FROM project_working_folders WHERE id = {}",
                        quoted(MANAGED_FOLDER)
                    ),
                )
                .await,
                ["origin"]
            );
            replica.check_invariants().await;
        }
    });
}

#[test]
fn kept_folder_with_an_unseen_edit_reports_no_recovery_offer() {
    block_on(async {
        let mut replicas = shared_managed_folder(3).await;
        replicas[2]
            .exec(&format!(
                "UPDATE project_working_folders SET display_name = 'Offline' WHERE id = {}",
                quoted(MANAGED_FOLDER)
            ))
            .await;
        replicas[2].seal().await.unwrap();
        let forged = forge_change(&mut replicas[0], folder_tombstone(MANAGED_FOLDER)).await;
        deliver(&mut replicas[1], std::slice::from_ref(&forged)).await;
        converge(&mut replicas).await;
        assert_converged(&mut replicas).await;
        for replica in &mut replicas {
            assert_eq!(
                folders_and_approvals(replica).await,
                every_folder_and_approval()
            );
            assert_eq!(surfaced(replica).await, (0, 0));
        }
    });
}

#[test]
fn project_deletion_removes_a_kept_folder_in_either_arrival_order() {
    block_on(async {
        let mut replicas = shared_managed_folder(4).await;
        let forged = forge_change(&mut replicas[1], folder_tombstone(MANAGED_FOLDER)).await;
        replicas[0]
            .exec(&format!(
                "DELETE FROM projects WHERE id = {}",
                quoted(PROJECT)
            ))
            .await;
        replicas[0].seal().await.unwrap();

        deliver(&mut replicas[2], std::slice::from_ref(&forged)).await;
        pull_all(&mut replicas, 2, 0).await;
        pull_all(&mut replicas, 3, 0).await;
        deliver(&mut replicas[3], std::slice::from_ref(&forged)).await;
        for replica in &mut replicas[2..] {
            assert_eq!(
                folders_and_approvals(replica).await,
                (Vec::new(), Vec::new()),
                "replica {} kept the folder",
                replica.index
            );
        }

        converge(&mut replicas).await;
        assert_converged(&mut replicas).await;
    });
}

#[test]
fn tombstone_of_an_external_folder_removes_it() {
    block_on(async {
        let mut replicas = shared_managed_folder(2).await;
        let forged = forge_change(&mut replicas[0], folder_tombstone(EXTERNAL_FOLDER)).await;
        deliver(&mut replicas[1], std::slice::from_ref(&forged)).await;
        assert_eq!(
            folders_and_approvals(&mut replicas[1]).await,
            (
                vec![MANAGED_FOLDER.to_owned()],
                vec![MANAGED_FOLDER.to_owned()]
            )
        );
    });
}

/// A tombstone of the shared project's Chat channel naming the managed folder as its cause.
fn channel_tombstone_caused_by_the_folder() -> Change {
    Change {
        table: CHANNELS_TABLE,
        row: RowKey::new(CHANNEL).unwrap(),
        action: ChangeAction::Tombstone,
        groups: Vec::new(),
        replaced_by: None,
        cause: Some(Cause {
            table: FOLDERS_TABLE,
            row: RowKey::new(MANAGED_FOLDER).unwrap(),
        }),
    }
}

/// Every replica holding the shared project's folders, after the last replica renamed the
/// Chat channel and sealed it without sharing it, and the first received a forged tombstone of
/// the managed folder with a forged channel tombstone it causes.
async fn forged_folder_and_channel_tombstones() -> Vec<Replica> {
    let mut replicas = shared_managed_folder(3).await;
    replicas[2]
        .exec(&format!(
            "UPDATE chat_channels SET name = 'offline' WHERE id = {}",
            quoted(CHANNEL)
        ))
        .await;
    replicas[2].seal().await.unwrap();
    let forged = forge_changes(
        &mut replicas[1],
        vec![
            folder_tombstone(MANAGED_FOLDER),
            channel_tombstone_caused_by_the_folder(),
        ],
    )
    .await;
    deliver(&mut replicas[0], std::slice::from_ref(&forged)).await;
    replicas
}

/// The roots of the recovery offers of a replica.
async fn offered_roots(replica: &mut Replica) -> Vec<(TableId, String)> {
    replica
        .engine
        .recovery_entries(&mut replica.conn, &replica.ctx)
        .await
        .unwrap()
        .into_iter()
        .map(|entry| (entry.table, entry.row_key))
        .collect()
}

#[test]
fn a_chat_tombstone_caused_by_a_kept_folder_is_offered_on_its_own() {
    block_on(async {
        let mut replicas = forged_folder_and_channel_tombstones().await;
        converge(&mut replicas).await;
        assert_converged(&mut replicas).await;
        for replica in &mut replicas {
            assert_eq!(
                folders_and_approvals(replica).await,
                every_folder_and_approval()
            );
            assert_eq!(
                offered_roots(replica).await,
                [(CHANNELS_TABLE, CHANNEL.to_owned())],
                "replica {}",
                replica.index
            );
        }
    });
}

#[test]
fn a_deleted_project_offers_what_its_forged_folder_tombstone_caused_under_the_project() {
    block_on(async {
        let mut replicas = forged_folder_and_channel_tombstones().await;
        replicas[0]
            .exec(&format!(
                "DELETE FROM projects WHERE id = {}",
                quoted(PROJECT)
            ))
            .await;
        replicas[0].seal().await.unwrap();
        converge(&mut replicas).await;
        assert_converged(&mut replicas).await;
        for replica in &mut replicas {
            assert_eq!(
                folders_and_approvals(replica).await,
                (Vec::new(), Vec::new())
            );
            assert_eq!(
                offered_roots(replica).await,
                [(PROJECTS_TABLE, PROJECT.to_owned())],
                "replica {}",
                replica.index
            );
        }
    });
}

const OTHER_PROJECT: &str = "project-other";

/// SQL adding a second project to the shared group.
fn other_project_sql() -> String {
    format!(
        "INSERT INTO projects (id, name, created_at, updated_at) VALUES ({other}, 'Other', {created}, {created}); INSERT INTO collaboration_placements (id, group_id, order_key) VALUES ({other}, {}, {});",
        quoted(GROUP),
        quoted(&rank(2)),
        other = quoted(OTHER_PROJECT),
        created = quoted(CREATED),
    )
}

/// The stored project and kind of `folder` as `project|kind`.
async fn folder_owner(replica: &mut Replica, folder: &str) -> Vec<String> {
    texts(
        replica,
        &format!(
            "SELECT project_id || '|' || kind FROM project_working_folders WHERE id = {}",
            quoted(folder)
        ),
    )
    .await
}

/// The operation `replica`'s writer seals with `change` at `clock`, below any clock an honest
/// writer would choose, so a Create wins an immutable minimum it did not see.
async fn forge_at(replica: &mut Replica, change: Change, clock: Hlc) -> Vec<u8> {
    let revision = view(replica).await.revision;
    let last = replica
        .own_ops()
        .await
        .pop()
        .expect("the replica has sealed");
    seal_at(
        &last,
        &replica.identity.key,
        Content::Changes(vec![change]),
        revision,
        clock,
    )
}

/// Seals an unrelated project rename on `replica`, so it has a writer chain to forge on.
async fn seal_unrelated_edit(replica: &mut Replica, name: &str) {
    replica
        .exec(&format!(
            "UPDATE projects SET name = {} WHERE id = {}",
            quoted(name),
            quoted(PROJECT)
        ))
        .await;
    replica.seal().await.unwrap();
}

/// A forged full Create of the managed folder's key with `created` as its creation group, at a
/// clock that wins the immutable minimum, followed by a forged tombstone of that key from
/// another writer. Neither forger saw the honest Create. Every replica keeps the managed row of
/// the shared project, whether the honest Create or the forgery arrives first.
async fn assert_forged_managed_key_create_is_held(created: Vec<Field>) {
    const HONEST_FIRST: usize = 3;
    const FORGED_FIRST: usize = 4;
    let mut replicas = shared(5, &other_project_sql()).await;
    replicas[0].exec(&managed_folder_sql()).await;
    replicas[0].seal().await.unwrap();
    let honest = sealed_change(
        &mut replicas[0],
        FOLDERS_TABLE,
        MANAGED_FOLDER,
        ChangeAction::Create,
    )
    .await;
    seal_unrelated_edit(&mut replicas[1], "Create forger").await;
    seal_unrelated_edit(&mut replicas[2], "Tombstone forger").await;
    let forged_create = forge_at(
        &mut replicas[1],
        with_group(honest, folder_group::CREATED, created),
        Hlc::new(1, 0),
    )
    .await;
    let create_delivery = delivery_with(&mut replicas[1], forged_create).await;
    let forged_tombstone = forge_change(&mut replicas[2], folder_tombstone(MANAGED_FOLDER)).await;
    let tombstone_delivery = delivery_with(&mut replicas[2], forged_tombstone).await;

    pull_all(&mut replicas, HONEST_FIRST, 0).await;
    for receiver in [HONEST_FIRST, FORGED_FIRST] {
        let outcomes = replicas[receiver].receive(&create_delivery).await;
        assert_eq!(
            outcomes.last(),
            Some(&StoreOutcome::Stored {
                held: Some(HoldReason::Invalid)
            }),
            "replica {receiver} admitted the forged Create"
        );
        replicas[receiver].apply_all().await.unwrap();
        deliver(&mut replicas[receiver], &tombstone_delivery).await;
    }
    pull_all(&mut replicas, FORGED_FIRST, 0).await;
    for replica in &mut replicas[HONEST_FIRST..] {
        assert_eq!(
            folder_owner(replica, MANAGED_FOLDER).await,
            [format!("{PROJECT}|managed")],
            "replica {}",
            replica.index
        );
        assert_eq!(
            folders_and_approvals(replica).await,
            every_folder_and_approval()
        );
        replica.check_invariants().await;
    }

    // The forger's own writer would hold its forged operation and stop sealing, so only the
    // honest replicas converge.
    replicas.remove(1);
    converge(&mut replicas).await;
    assert_converged(&mut replicas).await;
    for replica in &mut replicas {
        assert_eq!(
            folder_owner(replica, MANAGED_FOLDER).await,
            [format!("{PROJECT}|managed")]
        );
    }
}

#[test]
fn a_forged_external_create_on_a_managed_key_is_held() {
    block_on(assert_forged_managed_key_create_is_held(vec![
        Field::Text(PROJECT.to_owned()),
        Field::Text("external".to_owned()),
        Field::Null,
        Field::Integer(0),
        Field::Text(CREATED.to_owned()),
    ]));
}

#[test]
fn a_forged_external_create_under_another_project_on_a_managed_key_is_held() {
    block_on(assert_forged_managed_key_create_is_held(vec![
        Field::Text(OTHER_PROJECT.to_owned()),
        Field::Text("external".to_owned()),
        Field::Null,
        Field::Integer(0),
        Field::Text(CREATED.to_owned()),
    ]));
}

#[test]
fn a_forged_managed_create_of_another_project_on_a_managed_key_is_held() {
    block_on(assert_forged_managed_key_create_is_held(vec![
        Field::Text(OTHER_PROJECT.to_owned()),
        Field::Text("managed".to_owned()),
        Field::Text(format!("projects/{OTHER_PROJECT}")),
        Field::Integer(0),
        Field::Text(CREATED.to_owned()),
    ]));
}

#[test]
fn an_external_folder_with_a_client_key_replicates() {
    const CLIENT_FOLDER: &str = "working-folder:external:0f8e2c4a-6b1d-4e3f-9a7c-5d2b8e1f0a63";
    block_on(async {
        let created = quoted(CREATED);
        let mut replicas = shared(
            2,
            &format!(
                "INSERT INTO project_working_folders
                     (id, project_id, display_name, kind, managed_relative_path, created_at,
                      updated_at)
                 VALUES ({folder}, {project}, 'Repository', 'external', NULL, {created},
                         {created});",
                folder = quoted(CLIENT_FOLDER),
                project = quoted(PROJECT),
            ),
        )
        .await;
        assert_eq!(
            folder_owner(&mut replicas[1], CLIENT_FOLDER).await,
            [format!("{PROJECT}|external")]
        );
        assert_converged(&mut replicas).await;
    });
}
