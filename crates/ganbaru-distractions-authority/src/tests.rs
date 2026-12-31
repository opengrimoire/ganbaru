use super::*;
use serde_json::json;

/// A named edit that turns a valid state file into a malformed one.
type StateFileMutation = (&'static str, fn(&mut Value));

fn active(phase: BlockingPhase, pause_reason: Option<PauseReason>) -> RuntimeAuthority {
    RuntimeAuthority::Active(ActivePhase {
        phase,
        clock: match pause_reason {
            None => PhaseClock::Running { ends_at_ms: 60_000 },
            Some(reason) => PhaseClock::Paused {
                reason,
                remaining_ms: 60_000,
            },
        },
        run_id: "run-1".into(),
        occurrence_id: None,
        total_ms: 1_500_000,
    })
}

/// A phase that ended while its run waits for the user.
fn ended(phase: BlockingPhase) -> RuntimeAuthority {
    RuntimeAuthority::Active(ActivePhase {
        phase,
        clock: PhaseClock::Ended {},
        run_id: "run-1".into(),
        occurrence_id: None,
        total_ms: 1_500_000,
    })
}

/// Every representable authority: inactive, and each phase running, paused for each reason, or
/// ended.
fn every_authority() -> Vec<RuntimeAuthority> {
    let mut states = vec![RuntimeAuthority::Inactive {}];
    for phase in BlockingPhase::ALL {
        states.push(active(phase, None));
        states.push(ended(phase));
        for reason in PauseReason::ALL {
            states.push(active(phase, Some(reason)));
        }
    }
    states
}

fn every_setting() -> Vec<PhaseBlockingSettings> {
    (0..16_u8)
        .map(|bits| PhaseBlockingSettings {
            block_during_focus: bits & 1 != 0,
            block_during_short_breaks: bits & 2 != 0,
            block_during_long_breaks: bits & 4 != 0,
            pause_during_focus_pause: bits & 8 != 0,
        })
        .collect()
}

fn valid_file() -> Value {
    json!({
        "authority": {
            "status": "active",
            "phase": "focus",
            "clock": { "status": "running", "endsAtMs": 60_000 },
            "runId": "run-1",
            "occurrenceId": null,
            "totalMs": 1_500_000
        },
        "updatedAt": "2026-05-26T00:00:00.000Z",
        "validUntilMs": 1_000
    })
}

#[test]
fn enforcement_covers_every_state_and_setting_combination() {
    let states = every_authority();
    let settings = every_setting();
    assert_eq!(states.len(), 16);
    assert_eq!(settings.len(), 16);
    for state in &states {
        for setting in &settings {
            let expected = match state {
                RuntimeAuthority::Inactive {} => false,
                RuntimeAuthority::Active(active) => {
                    let phase_setting = match active.phase {
                        BlockingPhase::Focus => setting.block_during_focus,
                        BlockingPhase::ShortBreak => setting.block_during_short_breaks,
                        BlockingPhase::LongBreak => setting.block_during_long_breaks,
                    };
                    match active.pause_reason() {
                        None | Some(PauseReason::Idle | PauseReason::Suspend) => phase_setting,
                        Some(PauseReason::Manual) => {
                            phase_setting && !setting.pause_during_focus_pause
                        }
                    }
                }
            };
            assert_eq!(
                state.enforces_blocking(*setting),
                expected,
                "{state:?} with {setting:?}"
            );
        }
    }
}

#[test]
fn strict_pauses_keep_blocking_and_manual_pause_respects_the_setting() {
    let defaults = PhaseBlockingSettings::default();
    assert!(active(BlockingPhase::Focus, None).enforces_blocking(defaults));
    assert!(active(BlockingPhase::Focus, Some(PauseReason::Idle)).enforces_blocking(defaults));
    assert!(active(BlockingPhase::Focus, Some(PauseReason::Suspend)).enforces_blocking(defaults));
    assert!(!active(BlockingPhase::Focus, Some(PauseReason::Manual)).enforces_blocking(defaults));
    let keep_blocking_on_pause = PhaseBlockingSettings {
        pause_during_focus_pause: false,
        ..defaults
    };
    assert!(
        active(BlockingPhase::Focus, Some(PauseReason::Manual))
            .enforces_blocking(keep_blocking_on_pause)
    );
    assert!(!RuntimeAuthority::Inactive {}.enforces_blocking(defaults));
    for phase in BlockingPhase::ALL {
        assert!(ended(phase).enforces_blocking(keep_blocking_on_pause));
        assert!(ended(phase).enforces_blocking(defaults));
    }
    let breaks_open = PhaseBlockingSettings {
        block_during_short_breaks: false,
        ..defaults
    };
    assert!(!ended(BlockingPhase::ShortBreak).enforces_blocking(breaks_open));
    assert!(ended(BlockingPhase::Focus).enforces_blocking(breaks_open));
}

#[test]
fn settings_default_on_when_missing_or_not_boolean() {
    assert_eq!(
        PhaseBlockingSettings::from_rules(&json!({})),
        PhaseBlockingSettings::default()
    );
    assert_eq!(
        PhaseBlockingSettings::from_rules(&json!({ "blockDuringFocus": "no" })),
        PhaseBlockingSettings::default()
    );
    assert_eq!(
        PhaseBlockingSettings::from_rules(&json!({
            "blockDuringFocus": false,
            "blockDuringShortBreaks": true,
            "blockDuringLongBreaks": false,
            "pauseDuringFocusPause": false
        })),
        PhaseBlockingSettings {
            block_during_focus: false,
            block_during_short_breaks: true,
            block_during_long_breaks: false,
            pause_during_focus_pause: false,
        }
    );
}

#[test]
fn block_event_phase_names_the_phase_or_the_pause() {
    assert_eq!(RuntimeAuthority::Inactive {}.block_event_phase(), None);
    for phase in BlockingPhase::ALL {
        assert_eq!(
            active(phase, None).block_event_phase(),
            Some(phase.as_str())
        );
    }
    assert_eq!(
        active(BlockingPhase::LongBreak, Some(PauseReason::Manual)).block_event_phase(),
        Some("manual_pause")
    );
    assert_eq!(
        active(BlockingPhase::Focus, Some(PauseReason::Idle)).block_event_phase(),
        Some("idle_pause")
    );
    assert_eq!(
        active(BlockingPhase::Focus, Some(PauseReason::Suspend)).block_event_phase(),
        Some("suspend_pause")
    );
    assert_eq!(
        ended(BlockingPhase::ShortBreak).block_event_phase(),
        Some("short_break")
    );
}

#[test]
fn every_state_round_trips_through_the_file_format() {
    for authority in every_authority() {
        let state = DistractionsRuntimeState {
            authority,
            updated_at: "2026-05-26T00:00:00.000Z".into(),
            valid_until_ms: 1_000,
        };
        let encoded = serde_json::to_string(&state).unwrap();
        assert_eq!(DistractionsRuntimeState::parse(&encoded).unwrap(), state);
    }
    let inactive = json!({
        "authority": { "status": "inactive" },
        "updatedAt": "2026-05-26T00:00:00.000Z",
        "validUntilMs": 0
    });
    assert_eq!(
        DistractionsRuntimeState::parse(&inactive.to_string())
            .unwrap()
            .authority,
        RuntimeAuthority::Inactive {}
    );
    assert!(DistractionsRuntimeState::parse(&valid_file().to_string()).is_ok());
}

#[test]
fn rejects_malformed_state_files() {
    let mutations: [StateFileMutation; 19] = [
        ("ended clock with a time", |file| {
            file["authority"]["clock"] = json!({ "status": "ended", "remainingMs": 1 })
        }),
        ("unknown status", |file| {
            file["authority"]["status"] = json!("running")
        }),
        ("unknown phase", |file| {
            file["authority"]["phase"] = json!("inactive")
        }),
        (
            "unknown pause reason",
            |file| {
                file["authority"]["clock"] =
                    json!({ "status": "paused", "reason": "network", "remainingMs": 1 })
            },
        ),
        ("paused clock without a reason", |file| {
            file["authority"]["clock"] = json!({ "status": "paused", "remainingMs": 1 })
        }),
        ("missing occurrence", |file| {
            file["authority"]
                .as_object_mut()
                .unwrap()
                .remove("occurrenceId");
        }),
        ("missing run id", |file| {
            file["authority"].as_object_mut().unwrap().remove("runId");
        }),
        ("empty run id", |file| {
            file["authority"]["runId"] = json!(" ")
        }),
        ("missing clock", |file| {
            file["authority"].as_object_mut().unwrap().remove("clock");
        }),
        ("running clock without an end", |file| {
            file["authority"]["clock"] = json!({ "status": "running" })
        }),
        ("negative end", |file| {
            file["authority"]["clock"]["endsAtMs"] = json!(-1)
        }),
        (
            "negative remaining time",
            |file| {
                file["authority"]["clock"] =
                    json!({ "status": "paused", "reason": "manual", "remainingMs": -1 })
            },
        ),
        ("running clock with a pause reason", |file| {
            file["authority"]["clock"]["reason"] = json!("manual")
        }),
        ("unknown phase field", |file| {
            file["authority"]["paused"] = json!(true)
        }),
        ("phase data on an inactive state", |file| {
            file["authority"]["status"] = json!("inactive")
        }),
        ("missing validity", |file| {
            file.as_object_mut().unwrap().remove("validUntilMs");
        }),
        ("negative validity", |file| file["validUntilMs"] = json!(-1)),
        ("empty update time", |file| file["updatedAt"] = json!("")),
        ("unknown top-level field", |file| {
            file["active"] = json!(true)
        }),
    ];
    for (label, mutate) in mutations {
        let mut file = valid_file();
        mutate(&mut file);
        assert!(
            DistractionsRuntimeState::parse(&file.to_string()).is_err(),
            "{label} must be rejected"
        );
    }
}

#[test]
fn validity_ends_at_the_deadline_or_when_a_running_phase_elapses() {
    let running = DistractionsRuntimeState {
        authority: active(BlockingPhase::Focus, None),
        updated_at: "2026-05-26T00:00:00.000Z".into(),
        valid_until_ms: 100_000,
    };
    assert!(!running.validity_expired(59_999));
    assert!(running.validity_expired(60_000));
    let paused = DistractionsRuntimeState {
        authority: active(BlockingPhase::Focus, Some(PauseReason::Manual)),
        ..running.clone()
    };
    assert!(!paused.validity_expired(99_999));
    assert!(paused.validity_expired(100_000));
    let inactive = DistractionsRuntimeState {
        authority: RuntimeAuthority::Inactive {},
        ..running
    };
    assert!(!inactive.validity_expired(99_999));
    assert!(inactive.validity_expired(100_000));
    let waiting = DistractionsRuntimeState {
        authority: ended(BlockingPhase::ShortBreak),
        updated_at: "2026-05-26T00:00:00.000Z".into(),
        valid_until_ms: 100_000,
    };
    assert!(!waiting.validity_expired(99_999));
    assert!(waiting.validity_expired(100_000));
}

#[test]
fn a_running_clock_counts_to_its_end_and_a_paused_one_holds() {
    let running = PhaseClock::Running { ends_at_ms: 60_000 };
    assert_eq!(running.remaining_ms_at(1_500), 58_500);
    assert_eq!(running.remaining_ms_at(70_000), 0);
    let paused = PhaseClock::Paused {
        reason: PauseReason::Manual,
        remaining_ms: 42_000,
    };
    assert_eq!(paused.remaining_ms_at(1_500), 42_000);
    assert_eq!(paused.remaining_ms_at(70_000), 42_000);
    assert_eq!(PhaseClock::Ended {}.remaining_ms_at(1_500), 0);
}

#[test]
fn spool_reset_stamps_the_current_schema_version() {
    let stamp = format!("PRAGMA user_version = {};", spool::SPOOL_SCHEMA_VERSION);
    assert!(spool::SPOOL_RESET_SQL.trim_end().ends_with(&stamp));
}
