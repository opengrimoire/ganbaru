//! What the extension popup shows: the app and its session.

use chrono::{DateTime, Utc};
use ganbaru_distractions_authority::{BlockingPhase, PhaseClock};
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
    /// A phase is running, paused, or ended with its run waiting for the user.
    Session,
}

/// The current phase and its clock, passed on exactly as the app published them so every answer
/// about one phase agrees.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SessionState {
    pub(super) phase: BlockingPhase,
    pub(super) clock: PhaseClock,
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
        clock: active.clock,
        total_ms: active.total_ms.max(0),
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
