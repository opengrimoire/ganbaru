//! The run of another device as this device follows it. A follower shows the phase, applies the
//! blocklist, and selects the playlist, but it never writes history for that run. The published
//! facts carry their own end, so a device that stops publishing cannot hold a follower.

use super::activity::FocusDeviceActivity;
use super::companion::FocusCompanionNext;
use super::models::{FocusMode, FocusPhase, FocusSegmentStatus};

/// The phase of another device's run that holds on this device now.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FollowedFocusRun {
    pub device_id: String,
    pub run_id: String,
    pub event_id: String,
    pub event_title: Option<String>,
    pub event_date: String,
    pub phase_id: String,
    pub rhythm_position: i64,
    pub phase: FocusPhase,
    pub mode: FocusMode,
    pub phase_started_at_ms: i64,
    /// The planned end of a running phase, or the end of the facts for a phase that stands still.
    pub phase_ends_at_ms: i64,
    /// Remaining time of a phase that stands still. A running phase counts to its end.
    pub paused_remaining_ms: Option<i64>,
    pub total_ms: i64,
    /// Write time of the activity row, which a control request names.
    pub updated_at_ms: i64,
    /// The follower drops the run at this time, unless a newer row arrives.
    pub valid_until_ms: i64,
    /// Whether the phase is the announced successor of the published one.
    pub projected: bool,
    /// The phase that the executing device enters by itself after a running phase. A phase that
    /// stands still, and an announced phase itself, name none.
    pub announced_next: Option<FocusCompanionNext>,
    /// The planned end of the run on the executing device.
    pub run_ends_at_ms: i64,
    /// Whether the application of the executing device quit with the run open. No device
    /// executes the run then, and this one continues it on request.
    pub released: bool,
}

/// The run to follow among the fresh rows of other devices, which come newest first. A row whose
/// facts this app cannot read has nothing to follow. A run that a device executes comes before
/// a released one, which no device executes.
pub fn focus_followed_run(
    activities: &[FocusDeviceActivity],
    now_ms: i64,
) -> Option<FollowedFocusRun> {
    let follow_where = |released: bool| {
        activities
            .iter()
            .filter(|activity| {
                activity
                    .companion
                    .as_ref()
                    .is_some_and(|companion| companion.released == released)
            })
            .find_map(|activity| follow(activity, now_ms))
    };
    follow_where(false).or_else(|| follow_where(true))
}

fn follow(activity: &FocusDeviceActivity, now_ms: i64) -> Option<FollowedFocusRun> {
    let companion = activity.companion.as_ref()?;
    // The phase of a finished break is closed while its run waits for the user.
    let segment = activity.segment.as_ref().filter(|segment| {
        segment.status == FocusSegmentStatus::Active || companion.mode == FocusMode::ReturnWait
    })?;
    let occurrence_id = activity.occurrence_id.as_deref()?;
    let event_id = occurrence_id
        .split_once("::")
        .map_or(occurrence_id, |(event_id, _)| event_id);
    let current = FollowedFocusRun {
        device_id: activity.device_id.clone(),
        run_id: activity.run_id.clone()?,
        event_id: event_id.to_owned(),
        event_title: activity.event_title.clone(),
        event_date: segment.event_date.clone(),
        phase_id: segment.id.clone(),
        rhythm_position: segment.rhythm_position,
        phase: segment.phase,
        mode: companion.mode,
        phase_started_at_ms: segment.actual_start_ms,
        phase_ends_at_ms: 0,
        paused_remaining_ms: None,
        total_ms: companion.total_ms,
        updated_at_ms: activity.updated_at_ms,
        valid_until_ms: 0,
        projected: false,
        announced_next: None,
        run_ends_at_ms: companion.event_ends_at_ms,
        released: companion.released,
    };
    let followed = match companion.mode {
        FocusMode::Running => {
            let ends_at_ms = activity.phase_ends_at_ms?.min(companion.event_ends_at_ms);
            if now_ms < ends_at_ms {
                FollowedFocusRun {
                    phase_ends_at_ms: ends_at_ms,
                    valid_until_ms: ends_at_ms,
                    announced_next: companion.next,
                    ..current
                }
            } else if companion.released && companion.next.is_none() {
                // Nobody recorded the end of the break, because the application that ran it is
                // closed. The run waits for the user like one whose break ended in the open.
                let valid_until_ms = activity.expires_at_ms.min(companion.event_ends_at_ms);
                FollowedFocusRun {
                    mode: FocusMode::ReturnWait,
                    phase_ends_at_ms: valid_until_ms,
                    paused_remaining_ms: Some(0),
                    valid_until_ms,
                    projected: true,
                    ..current
                }
            } else {
                let next = companion.next?;
                // The row itself stops counting some minutes after its phase, even in a long break.
                let next_ends_at_ms = ends_at_ms
                    .saturating_add(next.duration_ms)
                    .min(companion.event_ends_at_ms);
                FollowedFocusRun {
                    phase_id: format!("{}:next", current.phase_id),
                    rhythm_position: match next.phase {
                        FocusPhase::Focus => current.rhythm_position.saturating_add(1),
                        FocusPhase::ShortBreak | FocusPhase::LongBreak => current.rhythm_position,
                    },
                    phase: next.phase,
                    phase_started_at_ms: ends_at_ms,
                    phase_ends_at_ms: next_ends_at_ms,
                    total_ms: next.duration_ms,
                    valid_until_ms: next_ends_at_ms.min(activity.expires_at_ms),
                    projected: true,
                    ..current
                }
            }
        }
        FocusMode::ManualPause
        | FocusMode::IdlePause
        | FocusMode::Suspended
        | FocusMode::ReturnWait => {
            let valid_until_ms = activity.expires_at_ms.min(companion.event_ends_at_ms);
            FollowedFocusRun {
                phase_ends_at_ms: valid_until_ms,
                paused_remaining_ms: Some(companion.remaining_ms.clamp(0, companion.total_ms)),
                valid_until_ms,
                ..current
            }
        }
        FocusMode::Stopped | FocusMode::IdleFailed | FocusMode::Expired => return None,
    };
    (now_ms < followed.valid_until_ms
        && followed.phase_started_at_ms < followed.phase_ends_at_ms
        && followed.total_ms > 0)
        .then_some(followed)
}

#[cfg(test)]
mod tests;
