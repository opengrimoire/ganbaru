//! Current post-commit authority, independent of asynchronous consumer delivery.

use std::time::{Duration, Instant};

use ganbaru_pomodoro::{CommittedFocusEffect, FocusMode, allows_existing_lease};

use super::FocusService;

#[derive(Clone)]
pub(super) struct EffectAuthority {
    effect: CommittedFocusEffect,
    expires_at: Instant,
    delivery_expires_at: Instant,
}

impl EffectAuthority {
    pub fn new(effect: CommittedFocusEffect, wall_ms: i64, monotonic: Instant) -> Self {
        let remaining_ms = effect
            .effective_valid_until_ms()
            .saturating_sub(wall_ms)
            .clamp(0, super::EFFECT_LEASE_MS);
        Self {
            effect,
            expires_at: monotonic + Duration::from_millis(remaining_ms as u64),
            delivery_expires_at: monotonic + Duration::from_millis(super::EFFECT_LEASE_MS as u64),
        }
    }

    fn current(&self, wall_ms: i64, monotonic: Instant) -> Option<&CommittedFocusEffect> {
        (monotonic < self.expires_at && wall_ms < self.effect.effective_valid_until_ms())
            .then_some(&self.effect)
    }

    fn presentable(&self, wall_ms: i64, monotonic: Instant) -> bool {
        if matches!(
            self.effect.mode,
            FocusMode::Running
                | FocusMode::ManualPause
                | FocusMode::IdlePause
                | FocusMode::Suspended
        ) {
            self.current(wall_ms, monotonic).is_some()
        } else {
            monotonic < self.delivery_expires_at
        }
    }
}

impl FocusService {
    /// Read fresh canonical authority rather than the last effect a consumer received.
    /// A civil-clock rollback cannot extend this owner's monotonic publication lease.
    pub(super) fn canonical_effect(
        &self,
        wall_ms: i64,
        require_phase_lease: bool,
    ) -> Result<Option<CommittedFocusEffect>, String> {
        let state = &self.state;
        if state.lifecycle.is_revoked() {
            return Ok(None);
        }
        let effect = state
            .authority
            .borrow()
            .as_ref()
            .and_then(|authority| {
                if require_phase_lease {
                    authority.current(wall_ms, Instant::now())
                } else {
                    authority
                        .presentable(wall_ms, Instant::now())
                        .then_some(&authority.effect)
                }
            })
            .cloned();
        let Some(effect) = effect else {
            return Ok(None);
        };
        if state.vault.vault_id()? != effect.vault_id || state.lifecycle.is_revoked() {
            return Ok(None);
        }
        // The vault read can wait for IO. Do not return the authority that preceded
        // a commit or revocation which happened while that read was in progress.
        let current = state.authority.borrow().as_ref().is_some_and(|authority| {
            same_revision(&authority.effect, &effect)
                && if require_phase_lease {
                    authority.current(wall_ms, Instant::now()).is_some()
                } else {
                    authority.presentable(wall_ms, Instant::now())
                }
        });
        Ok(current.then_some(effect))
    }

    /// Require the exact committed revision when admitting an asynchronous effect.
    pub(super) fn committed_effect_is_current(
        &self,
        effect: &CommittedFocusEffect,
        wall_ms: i64,
    ) -> Result<bool, String> {
        Ok(self
            .canonical_effect(wall_ms, false)?
            .is_some_and(|current| same_revision(&current, effect)))
    }

    /// Check the native callback immediately before changing a platform surface.
    /// Only cached committed authority is read here; platform callbacks do no vault IO.
    pub(super) fn accepts_presentation(&self, generation: u64, revision: i64) -> bool {
        let state = &self.state;
        if state.lifecycle.is_revoked() {
            return false;
        }
        let Ok(wall_ms) = self.now_ms() else {
            return false;
        };
        state.authority.borrow().as_ref().is_some_and(|authority| {
            authority.effect.vault_generation == generation
                && authority.effect.execution_revision == revision
                && authority.presentable(wall_ms, Instant::now())
        })
    }

    /// Monitor repair follows the same phase identity across heartbeat revisions.
    #[cfg(desktop)]
    pub(crate) fn overlay_context_is_current(&self, context: &super::FocusNativeContext) -> bool {
        let state = &self.state;
        if state.lifecycle.is_revoked() {
            return false;
        }
        let Ok(wall_ms) = self.now_ms() else {
            return false;
        };
        state.authority.borrow().as_ref().is_some_and(|authority| {
            authority.effect.vault_generation == context.vault_generation
                && authority.effect.run_id == context.run_id
                && authority.effect.segment_id == context.segment_id
                && authority.effect.mode == context.mode
                && authority.effect.phase == context.phase
                && (!matches!(
                    authority.effect.mode,
                    FocusMode::Running
                        | FocusMode::ManualPause
                        | FocusMode::IdlePause
                        | FocusMode::Suspended
                ) || authority.current(wall_ms, Instant::now()).is_some())
        })
    }

    /// Check a queued Music effect against current cached phase authority without vault IO.
    /// Heartbeats can renew the phase, but a different phase/mode or an expired original
    /// lease cannot authorize an older queued start or asynchronous source resolution.
    pub(super) fn accepts_music_delivery(
        &self,
        candidate: &CommittedFocusEffect,
        expires_at: Instant,
    ) -> bool {
        let state = &self.state;
        let Ok(now) = self.now_ms() else {
            return false;
        };
        if state.lifecycle.is_revoked()
            || Instant::now() >= expires_at
            || now >= candidate.effective_valid_until_ms()
        {
            return false;
        }
        state
            .authority
            .borrow()
            .as_ref()
            .and_then(|authority| authority.current(now, Instant::now()))
            .is_some_and(|current| allows_music_delivery(current, candidate))
    }

    /// Capture the owner's actual monotonic deadline, rather than deriving a new
    /// lease from wall time after clock rollback or a later heartbeat.
    pub(super) fn music_delivery(&self) -> Option<(CommittedFocusEffect, Instant)> {
        let state = &self.state;
        let now = self.now_ms().ok()?;
        let authority = state.authority.borrow().as_ref()?.clone();
        let candidate = authority.current(now, Instant::now())?.clone();
        self.accepts_music_delivery(&candidate, authority.expires_at)
            .then_some((candidate, authority.expires_at))
    }
}

fn same_revision(current: &CommittedFocusEffect, candidate: &CommittedFocusEffect) -> bool {
    current.vault_id == candidate.vault_id
        && current.vault_generation == candidate.vault_generation
        && current.execution_revision == candidate.execution_revision
        && current.run_id == candidate.run_id
        && current.segment_id == candidate.segment_id
        && current.mode == candidate.mode
        && current.phase == candidate.phase
        && current.phase_deadline_ms == candidate.phase_deadline_ms
        && current.event_deadline_ms == candidate.event_deadline_ms
}

fn allows_music_delivery(current: &CommittedFocusEffect, candidate: &CommittedFocusEffect) -> bool {
    same_revision(current, candidate) && allows_existing_lease(current, candidate)
}

#[cfg(test)]
mod tests;
