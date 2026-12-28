//! The Focus phase in progress on this device, as other domains read it.

use crate::{FocusExecutionSnapshot, FocusMode, FocusPhase};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

/// A Focus phase in progress on this device.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FocusPhaseActivity {
    /// Unix milliseconds the phase ends while its timer runs, or `None` while it is paused,
    /// suspended, or waiting for the person to return.
    pub deadline_ms: Option<i64>,
}

/// The Focus phase in progress in `snapshot`, if any. Breaks, a stopped or expired run, and an
/// idle failure are not a Focus phase in progress.
pub fn focus_phase_activity_of(
    snapshot: Option<&FocusExecutionSnapshot>,
) -> Option<FocusPhaseActivity> {
    let snapshot = snapshot?;
    if snapshot.segment.as_ref()?.phase != FocusPhase::Focus {
        return None;
    }
    match snapshot.mode.kind() {
        FocusMode::Running => Some(FocusPhaseActivity {
            deadline_ms: snapshot.phase_deadline_ms,
        }),
        FocusMode::ManualPause
        | FocusMode::IdlePause
        | FocusMode::Suspended
        | FocusMode::ReturnWait => Some(FocusPhaseActivity { deadline_ms: None }),
        FocusMode::Stopped | FocusMode::IdleFailed | FocusMode::Expired => None,
    }
}

/// Reads the native Focus owner without depending on it. A device whose owner is not running,
/// as before a vault opens, has no phase in progress.
pub trait FocusPhaseReader: Send + Sync {
    /// The Focus phase in progress now.
    fn activity(&self) -> Pin<Box<dyn Future<Output = Option<FocusPhaseActivity>> + Send + '_>>;
}

/// The reader of this process, shared by the domains that follow Focus.
pub type SharedFocusPhases = Arc<dyn FocusPhaseReader>;

#[cfg(test)]
mod tests;
