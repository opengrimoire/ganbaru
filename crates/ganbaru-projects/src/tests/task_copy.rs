use super::*;
use crate::task_copy::{ProjectTaskCopyRequest, copy_task_to_project};
use ganbaru_contacts::PersonKeyPair;

fn person_of(seed: u8) -> String {
    PersonKeyPair::from_seed(&[seed; 32])
        .unwrap()
        .public_key()
        .contact_id()
}

/// Adds project `project-b` with an open and a hidden section, a not started, a done, and a
/// deleted status, a tag named like one of `project-a`, and a custom priority.
async fn insert_destination(pool: &SqlitePool) {
    let statements = [
        (
            "project",
            "INSERT INTO projects (id, name, icon) VALUES ('project-b', 'Project B', 'lucide:folder');
             INSERT INTO collab_placements (id, group_id, order_key) VALUES ('project-b', 'group-a', 'a2')",
        ),
        (
            "sections",
            "INSERT INTO project_sections (id, project_id, name, order_key, hidden_at)
             VALUES ('section-b-hidden', 'project-b', 'Hidden', 'Zz', '2026-01-01T00:00:00.000Z'),
                    ('section-b', 'project-b', 'Inbox', 'a1', NULL)",
        ),
        (
            "statuses",
            "INSERT INTO project_statuses (id, project_id, name, category, order_key, terminal, deleted_at)
             VALUES ('status-b-gone', 'project-b', 'Gone', 'not_started', 'Zz', 0, '2026-01-01T00:00:00.000Z'),
                    ('status-b', 'project-b', 'Backlog', 'not_started', 'a1', 0, NULL),
                    ('status-b-done', 'project-b', 'Shipped', 'done', 'a2', 1, NULL)",
        ),
        (
            "priorities",
            "INSERT INTO project_priorities (id, project_id, name, color, order_key, sync_key)
             VALUES ('urgent', 'project-b', 'Urgent', 3, 'a1', 'priority-key-urgent')",
        ),
        (
            "tags",
            "INSERT INTO project_tags (id, project_id, name, order_key)
             VALUES ('tag-a', 'project-a', 'Design', 'a1'),
                    ('tag-a-other', 'project-a', 'Only here', 'a2'),
                    ('tag-b', 'project-b', 'Design', 'a1')",
        ),
    ];
    for (what, statement) in statements {
        sqlx::raw_sql(statement)
            .execute(pool)
            .await
            .unwrap_or_else(|error| panic!("insert destination {what}: {error}"));
    }
}

/// Gives `task-a` everything a copy decides about: fields, reminders, a priority the
/// destination lacks, a checklist, a subtask, an archived subtask, tags, `people` as both
/// assignees and reviewers, a custom field value, a dependency, and history.
async fn dress_source(pool: &SqlitePool, people: &[String]) {
    let statements = [
        (
            "fields",
            "UPDATE project_tasks
             SET description = 'Draft the plan', priority = 'high', task_type = 'milestone',
                 estimate_minutes = 90, start_date = '2026-03-01', start_time = '09:00',
                 start_reminder_minutes = 15, due_date = '2026-03-02', due_time = '17:00',
                 due_reminder_minutes = 30, blocker_reason = 'Waiting', milestone = 1
             WHERE id = 'task-a'",
        ),
        (
            "checklist",
            "INSERT INTO project_checklist_items (id, task_id, title, completed_at, order_key)
             VALUES ('item-2', 'task-a', 'Second', NULL, 'a2'),
                    ('item-1', 'task-a', 'First', '2026-02-01T00:00:00.000Z', 'a1')",
        ),
        (
            "subtasks",
            "INSERT INTO project_tasks
                (id, project_id, section_id, status_id, parent_task_id, title, section_order_key,
                 status_order_key, archived_at)
             VALUES ('sub-open', 'project-a', 'section-a', 'status-a', 'task-a', 'Open subtask', 'a1', 'a1', NULL),
                    ('sub-archived', 'project-a', 'section-a', 'status-a', 'task-a', 'Archived subtask', 'a2', 'a2',
                     '2026-02-01T00:00:00.000Z')",
        ),
        (
            "tag links",
            "INSERT INTO project_task_tag_links (task_id, tag_id, sync_key)
             VALUES ('task-a', 'tag-a', 'link-design'), ('task-a', 'tag-a-other', 'link-only-here')",
        ),
        (
            "custom field",
            "INSERT INTO project_custom_fields (id, project_id, name, field_type, order_key)
             VALUES ('note', 'project-a', 'Note', 'text', 'a1');
             INSERT INTO project_custom_field_values (task_id, field_id, text_value, sync_key) VALUES ('task-a', 'note', 'kept home', 'value-note')",
        ),
        (
            "dependency",
            "INSERT INTO project_task_dependencies (id, sync_key, blocking_task_id, blocked_task_id)
             VALUES ('dep', 'dep', 'task-b', 'task-a')",
        ),
        (
            "history",
            "INSERT INTO project_task_change_events (id, task_id, event_type) VALUES ('history', 'task-a', 'created')",
        ),
    ];
    for (what, statement) in statements {
        sqlx::raw_sql(statement)
            .execute(pool)
            .await
            .unwrap_or_else(|error| panic!("dress source {what}: {error}"));
    }
    for table in ["project_task_assignees", "project_task_reviewers"] {
        for person_id in people {
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "INSERT INTO {table} (task_id, person_id, sync_key)
                 VALUES ('task-a', ?1, '{table}-' || ?1)"
            )))
            .bind(person_id)
            .execute(pool)
            .await
            .unwrap();
        }
    }
}

fn request(section_id: Option<&str>, status_id: Option<&str>) -> ProjectTaskCopyRequest {
    ProjectTaskCopyRequest {
        task_id: "task-a".to_string(),
        project_id: "project-b".to_string(),
        section_id: section_id.map(str::to_string),
        status_id: status_id.map(str::to_string),
    }
}

async fn task(pool: &SqlitePool, id: &str) -> ProjectTaskRow {
    sqlx::query_as("SELECT * FROM project_tasks WHERE id = ?")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn count(pool: &SqlitePool, sql: &str, task_id: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_string()))
        .bind(task_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[test]
fn copy_keeps_the_task_fields_and_maps_its_rows_to_the_destination() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        insert_destination(&pool).await;
        let kept = person_of(1);
        let gone = person_of(2);
        dress_source(&pool, &[kept.clone(), gone.clone()]).await;

        let copy = copy_task_to_project(&pool, &request(None, None), std::slice::from_ref(&kept))
            .await
            .unwrap();

        assert_ne!(copy.task_id, "task-a");
        assert_eq!(copy.dropped_assignees, vec![gone.clone()]);
        assert_eq!(copy.dropped_reviewers, vec![gone]);
        let copied = task(&pool, &copy.task_id).await;
        assert_eq!(copied.project_id, "project-b");
        assert_eq!(copied.section_id, "section-b", "the first open section");
        assert_eq!(
            copied.status_id, "status-b",
            "the first live status of the category"
        );
        assert_eq!(copied.parent_task_id, None);
        assert_eq!(copied.title, "task-a");
        assert_eq!(copied.description, "Draft the plan");
        assert_eq!(
            copied.priority, "normal",
            "the destination lacks the priority"
        );
        assert_eq!(copied.task_type, "milestone");
        assert_eq!(copied.estimate_minutes, Some(90));
        assert_eq!(copied.start_time.as_deref(), Some("09:00"));
        assert_eq!(copied.due_date.as_deref(), Some("2026-03-02"));
        assert_eq!(
            copied.start_reminder_minutes,
            Some(15),
            "a personal destination keeps reminders"
        );
        assert_eq!(copied.due_reminder_minutes, Some(30));
        assert_eq!(copied.blocker_reason.as_deref(), Some("Waiting"));
        assert_eq!(copied.milestone, 1);
        assert_eq!(copied.completed_at, None);

        let checklist: Vec<(String, Option<String>)> = sqlx::query_as(
            "SELECT title, completed_at FROM project_checklist_items WHERE task_id = ?
             ORDER BY order_key",
        )
        .bind(&copy.task_id)
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(
            checklist,
            vec![
                (
                    "First".to_string(),
                    Some("2026-02-01T00:00:00.000Z".to_string())
                ),
                ("Second".to_string(), None),
            ]
        );
        let tags: Vec<String> =
            sqlx::query_scalar("SELECT tag_id FROM project_task_tag_links WHERE task_id = ?")
                .bind(&copy.task_id)
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(
            tags,
            vec!["tag-b".to_string()],
            "only tags the destination names"
        );
        let people: Vec<String> =
            sqlx::query_scalar("SELECT person_id FROM project_task_assignees WHERE task_id = ?")
                .bind(&copy.task_id)
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(people, vec![kept.clone()]);
        let reviewers: Vec<String> =
            sqlx::query_scalar("SELECT person_id FROM project_task_reviewers WHERE task_id = ?")
                .bind(&copy.task_id)
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(reviewers, vec![kept]);

        for (table, sql) in [
            (
                "custom field values",
                "SELECT COUNT(*) FROM project_custom_field_values WHERE task_id = ?",
            ),
            (
                "dependencies",
                "SELECT COUNT(*) FROM project_task_dependencies WHERE blocked_task_id = ?1 OR blocking_task_id = ?1",
            ),
        ] {
            assert_eq!(count(&pool, sql, &copy.task_id).await, 0, "{table}");
        }
        let history: Vec<String> = sqlx::query_scalar(
            "SELECT event_type FROM project_task_change_events WHERE task_id = ?",
        )
        .bind(&copy.task_id)
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(
            history,
            vec!["created".to_string()],
            "the original's history stays home"
        );
    });
}

#[test]
fn copy_carries_open_subtasks_and_leaves_the_original_untouched() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        insert_destination(&pool).await;
        dress_source(&pool, &[]).await;
        let before = serde_json::to_value(task(&pool, "task-a").await).unwrap();

        let copy = copy_task_to_project(&pool, &request(Some("section-b"), Some("status-b")), &[])
            .await
            .unwrap();

        assert_eq!(
            copy.subtask_ids.len(),
            1,
            "an archived subtask stays behind"
        );
        let subtask = task(&pool, &copy.subtask_ids[0]).await;
        assert_eq!(subtask.title, "Open subtask");
        assert_eq!(
            subtask.parent_task_id.as_deref(),
            Some(copy.task_id.as_str())
        );
        assert_eq!(subtask.project_id, "project-b");
        assert_eq!(subtask.status_id, "status-b");
        assert_eq!(
            serde_json::to_value(task(&pool, "task-a").await).unwrap(),
            before,
            "the original is archived by a separate change once the copy commits"
        );
        assert_eq!(
            count(
                &pool,
                "SELECT COUNT(*) FROM project_tasks WHERE parent_task_id = ?",
                "task-a"
            )
            .await,
            2
        );
    });
}

#[test]
fn copy_into_a_shared_project_leaves_reminders_behind() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        insert_destination(&pool).await;
        dress_source(&pool, &[]).await;
        share_project_fixture(&pool, "project-b", "pending").await;

        let copy = copy_task_to_project(&pool, &request(None, None), &[])
            .await
            .unwrap();

        let copied = task(&pool, &copy.task_id).await;
        assert_eq!(copied.start_reminder_minutes, None);
        assert_eq!(copied.due_reminder_minutes, None);
        assert_eq!(
            copied.start_date.as_deref(),
            Some("2026-03-01"),
            "dates stay"
        );
    });
}

#[test]
fn copy_into_a_done_status_completes_the_copy_and_keeps_a_held_priority() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        insert_destination(&pool).await;
        complete_fixture_task(&pool, "task-a", "2026-02-03T00:00:00.000Z").await;
        sqlx::query("UPDATE project_tasks SET priority = 'urgent' WHERE id = 'task-a'")
            .execute(&pool)
            .await
            .unwrap();

        let mapped = copy_task_to_project(&pool, &request(None, None), &[])
            .await
            .unwrap();
        let picked = copy_task_to_project(&pool, &request(None, Some("status-b")), &[])
            .await
            .unwrap();

        let mapped = task(&pool, &mapped.task_id).await;
        assert_eq!(
            mapped.status_id, "status-b-done",
            "a done task maps to a done status"
        );
        assert_eq!(
            mapped.completed_at.as_deref(),
            Some("2026-02-03T00:00:00.000Z")
        );
        assert_eq!(mapped.priority, "urgent");
        let picked = task(&pool, &picked.task_id).await;
        assert_eq!(picked.status_id, "status-b");
        assert_eq!(picked.completed_at, None, "an open status reopens the copy");
    });
}

#[test]
fn copy_refuses_a_section_or_status_outside_the_destination_and_writes_nothing() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        insert_destination(&pool).await;
        let tasks = |pool: SqlitePool| async move {
            sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM project_tasks")
                .fetch_one(&pool)
                .await
                .unwrap()
        };
        let before = tasks(pool.clone()).await;

        for (section, status) in [
            (Some("section-a"), None),
            (None, Some("status-a")),
            (None, Some("status-b-gone")),
            (Some("missing"), None),
        ] {
            assert!(
                copy_task_to_project(&pool, &request(section, status), &[])
                    .await
                    .is_err(),
                "{section:?} {status:?}"
            );
        }
        let mut missing = request(None, None);
        missing.task_id = "missing".to_string();
        assert!(copy_task_to_project(&pool, &missing, &[]).await.is_err());
        let mut blank = request(None, None);
        blank.project_id = " ".to_string();
        assert!(copy_task_to_project(&pool, &blank, &[]).await.is_err());
        assert_eq!(tasks(pool.clone()).await, before);
    });
}

#[test]
fn copy_refuses_a_destination_without_an_open_section_or_live_status() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        insert_destination(&pool).await;
        sqlx::query("UPDATE project_sections SET archived_at = '2026-01-01T00:00:00.000Z', hidden_at = NULL WHERE id = 'section-b'")
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(
            copy_task_to_project(&pool, &request(None, Some("status-b")), &[]).await,
            Err("project has no open section to copy into".to_string())
        );
        sqlx::query("UPDATE project_statuses SET deleted_at = '2026-01-01T00:00:00.000Z' WHERE project_id = 'project-b'")
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(
            copy_task_to_project(&pool, &request(Some("section-b-hidden"), None), &[]).await,
            Err("project has no live status to copy into".to_string())
        );
    });
}
