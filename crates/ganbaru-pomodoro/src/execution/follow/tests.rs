use serde_json::{Value, json};

use super::*;
use crate::execution::{FOCUS_ACTIVITY_PAUSED_GRACE_MS, FOCUS_ACTIVITY_RUNNING_GRACE_MS};

const MINUTE: i64 = 60_000;
const START: i64 = 1_900_000_000_000;
const PHASE_END: i64 = START + 25 * MINUTE;
const EVENT_END: i64 = START + 120 * MINUTE;

/// A published focus phase of 25 minutes, with a break of `next_minutes` announced after it.
fn focusing(next_minutes: Option<i64>) -> FocusDeviceActivity {
    activity(json!({
        "version": 1,
        "mode": "running",
        "remainingMs": 25 * MINUTE,
        "totalMs": 25 * MINUTE,
        "eventEndsAtMs": EVENT_END,
        "stateChangedAtMs": START,
        "next": next_minutes
            .map(|minutes| json!({ "phase": "short_break", "durationMs": minutes * MINUTE })),
    }))
}

fn activity(companion: Value) -> FocusDeviceActivity {
    serde_json::from_value(json!({
        "deviceId": "desktop",
        "state": "focus",
        "runId": "run",
        "occurrenceId": "event::2030-03-17",
        "eventTitle": "Study",
        "phaseStartedAtMs": START,
        "phaseEndsAtMs": PHASE_END,
        "expiresAtMs": PHASE_END + FOCUS_ACTIVITY_RUNNING_GRACE_MS,
        "updatedAtMs": START,
        "segment": {
            "id": "segment",
            "eventDate": "2030-03-17",
            "rhythmPosition": 1,
            "phase": "focus",
            "status": "active",
            "plannedStartMs": START,
            "plannedEndMs": PHASE_END,
            "actualStartMs": START,
            "actualEndMs": null,
            "chosenDurationMs": 25 * MINUTE,
            "pauses": [],
        },
        "companion": companion,
    }))
    .expect("activity fixture")
}

fn waiting(mode: FocusMode) -> FocusDeviceActivity {
    let mut activity = focusing(None);
    activity.phase_ends_at_ms = None;
    activity.expires_at_ms = START + 5 * MINUTE + FOCUS_ACTIVITY_PAUSED_GRACE_MS;
    let companion = activity.companion.as_mut().expect("companion");
    companion.mode = mode;
    companion.remaining_ms = 20 * MINUTE;
    activity
}

#[test]
fn a_running_phase_holds_until_its_planned_end() {
    let followed = focus_followed_run(&[focusing(None)], START + MINUTE).expect("followed");
    assert_eq!(followed.event_id, "event");
    assert_eq!(followed.phase, FocusPhase::Focus);
    assert_eq!(followed.phase_ends_at_ms, PHASE_END);
    assert_eq!(followed.valid_until_ms, PHASE_END);
    assert_eq!(followed.paused_remaining_ms, None);
    assert!(!followed.projected);
    assert_eq!(followed.announced_next, None);
    assert_eq!(followed.run_ends_at_ms, EVENT_END);
    assert_eq!(focus_followed_run(&[focusing(None)], PHASE_END), None);
}

#[test]
fn an_announced_break_continues_the_run_for_its_length_only() {
    let activities = [focusing(Some(5))];
    let published = focus_followed_run(&activities, START + MINUTE).expect("followed");
    assert_eq!(
        published.announced_next,
        Some(FocusCompanionNext {
            phase: FocusPhase::ShortBreak,
            duration_ms: 5 * MINUTE,
        })
    );
    let followed = focus_followed_run(&activities, PHASE_END).expect("followed");
    assert_eq!(followed.phase, FocusPhase::ShortBreak);
    assert_eq!(followed.phase_id, "segment:next");
    assert_eq!(followed.phase_started_at_ms, PHASE_END);
    assert_eq!(followed.phase_ends_at_ms, PHASE_END + 5 * MINUTE);
    assert_eq!(followed.total_ms, 5 * MINUTE);
    assert!(followed.projected);
    assert_eq!(followed.announced_next, None);
    assert_eq!(
        focus_followed_run(&activities, PHASE_END + 5 * MINUTE),
        None
    );
}

#[test]
fn a_long_announced_break_ends_with_the_freshness_of_the_row() {
    let followed = focus_followed_run(&[focusing(Some(30))], PHASE_END).expect("followed");
    assert_eq!(followed.phase_ends_at_ms, PHASE_END + 30 * MINUTE);
    assert_eq!(
        followed.valid_until_ms,
        PHASE_END + FOCUS_ACTIVITY_RUNNING_GRACE_MS
    );
}

#[test]
fn an_announced_break_never_passes_the_end_of_the_event() {
    let mut activity = focusing(Some(5));
    activity
        .companion
        .as_mut()
        .expect("companion")
        .event_ends_at_ms = PHASE_END + 2 * MINUTE;
    let followed = focus_followed_run(std::slice::from_ref(&activity), PHASE_END).expect("break");
    assert_eq!(followed.phase_ends_at_ms, PHASE_END + 2 * MINUTE);
    activity
        .companion
        .as_mut()
        .expect("companion")
        .event_ends_at_ms = PHASE_END;
    assert_eq!(focus_followed_run(&[activity], PHASE_END), None);
}

#[test]
fn a_pause_keeps_its_remaining_time_until_the_row_expires() {
    for mode in [
        FocusMode::ManualPause,
        FocusMode::IdlePause,
        FocusMode::Suspended,
    ] {
        let activities = [waiting(mode)];
        let followed = focus_followed_run(&activities, START + 10 * MINUTE).expect("followed");
        assert_eq!(followed.mode, mode);
        assert_eq!(followed.paused_remaining_ms, Some(20 * MINUTE));
        assert_eq!(followed.valid_until_ms, activities[0].expires_at_ms);
        assert_eq!(
            focus_followed_run(&activities, activities[0].expires_at_ms),
            None
        );
    }
}

#[test]
fn a_finished_break_that_waits_is_followed_with_its_closed_phase() {
    let mut activity = waiting(FocusMode::ReturnWait);
    let segment = activity.segment.as_mut().expect("segment");
    segment.phase = FocusPhase::ShortBreak;
    segment.status = FocusSegmentStatus::Completed;
    let followed = focus_followed_run(&[activity], START + 10 * MINUTE).expect("followed");
    assert_eq!(followed.mode, FocusMode::ReturnWait);
    assert_eq!(followed.phase, FocusPhase::ShortBreak);
}

#[test]
fn a_failed_or_closed_run_or_one_without_facts_is_not_followed() {
    assert_eq!(
        focus_followed_run(&[waiting(FocusMode::IdleFailed)], START + MINUTE),
        None
    );
    let mut closed = focusing(None);
    closed.segment.as_mut().expect("segment").status = FocusSegmentStatus::Interrupted;
    assert_eq!(focus_followed_run(&[closed], START + MINUTE), None);
    let mut unreadable = focusing(None);
    unreadable.companion = None;
    let mut readable = focusing(None);
    readable.device_id = "older".into();
    let followed =
        focus_followed_run(&[unreadable, readable], START + MINUTE).expect("the readable row");
    assert_eq!(followed.device_id, "older");
}
