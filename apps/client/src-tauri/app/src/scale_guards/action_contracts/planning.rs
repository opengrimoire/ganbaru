//! Calendar, Focus, and Projects actions.

use super::Run;
use ganbaru_pomodoro::{
    FocusExecutionContext, FocusExecutionSnapshot, FocusObservation, FocusPlatform,
    focus_apply_observation_tx, focus_read_execution_snapshot, focus_read_execution_snapshot_tx,
};

use crate::scale_guards::actions::{
    TaskViewQuery, calendar_window_request, done, next_cursor, task_view_request, week_view,
};
use chrono::NaiveDate;
use ganbaru_calendar::events::commit::{CommitReply, CommitRequest, DeletionLease};
use ganbaru_calendar::events::preview::{
    PreviewHost, PreviewRequest, PreviewResponse, ReviewContext, preview_edit,
};
use ganbaru_calendar::events::scope::DeviceDate;
use ganbaru_calendar::reads::native_window::{self, NativeCalendarWindow, WindowPurpose};
use ganbaru_calendar::recurrence::canonical::Window;
use ganbaru_focus_services::apply_observation_in_transaction;
use ganbaru_projects::ProjectOptionalDataKind;
use ganbaru_projects::guard;
use ganbaru_projects::reorder::{ProjectReorderRequest, ReorderItem, TaskOrderAxis, reorder_item};
use ganbaru_projects::shared_writes::SharedWrite;
use ganbaru_projects::task_bulk::{
    TaskBulkChange, TaskBulkRequest, TaskFieldExpectation, apply_task_bulk,
};
use ganbaru_projects::workspace;
use ganbaru_sync::manifest::vault::projects::TASKS_TABLE;
use sqlx::SqlitePool;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Tasks per List page (`components/projects/task-query-controller.svelte.ts`).
const LIST_PAGE_SIZE: i64 = 100;
/// Tasks per Kanban column page (same file).
const KANBAN_PAGE_SIZE: i64 = 50;
/// Tasks of the Gantt view, which has no pages (same file).
const GANTT_PAGE_SIZE: i64 = 10_000;
/// The List page the deep page action opens.
const DEEP_LIST_PAGE: u64 = 5;
/// Months the Android reconcile reads ahead (`lib/scheduling/mobile-calendar-notifications.ts`).
const RECONCILE_MONTHS: u32 = 12;
/// Deliveries the Android reconcile keeps, `MAX_NATIVE_DELIVERIES` in the same file.
const MAX_NATIVE_DELIVERIES: usize = 256;
/// Planned events the Android reconcile finds ahead on a full profile. The seeder plans nothing
/// past the anchor beside the last series occurrences, and both full profiles get the same
/// number, because the window is bounded.
const PLANNED_EVENTS: u32 = 1_000;
/// Planned events on the tiny profile, which only checks that the action works.
const TINY_PLANNED_EVENTS: u32 = 20;
/// Local hours the planned events start at, one after another.
const PLANNED_HOURS: [u32; 3] = [9, 12, 15];
/// Minutes before its start at which a planned event reminds.
const PLANNED_REMINDER_MINUTES: u32 = 10;
/// Occurrences of the series the edit action changes, one per pass with room to spare.
const EDIT_SERIES_OCCURRENCES: u32 = 24;
/// The series the edit action changes.
const EDIT_SERIES_ID: &str = "action-contract-series";
/// Vault generation the edit review and commit agree on.
const VAULT_GENERATION: u64 = 1;
/// How long a deletion stays undoable, which the commit lease carries for every edit.
const DELETION_LEASE_MS: u64 = 5_000;

/// Moves the Calendar to another week: `stores/calendar.svelte.ts` reads the render window
/// around the shown week, and `components/calendar/view/persisted-segments.svelte.ts` reads the
/// Focus segments of the events with a rhythm, with no call when there are none.
pub(super) async fn week_render(run: &mut Run) -> u64 {
    let (start, end) = run.last_full_week();
    render_window(run, &start, &end, false).await
}

/// The Focus planning read of the same week: `stores/calendar/pomodoro-window.ts`.
pub(super) async fn week_focus(run: &mut Run) -> u64 {
    let (start, end) = run.last_full_week();
    let request = calendar_window_request(&start, &end, &run.zone, false);
    let pool = run.pool.clone();
    let window = run
        .calls
        .call(
            &pool,
            "calendar focus window",
            ganbaru_calendar::reads::load_native_focus_window(&pool, request),
        )
        .await;
    window.occurrences.len() as u64
}

/// The Calendar soundtrack poll of the native Music session, which covers one day and stays in
/// the native process (`crates/ganbaru-music-services/src/session/runtime/context/calendar.rs`).
pub(super) async fn day_music(run: &mut Run) -> u64 {
    let pool = run.pool.clone();
    let today = run.clock.today.clone();
    let zone = done("render zone", ganbaru_civil_time::zone(&run.zone));
    let window = done("Music window", Window::new(&today, &today, &zone));
    let expanded = run
        .calls
        .native(&pool, "calendar music window", async {
            let source =
                ganbaru_music_services::session::runtime::read_calendar_snapshot(&pool, &window)
                    .await
                    .map_err(|error| format!("{error:?}"))?;
            match source {
                Some((source, _)) => source.expand(&window).map(Some),
                None => Ok(None),
            }
        })
        .await;
    expanded
        .expect("no Focus run is open, so the Calendar owns Music")
        .occurrences
        .len() as u64
}

/// The notification read of the same week, with the purpose the desktop scheduler and the
/// Android reconcile use.
pub(super) async fn week_notifications(run: &mut Run) -> u64 {
    let (start, end) = run.last_full_week();
    let window = notification_window(run, &start, &end).await;
    window.occurrences.len() as u64
}

/// The notification plan Android rebuilds after a Calendar change, at launch, and on resume:
/// `scheduling/mobile-calendar-notifications.ts` reads from yesterday to twelve months ahead.
///
/// The first pass plans events over those months before it measures, so no other action may run
/// after this one.
pub(super) async fn android_reconcile(run: &mut Run) -> u64 {
    if run.pass == 0 {
        plan_events_ahead(run).await;
    }
    let start = run.clock.date(-1);
    let end = run.clock.date_in_months(RECONCILE_MONTHS);
    let window = notification_window(run, &start, &end).await;
    let deliveries = native_deliveries(&window, run.clock.now_ms);
    let full = untrimmed_notification_window(run, &start, &end).await;
    let all_deliveries = native_deliveries(&full, run.clock.now_ms);
    let planned = planned_events(run);
    assert!(
        all_deliveries.len() >= planned as usize,
        "every planned event is in the whole window with its reminder"
    );
    let kept = deliveries.len().min(MAX_NATIVE_DELIVERIES);
    let expected_kept = all_deliveries.len().min(MAX_NATIVE_DELIVERIES);
    assert_eq!(
        deliveries[..kept],
        all_deliveries[..expected_kept],
        "the window holds every delivery among the earliest the scheduler keeps"
    );
    if all_deliveries.len() > MAX_NATIVE_DELIVERIES {
        assert!(
            window.occurrences.len() < full.occurrences.len(),
            "the window leaves out occurrences whose deliveries the scheduler drops"
        );
    }
    run.fact("plannedEvents", u64::from(planned));
    run.fact("deliveriesInWholeWindow", all_deliveries.len() as u64);
    run.fact("occurrencesInWholeWindow", full.occurrences.len() as u64);
    run.fact("deliveriesBeforeCap", deliveries.len() as u64);
    run.fact("deliveriesKept", kept as u64);
    if let Some(last) = deliveries[..kept].last() {
        let ahead = chrono::Duration::milliseconds(last - run.clock.now_ms).num_days();
        run.fact(
            "daysCoveredByKept",
            u64::try_from(ahead).expect("deliveries are ahead"),
        );
    }
    window.occurrences.len() as u64
}

/// Scheduled times of the reminders still ahead, earliest first: the filter and order of
/// `buildNativeCalendarNotifications`, read from the response the frontend gets, before its cap.
fn native_deliveries(window: &NativeCalendarWindow, now_ms: i64) -> Vec<i64> {
    let response = done("serialize the window", serde_json::to_value(window));
    let rows = |name: &str| response[name].as_array().expect("a list of rows").clone();
    let by_id = |rows: Vec<serde_json::Value>| -> BTreeMap<String, serde_json::Value> {
        rows.into_iter()
            .map(|row| (row["id"].as_str().expect("a row id").to_string(), row))
            .collect()
    };
    let events = by_id(rows("events"));
    let overrides = by_id(rows("overrides"));
    let mut deliveries = Vec::new();
    for occurrence in &window.occurrences {
        let event = &events[&occurrence.template_id];
        let status = occurrence
            .override_id
            .as_ref()
            .and_then(|id| overrides[id]["status"].as_str())
            .or_else(|| event["status"].as_str());
        if status == Some("cancelled") {
            continue;
        }
        let offsets: BTreeSet<i64> = event["notifications"]
            .as_str()
            .map_or_else(BTreeSet::new, |list| {
                done("reminder offsets", serde_json::from_str(list))
            });
        let start = done(
            "occurrence start",
            chrono::DateTime::parse_from_rfc3339(&occurrence.start_time),
        )
        .timestamp_millis();
        deliveries.extend(
            offsets
                .into_iter()
                .filter(|minutes| *minutes >= 0)
                .map(|minutes| start - minutes * 60_000)
                .filter(|deadline| *deadline >= now_ms),
        );
    }
    deliveries.sort_unstable();
    deliveries
}

/// Events the Android reconcile plans ahead on this profile.
fn planned_events(run: &Run) -> u32 {
    if run.full {
        PLANNED_EVENTS
    } else {
        TINY_PLANNED_EVENTS
    }
}

/// Creates single events with one reminder each, spread evenly over the months the Android
/// reconcile reads ahead, the way the Calendar's create panel saves them.
async fn plan_events_ahead(run: &mut Run) {
    let planned = planned_events(run);
    let first_day = run.clock.anchor;
    let days = (first_day + chrono::Months::new(RECONCILE_MONTHS) - first_day).num_days();
    let pool = run.pool.clone();
    for index in 0..planned {
        let offset = i64::from(index) * days / i64::from(planned);
        let day = first_day + chrono::Duration::days(1 + offset);
        let hour = PLANNED_HOURS[index as usize % PLANNED_HOURS.len()];
        let shown = day.to_string();
        let edit = serde_json::json!({
            "kind": "create",
            "draft": {
                "timing": {
                    "startTime": format!("{day}T{hour:02}:00"),
                    "endTime": format!("{day}T{:02}:00", hour + 1),
                    "timezone": run.zone,
                    "inputZone": run.zone,
                    "allDay": false,
                },
                "recurrence": { "kind": "clear" },
                "fields": [
                    { "field": "title", "value": format!("Planned event {index}") },
                    { "field": "notifications", "value": format!("[{PLANNED_REMINDER_MINUTES}]") },
                ],
            },
        });
        let command_id = run.operation_id("plan");
        let (host, request) = edit_review(run, &command_id, &edit, &shown, &shown);
        let reviewed = done("review the new event", preview_edit(host, request).await);
        let request = reviewed_commit(&reviewed, &command_id, &edit);
        let reply = done(
            "create the event",
            commit_edit(&pool, &run.zone, &request).await,
        );
        assert!(reply.receipt.changed, "the create added an event");
    }
}

/// The notification read, with its deliveries counted from the seeded clock instead of the wall
/// clock, so a run on another day keeps the same occurrences.
async fn notification_window(run: &mut Run, start: &str, end: &str) -> NativeCalendarWindow {
    let request = calendar_window_request(start, end, &run.zone, false);
    let pool = run.pool.clone();
    let now_ms = run.clock.now_ms;
    let window = run
        .calls
        .call(
            &pool,
            "calendar notification window",
            ganbaru_calendar::reads::load_native_notification_window_at(&pool, request, now_ms),
        )
        .await;
    record_window_rows(run, &window);
    window
}

/// The same notification window with every occurrence, outside the measured calls: the reference
/// the kept deliveries are checked against.
async fn untrimmed_notification_window(run: &Run, start: &str, end: &str) -> NativeCalendarWindow {
    let zone = done("seeded zone", ganbaru_civil_time::zone(&run.zone));
    let window = done("notification window", Window::new(start, end, &zone));
    let mut connection = done("acquire", run.pool.acquire().await);
    let source = done(
        "read the whole notification window",
        native_window::read(
            &mut connection,
            &window,
            WindowPurpose::Notifications,
            false,
        )
        .await,
    );
    done(
        "expand the whole notification window",
        source.expand(&window),
    )
}

/// Records the rows that cross to the frontend beside the occurrences of a window: the events
/// the occurrences expand from, selected before expansion, with their overrides and attendees.
fn record_window_rows(run: &mut Run, window: &NativeCalendarWindow) {
    run.fact("windowEvents", window.events.len() as u64);
    run.fact("windowOverrides", window.overrides.len() as u64);
    run.fact("windowAttendees", window.attendees.len() as u64);
}

/// Reads a render window and the Focus segments of its rhythm events.
pub(super) async fn render_window(
    run: &mut Run,
    start: &str,
    end: &str,
    include_total: bool,
) -> u64 {
    let request = calendar_window_request(start, end, &run.zone, include_total);
    let pool = run.pool.clone();
    let window = run
        .calls
        .call(
            &pool,
            "calendar render window",
            ganbaru_calendar::reads::load_native_window(&pool, request),
        )
        .await;
    record_window_rows(run, &window);
    let rhythm_ids = rhythm_occurrences(&window);
    if !rhythm_ids.is_empty() {
        run.calls
            .call(
                &pool,
                "focus segments of events",
                ganbaru_pomodoro::pomodoro_load_segments_for_events(pool.clone(), rhythm_ids),
            )
            .await;
    }
    window.occurrences.len() as u64
}

/// Occurrences whose event has a Focus rhythm, the only ones the segment read covers.
fn rhythm_occurrences(window: &NativeCalendarWindow) -> Vec<String> {
    let templates: BTreeSet<&str> = window
        .events
        .iter()
        .filter(|event| event.rhythm_kind.is_some())
        .map(|event| event.id.as_str())
        .collect();
    let ids: BTreeSet<String> = window
        .occurrences
        .iter()
        .filter(|occurrence| templates.contains(occurrence.template_id.as_str()))
        .map(|occurrence| occurrence.id.clone())
        .collect();
    ids.into_iter().collect()
}

/// The seeded zone as the device date source, like the platform source of the Tauri app.
struct SeededDeviceDate(String);

impl DeviceDate for SeededDeviceDate {
    fn local_date(&self, epoch_ms: i64) -> Result<NaiveDate, String> {
        let zone = ganbaru_civil_time::zone(&self.0)?;
        Ok(ganbaru_civil_time::instant_to_local(epoch_ms, &zone)?.date())
    }
}

/// The preview services of the app over the seeded vault.
#[derive(Clone)]
struct SeededPreviewHost {
    pool: SqlitePool,
    zone: String,
    clock_ms: i64,
}

impl PreviewHost for SeededPreviewHost {
    async fn review_context(&self) -> Result<ReviewContext, String> {
        Ok(ReviewContext {
            vault_id: crate::benchmark::seeded_vault::SEEDED_VAULT_ID.to_string(),
            vault_generation: VAULT_GENERATION,
            clock_ms: self.clock_ms,
        })
    }

    async fn connect(&self) -> Result<SqlitePool, String> {
        Ok(self.pool.clone())
    }

    fn active_vault_id(&self) -> Result<String, String> {
        Ok(crate::benchmark::seeded_vault::SEEDED_VAULT_ID.to_string())
    }

    fn device_date(&self) -> Arc<dyn DeviceDate> {
        Arc::new(SeededDeviceDate(self.zone.clone()))
    }
}

/// Adds the weekly series the edit action changes. An edit may only change occurrences after
/// the real now, which lies past every seeded single event, so the series starts tomorrow.
async fn insert_edit_series(run: &Run, first_day: NaiveDate) {
    let zone = done("render zone", ganbaru_civil_time::zone(&run.zone));
    let local = first_day.and_hms_opt(10, 0, 0).expect("ten in the morning");
    let start = done(
        "series start",
        ganbaru_civil_time::explicit_instant(local, &zone),
    );
    let start = chrono::DateTime::from_timestamp_millis(start).expect("series start");
    let instant = crate::benchmark::seeded_vault::rng::instant;
    let stamp = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    done(
        "insert the edited series",
        sqlx::query(
            "INSERT INTO calendar_events
                (id, title, start_time, end_time, timezone, calendar_id, rrule,
                 created_at, updated_at)
             VALUES (?, 'Weekly review', ?, ?, ?, 'local', ?, ?, ?)",
        )
        .bind(EDIT_SERIES_ID)
        .bind(instant(start))
        .bind(instant(start + chrono::Duration::hours(1)))
        .bind(&run.zone)
        .bind(format!("FREQ=WEEKLY;COUNT={EDIT_SERIES_OCCURRENCES}"))
        .bind(&stamp)
        .bind(&stamp)
        .execute(&run.pool)
        .await,
    );
}

/// Drags one occurrence of a weekly series half an hour later: the edit controller
/// (`components/calendar/view/native-edit-controller.svelte.ts`) previews the edit and commits
/// the reviewed revision through `api/calendar-edit.ts`, then the Calendar store reloads the
/// shown week.
pub(super) async fn occurrence_edit(run: &mut Run) -> u64 {
    let now = chrono::Utc::now();
    let device = SeededDeviceDate(run.zone.clone());
    let today = done("device date", device.local_date(now.timestamp_millis()));
    let first_day = run.edit_series_start.unwrap_or_else(|| {
        today
            .succ_opt()
            .expect("the real date is inside the calendar")
    });
    if run.edit_series_start.is_none() {
        insert_edit_series(run, first_day).await;
        run.edit_series_start = Some(first_day);
    }
    let weeks = i64::try_from(run.pass).expect("pass number") + 1;
    let day = first_day + chrono::Duration::weeks(weeks);
    let (start, end) = week_view(day);
    let shown = done(
        "shown week",
        ganbaru_calendar::reads::load_native_window(
            &run.pool,
            calendar_window_request(&start, &end, &run.zone, false),
        )
        .await,
    );
    let recurrence_date = shown
        .occurrences
        .iter()
        .find(|occurrence| occurrence.template_id == EDIT_SERIES_ID)
        .map(|occurrence| occurrence.recurrence_date.clone())
        .expect("the shown week has an occurrence of the edited series");

    let pool = run.pool.clone();
    let command_id = run.operation_id("edit");
    let edit = serde_json::json!({
        "selection": {
            "templateId": EDIT_SERIES_ID,
            "recurrenceDate": recurrence_date,
            "scope": "this",
        },
        "draft": {
            "timing": {
                "startTime": format!("{day}T10:30"),
                "endTime": format!("{day}T11:30"),
                "inputZone": run.zone,
            },
            "recurrence": { "kind": "unchanged" },
            "fields": [],
        },
    });
    let (host, request) = edit_review(run, &command_id, &edit, &start, &end);
    let reviewed = run
        .calls
        .call(&pool, "calendar_preview_edit", preview_edit(host, request))
        .await;
    let request = reviewed_commit(&reviewed, &command_id, &edit);
    let reply = run
        .calls
        .call(
            &pool,
            "calendar_commit_edit",
            commit_edit(&pool, &run.zone, &request),
        )
        .await;
    assert!(reply.receipt.changed, "the edit moved the occurrence");
    render_window(run, &start, &end, false).await
}

/// The preview the edit controller asks for before it saves `edit`, over the shown dates.
fn edit_review(
    run: &Run,
    command_id: &str,
    edit: &serde_json::Value,
    start: &str,
    end: &str,
) -> (SeededPreviewHost, PreviewRequest) {
    let request = done(
        "preview request",
        serde_json::from_value(serde_json::json!({
            "commandId": command_id,
            "edit": edit,
            "window": {
                "windowStartDate": start,
                "windowEndDate": end,
                "renderZone": run.zone,
            },
        })),
    );
    let host = SeededPreviewHost {
        pool: run.pool.clone(),
        zone: run.zone.clone(),
        clock_ms: chrono::Utc::now().timestamp_millis(),
    };
    (host, request)
}

/// The save of the reviewed revision, as `api/calendar-edit.ts` sends it.
fn reviewed_commit(
    reviewed: &PreviewResponse,
    command_id: &str,
    edit: &serde_json::Value,
) -> CommitRequest {
    let reviewed = done("serialize the preview", serde_json::to_value(reviewed));
    done(
        "commit request",
        serde_json::from_value(serde_json::json!({
            "vaultId": reviewed["vaultId"],
            "vaultGeneration": reviewed["vaultGeneration"],
            "commandId": command_id,
            "reviewRevision": reviewed["preview"]["reviewRevision"],
            "edit": edit,
        })),
    )
}

/// The database work of the Focus owner's Calendar save, in its order
/// (`crates/ganbaru-focus-services/src/runtime/calendar_edit.rs`), without the vault authority
/// checks between the steps, which run no SQL once the owner is attached to the vault.
async fn commit_edit(
    pool: &SqlitePool,
    zone: &str,
    request: &CommitRequest,
) -> Result<CommitReply, String> {
    let device = || -> Arc<dyn DeviceDate> { Arc::new(SeededDeviceDate(zone.to_string())) };
    let text = |error: &dyn std::fmt::Debug| format!("{error:?}");
    request.validate()?;
    let mut tx = pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|error| text(&error))?;
    let committed = request
        .read_receipt(&mut tx)
        .await
        .map_err(|error| text(&error))?;
    assert!(committed.is_none(), "every pass commits a new command");
    tx.rollback().await.map_err(|error| text(&error))?;

    let now = chrono::Utc::now().timestamp_millis();
    let mut tx = pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|error| text(&error))?;
    let before = focus_read_execution_snapshot_tx(&mut tx, now)
        .await
        .map_err(|error| text(&error))?;
    let prepared = request
        .prepare(device(), &mut tx, now)
        .await
        .map_err(|error| text(&error))?;
    let clock_fence = prepared.clock_fence;
    clock_fence.verify(device(), now).await?;
    let change = prepared
        .active_change(&before)
        .map_err(|error| text(&error))?;
    let stop = prepared
        .stop_focus_command(request, &before)
        .map_err(|error| text(&error))?;
    assert!(
        change.is_none() && stop.is_none() && prepared.start_occurrence.is_none(),
        "no Focus run follows the edited occurrence"
    );
    let (prepared, _undo) = prepared.into_write();
    let now_ms = u64::try_from(now).expect("now is after the epoch");
    let lease = DeletionLease {
        now_ms,
        until_ms: now_ms + DELETION_LEASE_MS,
    };
    let receipt = prepared
        .write_held(&mut tx, lease)
        .await
        .map_err(|error| text(&error))?;
    if receipt.changed {
        let calendar = ganbaru_calendar::reads::focus_context::resolve(&mut tx, now, None)
            .await
            .map_err(|error| text(&error))?;
        assert!(
            calendar.planned_blocks.is_empty(),
            "the seeded Calendar plans no Focus"
        );
        let context = FocusExecutionContext {
            now_ms: now,
            platform: FocusPlatform::Desktop,
            foreground: true,
            device_id: Some(crate::benchmark::seeded_vault::names::SEEDED_DEVICE_ID.to_string()),
            peer_runs: Vec::new(),
            commitment: calendar.commitment,
            local_time: None,
            planned_blocks: Vec::new(),
        };
        focus_apply_observation_tx(&mut tx, &FocusObservation::CalendarChanged, &context)
            .await
            .map_err(|error| text(&error))?;
    }
    request
        .record_receipt(&mut tx, &receipt, now)
        .await
        .map_err(|error| text(&error))?;
    clock_fence.verify(device(), now).await?;
    tx.commit().await.map_err(|error| text(&error))?;
    Ok(CommitReply {
        receipt,
        undo_available_for_ms: None,
    })
}

/// One snapshot request of the Focus owner (`crates/ganbaru-focus-services/src/runtime.rs`),
/// which only reads: Calendar edits reconcile through the owner's invalidation wake. The response
/// here is the snapshot, without the small in-memory fields the owner adds to it.
pub(super) async fn focus_snapshot(run: &mut Run) -> u64 {
    let snapshot = focus_snapshot_request(run).await;
    assert!(snapshot.run.is_none(), "no Focus run is open");
    1
}

/// The read behind every Focus snapshot request.
pub(super) async fn focus_snapshot_request(run: &mut Run) -> FocusExecutionSnapshot {
    let pool = run.pool.clone();
    let now = run.clock.now_ms;
    run.calls
        .call(&pool, "focus snapshot request", async {
            focus_read_execution_snapshot(&pool, now)
                .await
                .map_err(|error| format!("{error:?}"))
        })
        .await
}

/// The recovery the Focus owner runs when it first attaches to the vault.
pub(super) async fn focus_recovery(run: &mut Run) {
    let pool = run.pool.clone();
    let now = run.clock.now_ms;
    run.calls
        .native(&pool, "focus recovery", async {
            focus_read_execution_snapshot(&pool, now)
                .await
                .map_err(|error| format!("{error:?}"))?;
            observe_focus(&pool, FocusObservation::Recover, now).await
        })
        .await;
}

/// The heartbeat of the Focus owner's first tick, which follows the recovery in the same tick
/// because attaching leaves no reconciled day.
pub(super) async fn focus_first_heartbeat(run: &mut Run) {
    let pool = run.pool.clone();
    let now = run.clock.now_ms;
    run.calls
        .native(&pool, "focus first heartbeat", async {
            observe_focus(&pool, FocusObservation::Heartbeat, now).await
        })
        .await;
}

async fn observe_focus(
    pool: &SqlitePool,
    observation: FocusObservation,
    now: i64,
) -> Result<(), String> {
    let mut tx = pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|error| error.to_string())?;
    apply_observation_in_transaction(
        &mut tx,
        &observation,
        now,
        crate::benchmark::seeded_vault::names::SEEDED_DEVICE_ID.to_string(),
        true,
        Vec::new(),
        None,
    )
    .await
    .map_err(|error| format!("{error:?}"))?;
    tx.commit().await.map_err(|error| error.to_string())
}

/// Opens a project: `stores/projects.svelte.ts` loads the workspace, then the view preferences
/// of the resolved project.
pub(super) async fn projects_workspace(run: &mut Run) -> u64 {
    let pool = run.pool.clone();
    let project = Some(run.large_project.id.as_str());
    let snapshot = run
        .calls
        .call(
            &pool,
            "projects_load_workspace",
            workspace::load_workspace(&pool, project),
        )
        .await;
    run.calls
        .call(
            &pool,
            "projects_load_optional_data",
            workspace::load_optional_data(&pool, project, ProjectOptionalDataKind::ViewPreferences),
        )
        .await;
    let value = done("serialize the workspace", serde_json::to_value(&snapshot));
    // The snapshot nests its collections, so the count covers every array of rows in it.
    count_rows(&value)
}

/// Rows of every collection of a workspace response.
pub(super) fn count_rows(value: &serde_json::Value) -> u64 {
    match value {
        serde_json::Value::Array(rows) => rows.len() as u64,
        serde_json::Value::Object(fields) => fields.values().map(count_rows).sum(),
        _ => 0,
    }
}

/// A seeded project with the sections its task views show.
pub(super) struct ProjectTarget {
    pub(super) id: String,
    sections: Vec<String>,
    done_status: String,
    open_status: String,
}

impl ProjectTarget {
    /// Reads what the frontend holds about `id` after its workspace load: the sections, the
    /// first terminal status, and the status a reopened task returns to
    /// (`lib/projects/snapshot/loaded-data-index.ts`).
    pub(super) async fn load(pool: &SqlitePool, id: &str) -> Self {
        let sections = done(
            "project sections",
            sqlx::query_scalar(
                "SELECT id FROM project_sections
                 WHERE project_id = ? AND archived_at IS NULL ORDER BY order_key, id",
            )
            .bind(id)
            .fetch_all(pool)
            .await,
        );
        let statuses: Vec<(String, String, i64)> = done(
            "project statuses",
            sqlx::query_as(
                "SELECT id, name, terminal FROM project_statuses
                 WHERE project_id = ? AND deleted_at IS NULL ORDER BY order_key, id",
            )
            .bind(id)
            .fetch_all(pool)
            .await,
        );
        let done_status = statuses
            .iter()
            .find(|(_, _, terminal)| *terminal == 1)
            .map(|(id, _, _)| id.clone())
            .expect("the project has a terminal status");
        let open = || statuses.iter().filter(|(_, _, terminal)| *terminal == 0);
        let open_status = open()
            .find(|(_, name, _)| name.eq_ignore_ascii_case("to do"))
            .or_else(|| open().next())
            .map(|(id, _, _)| id.clone())
            .expect("the project has an open status");
        Self {
            id: id.to_string(),
            sections,
            done_status,
            open_status,
        }
    }

    fn view_request(
        &self,
        run: &Run,
        view: &str,
        page_size: i64,
        cursor: Option<&str>,
    ) -> ganbaru_projects::ProjectTaskViewRequest {
        task_view_request(
            &TaskViewQuery {
                project_id: &self.id,
                view,
                page_size,
                cursor,
                visible_section_ids: &self.sections,
            },
            &run.clock,
        )
    }
}

/// Runs one task view read and returns its tasks.
async fn task_view(
    run: &mut Run,
    project: &ProjectTarget,
    view: &str,
    page_size: i64,
    cursor: Option<&str>,
) -> u64 {
    let request = project.view_request(run, view, page_size, cursor);
    let pool = run.pool.clone();
    let page = run
        .calls
        .call(
            &pool,
            "projects_load_task_view",
            workspace::load_task_view(&pool, request),
        )
        .await;
    let value = done("serialize the task view", serde_json::to_value(&page));
    value["tasks"].as_array().expect("tasks of a view").len() as u64
}

/// Opens the List view (`components/projects/task-query-controller.svelte.ts`).
pub(super) async fn list_first_page(run: &mut Run) -> u64 {
    let project = Arc::clone(&run.large_project);
    task_view(run, &project, "list", LIST_PAGE_SIZE, None).await
}

/// Scrolls the List view to its fifth page: the one read that page takes, after the cursors of
/// the pages before it.
pub(super) async fn list_deep_page(run: &mut Run) -> u64 {
    let project = Arc::clone(&run.large_project);
    let mut cursor = None;
    let mut reached = 1;
    while reached < DEEP_LIST_PAGE {
        let request = project.view_request(run, "list", LIST_PAGE_SIZE, cursor.as_deref());
        let page = done(
            "earlier List page",
            workspace::load_task_view(&run.pool, request).await,
        );
        let Some(next) = next_cursor(&page) else {
            break;
        };
        cursor = Some(next);
        reached += 1;
    }
    run.expect_full("page", reached, DEEP_LIST_PAGE);
    task_view(run, &project, "list", LIST_PAGE_SIZE, cursor.as_deref()).await
}

/// Opens the Kanban view (same controller).
pub(super) async fn kanban(run: &mut Run) -> u64 {
    let project = Arc::clone(&run.large_project);
    task_view(run, &project, "kanban", KANBAN_PAGE_SIZE, None).await
}

/// Opens the Gantt view (same controller).
pub(super) async fn gantt(run: &mut Run) -> u64 {
    let project = Arc::clone(&run.large_project);
    task_view(run, &project, "gantt", GANTT_PAGE_SIZE, None).await
}

/// Opens a task: `stores/projects.svelte.ts` reads its detail.
pub(super) async fn task_detail(run: &mut Run) -> u64 {
    let pool = run.pool.clone();
    let task = first_section_task(run).await;
    run.calls
        .call(
            &pool,
            "projects_load_task_detail",
            workspace::load_task_detail(&pool, &task.id),
        )
        .await;
    1
}

/// Marks a task of the 5,000-task project done.
pub(super) async fn task_done(run: &mut Run) -> u64 {
    let project = Arc::clone(&run.large_project);
    mark_task_done(run, &project).await
}

/// Marks the one open task of the project with 16,000 completed tasks done.
pub(super) async fn task_done_among_completed(run: &mut Run) -> u64 {
    let project = Arc::clone(&run.completed_project);
    let completed: i64 = done(
        "completed tasks",
        sqlx::query_scalar("SELECT count(*) FROM project_tasks WHERE project_id = ?")
            .bind(&project.id)
            .fetch_one(&run.pool)
            .await,
    );
    let seeded = u64::try_from(completed).expect("task count");
    run.expect_full("completedTasks", seeded, 16_000);
    mark_task_done(run, &project).await
}

/// `stores/projects/actions.ts` sends one bulk status change, and the committed mutation makes
/// the open List view reload its first page. A project with no open task has one reopened
/// first, outside the measured calls.
async fn mark_task_done(run: &mut Run, project: &Arc<ProjectTarget>) -> u64 {
    let pool = run.pool.clone();
    let (task, status) = if let Some(open) = open_task(&pool, project).await {
        open
    } else {
        let completed: String = done(
            "completed task",
            sqlx::query_scalar(
                "SELECT id FROM project_tasks WHERE project_id = ? AND status_id = ?
                 ORDER BY id LIMIT 1",
            )
            .bind(&project.id)
            .bind(&project.done_status)
            .fetch_one(&pool)
            .await,
        );
        let request = status_change(
            run.operation_id("reopen"),
            project,
            &completed,
            &project.done_status,
            &project.open_status,
        );
        done("reopen a task", apply_task_bulk(&pool, &request).await);
        (completed, project.open_status.clone())
    };
    let request = status_change(
        run.operation_id("done"),
        project,
        &task,
        &status,
        &project.done_status,
    );
    run.calls
        .call(&pool, "projects_apply_task_bulk", async {
            guard::require(&pool, &[SharedWrite::row(TASKS_TABLE, &task)]).await?;
            apply_task_bulk(&pool, &request)
                .await
                .map_err(|error| format!("{error:?}"))
        })
        .await;
    task_view(run, project, "list", LIST_PAGE_SIZE, None).await
}

async fn open_task(pool: &SqlitePool, project: &ProjectTarget) -> Option<(String, String)> {
    done(
        "open task",
        sqlx::query_as(
            "SELECT t.id, t.status_id FROM project_tasks t
             JOIN project_statuses s ON s.id = t.status_id
             WHERE t.project_id = ? AND s.terminal = 0 AND t.archived_at IS NULL
             ORDER BY t.id LIMIT 1",
        )
        .bind(&project.id)
        .fetch_optional(pool)
        .await,
    )
}

fn status_change(
    operation_id: String,
    project: &ProjectTarget,
    task: &str,
    from: &str,
    to: &str,
) -> TaskBulkRequest {
    TaskBulkRequest {
        operation_id,
        project_id: project.id.clone(),
        tasks: vec![TaskFieldExpectation {
            id: task.to_string(),
            value: Some(from.to_string()),
        }],
        change: TaskBulkChange::Status {
            status_id: to.to_string(),
        },
    }
}

struct SectionTask {
    id: String,
    section_id: String,
    order_key: String,
}

/// The first top-level task of the large project in its section order.
async fn first_section_task(run: &Run) -> SectionTask {
    let (id, section_id, order_key) = done(
        "first section task",
        sqlx::query_as(
            "SELECT id, section_id, section_order_key FROM project_tasks
             WHERE project_id = ? AND parent_task_id IS NULL AND archived_at IS NULL
             ORDER BY section_order_key, id LIMIT 1",
        )
        .bind(&run.large_project.id)
        .fetch_one(&run.pool)
        .await,
    );
    SectionTask {
        id,
        section_id,
        order_key,
    }
}

/// Moves a task one place down its section: `stores/projects/actions.ts` sends one reorder, and
/// the committed mutation makes the open List view reload its first page.
pub(super) async fn task_move(run: &mut Run) -> u64 {
    let pool = run.pool.clone();
    let task = first_section_task(run).await;
    let request = ProjectReorderRequest {
        operation_id: run.operation_id("move"),
        project_id: run.large_project.id.clone(),
        direction: 1,
        item: ReorderItem::Task {
            id: task.id.clone(),
            axis: TaskOrderAxis::Section,
            group_id: task.section_id,
            parent_task_id: None,
            expected_order_key: task.order_key,
        },
    };
    run.calls
        .call(&pool, "projects_reorder_item", async {
            guard::require_row(&pool, TASKS_TABLE, &task.id).await?;
            reorder_item(&pool, &request)
                .await
                .map_err(|error| format!("{error:?}"))
        })
        .await;
    let project = Arc::clone(&run.large_project);
    task_view(run, &project, "list", LIST_PAGE_SIZE, None).await
}
