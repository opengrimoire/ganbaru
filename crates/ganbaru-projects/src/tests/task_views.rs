use super::*;
use crate::task_views::RELATED_TASKS_FILTER;
use std::collections::{HashMap, HashSet};

#[test]
fn sql_like_contains_pattern_escapes_wildcards() {
    assert_eq!(sql_like_contains_pattern("100% done"), "%100\\% done%");
    assert_eq!(sql_like_contains_pattern("task_1"), "%task\\_1%");
    assert_eq!(sql_like_contains_pattern(r"c:\work"), r"%c:\\work%");
}

#[test]
fn normalize_optional_date_filter_accepts_blank_and_iso_dates() {
    assert_eq!(normalize_optional_date_filter(None, "start_date"), Ok(None));
    assert_eq!(
        normalize_optional_date_filter(Some(" ".to_string()), "start_date"),
        Ok(None)
    );
    assert_eq!(
        normalize_optional_date_filter(Some("2026-06-12".to_string()), "start_date"),
        Ok(Some("2026-06-12".to_string()))
    );
}

#[test]
fn normalize_optional_date_filter_rejects_malformed_dates() {
    assert_eq!(
        normalize_optional_date_filter(Some("2026-6-12".to_string()), "start_date"),
        Err("start_date must use YYYY-MM-DD".to_string())
    );
    assert_eq!(
        normalize_optional_date_filter(Some("2026/06/12".to_string()), "end_date"),
        Err("end_date must use YYYY-MM-DD".to_string())
    );
}

pub(super) fn list_task_view_request(page_size: i64) -> ProjectTaskViewRequest {
    ProjectTaskViewRequest {
        project_id: "project-a".to_string(),
        view: ProjectViewId::List,
        page_size,
        cursor: None,
        column_cursors: HashMap::new(),
        show_archived: false,
        visible_section_ids: vec!["section-a".to_string()],
        search: String::new(),
        status_filter: "all".to_string(),
        section_filter: "all".to_string(),
        priority_filter: "all".to_string(),
        due_filter: "all".to_string(),
        due_range_start: String::new(),
        due_range_end: String::new(),
        today: "2026-07-11".to_string(),
        week_end: "2026-07-18".to_string(),
        utc_offset_minutes: 0,
        schedule_filter: "all".to_string(),
        dependency_filter: "all".to_string(),
        tag_filter: "all".to_string(),
        custom_field_filters: Vec::new(),
        sort_mode: "manual".to_string(),
        sort_direction: "asc".to_string(),
        candidate_event_ids: Vec::new(),
        dashboard_slices: ProjectDashboardSlices::default(),
    }
}

#[test]
fn task_view_column_calculations_cover_filtered_results_before_pagination() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        sqlx::raw_sql("UPDATE project_tasks SET estimate_minutes = CASE id WHEN 'task-a' THEN NULL WHEN 'task-b' THEN 20 ELSE 100 END;
            UPDATE project_tasks SET archived_at = '2026-07-01' WHERE id = 'task-c';
            INSERT INTO project_custom_fields (id, project_id, name, field_type, order_key) VALUES ('number', 'project-a', 'Points', 'number', 'a1'), ('choice', 'project-a', 'Phase', 'select', 'a2'), ('empty', 'project-a', 'Empty', 'number', 'a3');
            INSERT INTO project_custom_field_values (task_id, field_id, sync_key, number_value) VALUES ('task-a', 'number', 'value-a-number', 0), ('task-b', 'number', 'value-b-number', 10000000), ('task-c', 'number', 'value-c-number', 100000000), ('task-b', 'choice', 'value-b-choice', NULL);
            INSERT INTO project_custom_field_options (id, field_id, name, order_key) VALUES ('choice-one', 'choice', 'Planning', 'a1');
            INSERT INTO project_custom_field_option_values (value_key, ordinal, option_id) VALUES ('value-b-choice', 0, 'choice-one');")
            .execute(&pool).await.unwrap();
        let first = load_task_view(&pool, list_task_view_request(1))
            .await
            .unwrap();
        assert_eq!(first.tasks.len(), 1);
        let points = first
            .column_calculations
            .iter()
            .find(|entry| entry.column == "custom:number")
            .unwrap();
        assert_eq!(
            (
                points.total,
                points.filled,
                points.sum,
                points.average,
                points.minimum,
                points.maximum
            ),
            (2, 2, Some(10.0), Some(5.0), Some(0.0), Some(10.0))
        );
        let choices = first
            .column_calculations
            .iter()
            .find(|entry| entry.column == "custom:choice")
            .unwrap();
        assert_eq!((choices.total, choices.filled), (2, 1));
        let empty = first
            .column_calculations
            .iter()
            .find(|entry| entry.column == "custom:empty")
            .unwrap();
        assert_eq!((empty.total, empty.filled, empty.sum), (2, 0, None));
        let estimate = first
            .column_calculations
            .iter()
            .find(|entry| entry.column == "estimate")
            .unwrap();
        assert_eq!(
            (estimate.total, estimate.filled, estimate.sum),
            (2, 1, Some(20.0))
        );
        let mut next = list_task_view_request(1);
        next.cursor = first.next_cursor;
        let second = load_task_view(&pool, next).await.unwrap();
        let next_points = second
            .column_calculations
            .iter()
            .find(|entry| entry.column == "custom:number")
            .unwrap();
        assert_eq!((next_points.total, next_points.sum), (2, Some(10.0)));
        let mut filtered = list_task_view_request(1);
        filtered.search = "task-b".to_string();
        let filtered = load_task_view(&pool, filtered).await.unwrap();
        let filtered_points = filtered
            .column_calculations
            .iter()
            .find(|entry| entry.column == "custom:number")
            .unwrap();
        assert_eq!(
            (filtered_points.total, filtered_points.sum),
            (1, Some(10.0))
        );
    });
}

#[test]
fn task_view_custom_column_sort_keeps_numeric_order_and_resolves_option_names() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        sqlx::raw_sql("INSERT INTO project_custom_fields (id, project_id, name, field_type, order_key) VALUES ('number', 'project-a', 'Points', 'number', 'a1'), ('choice', 'project-a', 'Phase', 'select', 'a2');
            INSERT INTO project_custom_field_values (task_id, field_id, sync_key, number_value) VALUES ('task-a', 'number', 'value-a-number', 10000000), ('task-b', 'number', 'value-b-number', 2000000), ('task-a', 'choice', 'value-a-choice', NULL), ('task-b', 'choice', 'value-b-choice', NULL);
            INSERT INTO project_custom_field_options (id, field_id, name, order_key) VALUES ('choice-z', 'choice', 'Zebra', 'a1'), ('choice-a', 'choice', 'Alpha', 'a2');
            INSERT INTO project_custom_field_option_values (value_key, ordinal, option_id) VALUES ('value-a-choice', 0, 'choice-z'), ('value-b-choice', 0, 'choice-a');")
            .execute(&pool).await.unwrap();
        for field in ["number", "choice"] {
            let mut request = list_task_view_request(10);
            request.sort_mode = format!("custom:{field}");
            let result = load_task_view(&pool, request).await.unwrap();
            assert_eq!(
                result
                    .tasks
                    .iter()
                    .map(|task| task.id.as_str())
                    .collect::<Vec<_>>(),
                vec!["task-b", "task-a", "task-c"]
            );
        }
    });
}

#[test]
fn task_view_list_is_keyset_paginated_and_body_bounded() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        sqlx::query("DELETE FROM project_tasks")
            .execute(&pool)
            .await
            .unwrap();
        let mut tx = pool.begin().await.unwrap();
        for index in 0..10_000 {
            sqlx::query(
                "INSERT INTO project_tasks
                 (id, project_id, section_id, status_id, title, description, section_order_key, status_order_key)
                 VALUES (?, 'project-a', 'section-a', 'status-a', ?, ?, ?, ?)",
            )
            .bind(format!("task-{index:05}"))
            .bind(format!("Task {index:05}"))
            .bind("body".repeat(1_000))
            .bind(crate::order::rank_key(index).unwrap().into_string())
            .bind(crate::order::rank_key(index).unwrap().into_string())
            .execute(&mut *tx)
            .await
            .unwrap();
        }
        tx.commit().await.unwrap();

        let first = load_task_view(&pool, list_task_view_request(10_000))
            .await
            .unwrap();
        assert_eq!(first.total_count, 10_000);
        assert_eq!(first.matched_count, 10_000);
        assert_eq!(
            first.tasks.len(),
            crate::task_views::LIST_RESPONSE_TASK_CAP as usize
        );
        assert!(
            serde_json::to_vec(&first).unwrap().len()
                < 1_000 * crate::task_views::LIST_RESPONSE_TASK_CAP as usize
        );
        let first_ids: HashSet<_> = first.tasks.iter().map(|task| task.id.as_str()).collect();

        let mut next_request = list_task_view_request(100);
        next_request.cursor = first.next_cursor.clone();
        let second = load_task_view(&pool, next_request).await.unwrap();
        assert_eq!(second.tasks.len(), 100);
        assert!(
            second
                .tasks
                .iter()
                .all(|task| !first_ids.contains(task.id.as_str()))
        );

        let mut stale_request = list_task_view_request(100);
        stale_request.cursor = Some("removed-task".to_string());
        let error = match load_task_view(&pool, stale_request).await {
            Ok(_) => panic!("stale cursor should fail"),
            Err(error) => error,
        };
        assert_eq!(error, "project task cursor is stale");
    });
}

#[test]
fn task_view_handles_empty_single_and_exact_page_sizes() {
    block_on(async {
        for count in [0, 1, 100] {
            let pool = migrated_memory_pool().await;
            insert_project_graph_fixture(&pool).await;
            sqlx::query("DELETE FROM project_tasks")
                .execute(&pool)
                .await
                .unwrap();
            for index in 0..count {
                sqlx::query(
                    "INSERT INTO project_tasks
                     (id, project_id, section_id, status_id, title, section_order_key, status_order_key)
                     VALUES (?, 'project-a', 'section-a', 'status-a', ?, ?, ?)",
                )
                .bind(format!("task-{index}"))
                .bind(format!("Task {index}"))
                .bind(crate::order::rank_key(index).unwrap().into_string())
                .bind(crate::order::rank_key(index).unwrap().into_string())
                .execute(&pool)
                .await
                .unwrap();
            }
            let page = load_task_view(&pool, list_task_view_request(100))
                .await
                .unwrap();
            assert_eq!(page.tasks.len(), count);
            assert_eq!(page.matched_count, count as i64);
            assert!(page.next_cursor.is_none());
        }
    });
}

#[test]
fn task_view_filters_bodies_without_returning_them_and_detail_hydrates_one_task() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        sqlx::query(
            "UPDATE project_tasks SET description = 'private needle', blocker_reason = 'secret',
             due_date = '2026-07-10', estimate_minutes = 25 WHERE id = 'task-b'",
        )
        .execute(&pool)
        .await
        .unwrap();
        let mut request = list_task_view_request(100);
        request.search = "needle".to_string();
        request.sort_mode = "due".to_string();
        let page = load_task_view(&pool, request).await.unwrap();
        assert_eq!(page.matched_count, 1);
        assert_eq!(page.tasks[0].id, "task-b");
        let summary_json = serde_json::to_value(&page.tasks[0]).unwrap();
        assert!(summary_json.get("description").is_none());
        assert!(summary_json.get("blocker_reason").is_none());
        assert_eq!(summary_json["blocker_reason_present"], 1);

        let detail = load_task_detail(&pool, "task-b").await.unwrap();
        assert_eq!(detail.task.description, "private needle");
        assert_eq!(detail.task.blocker_reason.as_deref(), Some("secret"));
        assert!(detail.related_tasks.len() <= 200);
    });
}

#[test]
fn task_detail_related_tasks_read_seeks_indexes_without_a_project_scan() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        let sql = format!("SELECT t.id FROM project_tasks t WHERE {RELATED_TASKS_FILTER}");
        let plan = ganbaru_db::test_support::plan_guard::explain(&pool, &sql)
            .await
            .unwrap();
        let details: Vec<&str> = plan.iter().map(|row| row.detail.as_str()).collect();
        assert!(
            details.iter().all(|detail| (*detail == "SCAN CONSTANT ROW"
                || !detail.starts_with("SCAN"))
                && !detail.contains("AUTOMATIC")
                && !detail.contains("(project_id=?)")),
            "{details:?}"
        );
    });
}

#[test]
fn task_detail_related_tasks_hold_the_task_parent_subtasks_and_dependencies() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        sqlx::query("UPDATE project_tasks SET parent_task_id = 'task-a' WHERE id = 'task-b'")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO project_task_dependencies (id, blocking_task_id, blocked_task_id, sync_key)
             VALUES ('dep-1', 'task-c', 'task-a', 'dep-1')",
        )
        .execute(&pool)
        .await
        .unwrap();
        let related = |detail: &ProjectTaskDetailData| -> HashSet<String> {
            detail
                .related_tasks
                .iter()
                .map(|task| task.id.clone())
                .collect()
        };
        let parent = load_task_detail(&pool, "task-a").await.unwrap();
        assert_eq!(
            related(&parent),
            HashSet::from(["task-a", "task-b", "task-c"].map(String::from))
        );
        let child = load_task_detail(&pool, "task-b").await.unwrap();
        assert_eq!(
            related(&child),
            HashSet::from(["task-a", "task-b"].map(String::from))
        );
    });
}

#[test]
fn kanban_counts_columns_and_dashboard_names_no_tasks_without_signals() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        let mut kanban = list_task_view_request(100);
        kanban.view = ProjectViewId::Kanban;
        let kanban_page = load_task_view(&pool, kanban).await.unwrap();
        assert_eq!(kanban_page.column_counts.len(), 1);
        assert_eq!(kanban_page.column_counts[0].count, 3);

        let mut dashboard = list_task_view_request(100);
        dashboard.view = ProjectViewId::Dashboard;
        let dashboard_page = load_task_view(&pool, dashboard).await.unwrap();
        assert!(dashboard_page.tasks.is_empty());
        assert_eq!(dashboard_page.aggregates.unwrap().total, 3);
    });
}

#[test]
fn every_task_view_reads_on_the_one_connection_it_was_given() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        let mut conn = pool.acquire().await.unwrap();
        // The archive is visible only on this connection, so each count shows where the view read.
        sqlx::raw_sql(
            "BEGIN; UPDATE project_tasks SET archived_at = '2026-07-01' WHERE id = 'task-c';",
        )
        .execute(&mut *conn)
        .await
        .unwrap();
        for view in [
            ProjectViewId::List,
            ProjectViewId::Kanban,
            ProjectViewId::Calendar,
            ProjectViewId::Gantt,
            ProjectViewId::Dashboard,
        ] {
            let mut request = list_task_view_request(100);
            request.view = view;
            let page = crate::task_views::load_task_view_on(&mut conn, request)
                .await
                .unwrap();
            assert_eq!(page.archived_count, 1, "{view:?}");
        }
        sqlx::raw_sql("ROLLBACK").execute(&mut *conn).await.unwrap();
        drop(conn);
        let page = load_task_view(&pool, list_task_view_request(100))
            .await
            .unwrap();
        assert_eq!(page.archived_count, 0);
    });
}

/// The person assigned to task-a by `insert_dashboard_fixture`.
fn dashboard_fixture_person() -> String {
    format!("person:{}", "a".repeat(32))
}

/// Adds to the project graph fixture an overdue estimated task-a with an assignee, an archived task-d, a blocked
/// task-e due within the week, and task-c completed five days after its creation.
async fn insert_dashboard_fixture(pool: &sqlx::SqlitePool) {
    insert_project_graph_fixture(pool).await;
    sqlx::raw_sql(
        "UPDATE project_tasks SET due_date = '2026-07-08', estimate_minutes = 30 WHERE id = 'task-a';
         DELETE FROM project_tasks WHERE id = 'task-c';
         INSERT INTO project_tasks
           (id, project_id, section_id, status_id, title, section_order_key, status_order_key,
            created_at, archived_at, due_date, blocker_reason)
         VALUES ('task-d', 'project-a', 'section-a', 'status-a', 'Archived', 'a4', 'a4',
                 '2026-07-01T10:00:00.000Z', '2026-07-02T10:00:00.000Z', '2026-07-01', ''),
                ('task-e', 'project-a', 'section-a', 'status-a', 'Waiting', 'a5', 'a5',
                 '2026-07-10T23:30:00.000Z', NULL, '2026-07-12', 'waiting'),
                ('task-c', 'project-a', 'section-a', 'status-a', 'Shipped', 'a3', 'a3',
                 '2026-07-04T12:00:00.000Z', NULL, NULL, '');",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO project_task_people (task_id, role, participant_id, sync_key) VALUES ('task-a', 'assignee', ?, 'assignee-a')",
    )
    .bind(dashboard_fixture_person())
    .execute(pool)
    .await
    .unwrap();
    complete_fixture_task(pool, "task-c", "2026-07-09T12:00:00.000Z").await;
}

fn dashboard_request() -> ProjectTaskViewRequest {
    let mut request = list_task_view_request(100);
    request.view = ProjectViewId::Dashboard;
    request.utc_offset_minutes = 60;
    request
}

/// The breakdown rows of one dimension as (key, open, completed, overdue, open estimate).
fn breakdown(
    aggregates: &ProjectDashboardTaskAggregates,
    dimension: ProjectDashboardDimension,
) -> Vec<(String, i64, i64, i64, i64)> {
    aggregates
        .breakdowns
        .iter()
        .filter(|row| row.dimension == dimension)
        .map(|row| {
            (
                row.key.clone(),
                row.open,
                row.completed,
                row.overdue,
                row.open_estimate_minutes,
            )
        })
        .collect()
}

#[test]
fn dashboard_counts_lists_and_history_cover_the_whole_filtered_project() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_dashboard_fixture(&pool).await;
        let page = load_task_view(&pool, dashboard_request()).await.unwrap();
        let aggregates = page.aggregates.as_ref().unwrap();
        assert_eq!(
            (
                aggregates.total,
                aggregates.completed,
                aggregates.open_estimate_minutes
            ),
            (4, 1, 30)
        );
        assert_eq!(
            (
                aggregates.overdue,
                aggregates.due_this_week,
                aggregates.blocked,
                aggregates.stalled
            ),
            (1, 1, 1, 0)
        );
        assert_eq!(
            (
                aggregates.unscheduled_due,
                aggregates.missing_estimate,
                aggregates.unassigned
            ),
            (2, 2, 2)
        );
        assert_eq!(aggregates.overdue_task_ids, ["task-a"]);
        assert_eq!(aggregates.blocked_task_ids, ["task-e"]);
        assert_eq!(aggregates.unscheduled_task_ids, ["task-a", "task-e"]);
        assert_eq!(aggregates.due_task_ids, ["task-a", "task-e"]);
        let due_days: Vec<_> = aggregates
            .due_days
            .iter()
            .map(|day| (day.date.as_str(), day.open, day.milestones))
            .collect();
        assert_eq!(due_days, [("2026-07-08", 1, 0), ("2026-07-12", 1, 0)]);

        let key = |value: &str| value.to_string();
        assert_eq!(
            breakdown(aggregates, ProjectDashboardDimension::Status),
            [
                (key("status-a"), 3, 0, 1, 30),
                (key("status-done"), 0, 1, 0, 0)
            ]
        );
        assert_eq!(
            breakdown(aggregates, ProjectDashboardDimension::Assignee),
            [
                (key(""), 2, 1, 0, 0),
                (dashboard_fixture_person(), 1, 0, 1, 30)
            ]
        );
        assert_eq!(
            breakdown(aggregates, ProjectDashboardDimension::Tag),
            [(key(""), 3, 1, 1, 30)]
        );
        assert_eq!(
            breakdown(aggregates, ProjectDashboardDimension::Type),
            [(key("task"), 3, 1, 1, 30)]
        );

        let flow: Vec<_> = aggregates
            .daily_flow
            .iter()
            .map(|day| (day.date.as_str(), day.created, day.completed))
            .collect();
        assert_eq!(
            flow,
            [
                ("2026-07-04", 1, 0),
                ("2026-07-09", 0, 1),
                ("2026-07-11", 1, 0)
            ]
        );
        let lead_times: Vec<_> = aggregates
            .lead_times
            .iter()
            .map(|lead| {
                (
                    lead.task_id.as_str(),
                    lead.completed_date.as_str(),
                    lead.days,
                )
            })
            .collect();
        assert_eq!(lead_times, [("task-c", "2026-07-09", 5.0)]);
        let task_ids: HashSet<_> = page.tasks.iter().map(|task| task.id.as_str()).collect();
        assert_eq!(task_ids, HashSet::from(["task-a", "task-c", "task-e"]));
    });
}

#[test]
fn dashboard_slices_cross_filter_every_figure_but_their_own_breakdown() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_dashboard_fixture(&pool).await;
        let mut request = dashboard_request();
        request.dashboard_slices.assignee = Some(dashboard_fixture_person());
        let page = load_task_view(&pool, request).await.unwrap();
        let aggregates = page.aggregates.as_ref().unwrap();
        assert_eq!(
            (aggregates.total, aggregates.overdue, aggregates.blocked),
            (1, 1, 0)
        );
        assert_eq!(aggregates.due_task_ids, ["task-a"]);
        let key = |value: &str| value.to_string();
        assert_eq!(
            breakdown(aggregates, ProjectDashboardDimension::Assignee),
            [
                (key(""), 2, 1, 0, 0),
                (dashboard_fixture_person(), 1, 0, 1, 30)
            ]
        );
        assert_eq!(
            breakdown(aggregates, ProjectDashboardDimension::Status),
            [(key("status-a"), 1, 0, 1, 30)]
        );

        let mut request = dashboard_request();
        request.dashboard_slices.assignee = Some(String::new());
        request.dashboard_slices.tag_id = Some(String::new());
        request.dashboard_slices.status_id = Some("status-done".to_string());
        let aggregates = load_task_view(&pool, request)
            .await
            .unwrap()
            .aggregates
            .unwrap();
        assert_eq!((aggregates.total, aggregates.completed), (1, 1));
        assert_eq!(
            breakdown(&aggregates, ProjectDashboardDimension::Status),
            [
                (key("status-a"), 2, 0, 0, 0),
                (key("status-done"), 0, 1, 0, 0)
            ]
        );
        assert_eq!(aggregates.lead_times.len(), 1);

        let mut request = dashboard_request();
        request.dashboard_slices.task_type = Some("epic".to_string());
        let error = load_task_view(&pool, request).await.err().unwrap();
        assert!(error.contains("dashboard type slice"), "{error}");
        let mut request = dashboard_request();
        request.dashboard_slices.priority = Some(" ".to_string());
        assert!(load_task_view(&pool, request).await.is_err());
    });
}

#[test]
fn dashboard_finds_stalled_work_and_unscheduled_due_tasks() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_dashboard_fixture(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO project_statuses (id, project_id, name, category, order_key, terminal)
             VALUES ('status-active', 'project-a', 'Doing', 'active', 'a2', 0);
             UPDATE project_tasks SET status_id = 'status-active' WHERE id IN ('task-a', 'task-b');
             INSERT INTO project_task_change_events (id, task_id, event_type, occurred_at)
             VALUES ('change-a', 'task-a', 'status_changed', '2026-07-05T10:00:00.000Z'),
                    ('change-b', 'task-b', 'status_changed', '2026-06-20T10:00:00.000Z');
             INSERT INTO calendar_events (id, title, start_time, end_time)
             VALUES ('event-linked', 'Linked', '2026-07-10T10:00:00.000Z', '2026-07-10T11:00:00.000Z'),
                    ('event-other', 'Other', '2026-07-10T12:00:00.000Z', '2026-07-10T13:00:00.000Z');
             INSERT INTO project_task_event_links (task_id, event_id, link_kind, sync_key)
             VALUES ('task-a', 'event-linked', 'scheduled', 'link-a'),
                    ('task-e', 'event-linked', 'reference', 'link-e');",
        )
        .execute(&pool)
        .await
        .unwrap();

        let aggregates = load_task_view(&pool, dashboard_request())
            .await
            .unwrap()
            .aggregates
            .unwrap();
        assert_eq!(aggregates.stalled, 1);
        assert_eq!(aggregates.stalled_task_ids, ["task-b"]);
        assert_eq!(aggregates.unscheduled_due, 1);

        let mut request = dashboard_request();
        request.dashboard_slices.status_id = Some("status-done".to_string());
        let aggregates = load_task_view(&pool, request)
            .await
            .unwrap()
            .aggregates
            .unwrap();
        assert_eq!(aggregates.stalled, 0);
        assert_eq!(aggregates.unscheduled_due, 0);
    });
}

#[test]
fn dashboard_rejects_an_offset_beyond_any_time_zone() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        let mut request = list_task_view_request(100);
        request.view = ProjectViewId::Dashboard;
        request.utc_offset_minutes = 19 * 60;
        let error = load_task_view(&pool, request).await.err().unwrap();
        assert_eq!(error, "utc_offset_minutes is out of range");
    });
}

#[test]
fn task_view_counts_a_person_only_value_as_filled() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        let person = ganbaru_contacts::PersonKeyPair::from_seed(&[7; 32])
            .unwrap()
            .public_key()
            .contact_id();
        sqlx::raw_sql("INSERT INTO project_custom_fields (id, project_id, name, field_type, order_key) VALUES ('owner', 'project-a', 'Owner', 'person', 'a1')")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::raw_sql("INSERT INTO project_custom_field_values (task_id, field_id, sync_key) VALUES ('task-b', 'owner', 'value-b-owner')")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO project_custom_field_person_values (value_key, ordinal, person_id) VALUES ('value-b-owner', 0, ?)")
            .bind(&person)
            .execute(&pool)
            .await
            .unwrap();
        for (mode, expected) in [
            ("filled", vec!["task-b"]),
            ("empty", vec!["task-a", "task-c"]),
        ] {
            let mut request = list_task_view_request(10);
            request.custom_field_filters = vec![ProjectTaskCustomFieldFilterRequest {
                field_id: "owner".to_string(),
                mode: mode.to_string(),
                checked: None,
                option_id: None,
            }];
            let result = load_task_view(&pool, request).await.unwrap();
            let mut ids: Vec<&str> = result.tasks.iter().map(|task| task.id.as_str()).collect();
            ids.sort_unstable();
            assert_eq!(ids, expected, "{mode}");
        }
        let all = load_task_view(&pool, list_task_view_request(10))
            .await
            .unwrap();
        let owner = all
            .column_calculations
            .iter()
            .find(|entry| entry.column == "custom:owner")
            .unwrap();
        assert_eq!(owner.filled, 1);
    });
}

/// Seeds `count` tasks whose sort fields repeat and go missing, so every sort key has ties and NULLs.
async fn insert_paging_fixture(pool: &sqlx::SqlitePool, count: usize) {
    insert_project_graph_fixture(pool).await;
    sqlx::raw_sql("DELETE FROM project_tasks;
        INSERT INTO project_statuses (id, project_id, name, category, order_key, terminal) VALUES ('status-b', 'project-a', 'Doing', 'active', 'a2', 0);
        INSERT INTO project_priorities (id, project_id, name, color, order_key, sync_key) VALUES ('high', 'project-a', 'High', 1, 'a1', 'priority-high'), ('low', 'project-a', 'Low', 2, 'a2', 'priority-low');
        INSERT INTO project_custom_fields (id, project_id, name, field_type, order_key) VALUES ('points', 'project-a', 'Points', 'number', 'a1');")
        .execute(pool)
        .await
        .unwrap();
    let mut tx = pool.begin().await.unwrap();
    for index in 0..count {
        let id = format!("task-{index:05}");
        let parent = (index % 11 == 3 && index > 3).then(|| format!("task-{:05}", index - 3));
        let due_date = (index % 4 != 0).then(|| format!("2026-07-{:02}", 1 + index % 5));
        let due_time = (index % 8 == 1).then(|| format!("{:02}:00", 8 + index % 3));
        let start_date = (index % 3 == 0).then(|| format!("2026-06-{:02}", 1 + index % 4));
        let estimate = (index % 5 != 0).then_some((1 + index % 6) as i64 * 15);
        sqlx::query(
            "INSERT INTO project_tasks
             (id, project_id, section_id, status_id, parent_task_id, title, priority, estimate_minutes,
              due_date, due_time, start_date, section_order_key, status_order_key, created_at, updated_at)
             VALUES (?, 'project-a', 'section-a', ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(if index % 2 == 0 { "status-a" } else { "status-b" })
        .bind(parent)
        .bind(format!("Task {}", ["alpha", "Beta", "gamma", "alpha"][index % 4]))
        .bind(["high", "low", "normal"][index % 3])
        .bind(estimate)
        .bind(due_date)
        .bind(due_time)
        .bind(start_date)
        .bind(crate::order::rank_key(index % 17).unwrap().into_string())
        .bind(crate::order::rank_key(index % 13).unwrap().into_string())
        .bind(format!("2026-05-{:02}T00:00:00.000Z", 1 + index % 7))
        .bind(format!("2026-05-{:02}T00:00:00.000Z", 1 + index % 9))
        .execute(&mut *tx)
        .await
        .unwrap();
        if index % 3 != 2 {
            sqlx::query(
                "INSERT INTO project_custom_field_values (task_id, field_id, sync_key, number_value) VALUES (?, 'points', ?, ?)",
            )
            .bind(&id)
            .bind(format!("points-{id}"))
            .bind((index % 4) as f64)
            .execute(&mut *tx)
            .await
            .unwrap();
        }
    }
    tx.commit().await.unwrap();
}

/// Every id of `request`, read page by page through the cursor.
async fn paged_ids(pool: &sqlx::SqlitePool, mut request: ProjectTaskViewRequest) -> Vec<String> {
    let mut ids = Vec::new();
    loop {
        let page = load_task_view(pool, request.clone()).await.unwrap();
        ids.extend(page.tasks.iter().map(|task| task.id.clone()));
        match page.next_cursor {
            Some(cursor) => request.cursor = Some(cursor),
            None => return ids,
        }
    }
}

#[test]
fn task_view_pages_join_into_the_single_read_order_for_every_sort() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_paging_fixture(&pool, 157).await;
        let modes = [
            "manual",
            "title",
            "start",
            "status",
            "section",
            "priority",
            "due",
            "scheduled",
            "created",
            "updated",
            "estimate",
            "custom:points",
        ];
        for mode in modes {
            for direction in ["asc", "desc"] {
                let mut whole = list_task_view_request(1_000);
                whole.sort_mode = mode.to_string();
                whole.sort_direction = direction.to_string();
                let expected = load_task_view(&pool, whole.clone()).await.unwrap();
                assert_eq!(expected.tasks.len(), 157, "{mode} {direction}");
                assert!(expected.next_cursor.is_none());
                let expected: Vec<_> = expected.tasks.iter().map(|task| task.id.clone()).collect();
                for page_size in [1, 7, 50] {
                    let mut paged = whole.clone();
                    paged.page_size = page_size;
                    assert_eq!(
                        paged_ids(&pool, paged).await,
                        expected,
                        "{mode} {direction} pages of {page_size}"
                    );
                }
            }
        }
        let mut board = list_task_view_request(50);
        board.view = ProjectViewId::Kanban;
        for direction in ["asc", "desc"] {
            board.sort_direction = direction.to_string();
            let first = load_task_view(&pool, board.clone()).await.unwrap();
            for column in &first.column_counts {
                let expected = column_ids(&pool, &board, &column.status_id).await;
                assert_eq!(expected.len() as i64, column.count);
                let mut paged = board.clone();
                paged.page_size = 3;
                assert_eq!(
                    column_ids(&pool, &paged, &column.status_id).await,
                    expected,
                    "column {} {direction}",
                    column.status_id
                );
            }
        }
    });
}

/// Every id of one Kanban column, read page by page through its column cursor.
async fn column_ids(
    pool: &sqlx::SqlitePool,
    board: &ProjectTaskViewRequest,
    status_id: &str,
) -> Vec<String> {
    let mut request = board.clone();
    let mut ids = Vec::new();
    loop {
        let page = load_task_view(pool, request.clone()).await.unwrap();
        ids.extend(
            page.tasks
                .iter()
                .filter(|task| task.status_id == status_id)
                .map(|task| task.id.clone()),
        );
        let cursor = page
            .column_counts
            .iter()
            .find(|count| count.status_id == status_id)
            .and_then(|count| count.next_cursor.clone());
        match cursor {
            Some(cursor) => {
                request.column_cursors = HashMap::from([(status_id.to_string(), cursor)]);
            }
            None => return ids,
        }
    }
}

/// Prints the read time of list pages 1 and 5 for the sort modes, for the PR2 scoreboard.
#[test]
#[ignore = "timing probe"]
fn task_view_page_timing_probe() {
    block_on(async {
        for count in [1_000, 5_000, 20_000] {
            let pool = migrated_memory_pool().await;
            insert_paging_fixture(&pool, count).await;
            for mode in ["manual", "due", "title", "custom:points"] {
                let mut request = list_task_view_request(100);
                request.sort_mode = mode.to_string();
                let mut timings = Vec::new();
                for _ in 0..5 {
                    let started = std::time::Instant::now();
                    let page = load_task_view(&pool, request.clone()).await.unwrap();
                    timings.push(started.elapsed().as_secs_f64() * 1_000.0);
                    request.cursor = page.next_cursor;
                }
                println!(
                    "[probe] tasks={count} sort={mode} page1={:.1}ms page5={:.1}ms",
                    timings[0], timings[4]
                );
            }
        }
    });
}
