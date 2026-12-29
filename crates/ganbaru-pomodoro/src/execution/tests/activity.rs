use super::*;
use crate::pomodoro_load_segments_for_events;

const OTHER_DEVICE: &str = "device-other";

type Row = (
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<i64>,
    Option<i64>,
    i64,
    i64,
);

async fn activity(pool: &SqlitePool) -> Option<Row> {
    sqlx::query_as(
        "SELECT state, run_id, occurrence_id, event_title, phase_started_at_ms,
                phase_ends_at_ms, expires_at_ms, updated_at_ms
         FROM pomodoro_device_activity WHERE device_id = ?",
    )
    .bind(LOCAL_DEVICE)
    .fetch_optional(pool)
    .await
    .unwrap()
}

async fn other(pool: &SqlitePool, device_id: &str, state: &str, expires_at_ms: i64) {
    let run = (state != "idle").then_some("remote-run");
    sqlx::query(
        "INSERT INTO pomodoro_device_activity
             (device_id, state, run_id, occurrence_id, event_title, expires_at_ms, updated_at_ms)
         VALUES (?, ?, ?, 'focus-event', 'Focus', ?, ?)",
    )
    .bind(device_id)
    .bind(state)
    .bind(run)
    .bind(expires_at_ms)
    .bind(START)
    .execute(pool)
    .await
    .unwrap();
}

#[test]
fn activity_is_written_on_each_transition_and_expires_as_specified() {
    block_on(async {
        let pool = pool().await;
        let started = start(&pool).await;
        let run_id = started.run.as_ref().unwrap().id.clone();
        let deadline = started.phase_deadline_ms.unwrap();
        let running = activity(&pool).await.unwrap();
        assert_eq!(
            running,
            (
                "focus".to_owned(),
                Some(run_id.clone()),
                Some("focus-event".to_owned()),
                Some("Focus".to_owned()),
                Some(START),
                Some(deadline),
                deadline + FOCUS_ACTIVITY_RUNNING_GRACE_MS,
                START,
            )
        );

        let heartbeat = observe(&pool, FocusObservation::Heartbeat, &context(START + 10_000)).await;
        assert_eq!(heartbeat.mode, FocusMode::Running);
        assert_eq!(
            activity(&pool).await.unwrap(),
            running,
            "a heartbeat writes nothing"
        );

        let paused_at = START + 30_000;
        execute(
            &pool,
            &command("pause", started.revision, FocusIntent::Pause),
            &context(paused_at),
        )
        .await
        .unwrap();
        let paused = activity(&pool).await.unwrap();
        assert_eq!(paused.0, "paused");
        assert_eq!(paused.1.as_deref(), Some(run_id.as_str()));
        assert_eq!(paused.5, None);
        assert_eq!(paused.6, paused_at + FOCUS_ACTIVITY_PAUSED_GRACE_MS);
        assert_eq!(paused.7, paused_at);

        let resumed = execute(
            &pool,
            &command("resume", started.revision + 1, FocusIntent::Resume),
            &context(START + 90_000),
        )
        .await
        .unwrap();
        let resumed_deadline = resumed.phase_deadline_ms.unwrap();
        let running = activity(&pool).await.unwrap();
        assert_eq!(running.0, "focus");
        assert_eq!(running.5, Some(resumed_deadline));
        assert_eq!(
            running.6,
            resumed_deadline + FOCUS_ACTIVITY_RUNNING_GRACE_MS
        );

        let stopped_at = START + 100_000;
        execute(
            &pool,
            &command("stop", resumed.revision, FocusIntent::Stop),
            &context(stopped_at),
        )
        .await
        .unwrap();
        assert_eq!(
            activity(&pool).await.unwrap(),
            (
                "idle".to_owned(),
                None,
                None,
                None,
                None,
                None,
                stopped_at,
                stopped_at
            ),
            "a stopped device is idle and already expired"
        );
    });
}

#[test]
fn activity_phase_change_moves_the_row_to_the_break() {
    block_on(async {
        let pool = pool().await;
        let started = start(&pool).await;
        let advanced = execute(
            &pool,
            &command("advance", started.revision, FocusIntent::Advance),
            &context(START + 60_000),
        )
        .await
        .unwrap();
        let row = activity(&pool).await.unwrap();
        assert_eq!(row.0, "short_break");
        assert_eq!(row.4, Some(START + 60_000));
        assert_eq!(row.5, advanced.phase_deadline_ms);
    });
}

#[test]
fn activity_is_not_written_without_a_device_or_for_a_device_that_never_focused() {
    block_on(async {
        let pool = pool().await;
        let anonymous = FocusExecutionContext {
            device_id: None,
            peer_runs: Vec::new(),
            ..context(START)
        };
        execute(
            &pool,
            &command(
                "start",
                0,
                FocusIntent::StartScheduled {
                    occurrence_id: None,
                },
            ),
            &anonymous,
        )
        .await
        .unwrap();
        assert_eq!(activity(&pool).await, None);

        let pool = super::pool().await;
        execute(
            &pool,
            &command("stop", 0, FocusIntent::Stop),
            &context(START),
        )
        .await
        .unwrap();
        assert_eq!(
            activity(&pool).await,
            None,
            "an idle device publishes nothing"
        );
    });
}

#[test]
fn activity_reads_return_only_fresh_rows_of_other_devices() {
    block_on(async {
        let pool = pool().await;
        start(&pool).await;
        let now = START + MINUTE;
        other(&pool, OTHER_DEVICE, "focus", now + 1).await;
        other(&pool, "device-expired", "paused", now).await;
        other(&pool, "device-idle", "idle", now + MINUTE).await;
        let mut conn = pool.acquire().await.unwrap();
        let fresh = focus_read_other_device_activity(&mut conn, LOCAL_DEVICE, now)
            .await
            .unwrap();
        assert_eq!(
            fresh,
            [FocusDeviceActivity {
                device_id: OTHER_DEVICE.to_owned(),
                state: FocusActivityState::Focus,
                run_id: Some("remote-run".to_owned()),
                occurrence_id: Some("focus-event".to_owned()),
                event_title: Some("Focus".to_owned()),
                phase_started_at_ms: None,
                phase_ends_at_ms: None,
                expires_at_ms: now + 1,
                updated_at_ms: START,
                segment: None,
                companion: None,
            }],
            "the local row, expired rows, and idle rows are left out"
        );
    });
}

async fn published(pool: &SqlitePool) -> Vec<FocusActivitySegment> {
    let json: Option<String> = sqlx::query_scalar(
        "SELECT segments_json FROM pomodoro_device_activity WHERE device_id = ?",
    )
    .bind(LOCAL_DEVICE)
    .fetch_one(pool)
    .await
    .unwrap();
    json.map_or_else(Vec::new, |json| serde_json::from_str(&json).unwrap())
}

#[test]
fn activity_publishes_every_phase_of_the_open_run_and_clears_them_when_it_ends() {
    block_on(async {
        let pool = pool().await;
        let started = start(&pool).await;
        let first = published(&pool).await;
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].status, FocusSegmentStatus::Active);
        assert_eq!(first[0].actual_start_ms, START);

        let paused = execute(
            &pool,
            &command("pause", started.revision, FocusIntent::Pause),
            &context(START + 30_000),
        )
        .await
        .unwrap();
        let open_pause = &published(&pool).await[0].pauses;
        assert_eq!(open_pause.len(), 1);
        assert_eq!(open_pause[0].started_at_ms, START + 30_000);
        assert_eq!(open_pause[0].ended_at_ms, None);

        let resumed = execute(
            &pool,
            &command("resume", paused.revision, FocusIntent::Resume),
            &context(START + 40_000),
        )
        .await
        .unwrap();
        let advanced = execute(
            &pool,
            &command("advance", resumed.revision, FocusIntent::Advance),
            &context(START + 60_000),
        )
        .await
        .unwrap();
        let phases = published(&pool).await;
        assert_eq!(
            phases.len(),
            2,
            "the finished phase stays next to the new one"
        );
        assert_eq!(phases[0].id, first[0].id);
        assert_eq!(phases[0].actual_end_ms, Some(START + 60_000));
        assert_eq!(phases[0].pauses[0].ended_at_ms, Some(START + 40_000));
        assert_eq!(phases[1].phase, FocusPhase::ShortBreak);
        assert_eq!(phases[1].status, FocusSegmentStatus::Active);

        execute(
            &pool,
            &command("stop", advanced.revision, FocusIntent::Stop),
            &context(START + 70_000),
        )
        .await
        .unwrap();
        assert!(published(&pool).await.is_empty());
    });
}

#[test]
fn activity_publishes_the_newest_phases_of_a_run_over_the_limit() {
    block_on(async {
        let pool = pool().await;
        let started = start(&pool).await;
        let run_id = started.run.as_ref().unwrap().id.clone();
        sqlx::query(
            "WITH RECURSIVE n(i) AS (VALUES (1) UNION ALL SELECT i + 1 FROM n WHERE i < 80)
             INSERT INTO pomodoro_segments
                 (id, event_id, event_date, run_id, rhythm_position, phase, planned_start,
                  planned_end, actual_start, actual_end, status, end_reason, chosen_duration_ms)
             SELECT printf('old-%02d', i), 'focus-event', '2026-05-22', ?, 1, 'focus',
                 printf('2026-05-01T00:%02d:00.000Z', i % 60), '2026-05-01T02:00:00.000Z',
                 printf('2026-05-01T%02d:%02d:00.000Z', i / 60, i % 60),
                 '2026-05-01T02:00:00.000Z', 'completed', 'completed', 60000 FROM n",
        )
        .bind(&run_id)
        .execute(&pool)
        .await
        .unwrap();
        execute(
            &pool,
            &command("pause", started.revision, FocusIntent::Pause),
            &context(START + 30_000),
        )
        .await
        .unwrap();
        let phases = published(&pool).await;
        assert_eq!(phases.len(), 64);
        assert_eq!(phases[0].id, "old-18");
        assert_eq!(phases[63].status, FocusSegmentStatus::Active);
    });
}

/// Moves the local device's row, with its run gone, to another device, as replication shows it.
async fn as_remote_activity(pool: &SqlitePool) {
    sqlx::query(
        "INSERT INTO pomodoro_device_activity
             (device_id, state, run_id, occurrence_id, event_title, phase_started_at_ms,
              phase_ends_at_ms, expires_at_ms, updated_at_ms, segments_json)
         SELECT ?, state, run_id, occurrence_id, event_title, phase_started_at_ms,
             phase_ends_at_ms, expires_at_ms, updated_at_ms, segments_json
         FROM pomodoro_device_activity WHERE device_id = ?",
    )
    .bind(OTHER_DEVICE)
    .bind(LOCAL_DEVICE)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("DELETE FROM pomodoro_device_activity WHERE device_id = ?")
        .bind(LOCAL_DEVICE)
        .execute(pool)
        .await
        .unwrap();
}

#[test]
fn finished_phases_of_a_run_open_on_another_device_are_in_the_calendar_history_once() {
    block_on(async {
        let pool = pool().await;
        let started = start(&pool).await;
        execute(
            &pool,
            &command("advance", started.revision, FocusIntent::Advance),
            &context(START + 60_000),
        )
        .await
        .unwrap();
        as_remote_activity(&pool).await;
        let history =
            || pomodoro_load_segments_for_events(pool.clone(), vec!["focus-event".into()]);
        let local = serde_json::to_value(history().await.unwrap()).unwrap();
        assert_eq!(
            local.as_array().unwrap().len(),
            2,
            "a phase the history already has is not repeated"
        );

        sqlx::query("DELETE FROM pomodoro_runs")
            .execute(&pool)
            .await
            .unwrap();
        let remote = serde_json::to_value(history().await.unwrap()).unwrap();
        assert_eq!(
            remote,
            serde_json::json!([local[0]]),
            "the finished phase reads as its history row, and the active one is left out"
        );
        assert!(
            pomodoro_load_segments_for_events(pool.clone(), vec!["another-event".into()])
                .await
                .unwrap()
                .is_empty()
        );
    });
}

#[test]
fn activity_reads_carry_the_newest_phase_and_survive_an_unknown_shape() {
    block_on(async {
        let pool = pool().await;
        let started = start(&pool).await;
        as_remote_activity(&pool).await;
        let mut conn = pool.acquire().await.unwrap();
        let read = focus_read_other_device_activity(&mut conn, LOCAL_DEVICE, START + 1)
            .await
            .unwrap();
        let segment = read[0].segment.as_ref().unwrap();
        assert_eq!(segment.id, started.segment.as_ref().unwrap().id);
        assert_eq!(segment.chosen_duration_ms, 2 * MINUTE);

        sqlx::query("UPDATE pomodoro_device_activity SET segments_json = '[{\"id\":1}]'")
            .execute(&mut *conn)
            .await
            .unwrap();
        let read = focus_read_other_device_activity(&mut conn, LOCAL_DEVICE, START + 1)
            .await
            .unwrap();
        assert_eq!(read[0].segment, None);
        assert_eq!(read[0].state, FocusActivityState::Focus);
    });
}
