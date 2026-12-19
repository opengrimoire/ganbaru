use super::{
    GROWING_TABLES, ObservedScan, PlanRow, RegisteredScan, SMALL_TABLES, ScanVerdict,
    check_registry, clear_statistics, explain, growing_scans, normalize_sql, view_definitions,
};
use sqlx::SqlitePool;
use sqlx::sqlite::SqlitePoolOptions;
use std::collections::BTreeSet;

const GROWING: &[&str] = &["events", "tasks", "pages"];

fn rows(details: &[&str]) -> Vec<PlanRow> {
    details
        .iter()
        .enumerate()
        .map(|(index, detail)| PlanRow {
            id: index as i64 + 2,
            parent: 0,
            detail: (*detail).to_string(),
        })
        .collect()
}

fn scanned(sql: &str, details: &[&str]) -> Vec<&'static str> {
    growing_scans(sql, &[], &rows(details), GROWING)
        .into_iter()
        .map(|scan| scan.table)
        .collect()
}

#[test]
fn plain_and_index_scans_of_growing_tables_count() {
    assert_eq!(
        scanned("SELECT * FROM events", &["SCAN events"]),
        ["events"]
    );
    assert_eq!(
        scanned(
            "SELECT id FROM tasks ORDER BY order_key",
            &["SCAN tasks USING COVERING INDEX idx_tasks_order"]
        ),
        ["tasks"]
    );
    assert_eq!(
        scanned(
            "SELECT * FROM tasks t",
            &["SCAN t USING INDEX idx_tasks_order"]
        ),
        ["tasks"]
    );
}

#[test]
fn searches_constant_rows_and_virtual_tables_do_not_count() {
    let sql = "SELECT * FROM events e JOIN tasks t ON t.id = e.task_id, notes_fts f";
    assert!(
        scanned(
            sql,
            &[
                "SEARCH e USING INDEX idx_events_start (start>?)",
                "SEARCH t USING INTEGER PRIMARY KEY (rowid=?)",
                "SCAN f VIRTUAL TABLE INDEX 0:M1",
                "SCAN CONSTANT ROW",
                "USE TEMP B-TREE FOR ORDER BY",
                "BLOOM FILTER ON t (id=?)",
            ]
        )
        .is_empty()
    );
}

#[test]
fn automatic_indexes_count_as_scans() {
    assert_eq!(
        scanned(
            "SELECT * FROM events e JOIN tasks t ON t.label = e.label",
            &[
                "SCAN e",
                "SEARCH t USING AUTOMATIC COVERING INDEX (label=?)"
            ]
        ),
        ["events", "tasks"]
    );
}

#[test]
fn aliases_resolve_with_and_without_as() {
    assert_eq!(
        scanned("SELECT 1 FROM pages AS p WHERE p.x = 1", &["SCAN p"]),
        ["pages"]
    );
    assert_eq!(
        scanned(
            "SELECT 1 FROM \"pages\" p LEFT JOIN [tasks] AS `t2` ON t2.page = p.id",
            &["SCAN p", "SCAN t2"]
        ),
        ["pages", "tasks"]
    );
}

#[test]
fn keywords_after_a_table_name_are_not_aliases() {
    let sql = "SELECT 1 FROM events WHERE id IN (SELECT event_id FROM tasks ORDER BY id) \
               UNION ALL SELECT 1 FROM pages LIMIT 1";
    assert!(scanned(sql, &["SCAN where", "SCAN order", "SCAN limit"]).is_empty());
}

#[test]
fn qualified_columns_and_calls_are_not_aliases() {
    let sql = "UPDATE tasks SET done = 1 WHERE tasks.id IN (SELECT id FROM events)";
    assert_eq!(
        scanned(sql, &["SCAN tasks", "SCAN events"]),
        ["tasks", "events"]
    );
    assert!(scanned("INSERT INTO tasks (id) VALUES (1)", &["SCAN id"]).is_empty());
}

#[test]
fn common_table_expressions_and_subqueries_resolve_to_their_own_rows() {
    let sql = "WITH recent AS MATERIALIZED (SELECT * FROM events ORDER BY start LIMIT 5) \
               SELECT * FROM recent r JOIN (SELECT * FROM tasks) s ON s.event_id = r.id";
    assert_eq!(
        scanned(
            sql,
            &[
                "MATERIALIZE recent",
                "SCAN events USING INDEX idx_events_start",
                "SCAN r",
                "CO-ROUTINE s",
                "SCAN tasks",
                "SCAN s",
            ]
        ),
        ["events", "tasks"]
    );
}

#[test]
fn correlated_and_list_subqueries_and_compound_queries_are_read_through() {
    let sql = "SELECT (SELECT count(*) FROM tasks t WHERE t.page = p.id) FROM pages p \
               WHERE p.id IN (SELECT page FROM events) UNION ALL SELECT 1 FROM tasks";
    assert_eq!(
        scanned(
            sql,
            &[
                "COMPOUND QUERY",
                "LEFT-MOST SUBQUERY",
                "SEARCH p USING INTEGER PRIMARY KEY (rowid=?)",
                "LIST SUBQUERY 2",
                "SCAN events",
                "CORRELATED SCALAR SUBQUERY 1",
                "SEARCH t USING INDEX idx_tasks_page (page=?)",
                "UNION ALL",
                "SCAN tasks",
            ]
        ),
        ["events", "tasks"]
    );
}

#[test]
fn recursive_queries_and_or_branches_are_read_through() {
    let sql = "WITH RECURSIVE tree(id) AS (SELECT id FROM pages WHERE parent IS NULL \
               UNION ALL SELECT c.id FROM pages c JOIN tree ON c.parent = tree.id) \
               SELECT * FROM tree JOIN tasks k ON k.page = tree.id OR k.alt = tree.id";
    assert_eq!(
        scanned(
            sql,
            &[
                "CO-ROUTINE tree",
                "SETUP",
                "SCAN pages",
                "RECURSIVE STEP",
                "SCAN tree",
                "SEARCH c USING INDEX idx_pages_parent (parent=?)",
                "SCAN tree",
                "MULTI-INDEX OR",
                "INDEX 1",
                "SEARCH k USING INDEX idx_tasks_page (page=?)",
            ]
        ),
        ["pages"]
    );
}

#[test]
fn an_alias_given_to_two_tables_reports_both() {
    let sql = "SELECT 1 FROM events x UNION ALL SELECT 1 FROM tasks x";
    assert_eq!(scanned(sql, &["SCAN x"]), ["events", "tasks"]);
}

#[test]
fn view_definitions_resolve_aliases_inside_views() {
    let view = "CREATE VIEW numbered AS SELECT * FROM pages pg".to_string();
    let scans = growing_scans(
        "SELECT * FROM numbered",
        &[view],
        &rows(&["SCAN pg"]),
        GROWING,
    );
    assert_eq!(scans.len(), 1);
    assert_eq!(scans[0].table, "pages");
}

#[test]
fn strings_and_comments_do_not_declare_aliases() {
    let sql = "SELECT 'FROM events e' -- FROM tasks k\n /* FROM pages p */ FROM other o";
    assert!(scanned(sql, &["SCAN e", "SCAN k", "SCAN p", "SCAN o"]).is_empty());
}

fn observed(sql: &str, table: &'static str) -> ObservedScan {
    ObservedScan {
        sql: normalize_sql(sql),
        table,
        detail: format!("SCAN {table}"),
    }
}

const EXPECTED: RegisteredScan = RegisteredScan {
    fragment: "FROM events WHERE  label",
    table: "events",
    verdict: ScanVerdict::ExpectedFailure {
        step: "CA1",
        reason: "label has no index",
    },
};

#[test]
fn registry_accepts_registered_scans_with_any_layout() {
    let scans = [observed(
        "SELECT *\n  FROM events\n WHERE label = ?",
        "events",
    )];
    assert_eq!(check_registry(&scans, &[EXPECTED]), Ok(()));
    assert!(EXPECTED.is_expected_failure());
}

#[test]
fn registry_rejects_unregistered_scans() {
    let scans = [
        observed("SELECT * FROM events WHERE label = ?", "events"),
        observed("SELECT * FROM tasks", "tasks"),
    ];
    let failures = check_registry(&scans, &[EXPECTED]).unwrap_err();
    assert_eq!(failures.len(), 1);
    assert!(failures[0].starts_with("unregistered scan of tasks"));
}

#[test]
fn registry_rejects_an_entry_for_another_table() {
    let scans = [observed("SELECT * FROM events WHERE label = ?", "tasks")];
    let failures = check_registry(&scans, &[EXPECTED]).unwrap_err();
    assert_eq!(failures.len(), 2);
}

#[test]
fn registry_rejects_stale_entries() {
    let accepted = RegisteredScan {
        fragment: "FROM pages",
        table: "pages",
        verdict: ScanVerdict::Accepted {
            reason: "bounded by test",
        },
    };
    let failures = check_registry(&[], &[EXPECTED, accepted]).unwrap_err();
    assert_eq!(failures.len(), 2);
    assert!(failures.iter().all(|failure| failure.starts_with("stale")));
    assert!(!accepted.is_expected_failure());
}

fn block_on<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("create plan guard test runtime")
        .block_on(future)
}

async fn template_pool() -> SqlitePool {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    crate::test_support::apply_migrated_template(&pool)
        .await
        .unwrap();
    pool
}

#[test]
fn growth_lists_cover_every_base_table_exactly_once() {
    block_on(async {
        let pool = template_pool().await;
        let schema: BTreeSet<String> = sqlx::query_scalar(
            "SELECT name FROM pragma_table_list WHERE schema = 'main' AND type = 'table'
               AND name NOT LIKE 'sqlite_%' AND name <> '_sqlx_migrations'",
        )
        .fetch_all(&pool)
        .await
        .unwrap()
        .into_iter()
        .collect();
        let mut listed = BTreeSet::new();
        for name in GROWING_TABLES.iter().chain(SMALL_TABLES) {
            assert!(listed.insert(name.to_string()), "{name} is listed twice");
        }
        let missing: Vec<_> = schema.difference(&listed).collect();
        let unknown: Vec<_> = listed.difference(&schema).collect();
        assert!(
            missing.is_empty(),
            "tables missing from the growth lists: {missing:?}"
        );
        assert!(
            unknown.is_empty(),
            "listed tables not in the schema: {unknown:?}"
        );
    });
}

#[test]
fn explain_reads_plans_from_a_migrated_database_with_unbound_parameters() {
    block_on(async {
        let pool = template_pool().await;
        let views = view_definitions(&pool).await.unwrap();
        assert!(!views.is_empty());
        let by_id = "SELECT id FROM project_tasks t WHERE t.id = ?";
        let plan = explain(&pool, by_id).await.unwrap();
        assert!(growing_scans(by_id, &views, &plan, GROWING_TABLES).is_empty());
        let by_title = "SELECT id FROM project_tasks t WHERE t.title = ?";
        let plan = explain(&pool, by_title).await.unwrap();
        let scans = growing_scans(by_title, &views, &plan, GROWING_TABLES);
        assert_eq!(scans.len(), 1);
        assert_eq!(scans[0].table, "project_tasks");
        let error = explain(&pool, "SELECT * FROM missing_table")
            .await
            .unwrap_err();
        assert!(error.contains("missing_table"));
    });
}

#[test]
fn clearing_statistics_returns_plans_to_their_shape_without_row_counts() {
    block_on(async {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        assert_eq!(clear_statistics(&pool).await.unwrap(), 0);
        sqlx::raw_sql(
            "CREATE TABLE project_tasks (id TEXT PRIMARY KEY, title TEXT NOT NULL);
             CREATE INDEX project_tasks_title ON project_tasks(title);
             INSERT INTO project_tasks VALUES ('a', 'same'), ('b', 'same'), ('c', 'same');
             ANALYZE;",
        )
        .execute(&pool)
        .await
        .unwrap();
        assert!(clear_statistics(&pool).await.unwrap() > 0);
        let stats: i64 = sqlx::query_scalar("SELECT count(*) FROM sqlite_stat1")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(stats, 0);
        let by_title = "SELECT id FROM project_tasks t WHERE t.title = ?";
        let cleared = explain(&pool, by_title).await.unwrap();
        assert!(growing_scans(by_title, &[], &cleared, GROWING_TABLES).is_empty());
    });
}
