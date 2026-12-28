//! Calendar changes that views outside the edited window follow.
//!
//! A local command that changes Calendar rows outside the native Focus edit path marks the native
//! Focus Calendar projection stale and reloads open Calendar windows. Calendar stores reload after
//! a sync pass from the applied notice the frontend receives for the same tables.

use serde::Serialize;
use tauri::{AppHandle, Emitter, Runtime};

/// Window event Calendar stores listen to for changes made elsewhere. It matches
/// `CALENDAR_WINDOW_SYNC_EVENT` in the frontend Calendar window sync module.
pub(crate) const CALENDAR_WINDOW_SYNC_EVENT: &str = "calendar-window-sync";

/// Source of the change event; it differs from every window's random source id.
const SYNC_SOURCE_ID: &str = "sync";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DataChanged {
    kind: &'static str,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ChangeEnvelope {
    source_id: &'static str,
    payload: DataChanged,
}

/// Reloads open Calendar windows and marks the native Focus Calendar projection stale after a
/// local command changed Calendar rows outside the native Focus edit path.
pub(crate) fn publish_change<R: Runtime>(app: &AppHandle<R>) {
    if let Some(focus) = crate::pomodoro::handles::try_service(app) {
        focus.invalidate_calendar();
    }
    let envelope = ChangeEnvelope {
        source_id: SYNC_SOURCE_ID,
        payload: DataChanged {
            kind: "data-changed",
        },
    };
    if let Err(error) = app.emit(CALENDAR_WINDOW_SYNC_EVENT, envelope) {
        eprintln!("publish calendar sync changes: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_sync_envelope_matches_the_frontend_window_sync_shape() {
        let value = serde_json::to_value(ChangeEnvelope {
            source_id: SYNC_SOURCE_ID,
            payload: DataChanged {
                kind: "data-changed",
            },
        })
        .unwrap();
        assert_eq!(
            value,
            serde_json::json!({ "sourceId": "sync", "payload": { "kind": "data-changed" } })
        );
    }
}
