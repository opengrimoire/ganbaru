//! Control requests between devices. A device asks the device that executes a run to act on it
//! through its own row in `pomodoro_control_requests`. The executing device alone decides, and
//! reports the outcome in its companion document.

use ganbaru_db::impl_sqlite_from_row;
use serde::{Deserialize, Serialize};
use sqlx::{Sqlite, SqliteConnection, Transaction};

use super::activity::read_activity_run;
use super::companion::{
    FocusCompanion, FocusControlOutcome, FocusControlRejection, read_companion,
};
use super::decisions::{FOCUS_EXTENSION_MS, MAX_BREAK_EXTENSION_MS, MAX_COMMAND_ID_BYTES};
use super::models::*;

/// How long a request waits for the other device before the requester withdraws it.
pub const FOCUS_CONTROL_TIMEOUT_MS: i64 = 60_000;
/// Most requests one read returns; one row per enrolled device keeps this far above use.
const MAX_CONTROL_REQUESTS: i64 = 64;

/// What a device can ask of a run on another device. No intent starts a run or changes its
/// configuration.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FocusControlIntent {
    Pause,
    Resume,
    Stop,
    Advance,
    SkipBreak,
    ExtendBreak,
    ExtendFocus,
}

impl FocusControlIntent {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pause => "pause",
            Self::Resume => "resume",
            Self::Stop => "stop",
            Self::Advance => "advance",
            Self::SkipBreak => "skip_break",
            Self::ExtendBreak => "extend_break",
            Self::ExtendFocus => "extend_focus",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        [
            Self::Pause,
            Self::Resume,
            Self::Stop,
            Self::Advance,
            Self::SkipBreak,
            Self::ExtendBreak,
            Self::ExtendFocus,
        ]
        .into_iter()
        .find(|intent| intent.as_str() == value)
    }

    /// The local command of this intent. An extension without a length uses the largest one,
    /// which the local controls use too.
    fn command(self, seconds: Option<i64>) -> FocusIntent {
        match self {
            Self::Pause => FocusIntent::Pause,
            Self::Resume => FocusIntent::Resume,
            Self::Stop => FocusIntent::Stop,
            Self::Advance => FocusIntent::Advance,
            Self::SkipBreak => FocusIntent::SkipBreak,
            Self::ExtendBreak => FocusIntent::ExtendBreak {
                seconds: seconds.unwrap_or(MAX_BREAK_EXTENSION_MS / 1000),
            },
            Self::ExtendFocus => FocusIntent::ExtendFocus {
                seconds: seconds.unwrap_or(FOCUS_EXTENSION_MS / 1000),
            },
        }
    }
}

/// The pending request of one device.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FocusControlRequest {
    /// The device that asks.
    pub device_id: String,
    pub request_id: String,
    pub target_device_id: String,
    pub run_id: String,
    pub intent: FocusControlIntent,
    pub seconds: Option<i64>,
    /// Write time of the target's activity row that the requester saw.
    pub seen_updated_at_ms: i64,
    /// When the request was made, on the clock of the requester.
    pub requested_at_ms: i64,
}

/// What the executing device does with a request.
#[derive(Clone, Debug, PartialEq)]
pub enum FocusControlDecision {
    Execute(FocusCommand),
    Reject(FocusControlRejection),
    /// The request was handled before, or this device has no open run to act on.
    Ignore,
}

/// How a pending request ended for the device that made it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FocusControlSettlement {
    Applied,
    Rejected(FocusControlRejection),
    RunEnded,
    TimedOut,
}

/// Whether a synced identity is one that a command can carry.
pub(super) fn is_control_identity(value: &str) -> bool {
    !value.trim().is_empty()
        && value.len() <= MAX_COMMAND_ID_BYTES
        && !value.chars().any(char::is_control)
}

/// How the request ended, or `None` while it is pending. `target_run_id` and `companion` are what
/// the target device publishes now. A clock that moved far back ends the wait too.
pub fn focus_settle_control_request(
    request: &FocusControlRequest,
    target_run_id: Option<&str>,
    companion: Option<&FocusCompanion>,
    now_ms: i64,
) -> Option<FocusControlSettlement> {
    if target_run_id != Some(request.run_id.as_str()) {
        return Some(FocusControlSettlement::RunEnded);
    }
    let outcome = companion
        .and_then(|companion| companion.outcome_of(&request.device_id, &request.request_id));
    match outcome {
        Some(FocusControlOutcome::Applied) => Some(FocusControlSettlement::Applied),
        Some(FocusControlOutcome::Rejected { code }) => {
            Some(FocusControlSettlement::Rejected(code))
        }
        None => (now_ms.abs_diff(request.requested_at_ms)
            >= FOCUS_CONTROL_TIMEOUT_MS.unsigned_abs())
        .then_some(FocusControlSettlement::TimedOut),
    }
}

/// [`focus_settle_control_request`] with what the target device publishes in the database, and the
/// start of the state that the target had then.
pub async fn focus_read_control_settlement(
    conn: &mut SqliteConnection,
    request: &FocusControlRequest,
    now_ms: i64,
) -> Result<Option<(FocusControlSettlement, Option<i64>)>, FocusExecutionError> {
    let run_id = read_activity_run(conn, &request.target_device_id).await?;
    let companion = read_companion(conn, &request.target_device_id).await?;
    Ok(
        focus_settle_control_request(request, run_id.as_deref(), companion.as_ref(), now_ms).map(
            |settlement| {
                let state_changed_at_ms = companion.map(|companion| companion.state_changed_at_ms);
                (settlement, state_changed_at_ms)
            },
        ),
    )
}

/// Decides about a request that targets this device, whose committed state is `snapshot`. The
/// requester must have seen the current mode and phase: both compared times come from the clock of
/// this device, so clock differences between devices do not matter.
pub async fn focus_decide_control_request_tx(
    tx: &mut Transaction<'_, Sqlite>,
    request: &FocusControlRequest,
    snapshot: &FocusExecutionSnapshot,
) -> Result<FocusControlDecision, FocusExecutionError> {
    if !is_control_identity(&request.request_id) || !is_control_identity(&request.device_id) {
        return Ok(FocusControlDecision::Ignore);
    }
    let open_run = snapshot
        .run
        .as_ref()
        .filter(|run| run.ended_at_ms.is_none());
    let companion = read_companion(tx, &request.target_device_id).await?;
    let (Some(run), Some(companion)) = (open_run, companion) else {
        return Ok(FocusControlDecision::Ignore);
    };
    let is_reported = companion
        .outcome_of(&request.device_id, &request.request_id)
        .is_some();
    if is_reported || has_receipt(tx, &request.request_id).await? {
        return Ok(FocusControlDecision::Ignore);
    }
    if run.id != request.run_id {
        return Ok(FocusControlDecision::Reject(
            FocusControlRejection::WrongRun,
        ));
    }
    if request.seen_updated_at_ms < companion.state_changed_at_ms {
        return Ok(FocusControlDecision::Reject(
            FocusControlRejection::StateChanged,
        ));
    }
    Ok(FocusControlDecision::Execute(FocusCommand {
        command_id: request.request_id.clone(),
        expected_revision: snapshot.revision,
        intent: request.intent.command(request.seconds),
    }))
}

/// Whether a command with this identity was accepted, for a run that may have ended since.
async fn has_receipt(
    tx: &mut Transaction<'_, Sqlite>,
    command_id: &str,
) -> Result<bool, FocusExecutionError> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM pomodoro_execution_receipts WHERE command_id = ?)",
    )
    .bind(command_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| format!("Read Focus command receipt: {error}").into())
}

struct RequestRow {
    device_id: String,
    request_id: String,
    target_device_id: String,
    run_id: String,
    intent: String,
    seconds: Option<i64>,
    seen_updated_at_ms: i64,
    updated_at_ms: i64,
}

impl_sqlite_from_row!(RequestRow {
    device_id,
    request_id,
    target_device_id,
    run_id,
    intent,
    seconds,
    seen_updated_at_ms,
    updated_at_ms,
});

impl RequestRow {
    fn request(self) -> Result<FocusControlRequest, FocusExecutionError> {
        let intent = FocusControlIntent::parse(&self.intent)
            .ok_or_else(|| format!("Unknown Focus control intent {}", self.intent))?;
        Ok(FocusControlRequest {
            device_id: self.device_id,
            request_id: self.request_id,
            target_device_id: self.target_device_id,
            run_id: self.run_id,
            intent,
            seconds: self.seconds,
            seen_updated_at_ms: self.seen_updated_at_ms,
            requested_at_ms: self.updated_at_ms,
        })
    }
}

/// Reads the pending requests of other devices that target `local_device_id`, oldest first.
pub async fn focus_read_control_requests(
    conn: &mut SqliteConnection,
    local_device_id: &str,
) -> Result<Vec<FocusControlRequest>, FocusExecutionError> {
    sqlx::query_as::<_, RequestRow>(
        "SELECT device_id, request_id, target_device_id, run_id, intent, seconds,
                seen_updated_at_ms, updated_at_ms
         FROM pomodoro_control_requests
         WHERE target_device_id = ?1 AND device_id <> ?1
         ORDER BY updated_at_ms, device_id
         LIMIT ?2",
    )
    .bind(local_device_id)
    .bind(MAX_CONTROL_REQUESTS)
    .fetch_all(conn)
    .await
    .map_err(|error| format!("Read Focus control requests: {error}"))?
    .into_iter()
    .map(RequestRow::request)
    .collect()
}

/// Reads the pending request that `device_id` made.
pub async fn focus_read_own_control_request(
    conn: &mut SqliteConnection,
    device_id: &str,
) -> Result<Option<FocusControlRequest>, FocusExecutionError> {
    sqlx::query_as::<_, RequestRow>(
        "SELECT device_id, request_id, target_device_id, run_id, intent, seconds,
                seen_updated_at_ms, updated_at_ms
         FROM pomodoro_control_requests
         WHERE device_id = ? AND request_id IS NOT NULL",
    )
    .bind(device_id)
    .fetch_optional(conn)
    .await
    .map_err(|error| format!("Read the pending Focus control request: {error}"))?
    .map(RequestRow::request)
    .transpose()
}

/// Publishes the request of a device, in place of the one it made before.
pub async fn focus_write_control_request_tx(
    tx: &mut Transaction<'_, Sqlite>,
    request: &FocusControlRequest,
) -> Result<(), FocusExecutionError> {
    let identities = [
        &request.device_id,
        &request.request_id,
        &request.target_device_id,
        &request.run_id,
    ];
    if !identities.into_iter().all(|id| is_control_identity(id)) || request.seen_updated_at_ms < 0 {
        return Err(execution_error(
            FocusErrorCode::InvalidIntent,
            "Focus control request identity is invalid",
        ));
    }
    sqlx::query(
        "INSERT INTO pomodoro_control_requests
             (device_id, request_id, target_device_id, run_id, intent, seconds,
              seen_updated_at_ms, updated_at_ms)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT (device_id) DO UPDATE SET
             request_id = excluded.request_id, target_device_id = excluded.target_device_id,
             run_id = excluded.run_id, intent = excluded.intent, seconds = excluded.seconds,
             seen_updated_at_ms = excluded.seen_updated_at_ms,
             updated_at_ms = excluded.updated_at_ms",
    )
    .bind(&request.device_id)
    .bind(&request.request_id)
    .bind(&request.target_device_id)
    .bind(&request.run_id)
    .bind(request.intent.as_str())
    .bind(request.seconds)
    .bind(request.seen_updated_at_ms)
    .bind(request.requested_at_ms)
    .execute(&mut **tx)
    .await
    .map_err(|error| format!("Write the Focus control request: {error}"))?;
    Ok(())
}

/// Withdraws `request`, unless its device made another one since.
pub async fn focus_clear_control_request_tx(
    tx: &mut Transaction<'_, Sqlite>,
    request: &FocusControlRequest,
    now_ms: i64,
) -> Result<(), FocusExecutionError> {
    sqlx::query(
        "UPDATE pomodoro_control_requests SET
             request_id = NULL, target_device_id = NULL, run_id = NULL, intent = NULL,
             seconds = NULL, seen_updated_at_ms = NULL, updated_at_ms = ?
         WHERE device_id = ? AND request_id = ?",
    )
    .bind(now_ms)
    .bind(&request.device_id)
    .bind(&request.request_id)
    .execute(&mut **tx)
    .await
    .map_err(|error| format!("Clear the Focus control request: {error}"))?;
    Ok(())
}
