use super::*;
use crate::PomodoroRunRhythm;

const MINUTE: i64 = 60_000;
const NOW: i64 = 1_900_000_000_000;
const OCCURRENCE: &str = "event::2030-03-17";

/// Four focus phases of 25 minutes with breaks of 5 minutes, and 15 minutes after the fourth.
fn configuration() -> FocusConfiguration {
    FocusConfiguration {
        rhythm: PomodoroRunRhythm::Count {
            focus_duration_minutes: 25,
            short_break_minutes: 5,
            long_break_minutes: 15,
            long_break_after_focus_count: 4,
        },
        rhythm_source: "custom".to_owned(),
        preset_key: None,
        idle_timeout_minutes: None,
    }
}

/// A focus phase of `device_id` with 10 minutes left, running or standing by `mode`.
fn peer(device_id: &str, platform: Option<FocusPlatform>, mode: FocusMode) -> FocusPeerRun {
    FocusPeerRun {
        device_id: device_id.to_owned(),
        run_id: format!("run-{device_id}"),
        occurrence_id: OCCURRENCE.to_owned(),
        platform,
        mode,
        phase: FocusPhase::Focus,
        rhythm_position: 1,
        phase_ends_at_ms: (mode == FocusMode::Running).then_some(NOW + 10 * MINUTE),
        announced_next: None,
        standing_remaining_ms: 10 * MINUTE,
        released: false,
        expires_at_ms: NOW + 20 * MINUTE,
    }
}

fn desktop(mode: FocusMode) -> FocusPeerRun {
    peer("desktop", Some(FocusPlatform::Desktop), mode)
}

fn phone(mode: FocusMode) -> FocusPeerRun {
    peer("phone", Some(FocusPlatform::Android), mode)
}

fn admission(peers: &[FocusPeerRun], platform: FocusPlatform) -> PeerAdmission<'_> {
    peer_admission(peers, OCCURRENCE, platform, NOW)
}

#[test]
fn admission_is_free_without_a_fresh_run_of_the_occurrence() {
    assert_eq!(admission(&[], FocusPlatform::Android), PeerAdmission::Free);

    let mut other = desktop(FocusMode::Running);
    other.occurrence_id = "other::2030-03-17".to_owned();
    assert_eq!(
        admission(&[other], FocusPlatform::Android),
        PeerAdmission::Free
    );

    let mut expired = desktop(FocusMode::Running);
    expired.expires_at_ms = NOW;
    assert_eq!(
        admission(&[expired], FocusPlatform::Android),
        PeerAdmission::Free
    );
}

#[test]
fn a_phone_defers_to_a_desktop_until_that_desktop_sees_no_input() {
    for mode in [
        FocusMode::Running,
        FocusMode::ManualPause,
        FocusMode::ReturnWait,
        FocusMode::Suspended,
    ] {
        assert_eq!(
            admission(&[desktop(mode)], FocusPlatform::Android),
            PeerAdmission::Defer,
            "{mode:?}"
        );
    }
    for mode in [FocusMode::IdlePause, FocusMode::IdleFailed] {
        let peers = [desktop(mode)];
        assert_eq!(
            admission(&peers, FocusPlatform::Android),
            PeerAdmission::TakeOver(&peers[0]),
            "{mode:?}"
        );
    }
}

#[test]
fn a_desktop_takes_over_a_phone_that_runs_or_waits_but_not_one_that_the_user_paused() {
    for mode in [FocusMode::Running, FocusMode::ReturnWait] {
        let peers = [phone(mode)];
        assert_eq!(
            admission(&peers, FocusPlatform::Desktop),
            PeerAdmission::TakeOver(&peers[0]),
            "{mode:?}"
        );
    }
    assert_eq!(
        admission(&[phone(FocusMode::ManualPause)], FocusPlatform::Desktop),
        PeerAdmission::Defer
    );
}

#[test]
fn equal_or_unknown_platforms_keep_a_running_run() {
    assert_eq!(
        admission(&[desktop(FocusMode::Running)], FocusPlatform::Desktop),
        PeerAdmission::Defer
    );
    assert_eq!(
        admission(
            &[peer("old", None, FocusMode::Running)],
            FocusPlatform::Desktop
        ),
        PeerAdmission::Defer
    );
}

#[test]
fn one_run_that_keeps_the_occurrence_is_enough_to_defer() {
    let peers = [desktop(FocusMode::IdlePause), phone(FocusMode::ManualPause)];
    assert_eq!(
        admission(&peers, FocusPlatform::Android),
        PeerAdmission::Defer
    );
}

fn yields(peers: &[FocusPeerRun], mode: FocusMode, platform: FocusPlatform, id: &str) -> bool {
    let local = LocalRun {
        occurrence_id: OCCURRENCE,
        mode,
        released: false,
        platform,
        device_id: id,
    };
    yields_to_peer(peers, local, NOW)
}

#[test]
fn the_phone_yields_to_a_run_that_a_desktop_holds() {
    for mode in [
        FocusMode::Running,
        FocusMode::ManualPause,
        FocusMode::ReturnWait,
    ] {
        assert!(
            yields(
                &[desktop(mode)],
                FocusMode::Running,
                FocusPlatform::Android,
                "phone"
            ),
            "{mode:?}"
        );
        assert!(
            !yields(
                &[phone(mode)],
                FocusMode::Running,
                FocusPlatform::Desktop,
                "desktop"
            ),
            "{mode:?}"
        );
    }
}

#[test]
fn a_run_whose_user_left_yields_to_any_held_run_and_no_run_yields_to_a_left_one() {
    for mode in [
        FocusMode::IdlePause,
        FocusMode::IdleFailed,
        FocusMode::Suspended,
    ] {
        assert!(
            yields(
                &[phone(FocusMode::Running)],
                mode,
                FocusPlatform::Desktop,
                "desktop"
            ),
            "{mode:?}"
        );
        assert!(
            !yields(
                &[desktop(mode)],
                FocusMode::Running,
                FocusPlatform::Android,
                "phone"
            ),
            "{mode:?}"
        );
    }
}

#[test]
fn between_equal_platforms_the_smaller_device_id_keeps_its_run() {
    let peers = [peer("b", Some(FocusPlatform::Desktop), FocusMode::Running)];
    assert!(!yields(
        &peers,
        FocusMode::Running,
        FocusPlatform::Desktop,
        "a"
    ));
    assert!(yields(
        &peers,
        FocusMode::Running,
        FocusPlatform::Desktop,
        "c"
    ));
    let unknown = [peer("b", None, FocusMode::Running)];
    assert!(yields(
        &unknown,
        FocusMode::Running,
        FocusPlatform::Android,
        "c"
    ));
}

#[test]
fn a_run_of_another_occurrence_or_an_expired_row_asks_for_no_yield() {
    let mut other = desktop(FocusMode::Running);
    other.occurrence_id = "other::2030-03-17".to_owned();
    let mut expired = desktop(FocusMode::Running);
    expired.expires_at_ms = NOW;
    assert!(!yields(
        &[other, expired],
        FocusMode::Running,
        FocusPlatform::Android,
        "phone"
    ));
}

fn continued(peer: &FocusPeerRun) -> (FocusPhase, i64, i64, i64) {
    let continuation = peer.continuation(&configuration(), NOW);
    assert_eq!(continuation.run_id.as_deref(), Some(peer.run_id.as_str()));
    assert!(!continuation.awaits_return);
    (
        continuation.phase,
        continuation.position,
        continuation.phase_elapsed_ms,
        continuation.focus_elapsed_ms,
    )
}

/// The break and the rhythm position that a takeover of `peer` waits after.
fn awaited(peer: &FocusPeerRun) -> (FocusPhase, i64) {
    let continuation = peer.continuation(&configuration(), NOW);
    assert_eq!(continuation.run_id.as_deref(), Some(peer.run_id.as_str()));
    assert!(continuation.awaits_return);
    assert_eq!(continuation.phase_elapsed_ms, 0);
    assert_eq!(continuation.focus_elapsed_ms, 0);
    (continuation.phase, continuation.position)
}

#[test]
fn a_takeover_keeps_the_phase_and_the_time_spent_in_it() {
    let running = phone(FocusMode::Running);
    assert_eq!(
        continued(&running),
        (FocusPhase::Focus, 1, 15 * MINUTE, 15 * MINUTE)
    );

    let mut standing = desktop(FocusMode::IdlePause);
    standing.standing_remaining_ms = 20 * MINUTE;
    assert_eq!(
        continued(&standing),
        (FocusPhase::Focus, 1, 5 * MINUTE, 5 * MINUTE)
    );

    let mut resting = phone(FocusMode::Running);
    resting.phase = FocusPhase::ShortBreak;
    resting.phase_ends_at_ms = Some(NOW + 2 * MINUTE);
    assert_eq!(
        continued(&resting),
        (FocusPhase::ShortBreak, 1, 3 * MINUTE, 0)
    );
}

#[test]
fn a_takeover_of_a_focus_phase_that_is_over_continues_with_what_follows_it() {
    let mut due_focus = phone(FocusMode::Running);
    due_focus.phase_ends_at_ms = Some(NOW - MINUTE);
    // The start of the run turns a focus phase with its whole duration spent into the break.
    assert_eq!(
        continued(&due_focus),
        (FocusPhase::Focus, 1, 25 * MINUTE, 25 * MINUTE)
    );

    let mut after_focus = phone(FocusMode::ReturnWait);
    after_focus.rhythm_position = 4;
    assert_eq!(continued(&after_focus), (FocusPhase::LongBreak, 4, 0, 0));

    let failed = desktop(FocusMode::IdleFailed);
    assert_eq!(continued(&failed), (FocusPhase::Focus, 1, 0, 0));
}

#[test]
fn a_takeover_of_a_break_that_is_over_waits_for_the_user() {
    let mut due_break = phone(FocusMode::Running);
    due_break.phase = FocusPhase::ShortBreak;
    due_break.phase_ends_at_ms = Some(NOW);
    assert_eq!(awaited(&due_break), (FocusPhase::ShortBreak, 1));

    let mut after_break = phone(FocusMode::ReturnWait);
    after_break.phase = FocusPhase::LongBreak;
    after_break.rhythm_position = 4;
    assert_eq!(awaited(&after_break), (FocusPhase::LongBreak, 4));

    let mut left_in_break = desktop(FocusMode::IdlePause);
    left_in_break.phase = FocusPhase::ShortBreak;
    left_in_break.standing_remaining_ms = 0;
    assert_eq!(awaited(&left_in_break), (FocusPhase::ShortBreak, 1));
}

#[test]
fn a_takeover_after_a_focus_phase_that_is_over_enters_the_announced_phase_at_its_time() {
    let announced = |phase: FocusPhase, duration_ms: i64, since_ms: i64| {
        let mut due_focus = phone(FocusMode::Running);
        due_focus.phase_ends_at_ms = Some(NOW - since_ms);
        due_focus.announced_next = Some(FocusCompanionNext { phase, duration_ms });
        due_focus
    };

    // Two minutes of the announced break of five are over.
    assert_eq!(
        continued(&announced(FocusPhase::ShortBreak, 5 * MINUTE, 2 * MINUTE)),
        (FocusPhase::ShortBreak, 1, 2 * MINUTE, 0)
    );
    // The event cut the announced break to three minutes, of which one is left.
    assert_eq!(
        continued(&announced(FocusPhase::ShortBreak, 3 * MINUTE, 2 * MINUTE)),
        (FocusPhase::ShortBreak, 1, 4 * MINUTE, 0)
    );
    assert_eq!(
        awaited(&announced(FocusPhase::ShortBreak, 5 * MINUTE, 5 * MINUTE)),
        (FocusPhase::ShortBreak, 1)
    );
    // The user skipped the break, so the next focus phase runs since the end of this one.
    assert_eq!(
        continued(&announced(FocusPhase::Focus, 25 * MINUTE, 2 * MINUTE)),
        (FocusPhase::Focus, 2, 2 * MINUTE, 2 * MINUTE)
    );

    // A phase that still runs keeps its own time, whatever it announces.
    let mut running = phone(FocusMode::Running);
    running.announced_next = Some(FocusCompanionNext {
        phase: FocusPhase::ShortBreak,
        duration_ms: 5 * MINUTE,
    });
    assert_eq!(
        continued(&running),
        (FocusPhase::Focus, 1, 15 * MINUTE, 15 * MINUTE)
    );
}

#[test]
fn a_takeover_of_an_extended_phase_starts_that_phase_from_its_beginning() {
    let mut extended = phone(FocusMode::Running);
    extended.phase_ends_at_ms = Some(NOW + 40 * MINUTE);
    assert_eq!(continued(&extended), (FocusPhase::Focus, 1, 0, 0));
}

#[test]
fn a_run_ends_elsewhere_when_its_fresh_row_is_gone_and_no_device_runs_the_occurrence() {
    let before = [desktop(FocusMode::Running)];
    assert_eq!(
        focus_ended_peer_occurrences(&before, &[], NOW),
        [OCCURRENCE]
    );
    // Another phase of the same run, or the run of the device that took it over, is no end.
    let mut later = desktop(FocusMode::ManualPause);
    later.rhythm_position = 2;
    assert!(focus_ended_peer_occurrences(&before, &[later], NOW).is_empty());
    assert!(focus_ended_peer_occurrences(&before, &[phone(FocusMode::Running)], NOW).is_empty());
    // A row that only expired says nothing about its run.
    assert!(focus_ended_peer_occurrences(&before, &[], NOW + 20 * MINUTE).is_empty());

    let both = [desktop(FocusMode::Running), phone(FocusMode::Running)];
    assert_eq!(focus_ended_peer_occurrences(&both, &[], NOW), [OCCURRENCE]);
}

#[test]
fn peer_runs_are_read_from_rows_with_an_open_run_and_readable_facts() {
    let activity = |companion: serde_json::Value| -> FocusDeviceActivity {
        serde_json::from_value(serde_json::json!({
            "deviceId": "desktop",
            "state": "focus",
            "runId": "run",
            "occurrenceId": OCCURRENCE,
            "eventTitle": "Study",
            "phaseStartedAtMs": NOW,
            "phaseEndsAtMs": NOW + 25 * MINUTE,
            "expiresAtMs": NOW + 35 * MINUTE,
            "updatedAtMs": NOW,
            "segment": {
                "id": "segment",
                "eventDate": "2030-03-17",
                "rhythmPosition": 3,
                "phase": "focus",
                "status": "active",
                "plannedStartMs": NOW,
                "plannedEndMs": NOW + 25 * MINUTE,
                "actualStartMs": NOW,
                "actualEndMs": null,
                "chosenDurationMs": 25 * MINUTE,
                "pauses": [],
            },
            "companion": companion,
        }))
        .expect("activity fixture")
    };
    let companion = |mode: &str, platform: Option<&str>| {
        let mut companion = serde_json::json!({
            "version": 1,
            "mode": mode,
            "remainingMs": 7 * MINUTE,
            "totalMs": 25 * MINUTE,
            "eventEndsAtMs": NOW + 120 * MINUTE,
            "stateChangedAtMs": NOW,
            "next": null,
        });
        if let Some(platform) = platform {
            companion["platform"] = platform.into();
        }
        companion
    };

    let running = focus_peer_runs(&[activity(companion("running", Some("android")))]);
    assert_eq!(running.len(), 1);
    assert_eq!(running[0].platform, Some(FocusPlatform::Android));
    assert_eq!(running[0].rhythm_position, 3);
    assert_eq!(running[0].phase_ends_at_ms, Some(NOW + 25 * MINUTE));
    assert_eq!(running[0].announced_next, None);

    let next = serde_json::json!({ "phase": "short_break", "durationMs": 5 * MINUTE });
    let mut announcing = companion("running", Some("android"));
    announcing["next"] = next.clone();
    assert_eq!(
        focus_peer_runs(&[activity(announcing)])[0].announced_next,
        Some(FocusCompanionNext {
            phase: FocusPhase::ShortBreak,
            duration_ms: 5 * MINUTE,
        })
    );

    // Only a phase that runs reaches its announced successor by itself.
    let mut paused = companion("manual_pause", None);
    paused["next"] = next;
    let paused = focus_peer_runs(&[activity(paused)]);
    assert_eq!(paused[0].platform, None);
    assert_eq!(paused[0].phase_ends_at_ms, None);
    assert_eq!(paused[0].announced_next, None);
    assert_eq!(paused[0].standing_remaining_ms, 7 * MINUTE);

    let mut unreadable = activity(companion("running", Some("desktop")));
    unreadable.companion = None;
    let mut idle = activity(companion("running", Some("desktop")));
    idle.run_id = None;
    assert!(focus_peer_runs(&[unreadable, idle]).is_empty());
}

#[test]
fn a_released_run_holds_nothing_and_yields_to_any_run_that_a_user_holds() {
    let mut released = desktop(FocusMode::ManualPause);
    released.released = true;
    assert!(!yields(
        std::slice::from_ref(&released),
        FocusMode::Running,
        FocusPlatform::Android,
        "phone"
    ));
    // Nothing starts beside it either: a device continues it only on request.
    assert_eq!(
        admission(std::slice::from_ref(&released), FocusPlatform::Android),
        PeerAdmission::Defer
    );
    assert_eq!(
        released_peer(std::slice::from_ref(&released), "run-desktop", NOW),
        Some(&released)
    );
    assert_eq!(
        released_peer(
            std::slice::from_ref(&released),
            "run-desktop",
            released.expires_at_ms
        ),
        None
    );
    assert_eq!(
        released_peer(&[desktop(FocusMode::ManualPause)], "run-desktop", NOW),
        None
    );

    let local = LocalRun {
        occurrence_id: OCCURRENCE,
        mode: FocusMode::ManualPause,
        released: true,
        platform: FocusPlatform::Desktop,
        device_id: "desktop",
    };
    assert!(yields_to_peer(&[phone(FocusMode::Running)], local, NOW));
    let mut other = phone(FocusMode::ManualPause);
    other.released = true;
    assert!(!yields_to_peer(&[other], local, NOW));
}
