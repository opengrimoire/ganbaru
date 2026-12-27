//! The phases of an open run as a device publishes them with its activity, so the Calendar of
//! its other devices can draw the run before it closes and replicates. The published shape is
//! separate from the execution snapshot because other app versions read it.

use serde::{Deserialize, Serialize};
use sqlx::{AssertSqlSafe, Sqlite, Transaction};

use super::models::{
    FocusExecutionError, FocusPauseSnapshot, FocusPhase, FocusSegmentSnapshot, FocusSegmentStatus,
};
use super::persistence::{format_timestamp, load_segment};
use crate::{PomodoroPauseWrite, PomodoroSegmentRead};

/// Most phases one row publishes; the sync manifest refuses more.
const MAX_SEGMENTS: usize = 64;
/// Most characters of the published phases; the sync manifest refuses more.
const MAX_JSON_CHARS: usize = 64 * 1024;

/// One phase of a device's open run.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FocusActivitySegment {
    pub id: String,
    pub event_date: String,
    pub rhythm_position: i64,
    pub phase: FocusPhase,
    pub status: FocusSegmentStatus,
    pub planned_start_ms: i64,
    pub planned_end_ms: i64,
    pub actual_start_ms: i64,
    pub actual_end_ms: Option<i64>,
    pub chosen_duration_ms: i64,
    pub pauses: Vec<FocusActivityPause>,
}

/// One pause of a [`FocusActivitySegment`].
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FocusActivityPause {
    pub started_at_ms: i64,
    pub ended_at_ms: Option<i64>,
    pub reason: String,
}

/// An end no earlier than its start, as the sync manifest requires after a clock moved back.
fn ordered_end(start_ms: i64, end_ms: Option<i64>) -> Option<i64> {
    end_ms.map(|end_ms| end_ms.max(start_ms))
}

impl From<FocusPauseSnapshot> for FocusActivityPause {
    fn from(pause: FocusPauseSnapshot) -> Self {
        Self {
            started_at_ms: pause.started_at_ms,
            ended_at_ms: ordered_end(pause.started_at_ms, pause.ended_at_ms),
            reason: pause.reason,
        }
    }
}

impl From<FocusSegmentSnapshot> for FocusActivitySegment {
    fn from(segment: FocusSegmentSnapshot) -> Self {
        Self {
            id: segment.id,
            event_date: segment.event_date,
            rhythm_position: segment.rhythm_position,
            phase: segment.phase,
            status: segment.status,
            planned_start_ms: segment.planned_start_ms,
            planned_end_ms: segment.planned_end_ms.max(segment.planned_start_ms),
            actual_start_ms: segment.actual_start_ms,
            actual_end_ms: ordered_end(segment.actual_start_ms, segment.actual_end_ms),
            chosen_duration_ms: segment.chosen_duration_ms,
            pauses: segment.pauses.into_iter().map(Into::into).collect(),
        }
    }
}

/// The published phases of the run `run_id`, oldest first, or `None` when even its newest phase
/// is over the size limit. The oldest phases are left out when the run is longer than the limits.
pub(super) async fn published_segments_tx(
    tx: &mut Transaction<'_, Sqlite>,
    run_id: &str,
) -> Result<Option<String>, FocusExecutionError> {
    let newest_first = sqlx::query_scalar::<_, String>(
        "SELECT id FROM pomodoro_segments
         WHERE run_id = ? AND status IN ('active', 'completed', 'interrupted')
         ORDER BY actual_start DESC, rowid DESC LIMIT ?",
    )
    .bind(run_id)
    .bind(MAX_SEGMENTS as i64)
    .fetch_all(&mut **tx)
    .await
    .map_err(|error| format!("Read the phases of an open Focus run: {error}"))?;
    let mut segments = Vec::with_capacity(newest_first.len());
    // The brackets, then each phase with its comma.
    let mut length = 2;
    for id in &newest_first {
        let segment = FocusActivitySegment::from(load_segment(tx, id).await?);
        let json = serde_json::to_string(&segment)
            .map_err(|error| format!("Encode a phase of an open Focus run: {error}"))?;
        length += json.chars().count() + 1;
        if length > MAX_JSON_CHARS {
            break;
        }
        segments.push(json);
    }
    if segments.is_empty() {
        return Ok(None);
    }
    segments.reverse();
    Ok(Some(format!("[{}]", segments.join(","))))
}

/// The phases another device published. A shape this version cannot read, which a later version
/// may write, counts as no phases, so the rest of the activity stays usable.
fn parse_segments(json: &str) -> Vec<FocusActivitySegment> {
    serde_json::from_str(json).unwrap_or_default()
}

/// The newest published phase, active or not.
pub(super) fn latest_segment(json: &str) -> Option<FocusActivitySegment> {
    parse_segments(json).pop()
}

/// The finished phases devices published for open runs of the given Calendar occurrences, as
/// history rows. A run replicates its history only when it closes, so an activity row, even an
/// expired one, is the only evidence of the phases an open run already finished elsewhere.
pub(crate) async fn load_open_run_segments_tx(
    tx: &mut Transaction<'_, Sqlite>,
    occurrence_ids: &[String],
) -> Result<Vec<PomodoroSegmentRead>, FocusExecutionError> {
    let placeholders = std::iter::repeat_n("?", occurrence_ids.len())
        .collect::<Vec<_>>()
        .join(",");
    let query = format!(
        "SELECT run_id, occurrence_id, segments_json FROM pomodoro_device_activity
         WHERE segments_json IS NOT NULL AND run_id IS NOT NULL
           AND occurrence_id IN ({placeholders})"
    );
    let mut rows = sqlx::query_as::<_, (String, String, String)>(AssertSqlSafe(query));
    for occurrence_id in occurrence_ids {
        rows = rows.bind(occurrence_id);
    }
    let rows = rows
        .fetch_all(&mut **tx)
        .await
        .map_err(|error| format!("Read the phases of open Focus runs: {error}"))?;
    let mut segments = Vec::new();
    for (run_id, occurrence_id, json) in rows {
        for segment in parse_segments(&json) {
            if let Some(ended_at_ms) = segment.actual_end_ms {
                segments.push(history_row(segment, ended_at_ms, &run_id, &occurrence_id)?);
            }
        }
    }
    Ok(segments)
}

/// A published phase in the shape of the Calendar history.
fn history_row(
    segment: FocusActivitySegment,
    ended_at_ms: i64,
    run_id: &str,
    occurrence_id: &str,
) -> Result<PomodoroSegmentRead, FocusExecutionError> {
    Ok(PomodoroSegmentRead {
        id: segment.id,
        event_id: occurrence_id.to_owned(),
        event_date: segment.event_date,
        run_id: run_id.to_owned(),
        rhythm_position: segment.rhythm_position,
        phase: segment.phase.as_str().to_owned(),
        planned_start: format_timestamp(segment.planned_start_ms)?,
        planned_end: format_timestamp(segment.planned_end_ms)?,
        actual_start: Some(format_timestamp(segment.actual_start_ms)?),
        actual_end: Some(format_timestamp(ended_at_ms)?),
        status: segment.status.as_str().to_owned(),
        pauses: segment
            .pauses
            .into_iter()
            .map(|pause| {
                Ok(PomodoroPauseWrite {
                    started_at: format_timestamp(pause.started_at_ms)?,
                    ended_at: pause.ended_at_ms.map(format_timestamp).transpose()?,
                    reason: pause.reason,
                })
            })
            .collect::<Result<_, FocusExecutionError>>()?,
    })
}
