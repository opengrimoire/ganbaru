//! One run per Calendar occurrence across devices. Each device reads the open runs of the others
//! in their activity rows and decides by the same rules, so the devices agree without a
//! coordinator. A device starts no second run of an occurrence, a device with a present user takes
//! over a run that its own device cannot enforce or left, and of two runs of one occurrence the
//! device of lower rank closes its own.

use super::activity::FocusDeviceActivity;
use super::companion::FocusCompanionNext;
use super::decisions::{break_phase, next_position, normalize_position, phase_duration_ms};
use super::models::{FocusConfiguration, FocusMode, FocusPhase, FocusPlatform};
use super::mutations::Continuation;

/// The open run of another device, as its fresh activity row publishes it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FocusPeerRun {
    pub device_id: String,
    pub run_id: String,
    pub occurrence_id: String,
    /// Absent when the device does not publish its platform.
    pub platform: Option<FocusPlatform>,
    pub mode: FocusMode,
    pub phase: FocusPhase,
    pub rhythm_position: i64,
    /// End of a running phase. A phase that stands still has none.
    pub phase_ends_at_ms: Option<i64>,
    /// The phase that the device enters by itself after a running phase.
    pub announced_next: Option<FocusCompanionNext>,
    /// Remaining time of a phase that stands still.
    pub standing_remaining_ms: i64,
    /// Whether the application of the device quit with the run open; see
    /// [`FocusCompanion::released`](super::companion::FocusCompanion::released).
    pub released: bool,
    /// The row counts until this time, unless a newer one arrives.
    pub expires_at_ms: i64,
}

/// The open runs that the fresh rows of other devices publish. A row whose facts this app cannot
/// read names no run.
pub fn focus_peer_runs(activities: &[FocusDeviceActivity]) -> Vec<FocusPeerRun> {
    activities
        .iter()
        .filter_map(|activity| {
            let companion = activity.companion.as_ref()?;
            let segment = activity.segment.as_ref()?;
            Some(FocusPeerRun {
                device_id: activity.device_id.clone(),
                run_id: activity.run_id.clone()?,
                occurrence_id: activity.occurrence_id.clone()?,
                platform: companion.platform,
                mode: companion.mode,
                phase: segment.phase,
                rhythm_position: segment.rhythm_position,
                phase_ends_at_ms: (companion.mode == FocusMode::Running)
                    .then_some(activity.phase_ends_at_ms)
                    .flatten(),
                announced_next: companion
                    .next
                    .filter(|_| companion.mode == FocusMode::Running),
                standing_remaining_ms: companion.remaining_ms,
                released: companion.released,
                expires_at_ms: activity.expires_at_ms,
            })
        })
        .collect()
}

/// The occurrences whose run ended on its device between two reads: the run was still fresh in
/// `previous`, `current` does not list it, and no other device runs the occurrence. A device that
/// only went silent keeps its row until that row expires, so it ends nothing here.
pub fn focus_ended_peer_occurrences(
    previous: &[FocusPeerRun],
    current: &[FocusPeerRun],
    now_ms: i64,
) -> Vec<String> {
    let mut ended = Vec::new();
    for run in previous {
        let listed = current
            .iter()
            .any(|peer| peer.device_id == run.device_id && peer.run_id == run.run_id);
        let continues = current
            .iter()
            .any(|peer| peer.occurrence_id == run.occurrence_id);
        if now_ms < run.expires_at_ms
            && !listed
            && !continues
            && !ended.contains(&run.occurrence_id)
        {
            ended.push(run.occurrence_id.clone());
        }
    }
    ended
}

impl FocusPeerRun {
    /// Where a run that takes this one over starts at `now_ms`, so the user keeps the phase and
    /// the time already spent in it. A failed phase starts again, a finished focus phase continues
    /// with its successor, and a finished break waits for the user on the new device as well.
    pub(super) fn continuation(
        &self,
        configuration: &FocusConfiguration,
        now_ms: i64,
    ) -> Continuation {
        let position = normalize_position(configuration, self.rhythm_position);
        let at = |phase: FocusPhase, position: i64, elapsed_ms: i64| Continuation {
            run_id: Some(self.run_id.clone()),
            phase,
            position,
            focus_elapsed_ms: if phase == FocusPhase::Focus {
                elapsed_ms
            } else {
                0
            },
            phase_elapsed_ms: elapsed_ms,
            awaits_return: false,
        };
        let ended_break = |phase: FocusPhase| Continuation {
            awaits_return: true,
            ..at(phase, position, 0)
        };
        let is_focus = self.phase == FocusPhase::Focus;
        match self.mode {
            FocusMode::IdleFailed => at(FocusPhase::Focus, position, 0),
            FocusMode::ReturnWait if is_focus => {
                at(break_phase(configuration, position), position, 0)
            }
            FocusMode::ReturnWait => ended_break(self.phase),
            _ => {
                let remaining_ms = match self.phase_ends_at_ms {
                    Some(ends_at_ms) => ends_at_ms.saturating_sub(now_ms),
                    None => self.standing_remaining_ms,
                };
                if !is_focus && remaining_ms <= 0 {
                    return ended_break(self.phase);
                }
                // The device entered the announced phase by itself when its focus phase ended,
                // also when its row did not arrive here yet.
                if let Some(next) = self.announced_next.filter(|_| remaining_ms <= 0) {
                    let since_ms = remaining_ms.saturating_neg();
                    if next.phase == FocusPhase::Focus {
                        let position = next_position(configuration, position);
                        let duration_ms = phase_duration_ms(configuration, next.phase, position);
                        return at(next.phase, position, since_ms.clamp(0, duration_ms));
                    }
                    let left_ms = next.duration_ms.saturating_sub(since_ms);
                    if left_ms <= 0 {
                        return ended_break(next.phase);
                    }
                    let duration_ms = phase_duration_ms(configuration, next.phase, position);
                    return at(
                        next.phase,
                        position,
                        duration_ms.saturating_sub(left_ms).clamp(0, duration_ms),
                    );
                }
                let duration_ms = phase_duration_ms(configuration, self.phase, position);
                at(
                    self.phase,
                    position,
                    duration_ms
                        .saturating_sub(remaining_ms)
                        .clamp(0, duration_ms),
                )
            }
        }
    }
}

/// What automatic admission does about the runs of other devices for one occurrence.
#[derive(Debug, Eq, PartialEq)]
pub(super) enum PeerAdmission<'a> {
    /// No other device runs the occurrence.
    Free,
    /// Another device runs the occurrence and keeps it.
    Defer,
    /// This device starts its own run in place of the given one.
    TakeOver(&'a FocusPeerRun),
}

/// Decides whether a device on `platform` with a present user starts `occurrence_id`. It takes a
/// run over when the other device saw no input for too long, or when that device is a phone and
/// this one is a desktop, which can enforce breaks and detect idle time. A device that just woke
/// keeps its run, because its user is in front of it.
pub(super) fn peer_admission<'a>(
    peers: &'a [FocusPeerRun],
    occurrence_id: &str,
    platform: FocusPlatform,
    now_ms: i64,
) -> PeerAdmission<'a> {
    let mut runs = peers
        .iter()
        .filter(|peer| peer.occurrence_id == occurrence_id && now_ms < peer.expires_at_ms)
        .peekable();
    let Some(first) = runs.peek().copied() else {
        return PeerAdmission::Free;
    };
    let open_to_takeover = |peer: &FocusPeerRun| {
        matches!(peer.mode, FocusMode::IdlePause | FocusMode::IdleFailed)
            || (matches!(peer.mode, FocusMode::Running | FocusMode::ReturnWait)
                && peer
                    .platform
                    .is_some_and(|other| rank(other) < rank(platform)))
    };
    if runs.all(open_to_takeover) {
        PeerAdmission::TakeOver(first)
    } else {
        PeerAdmission::Defer
    }
}

/// The fresh released run `run_id` among `peers`, which this device continues on request.
pub(super) fn released_peer<'a>(
    peers: &'a [FocusPeerRun],
    run_id: &str,
    now_ms: i64,
) -> Option<&'a FocusPeerRun> {
    peers
        .iter()
        .find(|peer| peer.released && peer.run_id == run_id && now_ms < peer.expires_at_ms)
}

/// The open run of this device, as the yield rule reads it.
#[derive(Clone, Copy, Debug)]
pub(super) struct LocalRun<'a> {
    pub occurrence_id: &'a str,
    pub mode: FocusMode,
    /// Whether the application quit with the run open and no command continued it since.
    pub released: bool,
    pub platform: FocusPlatform,
    pub device_id: &'a str,
}

/// Whether a device gives its open run up to the run of another device. A run whose user left,
/// or which its application released, yields to any run that a user holds. Otherwise the higher
/// platform keeps its run, and the smaller device ID does between equal platforms. A released
/// run of another device holds nothing, because it waits for a device to continue it.
pub(super) fn yields_to_peer(peers: &[FocusPeerRun], local: LocalRun<'_>, now_ms: i64) -> bool {
    let left = local.released || is_left(local.mode);
    peers
        .iter()
        .filter(|peer| peer.occurrence_id == local.occurrence_id && now_ms < peer.expires_at_ms)
        .any(|peer| {
            let held = !peer.released
                && matches!(
                    peer.mode,
                    FocusMode::Running | FocusMode::ManualPause | FocusMode::ReturnWait
                );
            held && (left || outranks(peer, local.platform, local.device_id))
        })
}

/// Whether the device of a run in `mode` lost its user: it slept, or it saw no input.
fn is_left(mode: FocusMode) -> bool {
    matches!(
        mode,
        FocusMode::Suspended | FocusMode::IdlePause | FocusMode::IdleFailed
    )
}

fn rank(platform: FocusPlatform) -> u8 {
    match platform {
        FocusPlatform::Android => 0,
        FocusPlatform::Desktop => 1,
    }
}

/// Whether `peer` keeps the occurrence against the device `device_id` on `platform`. A peer that
/// publishes no platform counts as an equal one.
fn outranks(peer: &FocusPeerRun, platform: FocusPlatform, device_id: &str) -> bool {
    let local = rank(platform);
    let other = peer.platform.map_or(local, rank);
    other > local || (other == local && peer.device_id.as_str() < device_id)
}

#[cfg(test)]
mod tests;
