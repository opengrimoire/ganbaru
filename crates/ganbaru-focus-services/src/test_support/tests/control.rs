//! Requests between devices, seen from the device that executes a run and from the one that asks.

use super::*;
use crate::device_activity::{FocusOtherDeviceActivity, other_device_activity};
use crate::{FocusControlStatus, RemoteControlRequest};
use ganbaru_pomodoro::{
    FOCUS_CONTROL_TIMEOUT_MS, FocusControlIntent, FocusControlOutcome, FocusControlRejection,
    FocusControlRequest, FocusErrorCode, focus_read_other_device_activity,
    focus_read_own_control_request, focus_write_control_request_tx,
};

const LOCAL: &str = "device";
const OTHER: &str = "phone";

struct Bench {
    _directory: TestDirectory,
    pool: SqlitePool,
    vault: VaultAccess,
    clock: FocusClock,
}

async fn bench(name: &str) -> Bench {
    let directory = TestDirectory::new(name);
    activate_test_vault(
        directory.path(),
        &directory.path().join("vault"),
        "focus-vault",
        LOCAL,
    )
    .expect("activate the test vault");
    let vault = VaultAccess::new(
        directory.path(),
        DatabaseState::default(),
        VaultWriteFence::default(),
        Handle::current(),
    );
    Bench {
        pool: vault.connect().await.expect("open the test vault"),
        _directory: directory,
        vault,
        clock: FocusClock::default(),
    }
}

impl Bench {
    fn start(&self) -> FocusService {
        start(
            self.vault.clone(),
            &RecordingSurroundings::default(),
            self.clock.clone(),
        )
    }

    async fn write(&self, request: &FocusControlRequest) {
        let mut tx = self.pool.begin().await.unwrap();
        focus_write_control_request_tx(&mut tx, request)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    async fn own_request(&self) -> Option<FocusControlRequest> {
        let mut connection = self.pool.acquire().await.unwrap();
        focus_read_own_control_request(&mut connection, LOCAL)
            .await
            .unwrap()
    }

    /// The run, the write time, and the answer to `request_id` that this device publishes.
    async fn published(
        &self,
        request_id: &str,
    ) -> Option<(String, i64, Option<FocusControlOutcome>)> {
        let mut connection = self.pool.acquire().await.unwrap();
        let row = focus_read_other_device_activity(&mut connection, OTHER, 0)
            .await
            .unwrap()
            .into_iter()
            .find(|row| row.device_id == LOCAL)?;
        let outcome = row.companion?.outcome_of(OTHER, request_id);
        Some((row.run_id?, row.updated_at_ms, outcome))
    }

    /// Applies a sync write of the other device: its open run `run_id` in a mode that began at
    /// `changed_at_ms`, with its answer to a request.
    async fn sync_activity(
        &self,
        service: &FocusService,
        run_id: Option<&str>,
        changed_at_ms: i64,
        handled: serde_json::Value,
    ) {
        let companion = run_id.map(|_| {
            serde_json::json!({
                "version": 1, "mode": "running", "remainingMs": 1_000, "totalMs": 1_000,
                "eventEndsAtMs": i64::MAX, "stateChangedAtMs": changed_at_ms,
                "handledRequests": handled,
            })
            .to_string()
        });
        sqlx::query(
            "INSERT INTO pomodoro_device_activity
                 (device_id, state, run_id, expires_at_ms, updated_at_ms, companion_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (device_id) DO UPDATE SET state = excluded.state,
                 run_id = excluded.run_id, updated_at_ms = excluded.updated_at_ms,
                 companion_json = excluded.companion_json",
        )
        .bind(OTHER)
        .bind(if run_id.is_some() { "focus" } else { "idle" })
        .bind(run_id)
        .bind(chrono::Utc::now().timestamp_millis() + 3_600_000)
        .bind(changed_at_ms)
        .bind(companion)
        .execute(&self.pool)
        .await
        .unwrap();
        service.invalidate_calendar();
    }

    async fn shown(&self, service: &FocusService) -> Vec<FocusOtherDeviceActivity> {
        let names = ganbaru_sync::DeviceNames::new(LOCAL, Default::default());
        other_device_activity(
            &self.pool,
            LOCAL,
            self.clock.now_ms().unwrap(),
            &names,
            &service.outgoing_control(),
        )
        .await
        .unwrap()
    }

    async fn status(&self, service: &FocusService) -> Option<FocusControlStatus> {
        self.shown(service).await.pop()?.control
    }

    async fn wait_until_withdrawn(&self, service: &FocusService) {
        wait_until(service, "the withdrawn request", async || {
            // A request of the owner makes it look at a clock that the test moved.
            let _ = service.snapshot().await;
            self.own_request().await.is_none()
                && !matches!(
                    self.status(service).await,
                    Some(FocusControlStatus::Pending { .. })
                )
        })
        .await;
    }
}

fn ask(run_id: &str) -> RemoteControlRequest {
    RemoteControlRequest {
        target_device_id: OTHER.to_owned(),
        run_id: run_id.to_owned(),
        intent: FocusControlIntent::Pause,
        seconds: None,
        seen_updated_at_ms: i64::MAX,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_request_of_another_device_acts_once_and_only_on_the_state_it_saw() {
    let bench = bench("focus-control-execute").await;
    seed_short_rhythm_event(&bench.pool, EVENT_ID, chrono::Utc::now().timestamp_millis())
        .await
        .expect("seed the event");
    let service = bench.start();
    let running = Some((FocusMode::Running, Some(FocusPhase::Focus)));
    let paused = Some((FocusMode::ManualPause, Some(FocusPhase::Focus)));
    wait_until(&service, "the focus phase", async || {
        current(&service).await == running
    })
    .await;
    let (run_id, first_seen, _) = bench.published("").await.expect("published activity");

    let send = async |id: &str, run_id: &str, intent: FocusControlIntent, seen: i64| {
        bench
            .write(&FocusControlRequest {
                device_id: OTHER.to_owned(),
                request_id: id.to_owned(),
                target_device_id: LOCAL.to_owned(),
                run_id: run_id.to_owned(),
                intent,
                seconds: None,
                seen_updated_at_ms: seen,
                requested_at_ms: seen,
            })
            .await;
        service.invalidate_calendar();
    };
    let answered = async |id: &str, outcome: FocusControlOutcome| {
        wait_until(&service, id, async || {
            bench
                .published(id)
                .await
                .is_some_and(|row| row.2 == Some(outcome))
        })
        .await;
    };
    let rejected = |code| FocusControlOutcome::Rejected { code };
    let seen_now = async || bench.published("").await.expect("published activity").1;

    // The pause has to begin later than the state that the stale request below saw.
    tokio::time::sleep(Duration::from_millis(5)).await;
    send("pause", &run_id, FocusControlIntent::Pause, first_seen).await;
    answered("pause", FocusControlOutcome::Applied).await;
    assert_eq!(current(&service).await, paused);

    send("stale", &run_id, FocusControlIntent::Resume, first_seen).await;
    answered("stale", rejected(FocusControlRejection::StateChanged)).await;
    send(
        "other-run",
        "run-before",
        FocusControlIntent::Resume,
        seen_now().await,
    )
    .await;
    answered("other-run", rejected(FocusControlRejection::WrongRun)).await;
    send(
        "break",
        &run_id,
        FocusControlIntent::SkipBreak,
        seen_now().await,
    )
    .await;
    answered("break", rejected(FocusControlRejection::NotAllowed)).await;
    assert_eq!(current(&service).await, paused);
    assert_eq!(
        service.snapshot().await.expect("Focus state").error,
        None,
        "a refused request is no failure of the local run"
    );

    send(
        "resume",
        &run_id,
        FocusControlIntent::Resume,
        seen_now().await,
    )
    .await;
    answered("resume", FocusControlOutcome::Applied).await;
    // The receipt remembers the id after the report of a later request replaced its own.
    send(
        "pause",
        &run_id,
        FocusControlIntent::Pause,
        seen_now().await,
    )
    .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(current(&service).await, running);

    send("stop", &run_id, FocusControlIntent::Stop, seen_now().await).await;
    wait_until(&service, "the end of the run", async || {
        bench.published("").await.is_none()
    })
    .await;
    service.stop().await.expect("stop Focus");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_request_stays_until_its_answer_the_end_of_the_run_or_the_timeout() {
    let bench = bench("focus-control-request").await;
    let service = bench.start();
    let none = serde_json::json!([]);
    bench
        .sync_activity(&service, Some("run"), 1_000, none.clone())
        .await;

    let refused = service.request_remote_control(ask("run-before")).await;
    assert_eq!(refused.unwrap_err().code, FocusErrorCode::InvalidState);
    assert_eq!(bench.own_request().await, None);

    service.request_remote_control(ask("run")).await.unwrap();
    let sent = bench.own_request().await.expect("the stored request");
    assert_eq!(sent.seen_updated_at_ms, 1_000);
    assert_eq!(
        bench.status(&service).await,
        Some(FocusControlStatus::Pending {
            intent: FocusControlIntent::Pause,
            request_id: sent.request_id.clone(),
            expires_at_ms: sent.requested_at_ms + FOCUS_CONTROL_TIMEOUT_MS,
        })
    );
    let second = service.request_remote_control(ask("run")).await;
    assert_eq!(second.unwrap_err().code, FocusErrorCode::Busy);

    let answer = serde_json::json!([{
        "deviceId": LOCAL, "requestId": sent.request_id, "outcome": "rejected",
        "code": "state_changed", "handledAtMs": 1_500,
    }]);
    bench
        .sync_activity(&service, Some("run"), 1_200, answer.clone())
        .await;
    bench.wait_until_withdrawn(&service).await;
    assert_eq!(
        bench.status(&service).await,
        Some(FocusControlStatus::Rejected {
            intent: FocusControlIntent::Pause,
            code: FocusControlRejection::StateChanged,
        })
    );
    bench
        .sync_activity(&service, Some("run"), 1_800, answer)
        .await;
    assert_eq!(
        bench.status(&service).await,
        None,
        "a later state of the run makes the failure irrelevant"
    );

    service.request_remote_control(ask("run")).await.unwrap();
    let sent = bench.own_request().await.expect("the stored request");
    let applied = serde_json::json!([{
        "deviceId": LOCAL, "requestId": sent.request_id, "outcome": "applied",
        "handledAtMs": 1_900,
    }]);
    bench
        .sync_activity(&service, Some("run"), 1_900, applied)
        .await;
    bench.wait_until_withdrawn(&service).await;
    assert_eq!(bench.status(&service).await, None);

    service.request_remote_control(ask("run")).await.unwrap();
    bench
        .sync_activity(&service, None, 2_000, none.clone())
        .await;
    bench.wait_until_withdrawn(&service).await;

    bench
        .sync_activity(&service, Some("run-2"), 3_000, none)
        .await;
    assert_eq!(bench.status(&service).await, None);
    service.request_remote_control(ask("run-2")).await.unwrap();
    bench
        .clock
        .advance(Duration::from_millis(FOCUS_CONTROL_TIMEOUT_MS as u64));
    bench.wait_until_withdrawn(&service).await;
    assert_eq!(
        bench.status(&service).await,
        Some(FocusControlStatus::TimedOut {
            intent: FocusControlIntent::Pause,
        })
    );
    service.stop().await.expect("stop Focus");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_restarted_owner_withdraws_a_request_that_waited_too_long() {
    let bench = bench("focus-control-restart").await;
    bench
        .write(&FocusControlRequest {
            device_id: LOCAL.to_owned(),
            request_id: "before".to_owned(),
            target_device_id: OTHER.to_owned(),
            run_id: "run".to_owned(),
            intent: FocusControlIntent::Stop,
            seconds: None,
            seen_updated_at_ms: 1_000,
            requested_at_ms: 1_000,
        })
        .await;
    let service = bench.start();
    bench.wait_until_withdrawn(&service).await;
    service.stop().await.expect("stop Focus");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_run_of_another_device_is_followed_until_the_user_stops_it_or_it_ends() {
    const MINUTE: i64 = 60_000;
    let bench = bench("focus-follow").await;
    let surroundings = RecordingSurroundings::default();
    let service = start(bench.vault.clone(), &surroundings, bench.clock.clone());
    let started = chrono::Utc::now().timestamp_millis();
    let sync = async |mode: &str, changed_at_ms: i64, handled: serde_json::Value| {
        let segment = serde_json::json!([{
            "id": "phase", "eventDate": "2026-10-03", "rhythmPosition": 1, "phase": "focus",
            "status": "active", "plannedStartMs": started, "plannedEndMs": started + 25 * MINUTE,
            "actualStartMs": started, "actualEndMs": null, "chosenDurationMs": 25 * MINUTE,
            "pauses": [],
        }]);
        let companion = serde_json::json!({
            "version": 1, "mode": mode, "remainingMs": 25 * MINUTE, "totalMs": 25 * MINUTE,
            "eventEndsAtMs": started + 60 * MINUTE, "stateChangedAtMs": changed_at_ms,
            "handledRequests": handled,
        });
        sqlx::query(
            "INSERT INTO pomodoro_device_activity
                 (device_id, state, run_id, occurrence_id, phase_started_at_ms, phase_ends_at_ms,
                  expires_at_ms, updated_at_ms, segments_json, companion_json)
             VALUES (?1, ?2, 'run', 'event::2026-10-03', ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT (device_id) DO UPDATE SET state = excluded.state,
                 phase_ends_at_ms = excluded.phase_ends_at_ms,
                 updated_at_ms = excluded.updated_at_ms,
                 companion_json = excluded.companion_json",
        )
        .bind(OTHER)
        .bind(if mode == "running" { "focus" } else { "paused" })
        .bind(started)
        .bind((mode == "running").then_some(started + 25 * MINUTE))
        .bind(started + 60 * MINUTE)
        .bind(changed_at_ms)
        .bind(segment.to_string())
        .bind(companion.to_string())
        .execute(&bench.pool)
        .await
        .unwrap();
        service.invalidate_calendar();
    };
    let none = serde_json::json!([]);
    let music = || {
        let last = surroundings.received().followed_music.last().cloned();
        last.flatten().map(|run| (run.event_id, run.mode))
    };
    let followed = async |what: &str, expected: Option<FocusMode>| {
        let expected = expected.map(|mode| ("event".to_owned(), mode));
        wait_until(&service, what, async || music() == expected).await;
    };

    sync("running", started, none.clone()).await;
    followed("the followed phase", Some(FocusMode::Running)).await;
    assert_eq!(
        current(&service).await.map(|state| state.0),
        Some(FocusMode::Stopped)
    );

    sync("manual_pause", started + 1, none).await;
    followed("the followed pause", Some(FocusMode::ManualPause)).await;

    let stop = RemoteControlRequest {
        intent: FocusControlIntent::Stop,
        ..ask("run")
    };
    service.request_remote_control(stop).await.unwrap();
    followed("the stop from here", None).await;

    let sent = bench.own_request().await.expect("the stored request");
    let refused = serde_json::json!([{
        "deviceId": LOCAL, "requestId": sent.request_id, "outcome": "rejected",
        "code": "state_changed", "handledAtMs": started + 2,
    }]);
    sync("running", started + 2, refused).await;
    followed("the refused stop", Some(FocusMode::Running)).await;
    bench.clock.advance(Duration::from_secs(26 * 60));
    service.invalidate_calendar();
    followed("the end of the phase", None).await;
    service.stop().await.expect("stop Focus");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_desktop_that_opens_after_the_break_of_a_phone_ended_waits_for_the_user() {
    const MINUTE: i64 = 60_000;
    let bench = bench("focus-take-over").await;
    let now_ms = chrono::Utc::now().timestamp_millis();
    seed_short_rhythm_event(&bench.pool, EVENT_ID, now_ms)
        .await
        .expect("seed the event");
    let occurrence_id = {
        let mut connection = bench.pool.acquire().await.unwrap();
        ganbaru_calendar::reads::focus_context::resolve(&mut connection, now_ms, None)
            .await
            .expect("resolve the event")
            .commitment
            .expect("the event that runs now")
            .occurrence_id
    };
    let ended_at_ms = now_ms - 1_000;
    let segment = serde_json::json!([{
        "id": "break", "eventDate": "2026-10-03", "rhythmPosition": 1, "phase": "short_break",
        "status": "completed", "plannedStartMs": ended_at_ms - MINUTE,
        "plannedEndMs": ended_at_ms, "actualStartMs": ended_at_ms - MINUTE,
        "actualEndMs": ended_at_ms, "chosenDurationMs": MINUTE, "pauses": [],
    }]);
    let companion = serde_json::json!({
        "version": 1, "mode": "return_wait", "remainingMs": 0, "totalMs": MINUTE,
        "eventEndsAtMs": now_ms + 59 * MINUTE, "stateChangedAtMs": ended_at_ms,
        "platform": "android", "handledRequests": [],
    });
    sqlx::query(
        "INSERT INTO pomodoro_device_activity
             (device_id, state, run_id, occurrence_id, phase_started_at_ms, expires_at_ms,
              updated_at_ms, segments_json, companion_json)
         VALUES (?1, 'paused', 'phone-run', ?2, ?3, ?4, ?5, ?6, ?7)",
    )
    .bind(OTHER)
    .bind(occurrence_id)
    .bind(ended_at_ms - MINUTE)
    .bind(now_ms + 60 * MINUTE)
    .bind(ended_at_ms)
    .bind(segment.to_string())
    .bind(companion.to_string())
    .execute(&bench.pool)
    .await
    .unwrap();

    let surroundings = RecordingSurroundings::default();
    let service = start(bench.vault.clone(), &surroundings, bench.clock.clone());
    wait_until(&service, "the wait for the return", async || {
        current(&service).await.map(|state| state.0) == Some(FocusMode::ReturnWait)
    })
    .await;
    wait_until(&service, "the finished break screen", async || {
        matches!(
            surroundings.received().surfaces.last(),
            Some(Some(FocusSurface::ReturnWait { .. }))
        )
    })
    .await;

    command(&service, "return", FocusIntent::Advance)
        .await
        .expect("return to focus");
    wait_until(&service, "the focus phase after the return", async || {
        current(&service).await == Some((FocusMode::Running, Some(FocusPhase::Focus)))
    })
    .await;
    service.stop().await.expect("stop Focus");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_application_that_quits_leaves_its_focus_phase_paused_for_any_device_to_continue() {
    let bench = bench("focus-release").await;
    let idle = bench.start();
    assert!(
        !idle.release_for_exit().await,
        "an application without a run releases nothing"
    );
    idle.stop().await.expect("stop Focus");

    let now_ms = chrono::Utc::now().timestamp_millis();
    seed_short_rhythm_event(&bench.pool, EVENT_ID, now_ms)
        .await
        .expect("seed the event");
    let service = bench.start();
    let focus = Some((FocusMode::Running, Some(FocusPhase::Focus)));
    let paused = Some((FocusMode::ManualPause, Some(FocusPhase::Focus)));
    wait_until(&service, "the focus phase", async || {
        current(&service).await == focus
    })
    .await;

    assert!(service.release_for_exit().await);
    assert_eq!(current(&service).await, paused);
    service.stop().await.expect("stop Focus");
    let published = {
        let mut connection = bench.pool.acquire().await.unwrap();
        focus_read_other_device_activity(&mut connection, OTHER, 0)
            .await
            .unwrap()
            .into_iter()
            .find(|row| row.device_id == LOCAL)
            .and_then(|row| row.companion)
            .expect("the published run")
    };
    assert!(published.released);
    assert_eq!(published.mode, FocusMode::ManualPause);

    // The application that opens again shows the same paused phase, and only its user continues.
    let service = bench.start();
    wait_until(&service, "the kept run", async || {
        current(&service).await == paused
    })
    .await;
    let kept = service.snapshot().await.unwrap().snapshot.unwrap();
    assert!(kept.released);
    let resumed = command(&service, "resume", FocusIntent::Resume)
        .await
        .expect("resume the kept run");
    assert_eq!(resumed.receipt.mode.kind(), FocusMode::Running);
    assert!(!resumed.receipt.released);
    service.stop().await.expect("stop Focus");
}
