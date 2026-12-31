//! One run per occurrence across devices: admission, takeover, yield, and a stop elsewhere.

use super::*;

/// A fresh probe at `now_ms` with input at that moment.
fn present(now_ms: i64) -> FocusObservation {
    FocusObservation::AutomaticAdmission(FocusActivityObservation {
        observed_at_ms: now_ms,
        idle_ms: Some(0),
        webcam_in_use: false,
    })
}

fn on(platform: FocusPlatform, now_ms: i64, peers: Vec<FocusPeerRun>) -> FocusExecutionContext {
    let mut context = context(now_ms);
    context.platform = platform;
    context.peer_runs = peers;
    context
}

/// The first focus phase of the event, which `device_id` started with the event and runs.
fn running(device_id: &str, platform: FocusPlatform) -> FocusPeerRun {
    FocusPeerRun {
        device_id: device_id.to_owned(),
        run_id: format!("run-{device_id}"),
        occurrence_id: "focus-event".to_owned(),
        platform: Some(platform),
        mode: FocusMode::Running,
        phase: FocusPhase::Focus,
        rhythm_position: 1,
        phase_ends_at_ms: Some(START + 2 * MINUTE),
        announced_next: None,
        standing_remaining_ms: 2 * MINUTE,
        released: false,
        expires_at_ms: START + 12 * MINUTE,
    }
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

#[test]
fn a_phone_starts_no_second_run_of_an_occurrence_that_a_desktop_runs() {
    block_on(async {
        let pool = pool().await;
        let now = START + 30_000;
        let desktop = running("desktop", FocusPlatform::Desktop);

        let deferred = observe(
            &pool,
            present(now),
            &on(FocusPlatform::Android, now, vec![desktop.clone()]),
        )
        .await;
        assert_eq!(deferred.revision, 0);

        // The desktop went silent and its row expired, so the phone runs the event itself.
        let later = desktop.expires_at_ms;
        let started = observe(
            &pool,
            present(later),
            &on(FocusPlatform::Android, later, vec![desktop]),
        )
        .await;
        assert_eq!(started.mode, FocusMode::Running);
        let run = started.run.unwrap();
        assert_eq!(run_history(&pool, &run.id).await.0, "block_auto");
    });
}

#[test]
fn a_desktop_with_a_present_user_takes_the_run_of_a_phone_over_and_keeps_its_time() {
    block_on(async {
        let pool = pool().await;
        let now = START + 30_000;
        let phone = running("phone", FocusPlatform::Android);

        let started = observe(
            &pool,
            present(now),
            &on(FocusPlatform::Desktop, now, vec![phone]),
        )
        .await;

        assert_eq!(started.mode, FocusMode::Running);
        let segment = started.segment.unwrap();
        assert_eq!(segment.phase, FocusPhase::Focus);
        assert_eq!(segment.rhythm_position, 1);
        assert_eq!(segment.planned_end_ms, START + 2 * MINUTE);
        let run = started.run.unwrap();
        assert_eq!(
            run_history(&pool, &run.id).await,
            ("reconfigure".to_owned(), None, Some("run-phone".to_owned()))
        );
    });
}

/// The status, end reason, and length of the phases of a run in the history, oldest first.
async fn phase_history(pool: &SqlitePool, run_id: &str) -> Vec<(String, String, Option<String>)> {
    sqlx::query_as(
        "SELECT phase, status, end_reason FROM pomodoro_segments WHERE run_id = ?
         ORDER BY actual_start, rowid",
    )
    .bind(run_id)
    .fetch_all(pool)
    .await
    .unwrap()
}

#[test]
fn a_desktop_that_takes_a_finished_break_over_waits_for_the_user_before_the_next_focus() {
    block_on(async {
        let pool = pool().await;
        let now = START + 5 * MINUTE;
        let mut phone = running("phone", FocusPlatform::Android);
        phone.mode = FocusMode::ReturnWait;
        phone.phase = FocusPhase::ShortBreak;
        phone.phase_ends_at_ms = None;
        phone.standing_remaining_ms = 0;
        phone.expires_at_ms = START + 30 * MINUTE;

        let waiting = observe(
            &pool,
            present(now),
            &on(FocusPlatform::Desktop, now, vec![phone]),
        )
        .await;

        assert_eq!(waiting.mode, FocusMode::ReturnWait);
        assert_eq!(waiting.phase_deadline_ms, None);
        let run = waiting.run.clone().unwrap();
        assert_eq!(
            run_history(&pool, &run.id).await,
            ("reconfigure".to_owned(), None, Some("run-phone".to_owned()))
        );
        // The break ran on the phone, so the desktop records none of its time.
        let segment = waiting.segment.clone().unwrap();
        assert_eq!(segment.phase, FocusPhase::ShortBreak);
        assert_eq!(segment.rhythm_position, 1);
        assert_eq!(segment.actual_start_ms, now);
        assert_eq!(segment.actual_end_ms, Some(now));
        assert_eq!(
            phase_history(&pool, &run.id).await,
            [(
                "short_break".to_owned(),
                "interrupted".to_owned(),
                Some("reconfigured".to_owned())
            )]
        );

        // Time alone starts no focus phase.
        let later = now + 3 * MINUTE;
        let still = observe(
            &pool,
            FocusObservation::Deadline,
            &on(FocusPlatform::Desktop, later, vec![]),
        )
        .await;
        assert_eq!(still.mode, FocusMode::ReturnWait);

        let returned = execute(
            &pool,
            &command("return", still.revision, FocusIntent::Advance),
            &on(FocusPlatform::Desktop, later, vec![]),
        )
        .await
        .unwrap();
        assert_eq!(returned.mode, FocusMode::Running);
        let segment = returned.segment.unwrap();
        assert_eq!(segment.phase, FocusPhase::Focus);
        assert_eq!(segment.rhythm_position, 2);
        assert_eq!(segment.planned_end_ms, later + 2 * MINUTE);
    });
}

#[test]
fn a_desktop_that_takes_a_break_over_after_its_time_waits_for_the_user_too() {
    block_on(async {
        let pool = pool().await;
        let now = START + 4 * MINUTE;
        // The phone did not report the end of its break.
        let mut phone = running("phone", FocusPlatform::Android);
        phone.phase = FocusPhase::ShortBreak;
        phone.phase_ends_at_ms = Some(START + 3 * MINUTE);

        let waiting = observe(
            &pool,
            present(now),
            &on(FocusPlatform::Desktop, now, vec![phone]),
        )
        .await;
        assert_eq!(waiting.mode, FocusMode::ReturnWait);
        assert_eq!(waiting.segment.unwrap().phase, FocusPhase::ShortBreak);
    });
}

#[test]
fn a_desktop_enters_the_announced_break_of_a_phone_at_the_time_that_break_has() {
    block_on(async {
        let pool = pool().await;
        // The focus phase of the phone ended 20 seconds ago, and its break row did not arrive.
        let now = START + 2 * MINUTE + 20_000;
        let mut phone = running("phone", FocusPlatform::Android);
        phone.announced_next = Some(FocusCompanionNext {
            phase: FocusPhase::ShortBreak,
            duration_ms: MINUTE,
        });

        let resting = observe(
            &pool,
            present(now),
            &on(FocusPlatform::Desktop, now, vec![phone]),
        )
        .await;
        assert_eq!(resting.mode, FocusMode::Running);
        let segment = resting.segment.unwrap();
        assert_eq!(segment.phase, FocusPhase::ShortBreak);
        assert_eq!(segment.planned_end_ms, START + 3 * MINUTE);
    });
}

#[test]
fn a_desktop_without_input_leaves_the_run_on_the_phone() {
    block_on(async {
        let pool = pool().await;
        let now = START + 30_000;
        let away = FocusObservation::AutomaticAdmission(FocusActivityObservation {
            observed_at_ms: now,
            idle_ms: Some(60_000),
            webcam_in_use: false,
        });
        let followed = observe(
            &pool,
            away,
            &on(
                FocusPlatform::Desktop,
                now,
                vec![running("phone", FocusPlatform::Android)],
            ),
        )
        .await;
        assert_eq!(followed.revision, 0);
    });
}

#[test]
fn a_phone_takes_over_the_run_of_a_desktop_that_saw_no_input() {
    block_on(async {
        let pool = pool().await;
        let now = START + 90_000;
        let mut desktop = running("desktop", FocusPlatform::Desktop);
        desktop.mode = FocusMode::IdlePause;
        desktop.phase_ends_at_ms = None;
        desktop.standing_remaining_ms = 90_000;

        let started = observe(
            &pool,
            present(now),
            &on(FocusPlatform::Android, now, vec![desktop]),
        )
        .await;

        assert_eq!(started.mode, FocusMode::Running);
        let segment = started.segment.unwrap();
        assert_eq!(segment.phase, FocusPhase::Focus);
        assert_eq!(segment.planned_end_ms, now + 90_000);
    });
}

#[test]
fn a_phone_gives_its_run_up_when_a_desktop_runs_the_occurrence() {
    block_on(async {
        let pool = pool().await;
        let now = START + 30_000;
        let started = observe(
            &pool,
            present(now),
            &on(FocusPlatform::Android, now, vec![]),
        )
        .await;
        let run_id = started.run.unwrap().id;

        let later = now + 5_000;
        let yielded = observe(
            &pool,
            FocusObservation::PeerRunsChanged,
            &on(
                FocusPlatform::Android,
                later,
                vec![running("desktop", FocusPlatform::Desktop)],
            ),
        )
        .await;

        assert_eq!(yielded.mode, FocusMode::Stopped);
        assert_eq!(
            run_history(&pool, &run_id).await.1.as_deref(),
            Some("reconfigured")
        );
        // The session goes on, so the phone may take it back when the desktop loses its user.
        assert_eq!(yielded.dismissed_occurrence_id, None);
        let again = observe(
            &pool,
            present(later + 5_000),
            &on(
                FocusPlatform::Android,
                later + 5_000,
                vec![running("desktop", FocusPlatform::Desktop)],
            ),
        )
        .await;
        assert_eq!(again.revision, yielded.revision);
    });
}

#[test]
fn a_desktop_keeps_its_run_against_a_phone_until_it_sees_no_input() {
    block_on(async {
        let pool = pool().await;
        let now = START + 10_000;
        let phone = || vec![running("phone", FocusPlatform::Android)];
        let started = observe(
            &pool,
            present(now),
            &on(FocusPlatform::Desktop, now, vec![]),
        )
        .await;

        let kept = observe(
            &pool,
            FocusObservation::PeerRunsChanged,
            &on(FocusPlatform::Desktop, now + 1_000, phone()),
        )
        .await;
        assert_eq!(kept.revision, started.revision);

        let idle_at = now + 80_000;
        let idle = observe(
            &pool,
            FocusObservation::Activity(FocusActivityObservation {
                observed_at_ms: idle_at,
                idle_ms: Some(60_000),
                webcam_in_use: false,
            }),
            &on(FocusPlatform::Desktop, idle_at, vec![]),
        )
        .await;
        assert_eq!(idle.mode, FocusMode::IdlePause);

        let yielded = observe(
            &pool,
            FocusObservation::PeerRunsChanged,
            &on(FocusPlatform::Desktop, idle_at + 1_000, phone()),
        )
        .await;
        assert_eq!(yielded.mode, FocusMode::Stopped);
    });
}

#[test]
fn a_run_that_ended_on_its_device_is_not_started_again_here_by_itself() {
    block_on(async {
        let pool = pool().await;
        let now = START + 30_000;
        let ended = observe(
            &pool,
            FocusObservation::PeerRunEnded {
                occurrence_id: "focus-event".to_owned(),
            },
            &on(FocusPlatform::Android, now, vec![]),
        )
        .await;
        assert_eq!(
            ended.dismissed_occurrence_id.as_deref(),
            Some("focus-event")
        );

        let quiet = observe(
            &pool,
            present(now + 1_000),
            &on(FocusPlatform::Android, now + 1_000, vec![]),
        )
        .await;
        assert_eq!(quiet.revision, ended.revision);

        // The user started the session again on the phone, so the desktop enforces it again.
        let taken = observe(
            &pool,
            present(now + 2_000),
            &on(
                FocusPlatform::Desktop,
                now + 2_000,
                vec![running("phone", FocusPlatform::Android)],
            ),
        )
        .await;
        assert_eq!(taken.mode, FocusMode::Running);
    });
}

#[test]
fn the_end_of_a_run_elsewhere_changes_nothing_for_an_open_run_or_another_occurrence() {
    block_on(async {
        let pool = pool().await;
        let now = START + 30_000;
        let other = observe(
            &pool,
            FocusObservation::PeerRunEnded {
                occurrence_id: "other-event".to_owned(),
            },
            &on(FocusPlatform::Android, now, vec![]),
        )
        .await;
        assert_eq!(other.revision, 0);

        let started = observe(
            &pool,
            present(now),
            &on(FocusPlatform::Android, now, vec![]),
        )
        .await;
        let open = observe(
            &pool,
            FocusObservation::PeerRunEnded {
                occurrence_id: "focus-event".to_owned(),
            },
            &on(FocusPlatform::Android, now + 1_000, vec![]),
        )
        .await;
        assert_eq!(open.revision, started.revision);
        assert_eq!(open.mode, FocusMode::Running);
    });
}

#[test]
fn a_stop_in_the_history_of_another_device_dismisses_the_occurrence_on_a_device_that_opens_later() {
    block_on(async {
        let pool = pool().await;
        let timestamp = |ms: i64| persistence::format_timestamp(ms).unwrap();
        sqlx::query("UPDATE sync_apply_state SET applying = 1 WHERE singleton = 1")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO pomodoro_runs
                (id, original_event_id, event_date, planned_start, planned_end, started_at,
                 ended_at, end_reason, rhythm_kind, rhythm_source, last_heartbeat)
             VALUES ('run-phone', 'focus-event', '2026-05-22', ?1, ?2, ?1, ?3, 'stopped',
                 'count', 'custom', ?3)",
        )
        .bind(timestamp(START))
        .bind(timestamp(START + 20 * MINUTE))
        .bind(timestamp(START + MINUTE))
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("UPDATE sync_apply_state SET applying = 0 WHERE singleton = 1")
            .execute(&pool)
            .await
            .unwrap();

        let now = START + 5 * MINUTE;
        let dismissed = observe(
            &pool,
            present(now),
            &on(FocusPlatform::Desktop, now, vec![]),
        )
        .await;
        assert_eq!(dismissed.run, None);
        assert_eq!(
            dismissed.dismissed_occurrence_id.as_deref(),
            Some("focus-event")
        );

        let manual = execute(
            &pool,
            &command(
                "start",
                dismissed.revision,
                FocusIntent::StartScheduled {
                    occurrence_id: None,
                },
            ),
            &on(FocusPlatform::Desktop, now + 1_000, vec![]),
        )
        .await
        .unwrap();
        assert_eq!(manual.mode, FocusMode::Running);
    });
}
