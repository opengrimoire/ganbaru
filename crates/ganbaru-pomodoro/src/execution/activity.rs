//! Device Focus activity: the row each device publishes so other devices can see what it is
//! focusing on. It is projected from the committed execution snapshot and written in the same
//! transaction as the transition, only when the projection changes, so heartbeats and no-op
//! observations never write it.

use ganbaru_db::impl_sqlite_from_row;
use serde::{Deserialize, Serialize};
use sqlx::{Sqlite, SqliteConnection, Transaction};

use super::activity_segments::{FocusActivitySegment, latest_segment, published_segments_tx};
use super::companion::FocusCompanion;
use super::models::{
    FocusExecutionContext, FocusExecutionError, FocusExecutionSnapshot, FocusMode, FocusPhase,
    FocusPlatform,
};
use super::persistence::continued_at_ms;

/// How long a running phase stays fresh after its planned end.
pub const FOCUS_ACTIVITY_RUNNING_GRACE_MS: i64 = 10 * 60 * 1000;
/// How long a pause stays fresh after it started.
pub const FOCUS_ACTIVITY_PAUSED_GRACE_MS: i64 = 30 * 60 * 1000;
/// Most activity rows one read returns; one row per enrolled device keeps this far above use.
const MAX_ACTIVITY_ROWS: i64 = 64;

/// What a device is doing, as stored in `pomodoro_device_activity.state`.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FocusActivityState {
    Idle,
    Focus,
    ShortBreak,
    LongBreak,
    Paused,
}

impl FocusActivityState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Focus => "focus",
            Self::ShortBreak => "short_break",
            Self::LongBreak => "long_break",
            Self::Paused => "paused",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        [
            Self::Idle,
            Self::Focus,
            Self::ShortBreak,
            Self::LongBreak,
            Self::Paused,
        ]
        .into_iter()
        .find(|state| state.as_str() == value)
    }
}

/// The activity of one device, without its key or write time.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FocusActivityProjection {
    pub state: FocusActivityState,
    pub run_id: Option<String>,
    pub occurrence_id: Option<String>,
    pub event_title: Option<String>,
    pub phase_started_at_ms: Option<i64>,
    pub phase_ends_at_ms: Option<i64>,
    pub expires_at_ms: i64,
}

/// A fresh activity row of another device.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FocusDeviceActivity {
    pub device_id: String,
    pub state: FocusActivityState,
    pub run_id: Option<String>,
    pub occurrence_id: Option<String>,
    pub event_title: Option<String>,
    pub phase_started_at_ms: Option<i64>,
    pub phase_ends_at_ms: Option<i64>,
    pub expires_at_ms: i64,
    pub updated_at_ms: i64,
    /// The newest phase of the open run, when the device publishes its phases.
    pub segment: Option<FocusActivitySegment>,
    /// What the device publishes about its open run, when this app can read it.
    pub companion: Option<FocusCompanion>,
}

/// Projects the activity a committed snapshot shows: a running phase stays fresh until its
/// planned end plus `FOCUS_ACTIVITY_RUNNING_GRACE_MS`, any paused or waiting mode until its
/// start plus `FOCUS_ACTIVITY_PAUSED_GRACE_MS`, and a device without an open run is idle and
/// already expired. A released run stays fresh until its planned end, because its device writes
/// no newer row while its application is closed.
pub fn focus_activity_projection(snapshot: &FocusExecutionSnapshot) -> FocusActivityProjection {
    let now_ms = snapshot.observed_at_ms;
    let open_run = snapshot
        .run
        .as_ref()
        .filter(|run| run.ended_at_ms.is_none());
    let (Some(run), Some(segment)) = (open_run, snapshot.segment.as_ref()) else {
        return FocusActivityProjection {
            state: FocusActivityState::Idle,
            run_id: None,
            occurrence_id: None,
            event_title: None,
            phase_started_at_ms: None,
            phase_ends_at_ms: None,
            expires_at_ms: now_ms,
        };
    };
    let (state, phase_ends_at_ms, expires_at_ms) = if snapshot.mode == FocusMode::Running {
        let ends = snapshot.phase_deadline_ms.unwrap_or(now_ms);
        let state = match segment.phase {
            FocusPhase::Focus => FocusActivityState::Focus,
            FocusPhase::ShortBreak => FocusActivityState::ShortBreak,
            FocusPhase::LongBreak => FocusActivityState::LongBreak,
        };
        (
            state,
            Some(ends),
            ends.saturating_add(FOCUS_ACTIVITY_RUNNING_GRACE_MS),
        )
    } else {
        let paused_at = pause_started_at_ms(snapshot).unwrap_or(now_ms);
        (
            FocusActivityState::Paused,
            None,
            paused_at.saturating_add(FOCUS_ACTIVITY_PAUSED_GRACE_MS),
        )
    };
    let expires_at_ms = match snapshot.released {
        true => run.planned_end_ms,
        false => expires_at_ms,
    };
    FocusActivityProjection {
        state,
        run_id: Some(run.id.clone()),
        occurrence_id: Some(run.occurrence_id.clone()),
        event_title: run.title.clone(),
        phase_started_at_ms: Some(segment.actual_start_ms),
        phase_ends_at_ms,
        expires_at_ms,
    }
}

/// The start of the interruption a non-running snapshot is in.
fn pause_started_at_ms(snapshot: &FocusExecutionSnapshot) -> Option<i64> {
    let open_pause = snapshot.segment.as_ref().and_then(|segment| {
        segment
            .pauses
            .iter()
            .rev()
            .find(|pause| pause.ended_at_ms.is_none())
            .map(|pause| pause.started_at_ms)
    });
    open_pause.or_else(|| snapshot.mode.wait_started_at_ms())
}

type StoredActivity = (
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<i64>,
    Option<i64>,
    i64,
    Option<String>,
    Option<String>,
);

/// Writes the activity of `device_id` for a committed snapshot in the caller's transaction.
/// Nothing is written when the stored row already shows the projection, the companion facts, and
/// the phases of the open run, or when a device that never published activity is idle.
pub async fn focus_write_device_activity_tx(
    tx: &mut Transaction<'_, Sqlite>,
    device_id: &str,
    platform: FocusPlatform,
    snapshot: &FocusExecutionSnapshot,
) -> Result<bool, FocusExecutionError> {
    let projection = focus_activity_projection(snapshot);
    let stored = sqlx::query_as::<_, StoredActivity>(
        "SELECT state, run_id, occurrence_id, event_title, phase_started_at_ms,
                phase_ends_at_ms, expires_at_ms, segments_json, companion_json
         FROM pomodoro_device_activity WHERE device_id = ?",
    )
    .bind(device_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| format!("Read Focus device activity: {error}"))?;
    let mut companion = FocusCompanion::project(snapshot, platform);
    let unchanged = match &stored {
        None => projection.state == FocusActivityState::Idle,
        Some((state, run, occurrence, title, started, ends, expires, _, stored_companion)) => {
            if projection.state == FocusActivityState::Idle {
                state == FocusActivityState::Idle.as_str()
            } else {
                let stored_companion = stored_companion
                    .as_deref()
                    .filter(|_| run == &projection.run_id)
                    .and_then(FocusCompanion::parse);
                let same_facts = match (&mut companion, stored_companion) {
                    (Some(companion), Some(stored)) => {
                        let same_facts = companion.same_facts(&stored);
                        let same_phase = started == &projection.phase_started_at_ms;
                        companion.continue_from(stored, same_phase);
                        same_facts
                    }
                    (companion, _) => companion.is_none(),
                };
                same_facts
                    && state == projection.state.as_str()
                    && run == &projection.run_id
                    && occurrence == &projection.occurrence_id
                    && title == &projection.event_title
                    && started == &projection.phase_started_at_ms
                    && ends == &projection.phase_ends_at_ms
                    && *expires == projection.expires_at_ms
            }
        }
    };
    let stored_segments = stored.and_then(|row| row.7);
    let segments = match &projection.run_id {
        None => None,
        Some(_)
            if unchanged && snapshot.changed_segments.is_empty() && stored_segments.is_some() =>
        {
            return Ok(false);
        }
        Some(run_id) => published_segments_tx(tx, run_id).await?,
    };
    if unchanged && segments == stored_segments {
        return Ok(false);
    }
    let companion_json = companion.map(|value| value.encode()).transpose()?;
    sqlx::query(
        "INSERT INTO pomodoro_device_activity
             (device_id, state, run_id, occurrence_id, event_title, phase_started_at_ms,
              phase_ends_at_ms, expires_at_ms, updated_at_ms, segments_json, companion_json)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
         ON CONFLICT (device_id) DO UPDATE SET
             state = excluded.state, run_id = excluded.run_id,
             occurrence_id = excluded.occurrence_id, event_title = excluded.event_title,
             phase_started_at_ms = excluded.phase_started_at_ms,
             phase_ends_at_ms = excluded.phase_ends_at_ms,
             expires_at_ms = excluded.expires_at_ms, updated_at_ms = excluded.updated_at_ms,
             segments_json = excluded.segments_json, companion_json = excluded.companion_json",
    )
    .bind(device_id)
    .bind(projection.state.as_str())
    .bind(&projection.run_id)
    .bind(&projection.occurrence_id)
    .bind(&projection.event_title)
    .bind(projection.phase_started_at_ms)
    .bind(projection.phase_ends_at_ms)
    .bind(projection.expires_at_ms)
    .bind(snapshot.observed_at_ms)
    .bind(segments)
    .bind(companion_json)
    .execute(&mut **tx)
    .await
    .map_err(|error| format!("Write Focus device activity: {error}"))?;
    Ok(true)
}

/// Writes the activity of the context's device for a committed snapshot, when it has one.
pub(super) async fn record_activity(
    tx: &mut Transaction<'_, Sqlite>,
    context: &FocusExecutionContext,
    snapshot: &FocusExecutionSnapshot,
) -> Result<(), FocusExecutionError> {
    if let Some(device_id) = &context.device_id {
        focus_write_device_activity_tx(tx, device_id, context.platform, snapshot).await?;
    }
    Ok(())
}

/// The run that `device_id` publishes as open, even when its activity expired.
pub(super) async fn read_activity_run(
    conn: &mut SqliteConnection,
    device_id: &str,
) -> Result<Option<String>, FocusExecutionError> {
    let run: Option<Option<String>> =
        sqlx::query_scalar("SELECT run_id FROM pomodoro_device_activity WHERE device_id = ?")
            .bind(device_id)
            .fetch_optional(conn)
            .await
            .map_err(|error| format!("Read Focus device activity: {error}"))?;
    Ok(run.flatten())
}

struct ActivityRow {
    device_id: String,
    state: String,
    run_id: Option<String>,
    occurrence_id: Option<String>,
    event_title: Option<String>,
    phase_started_at_ms: Option<i64>,
    phase_ends_at_ms: Option<i64>,
    expires_at_ms: i64,
    updated_at_ms: i64,
    segments_json: Option<String>,
    companion_json: Option<String>,
}

impl_sqlite_from_row!(ActivityRow {
    device_id,
    state,
    run_id,
    occurrence_id,
    event_title,
    phase_started_at_ms,
    phase_ends_at_ms,
    expires_at_ms,
    updated_at_ms,
    segments_json,
    companion_json,
});

/// Reads the activity rows of devices other than `local_device_id` that are focusing, on a
/// break, or paused and have not expired at `now_ms`. Expired rows are only "last seen" facts
/// and never count as focusing. A released run that another run continues is not open any more,
/// also while the row of its closed application still names it.
pub async fn focus_read_other_device_activity(
    conn: &mut SqliteConnection,
    local_device_id: &str,
    now_ms: i64,
) -> Result<Vec<FocusDeviceActivity>, FocusExecutionError> {
    let rows = sqlx::query_as::<_, ActivityRow>(
        "SELECT device_id, state, run_id, occurrence_id, event_title, phase_started_at_ms,
                phase_ends_at_ms, expires_at_ms, updated_at_ms, segments_json, companion_json
         FROM pomodoro_device_activity
         WHERE device_id <> ?1 AND state <> 'idle' AND expires_at_ms > ?2
         ORDER BY updated_at_ms DESC, device_id
         LIMIT ?3",
    )
    .bind(local_device_id)
    .bind(now_ms)
    .bind(MAX_ACTIVITY_ROWS)
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| format!("Read Focus device activity: {error}"))?;
    let mut activities = Vec::with_capacity(rows.len());
    for row in rows {
        let state = FocusActivityState::parse(&row.state).ok_or_else(|| {
            FocusExecutionError::from(format!("Unknown Focus activity state {}", row.state))
        })?;
        let companion = row
            .companion_json
            .as_deref()
            .and_then(FocusCompanion::parse);
        if let (Some(run_id), Some(occurrence_id)) = (&row.run_id, &row.occurrence_id)
            && companion
                .as_ref()
                .is_some_and(|companion| companion.released)
            && continued_at_ms(&mut *conn, occurrence_id, run_id)
                .await?
                .is_some()
        {
            continue;
        }
        activities.push(FocusDeviceActivity {
            device_id: row.device_id,
            state,
            run_id: row.run_id,
            occurrence_id: row.occurrence_id,
            event_title: row.event_title,
            phase_started_at_ms: row.phase_started_at_ms,
            phase_ends_at_ms: row.phase_ends_at_ms,
            expires_at_ms: row.expires_at_ms,
            updated_at_ms: row.updated_at_ms,
            segment: row.segments_json.as_deref().and_then(latest_segment),
            companion,
        });
    }
    Ok(activities)
}
