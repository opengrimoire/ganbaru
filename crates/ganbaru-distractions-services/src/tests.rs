use super::*;
use chrono::{DateTime, Utc};
use ganbaru_distractions::contracts::{
    ActivePhase, BlockingPhase, PauseReason, PhaseClock, RuntimeAuthority,
};
#[cfg(target_os = "linux")]
use std::collections::VecDeque;
use std::time::{SystemTime, UNIX_EPOCH};

fn state(phase: BlockingPhase, pause_reason: Option<PauseReason>) -> DistractionsRuntimeState {
    DistractionsRuntimeState {
        authority: RuntimeAuthority::Active(ActivePhase {
            phase,
            clock: match pause_reason {
                None => PhaseClock::Running {
                    ends_at_ms: i64::MAX,
                },
                Some(reason) => PhaseClock::Paused {
                    reason,
                    remaining_ms: 30_000,
                },
            },
            run_id: "run-1".to_string(),
            occurrence_id: None,
            total_ms: 1_500_000,
        }),
        updated_at: "2026-05-26T00:00:00.000Z".to_string(),
        valid_until_ms: i64::MAX,
    }
}

fn focus_state() -> DistractionsRuntimeState {
    state(BlockingPhase::Focus, None)
}

mod catalog;
mod close_authorization;
mod contract;
#[cfg(target_os = "linux")]
mod process_scan;
mod rules;
mod state_files;
