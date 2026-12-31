//! What the other enrolled devices of the vault focus on.

use ganbaru_pomodoro::{
    FocusActivitySegment, FocusActivityState, FocusDeviceActivity, FocusMode,
    focus_read_other_device_activity,
};
use sqlx::SqlitePool;

use crate::runtime::{FocusControlStatus, OutgoingControl};

/// A fresh Focus activity row of another enrolled device, named from the enrolled-device records.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FocusOtherDeviceActivity {
    pub device: ganbaru_sync::DeviceRef,
    pub state: FocusActivityState,
    pub occurrence_id: Option<String>,
    pub event_title: Option<String>,
    pub phase_started_at_ms: Option<i64>,
    pub phase_ends_at_ms: Option<i64>,
    pub expires_at_ms: i64,
    pub updated_at_ms: i64,
    pub run_id: Option<String>,
    pub segment: Option<FocusActivitySegment>,
    /// The mode of the open run, when the device publishes companion facts and so answers requests.
    pub mode: Option<FocusMode>,
    /// Whether the application of the device quit with the run open. The run then answers no
    /// request, and this device continues it.
    pub released: bool,
    /// The last request of this device for that run, while it matters.
    pub control: Option<FocusControlStatus>,
}

/// Names each activity row with the device `devices` knows it as, and adds what the request in
/// `control` came to.
fn name_activity(
    rows: Vec<FocusDeviceActivity>,
    devices: &ganbaru_sync::DeviceNames,
    control: &OutgoingControl,
    now_ms: i64,
) -> Vec<FocusOtherDeviceActivity> {
    rows.into_iter()
        .map(|row| FocusOtherDeviceActivity {
            control: control.status_for(&row, now_ms),
            mode: row.companion.as_ref().map(|companion| companion.mode),
            released: row
                .companion
                .as_ref()
                .is_some_and(|companion| companion.released),
            device: devices.describe(&row.device_id),
            state: row.state,
            occurrence_id: row.occurrence_id,
            event_title: row.event_title,
            phase_started_at_ms: row.phase_started_at_ms,
            phase_ends_at_ms: row.phase_ends_at_ms,
            expires_at_ms: row.expires_at_ms,
            updated_at_ms: row.updated_at_ms,
            run_id: row.run_id,
            segment: row.segment,
        })
        .collect()
}

/// The fresh activity rows of the devices other than `local_device_id`, newest first, each named
/// as `devices` knows it. `control` is the request this device made last.
pub async fn other_device_activity(
    pool: &SqlitePool,
    local_device_id: &str,
    now_ms: i64,
    devices: &ganbaru_sync::DeviceNames,
    control: &OutgoingControl,
) -> Result<Vec<FocusOtherDeviceActivity>, String> {
    let mut connection = pool
        .acquire()
        .await
        .map_err(|error| format!("Open the vault to read Focus activity: {error}"))?;
    let rows = focus_read_other_device_activity(&mut connection, local_device_id, now_ms)
        .await
        .map_err(|error| error.message)?;
    Ok(name_activity(rows, devices, control, now_ms))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ganbaru_pomodoro::{FocusActivityPause, FocusPhase, FocusSegmentStatus};
    use std::collections::HashMap;

    #[test]
    fn device_activity_names_devices_and_matches_the_frontend_shape() {
        let devices = ganbaru_sync::DeviceNames::new(
            "local",
            HashMap::from([("laptop".to_string(), "Laptop".to_string())]),
        );
        let row = |device_id: &str| FocusDeviceActivity {
            device_id: device_id.to_string(),
            state: FocusActivityState::ShortBreak,
            occurrence_id: Some("occurrence".to_string()),
            event_title: Some("Write".to_string()),
            phase_started_at_ms: Some(1_000),
            phase_ends_at_ms: Some(2_000),
            expires_at_ms: 3_000,
            updated_at_ms: 1_500,
            run_id: Some("run".to_string()),
            companion: None,
            segment: Some(FocusActivitySegment {
                id: "segment".to_string(),
                event_date: "2027-01-05".to_string(),
                rhythm_position: 2,
                phase: FocusPhase::ShortBreak,
                status: FocusSegmentStatus::Active,
                planned_start_ms: 1_000,
                planned_end_ms: 2_000,
                actual_start_ms: 1_000,
                actual_end_ms: None,
                chosen_duration_ms: 900,
                pauses: vec![FocusActivityPause {
                    started_at_ms: 1_100,
                    ended_at_ms: Some(1_200),
                    reason: "manual".to_string(),
                }],
            }),
        };
        let named = name_activity(
            vec![row("laptop"), row("phone")],
            &devices,
            &OutgoingControl::Idle,
            1_500,
        );
        assert_eq!(
            serde_json::to_value(&named[0]).unwrap(),
            serde_json::json!({
                "device": { "deviceId": "laptop", "deviceLabel": "Laptop", "ownDevice": false },
                "state": "short_break",
                "occurrenceId": "occurrence",
                "eventTitle": "Write",
                "phaseStartedAtMs": 1_000,
                "phaseEndsAtMs": 2_000,
                "expiresAtMs": 3_000,
                "updatedAtMs": 1_500,
                "runId": "run",
                "segment": {
                    "id": "segment",
                    "eventDate": "2027-01-05",
                    "rhythmPosition": 2,
                    "phase": "short_break",
                    "status": "active",
                    "plannedStartMs": 1_000,
                    "plannedEndMs": 2_000,
                    "actualStartMs": 1_000,
                    "actualEndMs": null,
                    "chosenDurationMs": 900,
                    "pauses": [{ "startedAtMs": 1_100, "endedAtMs": 1_200, "reason": "manual" }],
                },
                "mode": null,
                "released": false,
                "control": null,
            })
        );
        assert_eq!(named[1].device.device_label, None);
        assert!(!named[1].device.own_device);
    }
}
