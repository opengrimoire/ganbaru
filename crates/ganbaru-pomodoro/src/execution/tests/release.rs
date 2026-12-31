//! A run that its application released at an orderly quit: it stands still for the user, the
//! device keeps it across a restart, and another device continues it on request only.

use super::*;

const PHONE: &str = "device-phone";

/// Copies the activity row of the desktop in `from` into `to`, as sync does.
async fn carry(from: &SqlitePool, to: &SqlitePool) {
    type Row = (
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<i64>,
        Option<i64>,
        i64,
        i64,
        Option<String>,
        Option<String>,
    );
    let row: Row = sqlx::query_as(
        "SELECT state, run_id, occurrence_id, event_title, phase_started_at_ms, phase_ends_at_ms,
                expires_at_ms, updated_at_ms, segments_json, companion_json
         FROM pomodoro_device_activity WHERE device_id = ?",
    )
    .bind(LOCAL_DEVICE)
    .fetch_one(from)
    .await
    .unwrap();
    sqlx::query(
        "INSERT OR REPLACE INTO pomodoro_device_activity
             (device_id, state, run_id, occurrence_id, event_title, phase_started_at_ms,
              phase_ends_at_ms, expires_at_ms, updated_at_ms, segments_json, companion_json)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(LOCAL_DEVICE)
    .bind(row.0)
    .bind(row.1)
    .bind(row.2)
    .bind(row.3)
    .bind(row.4)
    .bind(row.5)
    .bind(row.6)
    .bind(row.7)
    .bind(row.8)
    .bind(row.9)
    .execute(to)
    .await
    .unwrap();
}

/// The fresh rows of other devices that the phone in `pool` reads at `now_ms`.
async fn read(pool: &SqlitePool, now_ms: i64) -> Vec<FocusDeviceActivity> {
    let mut conn = pool.acquire().await.unwrap();
    focus_read_other_device_activity(&mut conn, PHONE, now_ms)
        .await
        .unwrap()
}

/// The phone in `pool` at `now_ms`, with the runs of other devices that it reads.
async fn phone(pool: &SqlitePool, now_ms: i64) -> FocusExecutionContext {
    let mut context = context(now_ms);
    context.platform = FocusPlatform::Android;
    context.device_id = Some(PHONE.to_owned());
    context.peer_runs = focus_peer_runs(&read(pool, now_ms).await);
    context
}

fn take_over(id: &str, revision: i64, run_id: &str, step: FocusTakeoverStep) -> FocusCommand {
    command(
        id,
        revision,
        FocusIntent::TakeOver {
            run_id: run_id.to_owned(),
            step,
        },
    )
}

async fn release(pool: &SqlitePool, now_ms: i64) -> FocusExecutionSnapshot {
    observe(pool, FocusObservation::Release, &context(now_ms)).await
}

/// The start trigger, end reason, and inherited run of a run in the history.
async fn run_history(pool: &SqlitePool, run_id: &str) -> (String, Option<String>, Option<String>) {
    sqlx::query_as(
        "SELECT start_trigger, end_reason, inherited_from_run_id FROM pomodoro_runs WHERE id = ?",
    )
    .bind(run_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// A desktop that started the event, and quit in order 30 seconds into its first focus phase.
async fn released_desktop() -> (SqlitePool, FocusExecutionSnapshot) {
    let pool = pool().await;
    start(&pool).await;
    let released = release(&pool, START + 30_000).await;
    (pool, released)
}

#[test]
fn a_quit_pauses_a_focus_phase_and_publishes_the_run_as_released_until_its_end() {
    block_on(async {
        let (pool, released) = released_desktop().await;
        assert_eq!(released.mode, FocusMode::ManualPause);
        assert!(released.released);
        assert_eq!(released.remaining_ms, 2 * MINUTE - 30_000);
        assert_eq!(released.segment.as_ref().unwrap().pauses.len(), 1);

        let mut conn = pool.acquire().await.unwrap();
        let companion = companion::read_companion(&mut conn, LOCAL_DEVICE)
            .await
            .unwrap()
            .unwrap();
        assert!(companion.released);
        assert_eq!(companion.mode, FocusMode::ManualPause);
        let expires_at_ms: i64 = sqlx::query_scalar(
            "SELECT expires_at_ms FROM pomodoro_device_activity WHERE device_id = ?",
        )
        .bind(LOCAL_DEVICE)
        .fetch_one(&mut *conn)
        .await
        .unwrap();
        assert_eq!(
            expires_at_ms,
            START + 20 * MINUTE,
            "nobody renews the row while the application is closed"
        );
        drop(conn);

        let again = release(&pool, START + 40_000).await;
        assert_eq!(again.revision, released.revision);
    });
}

#[test]
fn a_quit_lets_a_break_run_and_releases_nothing_without_an_open_run() {
    block_on(async {
        let pool = pool().await;
        let nothing = release(&pool, START).await;
        assert_eq!(nothing.revision, 0);
        assert!(!nothing.released);

        start(&pool).await;
        observe(
            &pool,
            FocusObservation::Deadline,
            &context(START + 2 * MINUTE),
        )
        .await;
        let released = release(&pool, START + 2 * MINUTE + 10_000).await;
        assert_eq!(released.mode, FocusMode::Running);
        assert!(released.released);
        let segment = released.segment.unwrap();
        assert_eq!(segment.phase, FocusPhase::ShortBreak);
        assert_eq!(segment.planned_end_ms, START + 3 * MINUTE);
        assert!(segment.pauses.is_empty());
    });
}

#[test]
fn a_restart_keeps_a_released_run_paused_until_its_user_continues_it() {
    block_on(async {
        let (pool, released) = released_desktop().await;
        let run_id = released.run.as_ref().unwrap().id.clone();

        let later = START + 5 * MINUTE;
        let restarted = observe(&pool, FocusObservation::Recover, &context(later)).await;
        assert_eq!(restarted.mode, FocusMode::ManualPause);
        assert!(restarted.released);
        assert_eq!(restarted.run.as_ref().unwrap().id, run_id);
        assert_eq!(restarted.remaining_ms, 2 * MINUTE - 30_000);

        // A setting moves no run, so the run still waits for a device to continue it.
        let dismissed = execute(
            &pool,
            &command(
                "dismiss",
                restarted.revision,
                FocusIntent::DismissPausedPrompts,
            ),
            &context(later),
        )
        .await
        .unwrap();
        assert!(dismissed.released);

        let resumed = execute(
            &pool,
            &command("resume", dismissed.revision, FocusIntent::Resume),
            &context(later),
        )
        .await
        .unwrap();
        assert_eq!(resumed.mode, FocusMode::Running);
        assert!(!resumed.released);
        assert_eq!(
            resumed.segment.unwrap().planned_end_ms,
            later + 2 * MINUTE - 30_000
        );

        // The run is executed here again, so a start without an orderly quit is a crash.
        let crashed = observe(&pool, FocusObservation::Recover, &context(later + 10_000)).await;
        assert_eq!(crashed.mode, FocusMode::Stopped);
        assert_eq!(
            run_history(&pool, &run_id).await.1.as_deref(),
            Some("interrupted")
        );
    });
}

#[test]
fn a_restart_after_the_released_break_ended_waits_for_the_user() {
    block_on(async {
        let pool = pool().await;
        start(&pool).await;
        observe(
            &pool,
            FocusObservation::Deadline,
            &context(START + 2 * MINUTE),
        )
        .await;
        release(&pool, START + 2 * MINUTE + 10_000).await;

        let later = START + 6 * MINUTE;
        let restarted = observe(&pool, FocusObservation::Recover, &context(later)).await;
        assert_eq!(restarted.mode, FocusMode::ReturnWait);
        assert!(restarted.released);
        let segment = restarted.segment.clone().unwrap();
        assert_eq!(segment.phase, FocusPhase::ShortBreak);
        assert_eq!(segment.actual_end_ms, Some(START + 3 * MINUTE));

        let returned = execute(
            &pool,
            &command("return", restarted.revision, FocusIntent::Advance),
            &context(later),
        )
        .await
        .unwrap();
        assert_eq!(returned.mode, FocusMode::Running);
        assert!(!returned.released);
        assert_eq!(returned.segment.unwrap().rhythm_position, 2);
    });
}

#[test]
fn a_released_run_ends_with_its_event_like_any_other() {
    block_on(async {
        let (pool, _) = released_desktop().await;
        let restarted = observe(
            &pool,
            FocusObservation::Recover,
            &context(START + 20 * MINUTE),
        )
        .await;
        assert_eq!(restarted.mode, FocusMode::Expired);
        assert!(!restarted.released);
    });
}

#[test]
fn a_phone_follows_a_released_run_and_starts_nothing_by_itself() {
    block_on(async {
        let (desktop, released) = released_desktop().await;
        let phone_pool = pool().await;
        carry(&desktop, &phone_pool).await;

        let now = START + 5 * MINUTE;
        let activities = read(&phone_pool, now).await;
        let followed = focus_followed_run(&activities, now).unwrap();
        assert!(followed.released);
        assert_eq!(followed.mode, FocusMode::ManualPause);
        assert_eq!(followed.run_id, released.run.unwrap().id);
        assert_eq!(followed.paused_remaining_ms, Some(2 * MINUTE - 30_000));

        let context = phone(&phone_pool, now).await;
        assert!(context.peer_runs[0].released);
        let present = FocusObservation::AutomaticAdmission(FocusActivityObservation {
            observed_at_ms: now,
            idle_ms: Some(0),
            webcam_in_use: false,
        });
        let waiting = observe(&phone_pool, present, &context).await;
        assert_eq!(waiting.revision, 0);
        assert_eq!(waiting.run, None);
    });
}

#[test]
fn a_phone_continues_a_released_focus_phase_on_request_with_its_time_kept() {
    block_on(async {
        let (desktop, released) = released_desktop().await;
        let desktop_run = released.run.unwrap().id;
        let phone_pool = pool().await;
        carry(&desktop, &phone_pool).await;

        let now = START + 5 * MINUTE;
        let resumed = execute(
            &phone_pool,
            &take_over("resume", 0, &desktop_run, FocusTakeoverStep::Resume),
            &phone(&phone_pool, now).await,
        )
        .await
        .unwrap();
        assert_eq!(resumed.mode, FocusMode::Running);
        assert!(!resumed.released);
        let segment = resumed.segment.clone().unwrap();
        assert_eq!(segment.phase, FocusPhase::Focus);
        assert_eq!(segment.rhythm_position, 1);
        assert_eq!(segment.planned_end_ms, now + 2 * MINUTE - 30_000);
        let run = resumed.run.clone().unwrap();
        assert_eq!(
            run_history(&phone_pool, &run.id).await,
            ("reconfigure".to_owned(), None, Some(desktop_run.clone()))
        );

        // The released row names a run that is continued, so nothing follows or continues it.
        assert_eq!(read(&phone_pool, now + 1_000).await, []);
        let again = execute(
            &phone_pool,
            &take_over(
                "again",
                resumed.revision,
                &desktop_run,
                FocusTakeoverStep::Resume,
            ),
            &phone(&phone_pool, now + 1_000).await,
        )
        .await
        .unwrap_err();
        assert_eq!(again.code, FocusErrorCode::IneligibleCommitment);
    });
}

#[test]
fn a_phone_stops_a_released_run_for_every_device() {
    block_on(async {
        let (desktop, released) = released_desktop().await;
        let desktop_run = released.run.unwrap().id;
        let phone_pool = pool().await;
        carry(&desktop, &phone_pool).await;

        let now = START + 5 * MINUTE;
        let stopped = execute(
            &phone_pool,
            &take_over("stop", 0, &desktop_run, FocusTakeoverStep::Stop),
            &phone(&phone_pool, now).await,
        )
        .await
        .unwrap();
        assert_eq!(stopped.mode, FocusMode::Stopped);
        assert_eq!(
            stopped.dismissed_occurrence_id.as_deref(),
            Some("focus-event")
        );
        let (run_id, end_reason, inherited): (String, String, String) =
            sqlx::query_as("SELECT id, end_reason, inherited_from_run_id FROM pomodoro_runs")
                .fetch_one(&phone_pool)
                .await
                .unwrap();
        assert_eq!(end_reason, "stopped");
        assert_eq!(inherited, desktop_run);
        assert_eq!(read(&phone_pool, now + 1_000).await, []);

        // The closed run reaches the desktop through sync, where it ends the released one.
        let timestamp = |ms: i64| persistence::format_timestamp(ms).unwrap();
        sqlx::query("UPDATE sync_apply_state SET applying = 1 WHERE singleton = 1")
            .execute(&desktop)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO pomodoro_runs
                (id, original_event_id, event_date, planned_start, planned_end, started_at,
                 ended_at, end_reason, start_trigger, inherited_from_run_id, rhythm_kind,
                 rhythm_source, last_heartbeat)
             VALUES (?1, 'focus-event', '2026-05-22', ?2, ?3, ?4, ?4, 'stopped', 'reconfigure',
                 ?5, 'count', 'custom', ?4)",
        )
        .bind(run_id)
        .bind(timestamp(START))
        .bind(timestamp(START + 20 * MINUTE))
        .bind(timestamp(now))
        .bind(&desktop_run)
        .execute(&desktop)
        .await
        .unwrap();
        sqlx::query("UPDATE sync_apply_state SET applying = 0 WHERE singleton = 1")
            .execute(&desktop)
            .await
            .unwrap();

        let restarted = observe(&desktop, FocusObservation::Recover, &context(now + MINUTE)).await;
        assert_eq!(restarted.mode, FocusMode::Stopped);
        assert!(!restarted.released);
        assert_eq!(
            run_history(&desktop, &desktop_run).await.1.as_deref(),
            Some("reconfigured")
        );
        let present = FocusObservation::AutomaticAdmission(FocusActivityObservation {
            observed_at_ms: now + 2 * MINUTE,
            idle_ms: Some(0),
            webcam_in_use: false,
        });
        let dismissed = observe(&desktop, present, &context(now + 2 * MINUTE)).await;
        assert!(
            dismissed.run.is_none_or(|run| run.ended_at_ms.is_some()),
            "a stop on the phone holds here too"
        );
    });
}

#[test]
fn a_phone_starts_the_next_focus_phase_of_a_released_break_that_ended() {
    block_on(async {
        let desktop = pool().await;
        start(&desktop).await;
        observe(
            &desktop,
            FocusObservation::Deadline,
            &context(START + 2 * MINUTE),
        )
        .await;
        let released = release(&desktop, START + 2 * MINUTE + 10_000).await;
        let desktop_run = released.run.unwrap().id;
        let phone_pool = pool().await;
        carry(&desktop, &phone_pool).await;

        // The break ended while no application ran it, so the run waits for the user.
        let now = START + 6 * MINUTE;
        let followed = focus_followed_run(&read(&phone_pool, now).await, now).unwrap();
        assert_eq!(followed.mode, FocusMode::ReturnWait);
        assert_eq!(followed.phase, FocusPhase::ShortBreak);
        assert!(followed.released);

        let returned = execute(
            &phone_pool,
            &take_over("return", 0, &desktop_run, FocusTakeoverStep::SkipBreak),
            &phone(&phone_pool, now).await,
        )
        .await
        .unwrap();
        assert_eq!(returned.mode, FocusMode::Running);
        let segment = returned.segment.unwrap();
        assert_eq!(segment.phase, FocusPhase::Focus);
        assert_eq!(segment.rhythm_position, 2);
        assert_eq!(segment.planned_end_ms, now + 2 * MINUTE);
    });
}

#[test]
fn a_released_run_gives_way_to_the_device_that_continues_it() {
    block_on(async {
        let (pool, released) = released_desktop().await;
        let run_id = released.run.unwrap().id;
        let later = START + 5 * MINUTE;
        let mut restarted = context(later);
        restarted.peer_runs = vec![FocusPeerRun {
            device_id: PHONE.to_owned(),
            run_id: "run-phone".to_owned(),
            occurrence_id: "focus-event".to_owned(),
            platform: Some(FocusPlatform::Android),
            mode: FocusMode::Running,
            phase: FocusPhase::Focus,
            rhythm_position: 1,
            phase_ends_at_ms: Some(later + MINUTE),
            announced_next: None,
            standing_remaining_ms: MINUTE,
            released: false,
            expires_at_ms: later + 11 * MINUTE,
        }];
        // A desktop keeps a run that it executes against a phone, but not one that it released.
        let yielded = observe(&pool, FocusObservation::PeerRunsChanged, &restarted).await;
        assert_eq!(yielded.mode, FocusMode::Stopped);
        assert!(!yielded.released);
        assert_eq!(
            run_history(&pool, &run_id).await.1.as_deref(),
            Some("reconfigured")
        );
    });
}

#[test]
fn a_takeover_needs_a_fresh_released_run_that_no_device_executes() {
    block_on(async {
        let (desktop, released) = released_desktop().await;
        let desktop_run = released.run.unwrap().id;
        let phone_pool = pool().await;
        carry(&desktop, &phone_pool).await;
        let now = START + 5 * MINUTE;
        let refused = |context: FocusExecutionContext, run_id: String| {
            let pool = phone_pool.clone();
            async move {
                execute(
                    &pool,
                    &take_over("take", 0, &run_id, FocusTakeoverStep::Resume),
                    &context,
                )
                .await
                .unwrap_err()
                .code
            }
        };

        let unknown = phone(&phone_pool, now).await;
        assert_eq!(
            refused(unknown, "another-run".to_owned()).await,
            FocusErrorCode::IneligibleCommitment
        );

        let mut executed = phone(&phone_pool, now).await;
        executed.peer_runs[0].released = false;
        assert_eq!(
            refused(executed, desktop_run.clone()).await,
            FocusErrorCode::IneligibleCommitment
        );

        // Another desktop continued the run first and executes it.
        let mut taken = phone(&phone_pool, now).await;
        let mut other = taken.peer_runs[0].clone();
        other.device_id = "device-other".to_owned();
        other.run_id = "run-other".to_owned();
        other.released = false;
        other.mode = FocusMode::Running;
        other.phase_ends_at_ms = Some(now + MINUTE);
        taken.peer_runs.push(other);
        assert_eq!(
            refused(taken, desktop_run.clone()).await,
            FocusErrorCode::IneligibleCommitment
        );

        let expired = phone(&phone_pool, START + 20 * MINUTE).await;
        assert_eq!(expired.peer_runs, []);

        let invalid = execute(
            &phone_pool,
            &take_over("empty", 0, "", FocusTakeoverStep::Resume),
            &phone(&phone_pool, now).await,
        )
        .await
        .unwrap_err();
        assert_eq!(invalid.code, FocusErrorCode::InvalidIntent);
    });
}
