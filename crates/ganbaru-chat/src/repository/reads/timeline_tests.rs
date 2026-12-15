//! Timeline reads return what their unbounded reference queries return, and cost the same
//! however long the thread is.

use super::{TIMELINE_PAGE_SQL, TIMELINE_REMOVED_SQL};
use sqlx::{Row, SqlitePool};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

const THREAD: &str = "thread:timeline";
const OTHER_THREAD: &str = "thread:other";
const NOW: &str = "2026-11-19T09:00:00.000Z";
/// How many timeline rows one turn of the fixture holds.
const TURN_ROWS: i64 = 20;

/// The page query without the bound inside its branches.
const PAGE_REFERENCE_SQL: &str = concat!(
    "SELECT row_id, turn_id, sequence_anchor, change_sequence, item_kind, schema_version, item_data
     FROM (",
    visible_timeline_rows!(""),
    ")
     WHERE sequence_anchor < ?2
        OR (sequence_anchor = ?2 AND (?3 IS NULL OR row_id < ?3))
     ORDER BY sequence_anchor DESC, row_id DESC
     LIMIT ?4"
);

/// The removals query joining every row of the thread.
const REMOVED_REFERENCE_SQL: &str = "SELECT item_id FROM chat_timeline_removals
     WHERE thread_id = ?1 AND change_sequence > ?2 AND change_sequence <= ?3
     UNION
     SELECT item.id FROM chat_turns t
     JOIN (
       SELECT id, turn_id FROM chat_messages WHERE thread_id = ?1
       UNION ALL SELECT id, turn_id FROM chat_activities WHERE thread_id = ?1
       UNION ALL SELECT id, origin_turn_id FROM chat_plans WHERE thread_id = ?1
     ) item ON item.turn_id = t.id
     WHERE t.thread_id = ?1 AND t.invalidated_at IS NOT NULL
       AND t.change_sequence > ?2 AND t.change_sequence <= ?3";

/// A pool whose thread [`THREAD`] holds `rows` timeline rows, two to an anchor, where the rows
/// of every tenth anchor belong to no turn, and a second thread that holds a few.
async fn pool_with_rows(rows: i64) -> SqlitePool {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    ganbaru_db::test_support::apply_migrated_template(&pool)
        .await
        .unwrap();
    // The thread needs no project, working folder, or execution environment rows.
    sqlx::raw_sql(
        "PRAGMA foreign_keys = OFF;
         DROP TRIGGER chat_threads_assign_current_environment;
         DROP TRIGGER chat_threads_execution_target_insert;
         DROP TRIGGER chat_threads_project_matches_working_folder_insert;",
    )
    .execute(&pool)
    .await
    .unwrap();
    for (thread, rows) in [(OTHER_THREAD, TURN_ROWS), (THREAD, rows)] {
        seed_thread(&pool, thread, rows).await;
    }
    pool
}

async fn seed_thread(pool: &SqlitePool, thread: &str, rows: i64) {
    sqlx::query(
        "INSERT INTO chat_threads
            (id, project_id, working_folder_id, title, provider_family_id, provider_instance_id,
             continuation_group_id, safety_mode, interaction_mode, state,
             last_activity_at, created_at, updated_at)
         VALUES (?1, 'project', 'folder', 'Timeline', 'codex', 'codex-personal',
                 'continuation', 'ask_for_approval', 'build', 'idle', ?2, ?2, ?2)",
    )
    .bind(thread)
    .bind(NOW)
    .execute(pool)
    .await
    .unwrap();
    for ordinal in 0..=rows / TURN_ROWS {
        sqlx::query(
            "INSERT INTO chat_turns
                (id, thread_id, ordinal, state, safety_mode, interaction_mode,
                 model_selection_data, created_at, updated_at)
             VALUES (?1 || '.' || ?2, ?1, ?2, 'completed', 'ask_for_approval', 'build',
                     '{\"modelId\":\"model\",\"options\":[]}', ?3, ?3)",
        )
        .bind(thread)
        .bind(ordinal)
        .bind(NOW)
        .execute(pool)
        .await
        .unwrap();
    }
    for index in 0..rows {
        let anchor = index / 2 + 1;
        let turn = (anchor % 10 != 0).then(|| format!("{thread}.{}", index / TURN_ROWS));
        let insert = match index % 25 {
            24 => {
                "INSERT INTO chat_plans
                    (id, thread_id, origin_turn_id, sequence_anchor, markdown, steps_data, state,
                     created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, 'plan', '[]', 'proposed', ?5, ?5)"
            }
            even if even % 2 == 0 => {
                "INSERT INTO chat_messages
                    (id, thread_id, turn_id, sequence_anchor, role, normalized_markdown,
                     streaming_state, content_metadata_data, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, 'assistant', 'text', 'complete', '{}', ?5, ?5)"
            }
            _ => {
                "INSERT INTO chat_activities
                    (id, thread_id, turn_id, sequence_anchor, item_kind, status, title,
                     safe_metadata_data, source_event_type, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, 'notice', 'completed', 'Notice', '{}',
                         'item_completed', ?5, ?5)"
            }
        };
        sqlx::query(insert)
            // Ids run against the anchors, so order inside an anchor is by id alone.
            .bind(format!("{thread}.row{:05}", rows - index))
            .bind(thread)
            .bind(turn)
            .bind(anchor)
            .bind(NOW)
            .execute(pool)
            .await
            .unwrap();
    }
}

/// Invalidates the turns `ordinals` of [`THREAD`].
async fn invalidate(pool: &SqlitePool, ordinals: &[i64]) {
    for ordinal in ordinals {
        sqlx::query("UPDATE chat_turns SET invalidated_at = ? WHERE thread_id = ? AND ordinal = ?")
            .bind(NOW)
            .bind(THREAD)
            .bind(ordinal)
            .execute(pool)
            .await
            .unwrap();
    }
}

async fn last_change(pool: &SqlitePool) -> i64 {
    sqlx::query_scalar("SELECT last_change FROM chat_timeline_change_clocks WHERE thread_id = ?")
        .bind(THREAD)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// The page `sql` reads from `anchor` and `row_id`, every column as text.
async fn page(
    pool: &SqlitePool,
    sql: &'static str,
    anchor: i64,
    row_id: Option<&str>,
    limit: i64,
) -> Vec<(String, Option<String>, i64, i64, String, i64, String)> {
    sqlx::query_as(sql)
        .bind(THREAD)
        .bind(anchor)
        .bind(row_id)
        .bind(limit)
        .fetch_all(pool)
        .await
        .unwrap()
}

async fn removed(pool: &SqlitePool, sql: &'static str, after: i64, through: i64) -> Vec<String> {
    sqlx::query(sql)
        .bind(THREAD)
        .bind(after)
        .bind(through)
        .fetch_all(pool)
        .await
        .unwrap()
        .iter()
        .map(|row| row.get(0))
        .collect()
}

/// Starts counting the SQLite instructions the one connection of `pool` runs.
async fn count_steps(pool: &SqlitePool) -> Arc<AtomicU64> {
    let steps = Arc::new(AtomicU64::new(0));
    let counted = Arc::clone(&steps);
    let mut connection = pool.acquire().await.unwrap();
    connection
        .lock_handle()
        .await
        .unwrap()
        .set_progress_handler(1, move || {
            counted.fetch_add(1, Ordering::Relaxed);
            true
        });
    steps
}

#[tokio::test]
async fn every_page_of_a_thread_equals_the_unbounded_read() {
    let pool = pool_with_rows(130).await;
    invalidate(&pool, &[1, 4]).await;
    let mut cursor = (65, None);
    let mut seen = 0;
    loop {
        let (anchor, row_id) = &cursor;
        let rows = page(&pool, TIMELINE_PAGE_SQL, *anchor, row_id.as_deref(), 7).await;
        assert_eq!(
            rows,
            page(&pool, PAGE_REFERENCE_SQL, *anchor, row_id.as_deref(), 7).await
        );
        let Some(last) = rows.last() else { break };
        seen += rows.len();
        cursor = (last.2, Some(last.0.clone()));
    }
    let whole = page(&pool, PAGE_REFERENCE_SQL, 65, None, 1_000).await;
    assert_eq!(seen, whole.len());
    assert!(seen < 130, "rows of the invalidated turns are hidden");
}

#[tokio::test]
async fn removals_equal_the_read_over_every_row() {
    let pool = pool_with_rows(100).await;
    let seeded = last_change(&pool).await;
    sqlx::query("DELETE FROM chat_messages WHERE thread_id = ? AND sequence_anchor = 3")
        .bind(THREAD)
        .execute(&pool)
        .await
        .unwrap();
    let deleted = last_change(&pool).await;
    invalidate(&pool, &[0, 2]).await;
    let through = last_change(&pool).await;
    for (after, through) in [
        (0, seeded),
        (seeded, deleted),
        (seeded, through),
        (deleted, through),
        (through - 1, through),
        (0, through),
    ] {
        assert_eq!(
            removed(&pool, TIMELINE_REMOVED_SQL, after, through).await,
            removed(&pool, REMOVED_REFERENCE_SQL, after, through).await,
            "{after} to {through}"
        );
    }
    assert_eq!(
        removed(&pool, TIMELINE_REMOVED_SQL, 0, seeded).await.len(),
        0
    );
    assert_eq!(
        removed(&pool, TIMELINE_REMOVED_SQL, seeded, deleted)
            .await
            .len(),
        1
    );
    assert!(
        removed(&pool, TIMELINE_REMOVED_SQL, deleted, through)
            .await
            .len()
            > 10
    );
}

#[tokio::test]
async fn an_older_page_and_the_removals_cost_the_same_on_a_longer_thread() {
    let mut page_steps = Vec::new();
    let mut removed_steps = Vec::new();
    for rows in [500, 2_000] {
        let pool = pool_with_rows(rows).await;
        let through = last_change(&pool).await;
        let steps = count_steps(&pool).await;
        let older = page(&pool, TIMELINE_PAGE_SQL, 100, Some("~"), 51).await;
        assert_eq!(older.len(), 51);
        page_steps.push(steps.swap(0, Ordering::Relaxed));
        // One streamed row changed, and no turn was invalidated.
        removed(&pool, TIMELINE_REMOVED_SQL, through - 1, through).await;
        removed_steps.push(steps.swap(0, Ordering::Relaxed));
    }
    assert_eq!(page_steps[0], page_steps[1]);
    assert_eq!(removed_steps[0], removed_steps[1]);
    assert!(removed_steps[0] < 300, "{} steps", removed_steps[0]);
}
