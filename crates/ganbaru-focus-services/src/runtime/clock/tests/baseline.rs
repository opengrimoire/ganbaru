use super::*;
use ganbaru_pomodoro::FocusModeState;

const HEARTBEAT: Duration = Duration::from_secs(15);

fn at(start: Instant, elapsed: Duration) -> ClockObservation {
    ClockObservation {
        wall_ms: 100_000 + i64::try_from(elapsed.as_millis()).unwrap(),
        monotonic: start + elapsed,
    }
}

fn running() -> FocusExecutionSnapshot {
    let mut snapshot = idle::idle();
    snapshot.mode = FocusModeState::Running;
    snapshot
}

fn waiting() -> FocusExecutionSnapshot {
    let mut snapshot = idle::idle();
    snapshot.mode = FocusModeState::ReturnWait {
        return_started_at_ms: 100_000,
        paused_prompts_dismissed: false,
    };
    snapshot
}

#[test]
fn a_phase_accepted_after_the_owner_slept_is_not_a_suspended_device() {
    let start = Instant::now();
    let before_sleep = at(start, Duration::ZERO);
    let accepted = at(start, HEARTBEAT);
    let next_tick = at(start, HEARTBEAT + Duration::from_millis(40));
    assert!(discontinuity(&before_sleep, &next_tick).is_some());
    assert!(starts_new_baseline(Some(&waiting()), &running()));
    assert!(discontinuity(&accepted, &next_tick).is_none());
}

#[test]
fn a_running_phase_keeps_its_baseline_so_a_real_gap_still_counts() {
    let start = Instant::now();
    assert!(!starts_new_baseline(Some(&running()), &running()));
    assert_eq!(
        discontinuity(
            &at(start, Duration::ZERO),
            &at(start, Duration::from_secs(60))
        ),
        Some((100_000, 160_000))
    );
}

#[test]
fn every_resumed_mode_and_every_run_change_starts_a_baseline() {
    assert!(starts_new_baseline(None, &running()));
    assert!(starts_new_baseline(Some(&idle::idle()), &running()));
    assert!(!starts_new_baseline(Some(&running()), &waiting()));
    let mut other = running();
    other.run.as_mut().unwrap().id = "other".into();
    assert!(starts_new_baseline(Some(&running()), &other));
}
