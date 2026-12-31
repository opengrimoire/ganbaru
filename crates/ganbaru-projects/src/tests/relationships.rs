use super::*;
use crate::mutations::{ensure_dependency_has_no_cycle, tag_for_task_tag_link};
use crate::relationship_commands::link_task_event_with_project_assignment;

#[test]
fn dependency_cycle_detection_rejects_reverse_chain() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        sqlx::query(
            "INSERT INTO project_task_dependencies
                (id, sync_key, blocking_task_id, blocked_task_id, dependency_type)
             VALUES ('dependency-a-b', 'dependency-a-b', 'task-a', 'task-b', 'blocks')",
        )
        .execute(&pool)
        .await
        .unwrap();

        let mut tx = pool.begin().await.unwrap();
        let result = ensure_dependency_has_no_cycle(&mut tx, "task-b", "task-a").await;

        assert_eq!(result, Err("dependency would create a cycle".to_string()));
    });
}

#[test]
fn dependency_cycle_detection_allows_forward_chain() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        sqlx::query(
            "INSERT INTO project_task_dependencies
                (id, sync_key, blocking_task_id, blocked_task_id, dependency_type)
             VALUES ('dependency-a-b', 'dependency-a-b', 'task-a', 'task-b', 'blocks')",
        )
        .execute(&pool)
        .await
        .unwrap();

        let mut tx = pool.begin().await.unwrap();
        let result = ensure_dependency_has_no_cycle(&mut tx, "task-c", "task-a").await;

        assert_eq!(result, Ok(()));
    });
}

#[test]
fn task_tag_link_rejects_tags_from_another_project() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        sqlx::query(
            "INSERT INTO projects (id, name) VALUES ('project-b', 'Project B'); INSERT INTO collaboration_placements (id, group_id, order_key) VALUES ('project-b', 'group-a', 'a2')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO project_sections (id, project_id, name, order_key)
             VALUES ('section-b', 'project-b', 'General', 'a1')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO project_statuses (id, project_id, name, category, order_key, terminal)
             VALUES ('status-b', 'project-b', 'To do', 'not_started', 'a1', 0)",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO project_tasks (id, project_id, section_id, status_id, title, section_order_key, status_order_key)
             VALUES ('task-other', 'project-b', 'section-b', 'status-b', 'Other task', 'a0', 'a0')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO project_tags (id, project_id, name, order_key)
             VALUES ('tag-a', 'project-a', 'Backend', 'a1')",
        )
        .execute(&pool)
        .await
        .unwrap();

        let mut tx = pool.begin().await.unwrap();
        let result = tag_for_task_tag_link(&mut tx, "task-other", "tag-a").await;

        assert_eq!(
            result,
            Err("tag must belong to the task project".to_string())
        );
    });
}

#[test]
fn task_event_link_assigns_missing_event_project() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        sqlx::query(
            "INSERT INTO calendar_events (id, title, start_time, end_time)
             VALUES ('event-a', 'Focus block', '2026-06-12T15:00:00Z', '2026-06-12T16:00:00Z')",
        )
        .execute(&pool)
        .await
        .unwrap();
        let link = ProjectTaskEventLinkCreate {
            task_id: "task-a".to_string(),
            event_id: "event-a".to_string(),
            link_kind: "scheduled".to_string(),
        };

        let mut tx = pool.begin().await.unwrap();
        link_task_event_with_project_assignment(&mut tx, &link)
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let event_project_id: Option<String> =
            sqlx::query_scalar("SELECT project_id FROM calendar_events WHERE id = 'event-a'")
                .fetch_one(&pool)
                .await
                .unwrap();
        let link_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*)
             FROM project_task_event_links
             WHERE task_id = 'task-a' AND event_id = 'event-a'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        let history_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*)
             FROM project_task_change_events
             WHERE task_id = 'task-a'
               AND event_type = 'scheduled'
               AND field_name = 'event_id'
               AND new_value = 'event-a'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();

        assert_eq!(event_project_id.as_deref(), Some("project-a"));
        assert_eq!(link_count, 1);
        assert_eq!(history_count, 1);
    });
}

/// An unlinked event, `event-a`, for the link tests.
async fn insert_dentist_event(pool: &SqlitePool) {
    sqlx::raw_sql(
        "INSERT INTO calendar_events (id, title, start_time, end_time)
         VALUES ('event-a', 'Dentist', '2026-06-12T15:00:00Z', '2026-06-12T16:00:00Z');",
    )
    .execute(pool)
    .await
    .unwrap();
}

#[test]
fn task_event_link_and_unlink_on_a_personal_project_record_task_activity() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        insert_dentist_event(&pool).await;
        let link = ProjectTaskEventLinkCreate {
            task_id: "task-a".to_string(),
            event_id: "event-a".to_string(),
            link_kind: "scheduled".to_string(),
        };
        let mut tx = pool.begin().await.unwrap();
        link_task_event_with_project_assignment(&mut tx, &link)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        crate::relationship_commands::unlink_task_event(
            &pool,
            "task-a".to_string(),
            "event-a".to_string(),
        )
        .await
        .unwrap();
        let activity: Vec<String> = sqlx::query_scalar(
            "SELECT event_type FROM project_task_change_events
             WHERE task_id = 'task-a' AND (old_value = 'event-a' OR new_value = 'event-a')
             ORDER BY event_type",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(activity, ["event_unlinked", "scheduled"]);
    });
}

/// Before a project is shared, the activity that names Calendar events goes, so the space never
/// restates a person's event ids; the rest of the task history and other projects stay.
#[test]
fn forgetting_event_activity_before_a_project_share_keeps_the_other_history() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        insert_dentist_event(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO projects (id, name) VALUES ('project-b', 'Project B');
             INSERT INTO project_sections (id, project_id, name, order_key)
             VALUES ('section-b', 'project-b', 'General', 'a1');
             INSERT INTO project_statuses (id, project_id, name, category, order_key, terminal)
             VALUES ('status-b', 'project-b', 'To do', 'not_started', 'a1', 0);
             INSERT INTO project_tasks
                (id, project_id, section_id, status_id, title, section_order_key, status_order_key)
             VALUES ('task-other', 'project-b', 'section-b', 'status-b', 'Other', 'a1', 'a1');
             INSERT INTO calendar_events (id, title, start_time, end_time)
             VALUES ('event-b', 'Gym', '2026-06-13T15:00:00Z', '2026-06-13T16:00:00Z');",
        )
        .execute(&pool)
        .await
        .unwrap();
        for (task_id, event_id) in [("task-a", "event-a"), ("task-other", "event-b")] {
            let mut tx = pool.begin().await.unwrap();
            link_task_event_with_project_assignment(
                &mut tx,
                &ProjectTaskEventLinkCreate {
                    task_id: task_id.to_string(),
                    event_id: event_id.to_string(),
                    link_kind: "scheduled".to_string(),
                },
            )
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }
        crate::relationship_commands::unlink_task_event(
            &pool,
            "task-a".to_string(),
            "event-a".to_string(),
        )
        .await
        .unwrap();
        let mut tx = pool.begin().await.unwrap();
        crate::history::insert_task_change_event(
            &mut tx,
            "task-b",
            "updated",
            Some("title"),
            Some("task-b"),
            Some("Renamed"),
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let mut conn = pool.acquire().await.unwrap();
        assert_eq!(
            crate::forget_event_activity(&mut conn, "project-a")
                .await
                .unwrap(),
            2
        );
        assert_eq!(
            crate::forget_event_activity(&mut conn, "project-a")
                .await
                .unwrap(),
            0
        );
        let left: Vec<(String, String)> = sqlx::query_as(
            "SELECT task_id, event_type FROM project_task_change_events
             WHERE task_id IN ('task-a', 'task-b', 'task-other')
             ORDER BY task_id, event_type",
        )
        .fetch_all(&mut *conn)
        .await
        .unwrap();
        assert_eq!(
            left,
            [
                ("task-b".to_string(), "updated".to_string()),
                ("task-other".to_string(), "scheduled".to_string()),
            ]
        );
    });
}

#[test]
fn task_event_link_on_a_shared_project_keeps_the_event_out_of_task_activity() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        share_project_fixture(&pool, "project-a", "pending").await;
        insert_dentist_event(&pool).await;
        let link = ProjectTaskEventLinkCreate {
            task_id: "task-a".to_string(),
            event_id: "event-a".to_string(),
            link_kind: "scheduled".to_string(),
        };

        let mut tx = pool.begin().await.unwrap();
        link_task_event_with_project_assignment(&mut tx, &link)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let linked: (i64, Option<String>) = sqlx::query_as(
            "SELECT (SELECT COUNT(*) FROM project_task_event_links
                     WHERE task_id = 'task-a' AND event_id = 'event-a'),
                    (SELECT project_id FROM calendar_events WHERE id = 'event-a')",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(linked, (1, Some("project-a".to_string())));

        crate::relationship_commands::unlink_task_event(
            &pool,
            "task-a".to_string(),
            "event-a".to_string(),
        )
        .await
        .unwrap();
        let activity: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM project_task_change_events
             WHERE task_id = 'task-a' AND (old_value = 'event-a' OR new_value = 'event-a')",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(activity, 0);
    });
}

#[test]
fn task_event_link_rejects_event_from_another_project() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        sqlx::query(
            "INSERT INTO projects (id, name) VALUES ('project-b', 'Project B'); INSERT INTO collaboration_placements (id, group_id, order_key) VALUES ('project-b', 'group-a', 'a2')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO calendar_events (id, title, start_time, end_time, project_id)
             VALUES (
                'event-b',
                'Other focus block',
                '2026-06-12T15:00:00Z',
                '2026-06-12T16:00:00Z',
                'project-b'
             )",
        )
        .execute(&pool)
        .await
        .unwrap();
        let link = ProjectTaskEventLinkCreate {
            task_id: "task-a".to_string(),
            event_id: "event-b".to_string(),
            link_kind: "scheduled".to_string(),
        };

        let mut tx = pool.begin().await.unwrap();
        let result = link_task_event_with_project_assignment(&mut tx, &link).await;

        assert_eq!(
            result,
            Err("calendar event does not belong to the task project".to_string())
        );
    });
}

#[test]
fn task_event_link_refuses_a_new_task_past_the_per_event_bound() {
    use crate::relationship_commands::{MAX_TASK_EVENT_LINK_ID_BYTES, MAX_TASK_LINKS_PER_EVENT};
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        sqlx::query(
            "INSERT INTO calendar_events (id, title, start_time, end_time, project_id)
             VALUES ('event-a', 'Focus block', '2026-06-12T15:00:00Z', '2026-06-12T16:00:00Z',
                     'project-a')",
        )
        .execute(&pool)
        .await
        .unwrap();
        for index in 0..MAX_TASK_LINKS_PER_EVENT {
            let task_id = format!("bulk-{index:03}");
            let order_key = format!("c{index:03}");
            sqlx::query(
                "INSERT INTO project_tasks
                    (id, project_id, section_id, status_id, title, section_order_key,
                     status_order_key)
                 VALUES (?, 'project-a', 'section-a', 'status-a', ?, ?, ?)",
            )
            .bind(&task_id)
            .bind(&task_id)
            .bind(&order_key)
            .bind(&order_key)
            .execute(&pool)
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO project_task_event_links (task_id, event_id, link_kind, sync_key)
                 VALUES (?, 'event-a', 'scheduled', ?)",
            )
            .bind(&task_id)
            .bind(crate::keys::task_event_key(&task_id, "event-a").unwrap())
            .execute(&pool)
            .await
            .unwrap();
        }
        let link = |task_id: &str, event_id: &str, link_kind: &str| ProjectTaskEventLinkCreate {
            task_id: task_id.to_string(),
            event_id: event_id.to_string(),
            link_kind: link_kind.to_string(),
        };

        let mut tx = pool.begin().await.unwrap();
        let refused = link_task_event_with_project_assignment(
            &mut tx,
            &link("task-a", "event-a", "scheduled"),
        )
        .await
        .unwrap_err();
        assert!(
            refused.contains(&MAX_TASK_LINKS_PER_EVENT.to_string()),
            "{refused}"
        );
        link_task_event_with_project_assignment(&mut tx, &link("bulk-000", "event-a", "reference"))
            .await
            .unwrap();
        let long_id = "e".repeat(MAX_TASK_EVENT_LINK_ID_BYTES + 1);
        let refused = link_task_event_with_project_assignment(
            &mut tx,
            &link("task-a", &long_id, "scheduled"),
        )
        .await
        .unwrap_err();
        assert!(
            refused.contains(&MAX_TASK_EVENT_LINK_ID_BYTES.to_string()),
            "{refused}"
        );
        tx.commit().await.unwrap();

        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM project_task_event_links WHERE event_id = 'event-a'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(count, MAX_TASK_LINKS_PER_EVENT as i64);
    });
}

/// SQLite `GLOB` pattern for the `strftime('%Y-%m-%dT%H:%M:%fZ', 'now')` timestamps every Projects writer stores, so
/// `updated_at` values compare and sort chronologically as text.
const ISO_MILLIS_TIMESTAMP_GLOB: &str =
    "[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z";

#[test]
fn task_scheduling_prefers_the_event_color_the_person_chose_for_the_project() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        sqlx::query("UPDATE projects SET color = 4 WHERE id = 'project-a'")
            .execute(&pool)
            .await
            .unwrap();
        let revision: i64 =
            sqlx::query_scalar("SELECT revision FROM project_tasks WHERE id = 'task-a'")
                .fetch_one(&pool)
                .await
                .unwrap();

        // A stored value that is not a palette slot reads as no choice, like the preference registry reads it.
        for (stored, expected) in [
            (None, 4),
            (Some("9"), 9),
            (Some("0"), 0),
            (Some("32"), 4),
            (Some("-1"), 4),
            (Some("\"9\""), 4),
            (Some("9.5"), 4),
        ] {
            sqlx::query("DELETE FROM vault_preferences")
                .execute(&pool)
                .await
                .unwrap();
            if let Some(value) = stored {
                sqlx::query(
                    "INSERT INTO vault_preferences (key, value, updated_at) VALUES
                     ('calendar.eventColorByPlace.project-a', ?1, '2026-06-12T15:00:00.000Z'),
                     ('calendar.eventColorByPlace.project-b', '7', '2026-06-12T15:00:00.000Z')",
                )
                .bind(value)
                .execute(&pool)
                .await
                .unwrap();
            }
            let mut tx = pool.begin().await.unwrap();
            let snapshot = crate::scheduling::read(
                &mut tx,
                "project-a",
                &[crate::scheduling::ScheduleTaskSelection {
                    id: "task-a".to_string(),
                    revision,
                }],
            )
            .await
            .unwrap();
            assert_eq!(snapshot.defaults.color, Some(expected), "{stored:?}");
        }
    });
}

#[test]
fn task_scheduling_takes_the_music_of_the_group_for_a_project_that_follows_it() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        sqlx::query(
            "INSERT INTO music_context_assignments
               (owner_kind, owner_id, phase, sync_key, behavior, playlist_id, provenance_kind, updated_at_ms)
             VALUES ('event-default', 'group-a', 'focus', 'group-focus', 'play-automatically', 'group-list', 'explicit', 1)",
        )
        .execute(&pool)
        .await
        .unwrap();
        let revision: i64 =
            sqlx::query_scalar("SELECT revision FROM project_tasks WHERE id = 'task-a'")
                .fetch_one(&pool)
                .await
                .unwrap();

        // Without a choice the project follows its group until it has music of its own. A stored value that is
        // not a boolean reads as no choice, and no choice follows a group the project is not in.
        for (in_group, own_music, choice, expected) in [
            (true, false, None, Some(("group-list", "group-a"))),
            (true, true, None, Some(("own-list", "project-a"))),
            (true, true, Some("true"), Some(("group-list", "group-a"))),
            (true, false, Some("false"), None),
            (true, true, Some("false"), Some(("own-list", "project-a"))),
            (true, true, Some("1"), Some(("own-list", "project-a"))),
            (
                true,
                false,
                Some("\"false\""),
                Some(("group-list", "group-a")),
            ),
            (false, false, None, None),
            (false, false, Some("true"), None),
            (false, true, Some("true"), Some(("own-list", "project-a"))),
        ] {
            sqlx::query(
                "DELETE FROM vault_preferences;
                 DELETE FROM music_context_assignments WHERE owner_kind = 'project-default';
                 UPDATE collaboration_placements SET group_id = ?1 WHERE id = 'project-a'",
            )
            .bind(in_group.then_some("group-a"))
            .execute(&pool)
            .await
            .unwrap();
            if own_music {
                sqlx::query(
                    "INSERT INTO music_context_assignments
                       (owner_kind, owner_id, phase, sync_key, behavior, playlist_id, provenance_kind, updated_at_ms)
                     VALUES ('project-default', 'project-a', 'focus', 'own-focus', 'play-automatically', 'own-list', 'explicit', 1)",
                )
                .execute(&pool)
                .await
                .unwrap();
            }
            if let Some(value) = choice {
                sqlx::query(
                    "INSERT INTO vault_preferences (key, value, updated_at) VALUES
                     ('calendar.groupMusicByProject.project-a', ?1, '2026-06-12T15:00:00.000Z'),
                     ('calendar.groupMusicByProject.project-b', 'true', '2026-06-12T15:00:00.000Z')",
                )
                .bind(value)
                .execute(&pool)
                .await
                .unwrap();
            }
            let mut tx = pool.begin().await.unwrap();
            let snapshot = crate::scheduling::read(
                &mut tx,
                "project-a",
                &[crate::scheduling::ScheduleTaskSelection {
                    id: "task-a".to_string(),
                    revision,
                }],
            )
            .await
            .unwrap();
            let copied: Vec<(Option<&str>, Option<&str>)> = snapshot
                .music
                .iter()
                .map(|assignment| {
                    (
                        assignment.playlist_id.as_deref(),
                        assignment.provenance_id.as_deref(),
                    )
                })
                .collect();
            let expected: Vec<(Option<&str>, Option<&str>)> = expected
                .into_iter()
                .map(|(playlist, owner)| (Some(playlist), Some(owner)))
                .collect();
            assert_eq!(copied, expected, "{in_group} {own_music} {choice:?}");
        }
    });
}

#[test]
fn task_scheduling_stamps_task_and_assigned_event_in_the_shared_timestamp_format() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        sqlx::query(
            "INSERT INTO calendar_events (id, title, start_time, end_time)
             VALUES ('event-a', 'Focus block', '2026-06-12T15:00:00Z', '2026-06-12T16:00:00Z')",
        )
        .execute(&pool)
        .await
        .unwrap();
        let revision: i64 =
            sqlx::query_scalar("SELECT revision FROM project_tasks WHERE id = 'task-a'")
                .fetch_one(&pool)
                .await
                .unwrap();

        let mut tx = pool.begin().await.unwrap();
        let snapshot = crate::scheduling::read(
            &mut tx,
            "project-a",
            &[crate::scheduling::ScheduleTaskSelection {
                id: "task-a".to_string(),
                revision,
            }],
        )
        .await
        .unwrap();
        let writes = snapshot
            .tasks
            .into_iter()
            .map(|task| crate::scheduling::ScheduledTaskWrite {
                task,
                event_id: "event-a".to_string(),
                date: "2026-06-12".to_string(),
            })
            .collect();
        crate::scheduling::write(&mut tx, writes).await.unwrap();
        tx.commit().await.unwrap();

        let task_stamp_matches: bool =
            sqlx::query_scalar("SELECT updated_at GLOB ? FROM project_tasks WHERE id = 'task-a'")
                .bind(ISO_MILLIS_TIMESTAMP_GLOB)
                .fetch_one(&pool)
                .await
                .unwrap();
        let event_stamp_matches: bool = sqlx::query_scalar(
            "SELECT updated_at GLOB ? FROM calendar_events WHERE id = 'event-a'",
        )
        .bind(ISO_MILLIS_TIMESTAMP_GLOB)
        .fetch_one(&pool)
        .await
        .unwrap();

        assert!(task_stamp_matches);
        assert!(event_stamp_matches);
    });
}
