//! The companion document of a Focus run: the facts that another device needs to show the run and
//! to ask for a change of it, beside the plain activity row.

use serde::{Deserialize, Serialize};
use sqlx::{Sqlite, SqliteConnection, Transaction};

use super::control::is_control_identity;
use super::decisions::{break_phase, next_position, phase_duration_ms};
use super::models::*;

/// The document shape this app writes and reads. A change that older readers would misread raises
/// it; a new optional field does not.
const COMPANION_VERSION: u32 = 1;
/// Requesting devices whose last request the document reports. It keeps the document far below
/// the stored limit, and is above the devices that send requests in one run.
const MAX_HANDLED_REQUESTS: usize = 16;

/// The phase that the executing device enters by itself when the current one ends.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FocusCompanionNext {
    pub phase: FocusPhase,
    /// The expected length. The adaptive rhythm can choose another one when the phase starts.
    pub duration_ms: i64,
}

/// Why the executing device refused a control request.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FocusControlRejection {
    /// The named run is not the open run of the device.
    WrongRun,
    /// The mode or phase changed after the state that the requester saw.
    StateChanged,
    /// The current state does not accept the intent.
    NotAllowed,
}

/// What the executing device did with a control request.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum FocusControlOutcome {
    Applied,
    Rejected { code: FocusControlRejection },
}

/// The last request of one device that the executing device handled.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FocusHandledRequest {
    pub device_id: String,
    pub request_id: String,
    #[serde(flatten)]
    pub outcome: FocusControlOutcome,
    pub handled_at_ms: i64,
}

/// What the executing device publishes about its open run.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FocusCompanion {
    version: u32,
    pub mode: FocusMode,
    /// Remaining time of the phase when the activity row was written.
    pub remaining_ms: i64,
    pub total_ms: i64,
    pub event_ends_at_ms: i64,
    /// Start of the current mode and phase on the clock of the executing device.
    pub state_changed_at_ms: i64,
    /// The platform of the executing device, which ranks it among devices that run one
    /// occurrence. Absent in a document of a device that does not publish it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<FocusPlatform>,
    /// Absent when the step after this phase waits for the user.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<FocusCompanionNext>,
    /// Whether the application of the device quit with the run open. The run then stands still
    /// for the user, and any device continues it on request.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub released: bool,
    #[serde(default)]
    pub handled_requests: Vec<FocusHandledRequest>,
}

impl FocusCompanion {
    /// The document of the open run in `snapshot`, or `None` without one.
    pub(super) fn project(
        snapshot: &FocusExecutionSnapshot,
        platform: FocusPlatform,
    ) -> Option<Self> {
        let run = snapshot
            .run
            .as_ref()
            .filter(|run| run.ended_at_ms.is_none())?;
        let segment = snapshot.segment.as_ref()?;
        Some(Self {
            version: COMPANION_VERSION,
            mode: snapshot.mode.kind(),
            remaining_ms: snapshot.remaining_ms.max(0),
            total_ms: segment.chosen_duration_ms,
            event_ends_at_ms: run.planned_end_ms,
            state_changed_at_ms: snapshot.observed_at_ms,
            platform: Some(platform),
            next: next_phase(snapshot, run, segment, platform),
            released: snapshot.released,
            handled_requests: Vec::new(),
        })
    }

    /// Takes over what outlives a rewrite from the `stored` document of the same run.
    /// `same_phase` tells that the stored row shows the phase this document describes.
    pub(super) fn continue_from(&mut self, stored: Self, same_phase: bool) {
        if same_phase && stored.mode == self.mode {
            // A clock that moved back must not date the change after the row that reports it.
            self.state_changed_at_ms = stored.state_changed_at_ms.min(self.state_changed_at_ms);
        }
        self.handled_requests = stored.handled_requests;
    }

    /// Whether both documents describe the same state. The remaining time passes by itself and
    /// counts only as part of a write that another fact causes.
    pub(super) fn same_facts(&self, other: &Self) -> bool {
        self.mode == other.mode
            && self.total_ms == other.total_ms
            && self.event_ends_at_ms == other.event_ends_at_ms
            && self.platform == other.platform
            && self.next == other.next
            && self.released == other.released
    }

    /// The outcome of `request_id`, when `device_id` asked for it and this device handled it.
    pub fn outcome_of(&self, device_id: &str, request_id: &str) -> Option<FocusControlOutcome> {
        self.handled_requests
            .iter()
            .find(|handled| handled.device_id == device_id && handled.request_id == request_id)
            .map(|handled| handled.outcome)
    }

    fn record(&mut self, handled: FocusHandledRequest) {
        self.handled_requests
            .retain(|known| known.device_id != handled.device_id);
        self.handled_requests.push(handled);
        let surplus = self
            .handled_requests
            .len()
            .saturating_sub(MAX_HANDLED_REQUESTS);
        self.handled_requests.drain(..surplus);
    }

    pub(super) fn encode(&self) -> Result<String, FocusExecutionError> {
        serde_json::to_string(self)
            .map_err(|error| format!("Encode the Focus companion document: {error}").into())
    }

    /// Reads a stored document. Another version or a malformed document has no companion facts,
    /// so the rest of the activity stays usable.
    pub(super) fn parse(json: &str) -> Option<Self> {
        #[derive(Deserialize)]
        struct Version {
            version: u32,
        }
        let Version { version } = serde_json::from_str(json).ok()?;
        if version != COMPANION_VERSION {
            return None;
        }
        serde_json::from_str::<Self>(json).ok().filter(|companion| {
            companion.remaining_ms >= 0
                && companion.total_ms >= 0
                && companion.state_changed_at_ms >= 0
                && companion.next.is_none_or(|next| next.duration_ms > 0)
        })
    }
}

/// The phase that follows a running focus phase without the user. A finished break always waits
/// for the user. Android starts the break by itself, and a focus phase that follows a skipped
/// break only in the foreground, which can end at any time.
fn next_phase(
    snapshot: &FocusExecutionSnapshot,
    run: &FocusRunSnapshot,
    segment: &FocusSegmentSnapshot,
    platform: FocusPlatform,
) -> Option<FocusCompanionNext> {
    if snapshot.mode != FocusMode::Running
        || segment.phase != FocusPhase::Focus
        || (platform != FocusPlatform::Desktop && snapshot.skip_next_break)
    {
        return None;
    }
    let starts_at_ms = snapshot.phase_deadline_ms?;
    let config = &run.configuration;
    let (phase, position) = if snapshot.skip_next_break {
        (
            FocusPhase::Focus,
            next_position(config, segment.rhythm_position),
        )
    } else {
        (
            break_phase(config, segment.rhythm_position),
            segment.rhythm_position,
        )
    };
    let duration_ms = phase_duration_ms(config, phase, position)
        .min(run.planned_end_ms.saturating_sub(starts_at_ms));
    (duration_ms > 0).then_some(FocusCompanionNext { phase, duration_ms })
}

/// The phase that the device on `platform` enters without the user after the running phase of
/// `snapshot`, or `None` when the next step waits for the user.
pub fn focus_announced_next(
    snapshot: &FocusExecutionSnapshot,
    platform: FocusPlatform,
) -> Option<FocusCompanionNext> {
    let run = snapshot
        .run
        .as_ref()
        .filter(|run| run.ended_at_ms.is_none())?;
    next_phase(snapshot, run, snapshot.segment.as_ref()?, platform)
}

/// The companion document that `device_id` publishes for its open run.
pub(super) async fn read_companion(
    conn: &mut SqliteConnection,
    device_id: &str,
) -> Result<Option<FocusCompanion>, FocusExecutionError> {
    let json: Option<Option<String>> = sqlx::query_scalar(
        "SELECT companion_json FROM pomodoro_device_activity WHERE device_id = ?",
    )
    .bind(device_id)
    .fetch_optional(conn)
    .await
    .map_err(|error| format!("Read the Focus companion document: {error}"))?;
    Ok(json.flatten().as_deref().and_then(FocusCompanion::parse))
}

/// Reports a handled request in the companion document of `device_id`. Without an open run there
/// is no document, and the requester sees that the run ended. The write time of the row stays,
/// because it dates the state that a requester saw.
pub async fn focus_record_control_outcome_tx(
    tx: &mut Transaction<'_, Sqlite>,
    device_id: &str,
    handled: FocusHandledRequest,
) -> Result<bool, FocusExecutionError> {
    if !is_control_identity(&handled.device_id) || !is_control_identity(&handled.request_id) {
        return Ok(false);
    }
    let Some(mut companion) = read_companion(tx, device_id).await? else {
        return Ok(false);
    };
    companion.record(handled);
    sqlx::query("UPDATE pomodoro_device_activity SET companion_json = ? WHERE device_id = ?")
        .bind(companion.encode()?)
        .bind(device_id)
        .execute(&mut **tx)
        .await
        .map_err(|error| format!("Write the Focus companion document: {error}"))?;
    Ok(true)
}
