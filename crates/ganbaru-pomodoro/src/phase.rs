//! The Focus phase in progress on this device, as other domains read it.

use crate::{CommittedFocusEffect, FocusExecutionSnapshot, FocusMode, FocusPhase};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Instant;

/// The longest a consumer may act on one committed effect without hearing from its owner again.
pub const EFFECT_LEASE_MS: i64 = 15_000;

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

/// Active transitions retain the consumer's original bounded lease until reconciliation.
/// A stop, another run, or a changed vault revokes it immediately. Keeping the
/// original lease avoids imposing a pause before the new phase's Music policy runs.
pub fn allows_existing_lease(
    current: &CommittedFocusEffect,
    candidate: &CommittedFocusEffect,
) -> bool {
    current.vault_id == candidate.vault_id
        && current.vault_generation == candidate.vault_generation
        && current.execution_revision >= candidate.execution_revision
        && current.run_id == candidate.run_id
        && current.run_id.is_some()
        && matches!(
            current.mode,
            FocusMode::Running
                | FocusMode::ManualPause
                | FocusMode::IdlePause
                | FocusMode::Suspended
        )
}

/// Reads the native Focus owner without depending on it. A device whose owner is not running,
/// as before a vault opens, has no phase in progress and authorizes nothing.
pub trait FocusPhaseReader: Send + Sync {
    /// The Focus phase in progress now.
    fn activity(&self) -> Pin<Box<dyn Future<Output = Option<FocusPhaseActivity>> + Send + '_>>;

    /// The committed effect that holds at `wall_ms`, rather than the last one a consumer received.
    /// Reads the active vault, so call it on a blocking thread.
    fn current_effect(&self, wall_ms: i64) -> Result<Option<CommittedFocusEffect>, String>;

    /// Whether `effect` is still the exact committed revision. Reads the active vault, so call it
    /// on a blocking thread.
    fn effect_is_current(
        &self,
        effect: &CommittedFocusEffect,
        wall_ms: i64,
    ) -> Result<bool, String>;

    /// Whether what was presented for this vault generation and revision still holds. Reads only
    /// cached authority.
    fn presentation_is_current(&self, generation: u64, revision: i64) -> bool;

    /// The effect that authorizes a Music delivery now, with the owner's monotonic deadline.
    fn capture_music_delivery(&self) -> Option<(CommittedFocusEffect, Instant)>;

    /// Whether a delivery captured as `candidate` may still start. Reads only cached authority.
    fn music_delivery_is_current(
        &self,
        candidate: &CommittedFocusEffect,
        expires_at: Instant,
    ) -> bool;
}

/// The reader of this process, shared by the domains that follow Focus.
pub type SharedFocusPhases = Arc<dyn FocusPhaseReader>;

/// The reader of a host that composes no Focus: no phase is in progress and nothing is authorized.
pub struct NoFocusPhases;

impl FocusPhaseReader for NoFocusPhases {
    fn activity(&self) -> Pin<Box<dyn Future<Output = Option<FocusPhaseActivity>> + Send + '_>> {
        Box::pin(std::future::ready(None))
    }

    fn current_effect(&self, _wall_ms: i64) -> Result<Option<CommittedFocusEffect>, String> {
        Ok(None)
    }

    fn effect_is_current(
        &self,
        _effect: &CommittedFocusEffect,
        _wall_ms: i64,
    ) -> Result<bool, String> {
        Ok(false)
    }

    fn presentation_is_current(&self, _generation: u64, _revision: i64) -> bool {
        false
    }

    fn capture_music_delivery(&self) -> Option<(CommittedFocusEffect, Instant)> {
        None
    }

    fn music_delivery_is_current(
        &self,
        _candidate: &CommittedFocusEffect,
        _expires_at: Instant,
    ) -> bool {
        false
    }
}

#[cfg(test)]
mod tests;
