use ganbaru_db::test_support::sql_trace::{SqlStatementCounts, SqlTrace};
use serde::Serialize;
use sqlx::SqlitePool;

use crate::notes;

const EMPTY_PROJECTS_SQL_READS: usize = 7;
const EMPTY_PROJECTS_SQL_WRITES: usize = 0;
const EMPTY_PROJECTS_RESPONSE_BYTES: usize = 423;
const EMPTY_NOTES_SQL_READS: usize = 7;
const EMPTY_NOTES_SQL_WRITES: usize = 0;
const EMPTY_NOTES_RESPONSE_BYTES: usize = 349;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum FirstUseIpcCommand {
    ProjectsLoadWorkspace,
    NotesLoadWorkspaceShell,
}

#[derive(Debug, Default, Eq, PartialEq)]
struct FirstUseContractMetrics {
    commands: Vec<FirstUseIpcCommand>,
    sql: SqlStatementCounts,
    serialized_response_bytes: usize,
}

impl FirstUseContractMetrics {
    fn record_response<T: Serialize>(&mut self, command: FirstUseIpcCommand, response: &T) {
        self.commands.push(command);
        self.serialized_response_bytes += serde_json::to_vec(response)
            .expect("first-use response should serialize")
            .len();
    }
}

async fn migrated_empty_pool() -> SqlitePool {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("connect empty first-use fixture");
    sqlx::raw_sql("PRAGMA foreign_keys=ON")
        .execute(&pool)
        .await
        .expect("enable foreign keys");
    ganbaru_db::test_support::apply_migrated_template(&pool)
        .await
        .expect("migrate empty first-use fixture");
    pool
}

async fn assert_no_user_content(pool: &SqlitePool) {
    for table in [
        "notes_pages",
        "notes_blocks",
        "notes_folders",
        "notes_page_templates",
        "projects",
        "project_groups",
        "project_tasks",
    ] {
        let count: i64 =
            sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT COUNT(*) FROM {table}")))
                .fetch_one(pool)
                .await
                .unwrap_or_else(|error| panic!("count {table}: {error}"));
        assert_eq!(count, 0, "fixture should have no rows in {table}");
    }
}

async fn traced_projects_workspace(
    pool: &SqlitePool,
    preferred_project_id: Option<&str>,
) -> (serde_json::Value, FirstUseContractMetrics, Vec<String>) {
    let trace = SqlTrace::start(pool).await;
    let mut metrics = FirstUseContractMetrics::default();
    let response = ganbaru_projects::workspace::load_workspace(pool, preferred_project_id).await;
    let trace = trace.finish().await;
    let response = response.expect("load Projects workspace");
    metrics.record_response(FirstUseIpcCommand::ProjectsLoadWorkspace, &response);
    let response = serde_json::to_value(response).expect("serialize Projects workspace");
    metrics.sql = trace.counts;
    (response, metrics, trace.statements)
}

fn assert_no_optional_project_queries(statements: &[String]) {
    for table in [
        "project_checklist_items",
        "project_tags",
        "project_task_tag_links",
        "project_task_people",
        "project_custom_fields",
        "project_custom_field_options",
        "project_custom_field_values",
        "project_custom_field_option_values",
        "project_custom_field_person_values",
        "project_task_dependencies",
        "project_task_event_links",
        "project_task_change_events",
        "project_view_preferences",
        "project_custom_emojis",
    ] {
        assert!(
            statements
                .iter()
                .all(|statement| !statement.contains(table)),
            "initial Projects workspace queried optional table {table}",
        );
    }
}

/// Gives the vault two projects, `project-first` ahead of `project-second`.
async fn insert_two_projects(pool: &SqlitePool) {
    for (id, name) in [("project-first", "First"), ("project-second", "Second")] {
        ganbaru_db::test_support::insert_test_project(pool, id, name)
            .await
            .expect("insert fixture project");
    }
}

#[test]
fn empty_projects_first_use_has_a_fixed_backend_contract() {
    tauri::async_runtime::block_on(async {
        let pool = migrated_empty_pool().await;
        assert_no_user_content(&pool).await;

        let (response, metrics, statements) = traced_projects_workspace(&pool, None).await;
        assert_eq!(response["resolved_project_id"], serde_json::Value::Null);
        for rows in ["groups", "projects", "event_defaults", "tasks"] {
            assert_eq!(response["snapshot"][rows], serde_json::json!([]), "{rows}");
        }
        assert_no_optional_project_queries(&statements);
        assert_eq!(
            metrics,
            FirstUseContractMetrics {
                commands: vec![FirstUseIpcCommand::ProjectsLoadWorkspace],
                sql: SqlStatementCounts {
                    reads: EMPTY_PROJECTS_SQL_READS,
                    writes: EMPTY_PROJECTS_SQL_WRITES,
                },
                serialized_response_bytes: EMPTY_PROJECTS_RESPONSE_BYTES,
            }
        );
    });
}

#[test]
fn projects_first_use_resolves_invalid_preferred_project_without_repair() {
    tauri::async_runtime::block_on(async {
        let pool = migrated_empty_pool().await;
        insert_two_projects(&pool).await;
        let (response, metrics, statements) =
            traced_projects_workspace(&pool, Some("missing-project")).await;

        assert_eq!(response["resolved_project_id"], "project-first");
        assert_eq!(
            metrics.commands,
            vec![FirstUseIpcCommand::ProjectsLoadWorkspace]
        );
        assert_eq!(metrics.sql.writes, 0);
        assert_no_optional_project_queries(&statements);
    });
}

#[test]
fn projects_first_use_keeps_a_valid_saved_project() {
    tauri::async_runtime::block_on(async {
        let pool = migrated_empty_pool().await;
        insert_two_projects(&pool).await;
        let (response, metrics, statements) =
            traced_projects_workspace(&pool, Some("project-second")).await;

        assert_eq!(response["resolved_project_id"], "project-second");
        assert_eq!(
            metrics.commands,
            vec![FirstUseIpcCommand::ProjectsLoadWorkspace]
        );
        assert_eq!(metrics.sql.writes, 0);
        assert_no_optional_project_queries(&statements);
    });
}

#[test]
fn project_refresh_only_reads() {
    tauri::async_runtime::block_on(async {
        let pool = migrated_empty_pool().await;
        insert_two_projects(&pool).await;
        let trace = SqlTrace::start(&pool).await;
        let refresh =
            ganbaru_projects::workspace::refresh_workspace(&pool, Some("project-first")).await;
        let trace = trace.finish().await;
        refresh.expect("refresh Projects workspace");

        assert_eq!(trace.counts.writes, 0);
        assert!(
            trace
                .statements
                .iter()
                .all(|statement| !statement.contains("SELECT EXISTS(SELECT 1 FROM project_groups")),
        );
        assert_no_optional_project_queries(&trace.statements);
    });
}

#[test]
fn empty_notes_first_use_has_a_fixed_backend_contract() {
    tauri::async_runtime::block_on(async {
        let pool = migrated_empty_pool().await;
        assert_no_user_content(&pool).await;

        let trace = SqlTrace::start(&pool).await;
        let mut metrics = FirstUseContractMetrics::default();
        let shell = notes::load_workspace_shell_for_first_use_contract(&pool).await;
        let trace = trace.finish().await;
        let shell = shell.expect("load Notes workspace shell");
        metrics.record_response(FirstUseIpcCommand::NotesLoadWorkspaceShell, &shell);
        metrics.sql = trace.counts;
        let response = serde_json::to_value(&shell).expect("serialize Notes workspace shell");
        assert_eq!(response["navigation_databases"], serde_json::json!([]));
        // Shell page reads name `notes_blocks`, `notes_databases`, and `notes_data_sources`
        // only inside the derived page project walk, which runs for nested pages alone, so
        // those containers are not listed here.
        for optional_table in [
            "notes_database_views",
            "notes_page_templates",
            "notes_page_history",
            "notes_project_history",
            "notes_history_maintenance_state",
            "notes_comments",
            "notes_suggestions",
            "notes_backlinks",
            "notes_page_aliases",
            "notes_unresolved_links",
            "notes_undo_state",
        ] {
            assert!(
                trace
                    .statements
                    .iter()
                    .all(|statement| !statement.contains(optional_table)),
                "empty Notes shell queried auxiliary table {optional_table}",
            );
        }

        assert_eq!(
            metrics,
            FirstUseContractMetrics {
                commands: vec![FirstUseIpcCommand::NotesLoadWorkspaceShell],
                sql: SqlStatementCounts {
                    reads: EMPTY_NOTES_SQL_READS,
                    writes: EMPTY_NOTES_SQL_WRITES,
                },
                serialized_response_bytes: EMPTY_NOTES_RESPONSE_BYTES,
            }
        );
    });
}
