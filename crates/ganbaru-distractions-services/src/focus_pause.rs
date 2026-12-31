//! How a committed Focus mode reaches the shared phase blocking rule, on every platform.

use ganbaru_distractions::contracts::PauseReason;
use ganbaru_pomodoro::FocusMode;

/// Whether a Focus mode holds an accepted phase, and whether the phase runs, is paused, or ended.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FocusPhaseHold {
    /// The phase is running.
    Running,
    /// The phase is paused for this reason.
    Paused(PauseReason),
    /// The phase ended and its run waits for the user, so the phase keeps its blocking.
    Ended,
    /// No phase is held, so phase blocking never applies.
    Released,
}

impl FocusPhaseHold {
    /// The hold a committed Focus mode places on its phase.
    pub fn of(mode: FocusMode) -> Self {
        match mode {
            FocusMode::Running => Self::Running,
            FocusMode::ManualPause => Self::Paused(PauseReason::Manual),
            FocusMode::IdlePause => Self::Paused(PauseReason::Idle),
            FocusMode::Suspended => Self::Paused(PauseReason::Suspend),
            FocusMode::IdleFailed | FocusMode::ReturnWait => Self::Ended,
            FocusMode::Stopped | FocusMode::Expired => Self::Released,
        }
    }

    /// Whether the `pauseDuringFocusPause` setting lifts phase blocking for this hold. Only the
    /// Android notification bridge sends it; desktop applies the rule inside its authority.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub fn pause_lifts_blocking(self) -> bool {
        matches!(self, Self::Paused(reason) if reason.lifts_phase_blocking())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_manual_pause_lets_the_pause_setting_lift_blocking() {
        let lifting = [
            FocusMode::Running,
            FocusMode::ManualPause,
            FocusMode::IdlePause,
            FocusMode::Suspended,
            FocusMode::Stopped,
            FocusMode::IdleFailed,
            FocusMode::ReturnWait,
            FocusMode::Expired,
        ]
        .into_iter()
        .filter(|mode| FocusPhaseHold::of(*mode).pause_lifts_blocking())
        .collect::<Vec<_>>();
        assert_eq!(lifting, vec![FocusMode::ManualPause]);
    }

    #[test]
    fn a_run_that_waits_for_the_user_holds_its_ended_phase() {
        for mode in [FocusMode::ReturnWait, FocusMode::IdleFailed] {
            assert_eq!(FocusPhaseHold::of(mode), FocusPhaseHold::Ended);
        }
        for mode in [FocusMode::Stopped, FocusMode::Expired] {
            assert_eq!(FocusPhaseHold::of(mode), FocusPhaseHold::Released);
        }
    }
}
