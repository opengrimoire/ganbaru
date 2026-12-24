//! A seal call that plans part of a large backlog seals what planning all of it seals. The
//! seal itself also compares both at small limits in every test, see
//! `assert_windows_plan_the_backlog`, so these tests cover the limits a vault meets.

use sqlx::AssertSqlSafe;

use super::block_on;
use super::calendar::{calendar_sql, event_sql};
use super::fixture::{MEMOS_TABLE, test_engine};
use super::focus::{close_run_sql, open_run_sql};
use super::projects::{project_sql, task_sql};
use super::replica::{Replica, quoted};
use crate::hold;
use crate::{MAX_BYTES_PER_SEAL, SealReport};

/// Windows compared: one capture, fewer rows than a batch holds, and the whole backlog.
const WINDOWS: [usize; 3] = [1, 64, usize::MAX];
/// Description bytes of each large event.
const DESCRIPTION_BYTES: usize = 8 * 1024;
/// Large events that fill more than three batches.
const EVENTS: u32 = (3 * MAX_BYTES_PER_SEAL / DESCRIPTION_BYTES) as u32 + 20;
const TASKS: u32 = 300;
const SEGMENTS: u32 = 40;

/// Events of the shared calendar with large descriptions, ids `{prefix}-00000` onwards.
fn events_sql(prefix: &str, count: u32) -> String {
    let body = quoted(&"text ".repeat(DESCRIPTION_BYTES / 5));
    (0..count)
        .map(|event| {
            let id = format!("{prefix}-{event:05}");
            format!(
                "{}UPDATE calendar_events SET description = {body} WHERE id = '{id}';",
                event_sql(&id, &format!("uid-{id}"), "Large"),
            )
        })
        .collect()
}

/// A vault's worth of unsealed rows: a calendar no seal may publish with an event on it, a
/// closed Focus run, a project whose first tasks nest under its last, and the large events.
///
/// Without its value guard, the domain stores a calendar name no device would accept.
fn backlog_sql() -> String {
    let mut sql = calendar_sql();
    sql.push_str(
        "DROP TRIGGER sync_values_calendars_insert;
         INSERT INTO calendars (id, name, source) VALUES ('held', 'Held' || char(0), 'local');",
    );
    sql.push_str(&event_sql("event-a", "uid-a", "Deep work"));
    sql.push_str(&event_sql("event-0", "uid-0", "Held"));
    sql.push_str("UPDATE calendar_events SET calendar_id = 'held' WHERE id = 'event-0';");
    sql.push_str(&project_sql());
    for task in 0..TASKS {
        sql.push_str(&task_sql(&format!("task-{task:04}"), "Write", task));
    }
    for task in 0..10 {
        sql.push_str(&format!(
            "UPDATE project_tasks SET parent_task_id = 'task-{:04}' WHERE id = 'task-{task:04}';",
            TASKS - 1 - task,
        ));
    }
    sql.push_str(&events_sql("large", EVENTS));
    sql.push_str(&open_run_sql("run-a", "event-a", SEGMENTS, 4 * SEGMENTS));
    sql.push_str(&close_run_sql("run-a", SEGMENTS));
    sql
}

/// A copy of `source`, with the same writer, for each of [`WINDOWS`].
async fn windowed(source: &mut Replica) -> Vec<Replica> {
    let mut copies = Vec::new();
    for window in WINDOWS {
        let mut copy = source.clone_device().await;
        copy.engine = test_engine().with_seal_window(window);
        copies.push(copy);
    }
    copies
}

async fn seal_all(replica: &mut Replica) -> Vec<SealReport> {
    let mut reports = Vec::new();
    loop {
        let report = replica.seal().await.unwrap();
        let more = report.more;
        reports.push(report);
        if !more {
            return reports;
        }
    }
}

/// Asserts that every copy sealed the same operations and left the same captures.
async fn assert_alike(copies: &mut [Replica]) {
    let mut expected = None;
    for (copy, window) in copies.iter_mut().zip(WINDOWS) {
        let ops = copy.own_ops().await;
        let captures: Vec<(i64, String)> = sqlx::query_as(AssertSqlSafe(
            "SELECT table_id, row_key FROM sync_capture ORDER BY table_id, row_key",
        ))
        .fetch_all(&mut copy.conn)
        .await
        .unwrap();
        let state = (ops, captures, copy.dump().await);
        match &expected {
            None => expected = Some(state),
            Some(expected) => {
                assert!(
                    state.0 == expected.0,
                    "a window of {window} sealed other operations: {} and {}",
                    state.0.len(),
                    expected.0.len(),
                );
                assert_eq!(state.1, expected.1, "captures left at a window of {window}");
                assert!(state.2 == expected.2, "rows at a window of {window}");
            }
        }
    }
}

#[test]
fn a_first_seal_seals_the_same_operations_at_every_window() {
    block_on(async {
        let mut source = Replica::new(0, 211).await;
        source.exec(&backlog_sql()).await;
        let mut copies = windowed(&mut source).await;
        for copy in &mut copies {
            let reports = seal_all(copy).await;
            assert!(reports.len() > 3, "{} seals", reports.len());
            let last = reports.last().unwrap();
            assert_eq!(last.invalid_rows.len(), 2, "{:?}", last.invalid_rows);
        }
        assert_alike(&mut copies).await;

        let mut receiver = Replica::new(1, 211).await;
        receiver.pull(&mut copies[0]).await;
        let sender = copies[0].dump().await;
        let received = receiver.dump().await;
        let changed: Vec<_> = sender
            .iter()
            .zip(&received)
            .filter(|(sent, received)| sent != received)
            .map(|(sent, _)| sent.0)
            .collect();
        // The held calendar, its event, and the event's alarm never left the sender.
        assert_eq!(
            changed,
            ["calendars", "calendar_events", "calendar_event_alarms"]
        );
    });
}

#[test]
fn an_interrupted_first_seal_continues_the_same_at_every_window() {
    block_on(async {
        let mut source = Replica::new(0, 223).await;
        source.exec(&backlog_sql()).await;
        source.engine = test_engine().with_seal_window(64);
        assert!(source.seal().await.unwrap().more);
        // Edits of sealed and unsealed rows, deletions that free the held calendar, and an Undo hold
        // arrive in between.
        source
            .exec(&format!(
                "UPDATE project_tasks SET title = 'Edited' WHERE id < 'task-0040';
                 DELETE FROM project_tasks WHERE id = 'task-{:04}';
                 UPDATE calendar_events SET title = 'Edited' WHERE id BETWEEN 'large-00000'
                     AND 'large-00002';
                 DELETE FROM calendar_events WHERE id = 'large-00004';
                 INSERT INTO fixture_memos (id, label) VALUES ('memo-1', 'One');
                 DELETE FROM calendar_events WHERE id = 'event-0';
                 DELETE FROM calendars WHERE id = 'held';
                 {}",
                TASKS - 1,
                events_sql("another", EVENTS / 2),
            ))
            .await;
        let now = source.now_ms;
        hold::hold_creates(
            &source.engine,
            &mut source.conn,
            MEMOS_TABLE,
            &["memo-1"],
            now,
            now + 1_000,
        )
        .await
        .unwrap();
        let mut copies = windowed(&mut source).await;
        for copy in &mut copies {
            assert!(seal_all(copy).await.len() > 2);
        }
        assert_alike(&mut copies).await;
        for copy in &mut copies {
            assert_eq!(copy.count("SELECT count(*) FROM sync_capture").await, 1);
            copy.now_ms += 2_000;
            seal_all(copy).await;
            assert_eq!(copy.count("SELECT count(*) FROM sync_capture").await, 0);
        }
        assert_alike(&mut copies).await;
    });
}

/// Small rows fill a batch by count, past the first window.
#[test]
fn a_backlog_of_small_rows_grows_its_window() {
    block_on(async {
        let mut source = Replica::new(0, 227).await;
        let rows = crate::MAX_CHANGES_PER_SEAL + 500;
        let values: Vec<String> = (0..rows)
            .map(|row| format!("('memo-{row:05}', 'One')"))
            .collect();
        source
            .exec(&format!(
                "INSERT INTO fixture_memos (id, label) VALUES {};",
                values.join(",")
            ))
            .await;
        let mut copies = windowed(&mut source).await;
        for copy in &mut copies {
            assert_eq!(seal_all(copy).await.len(), 2);
        }
        assert_alike(&mut copies).await;
    });
}
