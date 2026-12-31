use super::*;
use ganbaru_pomodoro::{FocusModeState, FocusSegmentStatus};
use serde_json::{Value, json};

fn copy() -> FocusNotificationCopy {
    serde_json::from_value(json!({
        "channelName": "Focus", "channelDescription": "Progress",
        "alertsChannelName": "Alerts", "alertsChannelDescription": "Phase alerts",
        "focusTitle": "Focus", "shortBreakTitle": "Short break", "longBreakTitle": "Long break",
        "pausedText": "Paused", "resumeLabel": "Resume focus", "returnLabel": "Back to focus",
        "focusCompleteTitle": "Focus complete",
        "breakCompleteTitle": "Return", "sessionCompleteText": "Open the app to continue",
        "pausedReminderTitle": "Focus session is paused",
        "pausedReminderBody": "Still paused", "dismissPromptsLabel": "Stop asking"
    }))
    .unwrap()
}

fn snapshot(mode: FocusMode) -> FocusExecutionSnapshot {
    serde_json::from_value(json!({
        "revision": 1, "observedAtMs": 100_000, "mode": mode,
        "run": {
            "id": "run", "eventId": "event", "occurrenceId": "event::2026-10-03",
            "eventDate": "2026-10-03", "title": "Work", "startedAtMs": 100_000,
            "plannedStartMs": 100_000, "plannedEndMs": 500_000, "endedAtMs": null,
            "inheritedFocusMs": 0, "inheritedPhaseMs": 0,
            "configuration": {"rhythm": {"kind": "count", "focusDurationMinutes": 2,
                "shortBreakMinutes": 1, "longBreakMinutes": 2, "longBreakAfterFocusCount": 2},
                "rhythmSource": "custom", "presetKey": null, "idleTimeoutMinutes": null}
        },
        "segment": {"id": "phase", "runId": "run", "eventId": "event", "eventDate": "2026-10-03",
            "phase": "focus", "rhythmPosition": 1, "plannedStartMs": 100_000,
            "plannedEndMs": 220_000, "actualStartMs": 100_000, "actualEndMs": null,
            "chosenDurationMs": 120_000, "status": "active", "endReason": null, "pauses": []},
        "changedSegments": [], "phaseDeadlineMs": 220_000, "remainingMs": 120_000,
        "elapsedMs": 0, "completedFocusCount": 0, "skipNextBreak": false,
        "focusExtensionUsed": false, "breakExtensionMs": 0, "dismissedOccurrenceId": null,
        "automaticAdmissionSuppressed": false, "pausedPromptsDismissed": false,
        "idleStartedAtMs": 100_000, "idleDetectedAtMs": 100_000, "focusFailedAtMs": 100_000,
        "suspendStartedAtMs": 100_000, "suspendReturnedAtMs": 100_000, "returnStartedAtMs": 100_000,
        "activitySourceUnavailable": false, "effectiveIdleTimeoutMinutes": null
    }))
    .unwrap()
}

fn encoded(snapshot: &FocusExecutionSnapshot, now: i64) -> Option<Value> {
    encoded_with(snapshot, now, false)
}

fn encoded_with(
    snapshot: &FocusExecutionSnapshot,
    now: i64,
    pause_lifts_blocking: bool,
) -> Option<Value> {
    accepted_notification(snapshot, now, copy(), pause_lifts_blocking)
        .unwrap()
        .map(|value| serde_json::to_value(value).unwrap())
}

#[test]
fn android_publishes_the_accepted_phase_with_a_latency_adjusted_deadline() {
    let notification = encoded(&snapshot(FocusMode::Running), 100_001).unwrap();
    assert_eq!(notification["phases"].as_array().unwrap().len(), 2);
    assert_eq!(notification["phases"][0]["id"], "phase");
    assert_eq!(notification["phases"][0]["endsAtEpochMs"], 220_000);
    assert_eq!(notification["remainingSeconds"], 120);
    assert_eq!(notification["totalSeconds"], 120);
    assert_eq!(notification["generatedAtEpochMs"], 100_001);
    assert_eq!(notification["isResumable"], false);
    assert_eq!(notification["pauseLiftsBlocking"], false);
    let later = encoded(&snapshot(FocusMode::Running), 101_001).unwrap();
    assert_eq!(later["remainingSeconds"], 119);
    assert!(encoded(&snapshot(FocusMode::Running), 220_000).is_none());
    let configuration: Value =
        serde_json::from_str(notification["configJson"].as_str().unwrap()).unwrap();
    assert_eq!(configuration["rhythm"]["focusDurationMinutes"], 2);
}

#[test]
fn a_running_focus_phase_announces_the_break_that_starts_without_the_user() {
    let notification = encoded(&snapshot(FocusMode::Running), 100_001).unwrap();
    assert_eq!(
        notification["phases"][1],
        json!({
            "id": "phase:next", "phase": "short_break", "rhythmPosition": 1,
            "startsAtEpochMs": 220_000, "endsAtEpochMs": 280_000
        })
    );

    let mut near_the_end = snapshot(FocusMode::Running);
    near_the_end.run.as_mut().unwrap().planned_end_ms = 250_000;
    let clipped = encoded(&near_the_end, 100_001).unwrap();
    assert_eq!(clipped["phases"][1]["endsAtEpochMs"], 250_000);
    near_the_end.run.as_mut().unwrap().planned_end_ms = 220_000;
    let last = encoded(&near_the_end, 100_001).unwrap();
    assert_eq!(last["phases"].as_array().unwrap().len(), 1);
}

#[test]
fn only_a_running_focus_phase_with_a_break_ahead_announces_a_phase() {
    let mut skipped = snapshot(FocusMode::Running);
    skipped.skip_next_break = true;
    let mut on_break = snapshot(FocusMode::Running);
    on_break.segment.as_mut().unwrap().phase = FocusPhase::ShortBreak;
    for snapshot in [skipped, on_break, snapshot(FocusMode::ManualPause)] {
        let notification = encoded(&snapshot, 100_001).unwrap();
        assert_eq!(notification["phases"].as_array().unwrap().len(), 1);
        assert_eq!(notification["phases"][0]["id"], "phase");
    }
}

#[test]
fn paused_android_phases_keep_fixed_work_remaining_and_expire_at_the_event_end() {
    for mode in [
        FocusMode::ManualPause,
        FocusMode::IdlePause,
        FocusMode::Suspended,
    ] {
        let snapshot = snapshot(mode);
        let notification = encoded(&snapshot, 300_000).unwrap();
        assert_eq!(notification["isRunning"], false);
        assert_eq!(notification["isResumable"], mode == FocusMode::ManualPause);
        for lifts in [false, true] {
            assert_eq!(
                encoded_with(&snapshot, 300_000, lifts).unwrap()["pauseLiftsBlocking"],
                lifts
            );
        }
        assert_eq!(notification["remainingSeconds"], 120);
        assert_eq!(notification["phases"][0]["endsAtEpochMs"], 500_000);
        assert_eq!(encoded(&snapshot, 499_999).unwrap()["remainingSeconds"], 1);
        assert!(encoded(&snapshot, 500_000).is_none());
    }
}

#[test]
fn waiting_failed_stopped_and_expired_modes_cannot_publish_successor_phases() {
    for mode in [
        FocusMode::ReturnWait,
        FocusMode::IdleFailed,
        FocusMode::Stopped,
        FocusMode::Expired,
    ] {
        assert!(encoded(&snapshot(mode), 100_000).is_none());
    }
    let mut closed = snapshot(FocusMode::Running);
    closed.run.as_mut().unwrap().ended_at_ms = Some(100_001);
    assert!(encoded(&closed, 100_001).is_none());
}

#[test]
fn malformed_accepted_phase_identity_and_future_evidence_are_rejected() {
    let mut snapshot = snapshot(FocusMode::Running);
    snapshot.segment.as_mut().unwrap().run_id = "other-run".into();
    assert!(accepted_notification(&snapshot, 100_000, copy(), false).is_err());
    snapshot.segment.as_mut().unwrap().run_id = "run".into();
    assert!(accepted_notification(&snapshot, 99_999, copy(), false).is_err());
    snapshot.phase_deadline_ms = None;
    assert!(accepted_notification(&snapshot, 100_000, copy(), false).is_err());
}

#[test]
fn android_deadlines_and_unicode_titles_obey_platform_bounds() {
    let mut snapshot = snapshot(FocusMode::Running);
    snapshot.run.as_mut().unwrap().planned_end_ms = 101_500;
    snapshot.run.as_mut().unwrap().title = Some("🦀".repeat(100));
    let notification = encoded(&snapshot, 100_000).unwrap();
    assert_eq!(notification["phases"][0]["endsAtEpochMs"], 101_500);
    assert_eq!(notification["remainingSeconds"], 2);
    assert_eq!(
        notification["eventTitle"]
            .as_str()
            .unwrap()
            .encode_utf16()
            .count(),
        160
    );
    assert!(encoded(&snapshot, 101_500).is_none());
}

#[test]
fn notification_language_rejects_execution_fields_and_overlong_text() {
    let mut value = serde_json::to_value(copy()).unwrap();
    value["runId"] = json!("forged-run");
    assert!(serde_json::from_value::<FocusNotificationCopy>(value).is_err());
    let mut copy = copy();
    copy.focus_title = "🦀".repeat(81);
    assert!(copy.validate().is_err());
    copy.focus_title = " ".into();
    assert!(copy.validate().is_err());
}

#[test]
fn committed_boundaries_prepare_reminders_without_fabricating_an_active_phase() {
    let mut ended = snapshot(FocusMode::ReturnWait);
    ended.revision = 2;
    let phase = ended.segment.as_mut().unwrap();
    phase.actual_end_ms = Some(220_000);
    phase.status = FocusSegmentStatus::Completed;
    phase.end_reason = Some("completed".into());
    let reminder = completion_notification(
        ended.run.as_ref().unwrap(),
        ended.segment.as_ref().unwrap(),
        220_000,
        copy(),
    )
    .unwrap();
    let reminder = serde_json::to_value(reminder).unwrap();
    assert_eq!(reminder["remainingSeconds"], 0);
    assert_eq!(reminder["isRunning"], false);
    assert_eq!(reminder["isResumable"], false);
    assert_eq!(reminder["pauseLiftsBlocking"], false);
    assert_eq!(reminder["phases"][0]["id"], "phase");
    assert_eq!(reminder["phases"][0]["endsAtEpochMs"], 220_000);
    assert_eq!(ended.mode, FocusMode::ReturnWait);
    assert_eq!(
        ended.segment.as_ref().unwrap().status,
        FocusSegmentStatus::Completed
    );
    assert!(
        completion_notification(
            ended.run.as_ref().unwrap(),
            ended.segment.as_ref().unwrap(),
            219_999,
            copy()
        )
        .is_err()
    );
}

#[test]
fn completion_delivery_requires_a_new_close_of_the_previously_published_phase() {
    let previous = PublishedPhase {
        generation: 1,
        revision: 1,
        run_id: Some("run".into()),
        phase_id: Some("phase".into()),
        active: true,
        followed: None,
    };
    let mut ended = snapshot(FocusMode::ReturnWait);
    ended.revision = 2;
    ended.segment.as_mut().unwrap().status = FocusSegmentStatus::Completed;
    ended.segment.as_mut().unwrap().actual_end_ms = Some(220_000);
    assert_eq!(
        newly_closed_phase(Some(&previous), 1, &ended).unwrap().id,
        "phase"
    );
    assert!(newly_closed_phase(None, 1, &ended).is_none());
    assert!(newly_closed_phase(Some(&previous), 2, &ended).is_none());
    ended.segment.as_mut().unwrap().actual_end_ms = Some(100_000);
    assert!(newly_closed_phase(Some(&previous), 1, &ended).is_none());
    ended.segment.as_mut().unwrap().actual_end_ms = Some(220_000);
    ended.revision = 1;
    assert!(newly_closed_phase(Some(&previous), 1, &ended).is_none());
    ended.revision = 2;
    ended.mode = FocusModeState::Stopped;
    assert!(newly_closed_phase(Some(&previous), 1, &ended).is_none());
    ended.mode = FocusModeState::Running;
    let closed = ended.segment.take().unwrap();
    ended.changed_segments.push(closed);
    ended.segment = snapshot(FocusMode::Running).segment;
    ended.segment.as_mut().unwrap().id = "next-phase".into();
    assert_eq!(
        newly_closed_phase(Some(&previous), 1, &ended).unwrap().id,
        "phase"
    );
    ended.run.as_mut().unwrap().id = "other-run".into();
    assert!(newly_closed_phase(Some(&previous), 1, &ended).is_none());
}

fn followed(mode: FocusMode) -> FollowedFocusRun {
    let paused = mode != FocusMode::Running;
    FollowedFocusRun {
        device_id: "desktop".into(),
        run_id: "run".into(),
        event_id: "event".into(),
        event_title: Some(" Work ".into()),
        event_date: "2026-10-03".into(),
        phase_id: "phase".into(),
        rhythm_position: 1,
        phase: FocusPhase::Focus,
        mode,
        phase_started_at_ms: 100_000,
        phase_ends_at_ms: 220_000,
        paused_remaining_ms: paused.then_some(60_000),
        total_ms: 120_000,
        updated_at_ms: 100_000,
        valid_until_ms: 220_000,
        projected: false,
        announced_next: None,
        run_ends_at_ms: 500_000,
        released: false,
    }
}

fn encoded_followed(followed: &FollowedFocusRun, now: i64) -> Option<Value> {
    followed_notification(followed, now, copy(), true)
        .unwrap()
        .map(|value| serde_json::to_value(value).unwrap())
}

#[test]
fn a_followed_phase_counts_down_to_its_planned_end_without_a_rhythm() {
    let notification = encoded_followed(&followed(FocusMode::Running), 130_000).unwrap();
    assert_eq!(notification["eventTitle"], "Work");
    assert_eq!(notification["isRunning"], true);
    assert_eq!(notification["pauseLiftsBlocking"], false);
    assert_eq!(notification["remainingSeconds"], 90);
    assert_eq!(notification["totalSeconds"], 120);
    assert_eq!(notification["configJson"], Value::Null);
    assert_eq!(notification["phases"][0]["endsAtEpochMs"], 220_000);
    assert_eq!(
        encoded_followed(&followed(FocusMode::Running), 220_000),
        None
    );
}

#[test]
fn a_followed_focus_phase_announces_the_break_of_its_device() {
    let mut run = followed(FocusMode::Running);
    run.announced_next = Some(FocusCompanionNext {
        phase: FocusPhase::LongBreak,
        duration_ms: 400_000,
    });
    let notification = encoded_followed(&run, 130_000).unwrap();
    assert_eq!(notification["eventEndsAtEpochMs"], 500_000);
    assert_eq!(
        notification["phases"][1],
        json!({
            "id": "phase:next", "phase": "long_break", "rhythmPosition": 1,
            "startsAtEpochMs": 220_000, "endsAtEpochMs": 500_000
        })
    );

    run.announced_next = Some(FocusCompanionNext {
        phase: FocusPhase::Focus,
        duration_ms: 120_000,
    });
    let focus_next = encoded_followed(&run, 130_000).unwrap();
    assert_eq!(focus_next["phases"].as_array().unwrap().len(), 1);

    let mut paused = followed(FocusMode::ManualPause);
    paused.announced_next = Some(FocusCompanionNext {
        phase: FocusPhase::ShortBreak,
        duration_ms: 60_000,
    });
    let standing = encoded_followed(&paused, 130_000).unwrap();
    assert_eq!(standing["phases"].as_array().unwrap().len(), 1);
    assert_eq!(standing["eventEndsAtEpochMs"], 220_000);
}

#[test]
fn a_followed_phase_of_a_device_with_a_clock_ahead_starts_now() {
    let notification = encoded_followed(&followed(FocusMode::Running), 99_000).unwrap();
    assert_eq!(notification["phases"][0]["startsAtEpochMs"], 99_000);
    assert_eq!(notification["remainingSeconds"], 120);
}

#[test]
fn a_followed_pause_offers_resume_only_when_the_user_paused() {
    let manual = encoded_followed(&followed(FocusMode::ManualPause), 130_000).unwrap();
    assert_eq!(manual["isRunning"], false);
    assert_eq!(manual["isResumable"], true);
    assert_eq!(manual["pauseLiftsBlocking"], true);
    assert_eq!(manual["remainingSeconds"], 60);
    let idle = encoded_followed(&followed(FocusMode::IdlePause), 130_000).unwrap();
    assert_eq!(idle["isResumable"], false);
    assert_eq!(
        encoded_followed(&followed(FocusMode::ReturnWait), 130_000),
        None
    );
}

#[test]
fn only_a_paused_run_that_its_device_left_reminds_the_user() {
    let paused_there = encoded_followed(&followed(FocusMode::ManualPause), 130_000).unwrap();
    assert_eq!(paused_there["remindsPaused"], false);

    let mut left = followed(FocusMode::ManualPause);
    left.released = true;
    let reminding = encoded_followed(&left, 130_000).unwrap();
    assert_eq!(reminding["remindsPaused"], true);
    assert_eq!(reminding["isResumable"], true);

    // A break that its device left keeps counting, and nothing asks for an answer yet.
    let mut running = followed(FocusMode::Running);
    running.released = true;
    assert_eq!(
        encoded_followed(&running, 130_000).unwrap()["remindsPaused"],
        false
    );
    assert_eq!(
        encoded(&snapshot(FocusMode::ManualPause), 130_000).unwrap()["remindsPaused"],
        false
    );
}

#[test]
fn the_return_alert_stays_only_while_an_open_run_waits_for_the_user() {
    let waiting = snapshot(FocusMode::ReturnWait);
    assert!(waits_for_return(&waiting, None, 300_000));
    assert!(!waits_for_return(&waiting, None, 500_000));
    let mut closed = snapshot(FocusMode::ReturnWait);
    closed.run.as_mut().unwrap().ended_at_ms = Some(300_000);
    assert!(!waits_for_return(&closed, None, 300_000));
    for mode in [
        FocusMode::Running,
        FocusMode::ManualPause,
        FocusMode::Stopped,
    ] {
        assert!(!waits_for_return(&snapshot(mode), None, 300_000));
    }

    let stopped = snapshot(FocusMode::Stopped);
    assert!(waits_for_return(
        &stopped,
        Some(&followed(FocusMode::ReturnWait)),
        300_000
    ));
    assert!(!waits_for_return(
        &stopped,
        Some(&followed(FocusMode::ManualPause)),
        300_000
    ));
}
