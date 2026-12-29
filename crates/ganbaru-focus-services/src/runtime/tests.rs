use super::*;
use ganbaru_pomodoro::FocusModeState;

fn snapshot() -> FocusExecutionSnapshot {
    serde_json::from_value(serde_json::json!({
        "revision": 10, "observedAtMs": 1000, "mode": "running",
        "run": {"id": "run", "occurrenceId": "event::2026-10-03", "eventDate": "2026-10-03",
            "startedAtMs": 1000, "plannedStartMs": 1000, "plannedEndMs": 100000,
            "inheritedFocusMs": 0, "inheritedPhaseMs": 0,
            "configuration": {"rhythm": {"kind": "count", "focusDurationMinutes": 25,
                "shortBreakMinutes": 5, "longBreakMinutes": 15, "longBreakAfterFocusCount": 4},
                "rhythmSource": "custom"}},
        "segment": {"id": "segment", "runId": "run", "eventDate": "2026-10-03",
            "phase": "focus", "rhythmPosition": 1, "plannedStartMs": 1000,
            "plannedEndMs": 100000, "actualStartMs": 1000, "chosenDurationMs": 99000,
            "status": "active", "pauses": []},
        "changedSegments": [], "remainingMs": 99000, "elapsedMs": 0,
        "completedFocusCount": 0, "skipNextBreak": false, "focusExtensionUsed": false,
        "breakExtensionMs": 0, "automaticAdmissionSuppressed": false,
        "pausedPromptsDismissed": false, "activitySourceUnavailable": false
    }))
    .unwrap()
}

fn context() -> FocusNativeContext {
    FocusNativeContext {
        vault_id: "vault".into(),
        vault_generation: 3,
        revision: 10,
        mode: FocusMode::Running,
        phase: Some(FocusPhase::Focus),
        run_id: Some("run".into()),
        segment_id: Some("segment".into()),
        idle_detected_at_ms: None,
    }
}

#[test]
fn native_tray_publication_requires_its_exact_snapshot_but_clicks_survive_heartbeats() {
    let context = context();
    let mut snapshot = snapshot();
    assert!(context.matches_snapshot(3, &snapshot));
    snapshot.revision += 1;
    snapshot.observed_at_ms += 1000;
    snapshot.remaining_ms -= 1000;
    assert!(!context.matches_snapshot(3, &snapshot));
    assert!(context.matches_phase(3, &snapshot));
}

#[test]
fn native_displayed_controls_reject_changed_run_segment_phase_mode_and_idle_episode() {
    let context = context();
    let snapshot = snapshot();
    assert!(!context.matches_phase(4, &snapshot));
    let mut changed = snapshot.clone();
    changed.run.as_mut().unwrap().id = "new-run".into();
    assert!(!context.matches_phase(3, &changed));
    changed = snapshot.clone();
    changed.segment.as_mut().unwrap().id = "new-segment".into();
    assert!(!context.matches_phase(3, &changed));
    changed = snapshot.clone();
    changed.segment.as_mut().unwrap().phase = FocusPhase::ShortBreak;
    assert!(!context.matches_phase(3, &changed));
    changed = snapshot.clone();
    changed.mode = FocusModeState::ManualPause {
        paused_prompts_dismissed: false,
    };
    assert!(!context.matches_phase(3, &changed));
    let idle_pause = |idle_detected_at_ms| FocusModeState::IdlePause {
        idle_started_at_ms: 1000,
        idle_detected_at_ms,
        idle_overlay_visible_at_ms: None,
        paused_prompts_dismissed: false,
    };
    let idle_context = FocusNativeContext {
        mode: FocusMode::IdlePause,
        idle_detected_at_ms: Some(1500),
        ..context
    };
    changed = snapshot;
    changed.mode = idle_pause(1500);
    assert!(idle_context.matches_phase(3, &changed));
    changed.mode = idle_pause(2000);
    assert!(!idle_context.matches_phase(3, &changed));
}

#[test]
fn vault_access_is_frozen_until_attached_and_only_resuming_carries_a_revision() {
    assert!(!VaultAttachment::Attached.is_frozen());
    assert!(VaultAttachment::Frozen.is_frozen());
    assert!(VaultAttachment::Resuming { revision: 7 }.is_frozen());
    assert_eq!(VaultAttachment::Attached.resume_revision(), None);
    assert_eq!(VaultAttachment::Frozen.resume_revision(), None);
    assert_eq!(
        VaultAttachment::Resuming { revision: 7 }.resume_revision(),
        Some(7)
    );
}

#[test]
fn activity_probes_run_only_while_automatic_admission_is_open() {
    let mut stopped = snapshot();
    stopped.mode = FocusModeState::Stopped;
    let run = stopped.run.take().unwrap();
    let commitment = ganbaru_pomodoro::FocusCommitment {
        event_id: "event".into(),
        occurrence_id: run.occurrence_id.clone(),
        event_date: run.event_date.clone(),
        title: None,
        start_ms: 1000,
        end_ms: 100_000,
        configuration: run.configuration.clone(),
        calendar_revision: "revision".into(),
    };
    assert!(!execution::admission_open(None, &stopped));
    assert!(execution::admission_open(Some(&commitment), &stopped));
    stopped.automatic_admission_suppressed = true;
    assert!(!execution::admission_open(Some(&commitment), &stopped));
    stopped.automatic_admission_suppressed = false;
    stopped.dismissed_occurrence_id = Some(run.occurrence_id.clone());
    assert!(!execution::admission_open(Some(&commitment), &stopped));
    stopped.dismissed_occurrence_id = Some("event::2026-10-02".into());
    assert!(execution::admission_open(Some(&commitment), &stopped));
}

#[test]
fn a_window_stays_open_only_for_another_mode_of_its_own_phase() {
    let running_break = FocusNativeContext {
        phase: Some(FocusPhase::ShortBreak),
        ..context()
    };
    let waiting = FocusNativeContext {
        revision: 11,
        mode: FocusMode::ReturnWait,
        ..running_break.clone()
    };
    assert!(running_break.continues_into(&waiting));

    let other_segment = FocusNativeContext {
        segment_id: Some("next".into()),
        ..waiting.clone()
    };
    let other_run = FocusNativeContext {
        run_id: Some("other".into()),
        ..waiting.clone()
    };
    let other_vault = FocusNativeContext {
        vault_generation: 4,
        ..waiting.clone()
    };
    let other_idle = FocusNativeContext {
        idle_detected_at_ms: Some(5),
        ..waiting.clone()
    };
    for next in [other_segment, other_run, other_vault, other_idle] {
        assert!(!running_break.continues_into(&next));
    }
    let closed = FocusNativeContext {
        run_id: None,
        segment_id: None,
        ..context()
    };
    assert!(!closed.continues_into(&closed));
}
