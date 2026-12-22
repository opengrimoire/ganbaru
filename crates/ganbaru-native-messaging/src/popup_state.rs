//! What the extension popup shows: the app and its session.

use chrono::{DateTime, Utc};
use ganbaru_distractions_authority::BlockingPhase;
use serde::Serialize;

use crate::snapshot::{InactiveReason, StateSnapshot, accepted_runtime_at};

/// Whether the app is open and what it runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum AppState {
    /// The app publishes no fresh state, so nothing is blocked.
    Closed,
    /// The app is open without a session.
    Idle,
    /// The last phase ended and the app has not published what follows.
    Changing,
    /// A phase is running or paused.
    Session,
}

/// The current phase with the time it has left.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SessionState {
    pub(super) phase: BlockingPhase,
    pub(super) paused: bool,
    /// Time left at the moment of the response.
    pub(super) remaining_ms: i64,
    /// Full length of the phase, or 0 when it is unknown.
    pub(super) total_ms: i64,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PopupState {
    pub(super) app: AppState,
    pub(super) session: Option<SessionState>,
}

/// Reads what the popup shows. It records nothing.
pub(super) fn popup_state_at(snapshot: &StateSnapshot, checked_at: DateTime<Utc>) -> PopupState {
    let status = accepted_runtime_at(snapshot.runtime.as_ref(), checked_at);
    let session = status.active_phase().map(|active| SessionState {
        phase: active.phase,
        paused: active.is_paused(),
        remaining_ms: if active.is_paused() {
            active.remaining_seconds.saturating_mul(1000)
        } else {
            running_remaining_ms(snapshot, active.remaining_seconds, checked_at)
        },
        total_ms: active.total_seconds.max(0).saturating_mul(1000),
    });
    let app = match status.reason {
        None if session.is_some() => AppState::Session,
        None => AppState::Idle,
        // An expired file that names no phase holds nothing to wait for.
        Some(InactiveReason::ValidityExpired) => {
            let ended_phase = snapshot
                .runtime
                .as_ref()
                .and_then(|runtime| runtime.authority.active_phase());
            if ended_phase.is_some() {
                AppState::Changing
            } else {
                AppState::Idle
            }
        }
        Some(_) => AppState::Closed,
    };
    PopupState { app, session }
}

/// Time left in a running phase, aged by the time since the app wrote the file.
fn running_remaining_ms(
    snapshot: &StateSnapshot,
    remaining_seconds: i64,
    checked_at: DateTime<Utc>,
) -> i64 {
    let age_ms = snapshot
        .runtime
        .as_ref()
        .and_then(|runtime| DateTime::parse_from_rfc3339(&runtime.updated_at).ok())
        .map_or(0, |updated_at| {
            checked_at.timestamp_millis() - updated_at.timestamp_millis()
        });
    remaining_seconds
        .saturating_mul(1000)
        .saturating_sub(age_ms)
        .max(0)
}
