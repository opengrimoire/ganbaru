use super::*;
use FocusControlRejection::{NotAllowed, StateChanged, WrongRun};

const OTHER_DEVICE: &str = "device-other";

async fn stored(pool: &SqlitePool) -> (Option<FocusCompanion>, i64) {
    let mut conn = pool.acquire().await.unwrap();
    let updated_at_ms: i64 = sqlx::query_scalar(
        "SELECT updated_at_ms FROM pomodoro_device_activity WHERE device_id = ?",
    )
    .bind(LOCAL_DEVICE)
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    let companion = companion::read_companion(&mut conn, LOCAL_DEVICE)
        .await
        .unwrap();
    (companion, updated_at_ms)
}

async fn companion_of(pool: &SqlitePool) -> FocusCompanion {
    stored(pool).await.0.unwrap()
}

/// A request of the other device against the open run that `snapshot` shows.
fn request(id: &str, snapshot: &FocusExecutionSnapshot, seen: i64) -> FocusControlRequest {
    FocusControlRequest {
        device_id: OTHER_DEVICE.to_owned(),
        request_id: id.to_owned(),
        target_device_id: LOCAL_DEVICE.to_owned(),
        run_id: snapshot.run.as_ref().unwrap().id.clone(),
        intent: FocusControlIntent::Pause,
        seconds: None,
        seen_updated_at_ms: seen,
        requested_at_ms: seen,
    }
}

async fn decide(
    pool: &SqlitePool,
    request: &FocusControlRequest,
    snapshot: &FocusExecutionSnapshot,
) -> FocusControlDecision {
    let mut tx = pool.begin().await.unwrap();
    focus_decide_control_request_tx(&mut tx, request, snapshot)
        .await
        .unwrap()
}

async fn report(
    pool: &SqlitePool,
    device_id: &str,
    request_id: &str,
    outcome: FocusControlOutcome,
) {
    let mut tx = pool.begin().await.unwrap();
    let handled = FocusHandledRequest {
        device_id: device_id.to_owned(),
        request_id: request_id.to_owned(),
        outcome,
        handled_at_ms: START,
    };
    focus_record_control_outcome_tx(&mut tx, LOCAL_DEVICE, handled)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

#[test]
fn companion_follows_the_run_and_is_cleared_with_it() {
    block_on(async {
        let pool = pool().await;
        let started = start(&pool).await;
        let running = companion_of(&pool).await;
        assert_eq!(running.mode, FocusMode::Running);
        assert_eq!(running.remaining_ms, 2 * MINUTE);
        assert_eq!(running.total_ms, 2 * MINUTE);
        assert_eq!(running.event_ends_at_ms, START + 20 * MINUTE);
        assert_eq!(running.state_changed_at_ms, START);
        assert_eq!(
            running.next,
            Some(FocusCompanionNext {
                phase: FocusPhase::ShortBreak,
                duration_ms: MINUTE
            })
        );

        let paused_at = START + 30_000;
        let paused = execute(
            &pool,
            &command("pause", started.revision, FocusIntent::Pause),
            &context(paused_at),
        )
        .await
        .unwrap();
        let (companion, updated_at_ms) = stored(&pool).await;
        let companion = companion.unwrap();
        assert_eq!(companion.mode, FocusMode::ManualPause);
        assert_eq!(companion.remaining_ms, 2 * MINUTE - 30_000);
        assert_eq!(companion.state_changed_at_ms, paused_at);
        assert_eq!(updated_at_ms, paused_at);
        assert_eq!(companion.next, None, "a pause ends only by the user");

        execute(
            &pool,
            &command("stop", paused.revision, FocusIntent::Stop),
            &context(START + 40_000),
        )
        .await
        .unwrap();
        assert_eq!(stored(&pool).await.0, None);
    });
}

#[test]
fn companion_names_no_next_phase_that_needs_the_user() {
    block_on(async {
        let pool = pool().await;
        let started = start(&pool).await;
        let android = FocusCompanion::project(&started, FocusPlatform::Android).unwrap();
        assert_eq!(
            android.next,
            Some(FocusCompanionNext {
                phase: FocusPhase::ShortBreak,
                duration_ms: MINUTE
            }),
            "a break asks nothing of the user"
        );

        let mut skipping = started.clone();
        skipping.skip_next_break = true;
        assert_eq!(
            FocusCompanion::project(&skipping, FocusPlatform::Android)
                .unwrap()
                .next,
            None,
            "Android may be in the background"
        );
        assert_eq!(
            FocusCompanion::project(&skipping, FocusPlatform::Desktop)
                .unwrap()
                .next,
            Some(FocusCompanionNext {
                phase: FocusPhase::Focus,
                duration_ms: 2 * MINUTE
            })
        );

        let mut ending = started.clone();
        ending.run.as_mut().unwrap().planned_end_ms = ending.phase_deadline_ms.unwrap() + 20_000;
        assert_eq!(
            FocusCompanion::project(&ending, FocusPlatform::Desktop)
                .unwrap()
                .next
                .unwrap()
                .duration_ms,
            20_000,
            "the event end cuts the next phase"
        );
        ending.run.as_mut().unwrap().planned_end_ms = ending.phase_deadline_ms.unwrap();
        assert_eq!(
            FocusCompanion::project(&ending, FocusPlatform::Desktop)
                .unwrap()
                .next,
            None
        );

        execute(
            &pool,
            &command("advance", started.revision, FocusIntent::Advance),
            &context(START + MINUTE),
        )
        .await
        .unwrap();
        assert_eq!(
            companion_of(&pool).await.next,
            None,
            "a finished break waits for the user"
        );
    });
}

#[test]
fn an_extension_updates_the_document_without_dating_a_new_state() {
    block_on(async {
        let pool = pool().await;
        let started = start(&pool).await;
        execute(
            &pool,
            &command(
                "extend",
                started.revision,
                FocusIntent::ExtendFocus { seconds: 60 },
            ),
            &context(START + 10_000),
        )
        .await
        .unwrap();
        let (companion, updated_at_ms) = stored(&pool).await;
        let companion = companion.unwrap();
        assert_eq!(updated_at_ms, START + 10_000);
        assert_eq!(companion.total_ms, 3 * MINUTE);
        assert_eq!(companion.state_changed_at_ms, START);
    });
}

#[test]
fn a_mode_change_behind_the_same_activity_state_moves_the_write_time_too() {
    block_on(async {
        let pool = pool().await;
        let started = start(&pool).await;
        let mut paused = execute(
            &pool,
            &command("pause", started.revision, FocusIntent::Pause),
            &context(START + 30_000),
        )
        .await
        .unwrap();
        paused.mode = FocusModeState::ReturnWait {
            return_started_at_ms: START + 30_000,
            paused_prompts_dismissed: false,
        };
        paused.observed_at_ms = START + 50_000;
        paused.changed_segments.clear();
        let mut tx = pool.begin().await.unwrap();
        assert!(
            focus_write_device_activity_tx(&mut tx, LOCAL_DEVICE, FocusPlatform::Desktop, &paused)
                .await
                .unwrap()
        );
        tx.commit().await.unwrap();
        let (companion, updated_at_ms) = stored(&pool).await;
        assert_eq!(companion.unwrap().state_changed_at_ms, START + 50_000);
        assert_eq!(updated_at_ms, START + 50_000);
        assert!(matches!(
            decide(&pool, &request("r", &paused, updated_at_ms), &paused).await,
            FocusControlDecision::Execute(_)
        ));
    });
}

#[test]
fn an_outcome_stays_through_rewrites_and_keeps_the_write_time() {
    block_on(async {
        let pool = pool().await;
        let started = start(&pool).await;
        let rejected = FocusControlOutcome::Rejected { code: NotAllowed };
        report(&pool, OTHER_DEVICE, "first", FocusControlOutcome::Applied).await;
        report(&pool, "device-third", "third", rejected).await;
        report(&pool, OTHER_DEVICE, "second", rejected).await;
        let (companion, updated_at_ms) = stored(&pool).await;
        assert_eq!(companion.unwrap().handled_requests.len(), 2);
        assert_eq!(updated_at_ms, START);

        execute(
            &pool,
            &command("pause", started.revision, FocusIntent::Pause),
            &context(START + 30_000),
        )
        .await
        .unwrap();
        let companion = companion_of(&pool).await;
        assert_eq!(companion.outcome_of(OTHER_DEVICE, "first"), None);
        assert_eq!(companion.outcome_of(OTHER_DEVICE, "second"), Some(rejected));
        assert_eq!(
            companion.outcome_of("device-third", "third"),
            Some(rejected)
        );

        for device in 0..40 {
            report(&pool, &format!("device-{device}"), "many", rejected).await;
        }
        let companion = companion_of(&pool).await;
        assert_eq!(companion.handled_requests.len(), 16);
        assert_eq!(companion.outcome_of("device-39", "many"), Some(rejected));
    });
}

#[test]
fn an_unknown_or_malformed_document_leaves_the_activity_readable() {
    block_on(async {
        let pool = pool().await;
        let started = start(&pool).await;
        let json = companion_of(&pool).await.encode().unwrap();
        assert_eq!(
            FocusCompanion::parse(&json),
            Some(companion_of(&pool).await)
        );
        let newer = json.replace("\"version\":1", "\"version\":2");
        assert_ne!(newer, json);
        for unreadable in [newer.as_str(), "{\"version\":1}", "[]", "{"] {
            assert_eq!(FocusCompanion::parse(unreadable), None, "{unreadable}");
        }
        sqlx::query("UPDATE pomodoro_device_activity SET companion_json = ?")
            .bind(&newer)
            .execute(&pool)
            .await
            .unwrap();
        let mut conn = pool.acquire().await.unwrap();
        let read = focus_read_other_device_activity(&mut conn, OTHER_DEVICE, START + 1)
            .await
            .unwrap();
        assert_eq!(read[0].run_id, started.run.map(|run| run.id));
        assert_eq!(read[0].companion, None);
    });
}

#[test]
fn a_request_is_executed_only_for_the_open_run_and_the_state_that_was_seen() {
    block_on(async {
        let pool = pool().await;
        let started = start(&pool).await;
        let seen = stored(&pool).await.1;
        let pause = request("pause-request", &started, seen);
        let FocusControlDecision::Execute(accepted) = decide(&pool, &pause, &started).await else {
            panic!("the request matches the run and its state");
        };
        assert_eq!(
            accepted,
            command("pause-request", started.revision, FocusIntent::Pause)
        );

        let wrong_run = FocusControlRequest {
            run_id: "another-run".to_owned(),
            ..pause.clone()
        };
        assert_eq!(
            decide(&pool, &wrong_run, &started).await,
            FocusControlDecision::Reject(WrongRun)
        );
        let blank = FocusControlRequest {
            request_id: "a\u{1}".to_owned(),
            ..pause.clone()
        };
        assert_eq!(
            decide(&pool, &blank, &started).await,
            FocusControlDecision::Ignore
        );

        let paused = execute(&pool, &accepted, &context(START + 30_000))
            .await
            .unwrap();
        assert_eq!(
            decide(&pool, &pause, &paused).await,
            FocusControlDecision::Ignore,
            "a receipt answers the same request"
        );
        let stale = request("stale", &paused, seen);
        assert_eq!(
            decide(&pool, &stale, &paused).await,
            FocusControlDecision::Reject(StateChanged)
        );
        report(
            &pool,
            OTHER_DEVICE,
            "stale",
            FocusControlOutcome::Rejected { code: StateChanged },
        )
        .await;
        assert_eq!(
            decide(&pool, &stale, &paused).await,
            FocusControlDecision::Ignore,
            "a reported rejection is final"
        );

        let stopped = execute(
            &pool,
            &command("stop", paused.revision, FocusIntent::Stop),
            &context(START + 40_000),
        )
        .await
        .unwrap();
        assert_eq!(
            decide(&pool, &request("late", &started, START + 40_000), &stopped).await,
            FocusControlDecision::Ignore,
            "a request never starts a run"
        );
    });
}

#[test]
fn an_extension_without_a_length_uses_the_local_default() {
    block_on(async {
        let pool = pool().await;
        let started = start(&pool).await;
        let extend = FocusControlRequest {
            intent: FocusControlIntent::ExtendFocus,
            ..request("extend", &started, START)
        };
        let FocusControlDecision::Execute(command) = decide(&pool, &extend, &started).await else {
            panic!("the request matches the run and its state");
        };
        assert_eq!(command.intent, FocusIntent::ExtendFocus { seconds: 180 });
        execute(&pool, &command, &context(START + 1_000))
            .await
            .unwrap();
    });
}

#[test]
fn a_request_settles_by_its_outcome_the_end_of_the_run_or_the_timeout() {
    block_on(async {
        let pool = pool().await;
        let started = start(&pool).await;
        let pending = request("request", &started, START);
        let run = started.run.as_ref().map(|run| run.id.as_str());
        let companion = companion_of(&pool).await;
        let settle =
            |run, companion, now| focus_settle_control_request(&pending, run, companion, now);
        let deadline = START + FOCUS_CONTROL_TIMEOUT_MS;
        assert_eq!(settle(run, Some(&companion), deadline - 1), None);
        assert_eq!(settle(run, None, START + 1), None);
        assert_eq!(
            settle(run, Some(&companion), deadline),
            Some(FocusControlSettlement::TimedOut)
        );
        assert_eq!(
            settle(run, None, START - FOCUS_CONTROL_TIMEOUT_MS),
            Some(FocusControlSettlement::TimedOut),
            "a clock that moved back does not keep the request forever"
        );
        for ended in [None, Some("another-run")] {
            assert_eq!(
                settle(ended, Some(&companion), START + 1),
                Some(FocusControlSettlement::RunEnded)
            );
        }

        for (outcome, settlement) in [
            (
                FocusControlOutcome::Applied,
                FocusControlSettlement::Applied,
            ),
            (
                FocusControlOutcome::Rejected { code: NotAllowed },
                FocusControlSettlement::Rejected(NotAllowed),
            ),
        ] {
            report(&pool, OTHER_DEVICE, "request", outcome).await;
            assert_eq!(
                focus_settle_control_request(
                    &pending,
                    run,
                    Some(&companion_of(&pool).await),
                    deadline
                ),
                Some(settlement),
                "an outcome wins over the timeout"
            );
        }
    });
}

#[test]
fn request_rows_reach_only_their_target_and_clear_only_their_own_request() {
    block_on(async {
        let pool = pool().await;
        let started = start(&pool).await;
        let pending = request("request", &started, START);
        let mut tx = pool.begin().await.unwrap();
        focus_write_control_request_tx(&mut tx, &pending)
            .await
            .unwrap();
        assert_eq!(
            focus_read_control_requests(&mut tx, LOCAL_DEVICE)
                .await
                .unwrap(),
            std::slice::from_ref(&pending)
        );
        assert!(
            focus_read_control_requests(&mut tx, OTHER_DEVICE)
                .await
                .unwrap()
                .is_empty()
        );
        let own = focus_read_own_control_request(&mut tx, OTHER_DEVICE).await;
        assert_eq!(own.unwrap(), Some(pending.clone()));

        let older = FocusControlRequest {
            request_id: "older".to_owned(),
            ..pending.clone()
        };
        focus_clear_control_request_tx(&mut tx, &older, START + 1)
            .await
            .unwrap();
        assert!(
            focus_read_own_control_request(&mut tx, OTHER_DEVICE)
                .await
                .unwrap()
                .is_some()
        );
        focus_clear_control_request_tx(&mut tx, &pending, START + 1)
            .await
            .unwrap();
        assert_eq!(
            focus_read_own_control_request(&mut tx, OTHER_DEVICE)
                .await
                .unwrap(),
            None
        );

        let blank = FocusControlRequest {
            run_id: " ".to_owned(),
            ..pending
        };
        assert_eq!(
            focus_write_control_request_tx(&mut tx, &blank)
                .await
                .unwrap_err()
                .code,
            FocusErrorCode::InvalidIntent
        );
    });
}
