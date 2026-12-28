use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ganbaru_pomodoro::{
    FOCUS_IDLE_FAILURE_GRACE_MS, FocusErrorCode, FocusExecutionError, FocusExecutionSnapshot,
    FocusMode, FocusObservation,
};

/// The clocks that date Focus evidence.
#[derive(Clone, Default)]
pub struct FocusClock {
    /// How far a test moved both clocks ahead of the device.
    #[cfg(any(test, feature = "test-support"))]
    moved_ms: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

impl FocusClock {
    /// The wall clock in milliseconds since 1970.
    pub(crate) fn now_ms(&self) -> Result<i64, FocusExecutionError> {
        let value = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .saturating_add(self.moved())
            .as_millis();
        i64::try_from(value).map_err(|_| {
            super::error(
                FocusErrorCode::Unavailable,
                "Native clock is outside the supported Focus range",
            )
        })
    }

    /// The monotonic clock that a wall clock reading is compared with to find a suspend.
    pub(super) fn monotonic(&self) -> Instant {
        Instant::now() + self.moved()
    }

    #[cfg(not(any(test, feature = "test-support")))]
    fn moved(&self) -> Duration {
        Duration::ZERO
    }

    #[cfg(any(test, feature = "test-support"))]
    fn moved(&self) -> Duration {
        Duration::from_millis(self.moved_ms.load(std::sync::atomic::Ordering::Acquire))
    }

    /// Moves both clocks ahead. A running phase takes a step of more than 15 seconds as a
    /// suspended device, and the owner looks at the clock once a second.
    #[cfg(any(test, feature = "test-support"))]
    pub fn advance(&self, step: Duration) {
        let step = u64::try_from(step.as_millis()).expect("a step in milliseconds");
        self.moved_ms
            .fetch_add(step, std::sync::atomic::Ordering::AcqRel);
    }
}

const SUSPEND_THRESHOLD_MS: i64 = 15_000;

#[derive(Clone, Copy, Eq, PartialEq)]
struct IdleEpisode {
    generation: u64,
    detected_at_ms: i64,
    visible_at_ms: i64,
}

/// A live warning's grace clock cannot be shortened or extended by civil clock edits.
#[derive(Default)]
pub(super) struct IdleGraceClock {
    active: Option<(IdleEpisode, Instant)>,
}

impl IdleGraceClock {
    pub fn update(
        &mut self,
        generation: u64,
        snapshot: Option<&FocusExecutionSnapshot>,
        now: Instant,
    ) {
        let episode = snapshot.and_then(|snapshot| Self::episode(generation, snapshot));
        if episode != self.active.as_ref().map(|(episode, _)| *episode) {
            self.active = episode.map(|episode| (episode, now));
        }
    }

    pub fn remaining(&self, now: Instant) -> Option<Duration> {
        self.active.map(|(_, started)| {
            Duration::from_millis(FOCUS_IDLE_FAILURE_GRACE_MS)
                .saturating_sub(now.saturating_duration_since(started))
        })
    }

    pub fn elapsed_observation(
        &self,
        generation: u64,
        snapshot: &FocusExecutionSnapshot,
        now: Instant,
    ) -> Option<FocusObservation> {
        let (episode, started) = self.active?;
        if Self::episode(generation, snapshot) != Some(episode)
            || self.remaining(now)? != Duration::ZERO
        {
            return None;
        }
        Some(FocusObservation::IdleGraceElapsed {
            run_id: snapshot.run.as_ref()?.id.clone(),
            segment_id: snapshot.segment.as_ref()?.id.clone(),
            visible_at_ms: episode.visible_at_ms,
            elapsed_ms: now
                .saturating_duration_since(started)
                .as_millis()
                .min(u64::MAX as u128) as u64,
        })
    }

    fn episode(generation: u64, snapshot: &FocusExecutionSnapshot) -> Option<IdleEpisode> {
        if snapshot.mode != FocusMode::IdlePause {
            return None;
        }
        Some(IdleEpisode {
            generation,
            detected_at_ms: snapshot.mode.idle_detected_at_ms()?,
            visible_at_ms: snapshot.mode.idle_overlay_visible_at_ms()?,
        })
    }
}

/// New work may advance a scheduled wake, but unrelated traffic cannot postpone it.
pub(super) fn earlier_wake(current: Instant, now: Instant, delay: std::time::Duration) -> Instant {
    current.min(now + delay)
}

/// Whether a due heartbeat must open a write transaction. An open run persists its heartbeat
/// and expiry. Without one, Calendar edits and occurrence boundaries reconcile through their
/// own wakes, so only a new device-local date since the last reconciliation can change what
/// Calendar commits this device to.
pub fn heartbeat_needs_write(
    snapshot: Option<&FocusExecutionSnapshot>,
    reconciled_date: Option<chrono::NaiveDate>,
    today: chrono::NaiveDate,
) -> bool {
    let Some(snapshot) = snapshot else {
        return true;
    };
    let open_run = snapshot
        .run
        .as_ref()
        .is_some_and(|run| run.ended_at_ms.is_none());
    open_run
        || !(snapshot.mode == FocusMode::Stopped || snapshot.mode == FocusMode::Expired)
        || reconciled_date != Some(today)
}

pub(super) struct ClockObservation {
    pub wall_ms: i64,
    pub monotonic: Instant,
}

/// Whether a committed snapshot starts a new clock baseline.
///
/// The owner ticks often only while a phase runs. In any other mode it sleeps for up to a
/// whole heartbeat, so a baseline from before the phase resumed would report that sleep as a
/// suspended device.
pub(super) fn starts_new_baseline(
    previous: Option<&FocusExecutionSnapshot>,
    next: &FocusExecutionSnapshot,
) -> bool {
    let run_id =
        |snapshot: &FocusExecutionSnapshot| snapshot.run.as_ref().map(|run| run.id.clone());
    let is_running = |snapshot: &FocusExecutionSnapshot| snapshot.mode == FocusMode::Running;
    previous.and_then(run_id) != run_id(next)
        || (is_running(next) && !previous.is_some_and(is_running))
}

/// Both a delayed native owner and a wall-clock discontinuity pause conservatively.
pub(super) fn discontinuity(
    previous: &ClockObservation,
    current: &ClockObservation,
) -> Option<(i64, i64)> {
    let wall_gap = current.wall_ms.saturating_sub(previous.wall_ms);
    let monotonic_gap = current
        .monotonic
        .saturating_duration_since(previous.monotonic)
        .as_millis();
    if !(0..=SUSPEND_THRESHOLD_MS).contains(&wall_gap)
        || monotonic_gap > SUSPEND_THRESHOLD_MS as u128
    {
        Some((previous.wall_ms, current.wall_ms.max(previous.wall_ms)))
    } else {
        None
    }
}

#[cfg(test)]
mod tests;
