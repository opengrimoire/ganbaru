//! Receipt retention over a simulated year.

use super::block_on;
use super::helpers::{migrated_memory_pool, query_plan};
use crate::retention::{RECEIPT_TABLES, prune_receipts, prune_statement, receipt_tables};
use sqlx::SqlitePool;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const DAY_MS: i64 = 24 * 60 * 60 * 1000;
const NOW_MS: i64 = 1_800_000_000_000;

fn now() -> SystemTime {
    UNIX_EPOCH + Duration::from_millis(NOW_MS.unsigned_abs())
}

/// Writes one receipt of every table at each time of `ages_ms` before [`NOW_MS`].
async fn write_receipts(pool: &SqlitePool, ages_ms: &[i64]) {
    sqlx::query(
        "INSERT INTO notes_pages (id, parent_type, title)
         VALUES ('page', 'workspace', 'Page')",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO projects (id, name) VALUES ('project', 'Project')")
        .execute(pool)
        .await
        .unwrap();
    for age in ages_ms {
        let at = NOW_MS - age;
        let id = format!("age-{age}");
        for statement in [
            "INSERT INTO calendar_edit_receipts VALUES (?1, '', '{}', ?2)",
            "INSERT INTO notes_edit_receipts VALUES
             (?1, 'page', '', '', strftime('%Y-%m-%dT%H:%M:%fZ', ?2 / 1000.0, 'unixepoch'))",
            "INSERT INTO music_session_receipts VALUES ('device', ?1, '', '{}', ?2)",
            "INSERT INTO music_transfer_receipts VALUES (?1, '', '{}', ?2)",
            "INSERT INTO pomodoro_execution_receipts
             (command_id, request_json, result_json, revision, committed_at_ms)
             VALUES (?1, '{}', '{}', 0, ?2)",
        ] {
            sqlx::query(statement)
                .bind(&id)
                .bind(at)
                .execute(pool)
                .await
                .unwrap();
        }
        for table in [
            "project_task_bulk_receipts",
            "project_reorder_receipts",
            "project_dependency_cascade_receipts",
        ] {
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "INSERT INTO {table} VALUES (?1, ?3, '{{}}', '{{}}',
                 strftime('%Y-%m-%dT%H:%M:%fZ', ?2 / 1000.0, 'unixepoch'))"
            )))
            .bind(&id)
            .bind(at)
            .bind("project")
            .execute(pool)
            .await
            .unwrap();
        }
    }
}

async fn count(pool: &SqlitePool, table: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
        .fetch_one(pool)
        .await
        .unwrap()
}

#[test]
fn a_year_of_receipts_shrinks_to_the_window() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        let week = 7 * DAY_MS;
        let year: Vec<i64> = (0..365)
            .map(|day| day * DAY_MS)
            .chain([week - 1, week + 1])
            .collect();
        write_receipts(&pool, &year).await;

        let tables = u64::try_from(RECEIPT_TABLES.len()).unwrap();
        // Days 0 to 7 and the receipt just inside the window stay replayable.
        let kept = 9;
        let removed = prune_receipts(&pool, now()).await.unwrap();
        assert_eq!(removed, tables * (year.len() as u64 - kept));
        for table in receipt_tables() {
            assert_eq!(count(&pool, table).await, kept as i64, "{table}");
        }
        assert_eq!(prune_receipts(&pool, now()).await.unwrap(), 0);
    });
}

#[test]
fn every_prune_seeks_past_its_cutoff() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        for (table, time) in RECEIPT_TABLES {
            let statement = prune_statement(table, *time)
                .replace("?1", "1800000000000")
                .replace("?2", "200");
            let plan = query_plan(&pool, &statement).await;
            assert!(
                plan.contains(&format!("SEARCH {table} USING COVERING INDEX idx_{table}_"))
                    && plan.contains(&format!("({}<?)", time.column())),
                "{table}:\n{plan}"
            );
            assert!(
                !plan.contains("TEMP B-TREE") && !plan.contains("SCAN"),
                "{table}:\n{plan}"
            );
        }
    });
}
