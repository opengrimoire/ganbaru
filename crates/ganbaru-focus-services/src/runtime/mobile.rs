//! Android presentation receives only canonical accepted phases and localized copy.

use ganbaru_pomodoro::{
    FocusCompanionNext, FocusExecutionError, FocusExecutionSnapshot, FocusMode, FocusPhase,
    FocusPlatform, FocusRunSnapshot, FocusSegmentSnapshot, FocusSegmentStatus, FollowedFocusRun,
    focus_announced_next,
};
use serde::{Deserialize, Serialize};

const MAX_TEXT_UTF16_UNITS: usize = 160;
const MILLIS_PER_SECOND: i64 = 1000;

/// Localized presentation values cannot supply execution state or scheduling inputs.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FocusNotificationCopy {
    channel_name: String,
    channel_description: String,
    alerts_channel_name: String,
    alerts_channel_description: String,
    focus_title: String,
    short_break_title: String,
    long_break_title: String,
    paused_text: String,
    resume_label: String,
    return_label: String,
    focus_complete_title: String,
    break_complete_title: String,
    session_complete_text: String,
    paused_reminder_title: String,
    paused_reminder_body: String,
    dismiss_prompts_label: String,
}

impl FocusNotificationCopy {
    pub fn validate(&self) -> Result<(), FocusExecutionError> {
        for value in [
            &self.channel_name,
            &self.channel_description,
            &self.alerts_channel_name,
            &self.alerts_channel_description,
            &self.focus_title,
            &self.short_break_title,
            &self.long_break_title,
            &self.paused_text,
            &self.resume_label,
            &self.return_label,
            &self.focus_complete_title,
            &self.break_complete_title,
            &self.session_complete_text,
            &self.paused_reminder_title,
            &self.paused_reminder_body,
            &self.dismiss_prompts_label,
        ] {
            if value.trim().is_empty() || value.encode_utf16().count() > MAX_TEXT_UTF16_UNITS {
                return Err(super::error(
                    ganbaru_pomodoro::FocusErrorCode::InvalidIntent,
                    "Focus notification text must contain 1 to 160 UTF-16 units",
                ));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct AcceptedPhase {
    id: String,
    phase: FocusPhase,
    rhythm_position: i64,
    starts_at_epoch_ms: i64,
    ends_at_epoch_ms: i64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AcceptedNotification {
    run_id: String,
    event_id: String,
    event_title: Option<String>,
    event_date: String,
    event_ends_at_epoch_ms: i64,
    generated_at_epoch_ms: i64,
    is_running: bool,
    /// Whether the notification may offer Resume: only a manual pause, which Resume ends.
    is_resumable: bool,
    /// Whether Android reminds the user of the paused phase until an answer: a run that the
    /// application of another device left open when it quit, which continues here on Resume. A
    /// phase that the user paused here does not remind.
    reminds_paused: bool,
    /// Whether the distraction blocker's pause setting lifts phase blocking now, computed by the
    /// shared rule so Android only applies it.
    pause_lifts_blocking: bool,
    remaining_seconds: i64,
    total_seconds: i64,
    /// The rhythm of the run. A followed run has none, because its device owns the rhythm.
    config_json: Option<String>,
    /// The phase that holds now. A break that the executing device starts without the user
    /// follows a running focus phase, so that Android shows it while the application is away.
    phases: Vec<AcceptedPhase>,
    copy: FocusNotificationCopy,
}

fn seconds(milliseconds: i64) -> i64 {
    milliseconds.saturating_add(MILLIS_PER_SECOND - 1) / MILLIS_PER_SECOND
}

/// The trimmed title within the platform limit, or `None` when nothing is left of it.
fn bounded_title(title: Option<&str>) -> Option<String> {
    let trimmed = title?.trim();
    let mut units = 0;
    let bounded: String = trimmed
        .chars()
        .take_while(|character| {
            units += character.len_utf16();
            units <= MAX_TEXT_UTF16_UNITS
        })
        .collect();
    (!bounded.is_empty()).then_some(bounded)
}

/// Waiting, failed and closed phases revoke presentation; they never publish a successor.
fn accepted_notification(
    snapshot: &FocusExecutionSnapshot,
    now: i64,
    copy: FocusNotificationCopy,
    pause_lifts_blocking: bool,
) -> Result<Option<AcceptedNotification>, FocusExecutionError> {
    copy.validate()?;
    if !matches!(
        snapshot.mode.kind(),
        FocusMode::Running | FocusMode::ManualPause | FocusMode::IdlePause | FocusMode::Suspended
    ) {
        return Ok(None);
    }
    let run = snapshot
        .run
        .as_ref()
        .ok_or_else(|| "Accepted Focus phase has no run".to_owned())?;
    let segment = snapshot
        .segment
        .as_ref()
        .ok_or_else(|| "Accepted Focus phase has no segment".to_owned())?;
    if run.ended_at_ms.is_some() || now >= run.planned_end_ms {
        return Ok(None);
    }
    if segment.run_id != run.id
        || segment.status != FocusSegmentStatus::Active
        || segment.actual_end_ms.is_some()
        || segment.actual_start_ms > now
        || segment.chosen_duration_ms <= 0
        || snapshot.observed_at_ms > now
    {
        return Err(
            "Accepted Focus phase is inconsistent with its canonical run"
                .to_owned()
                .into(),
        );
    }
    let running = snapshot.mode == FocusMode::Running;
    let phase_end = if running {
        snapshot
            .phase_deadline_ms
            .ok_or_else(|| "Running Focus phase has no accepted deadline".to_owned())?
            .min(run.planned_end_ms)
    } else {
        run.planned_end_ms
    };
    let remaining_ms = if running {
        phase_end.saturating_sub(now)
    } else {
        snapshot
            .remaining_ms
            .min(run.planned_end_ms.saturating_sub(now))
    };
    if remaining_ms <= 0 {
        return Ok(None);
    }
    notification_payload(
        run,
        segment,
        NotificationTiming {
            now,
            phase_end,
            remaining_ms,
            running,
            resumable: snapshot.mode == FocusMode::ManualPause,
            pause_lifts_blocking,
            announced: focus_announced_next(snapshot, FocusPlatform::Android),
        },
        copy,
    )
    .map(Some)
}

struct NotificationTiming {
    now: i64,
    phase_end: i64,
    remaining_ms: i64,
    running: bool,
    resumable: bool,
    pause_lifts_blocking: bool,
    /// The phase that follows the running one without the user.
    announced: Option<FocusCompanionNext>,
}

/// The current phase, and after a running focus phase the break that its device starts without
/// the user. The next focus phase is never announced, because only the user starts it.
fn shown_phases(
    current: AcceptedPhase,
    running: bool,
    announced: Option<FocusCompanionNext>,
    run_ends_at_ms: i64,
) -> Vec<AcceptedPhase> {
    let announced = announced
        .filter(|next| {
            running && current.phase == FocusPhase::Focus && next.phase != FocusPhase::Focus
        })
        .map(|next| AcceptedPhase {
            id: format!("{}:next", current.id),
            phase: next.phase,
            rhythm_position: current.rhythm_position,
            starts_at_epoch_ms: current.ends_at_epoch_ms,
            ends_at_epoch_ms: current
                .ends_at_epoch_ms
                .saturating_add(next.duration_ms)
                .min(run_ends_at_ms),
        })
        .filter(|next| next.starts_at_epoch_ms < next.ends_at_epoch_ms);
    std::iter::once(current).chain(announced).collect()
}

fn notification_payload(
    run: &FocusRunSnapshot,
    segment: &FocusSegmentSnapshot,
    timing: NotificationTiming,
    copy: FocusNotificationCopy,
) -> Result<AcceptedNotification, FocusExecutionError> {
    let total_seconds = seconds(segment.chosen_duration_ms);
    let remaining_seconds = seconds(timing.remaining_ms).min(total_seconds);
    Ok(AcceptedNotification {
        run_id: run.id.clone(),
        event_id: run
            .event_id
            .clone()
            .unwrap_or_else(|| run.occurrence_id.clone()),
        event_title: bounded_title(run.title.as_deref()),
        event_date: run.event_date.clone(),
        event_ends_at_epoch_ms: run.planned_end_ms,
        generated_at_epoch_ms: timing.now,
        is_running: timing.running,
        is_resumable: timing.resumable,
        reminds_paused: false,
        pause_lifts_blocking: timing.pause_lifts_blocking,
        remaining_seconds,
        total_seconds,
        config_json: Some(
            serde_json::to_string(&run.configuration)
                .map_err(|error| format!("Encode accepted Focus configuration: {error}"))?,
        ),
        phases: shown_phases(
            AcceptedPhase {
                id: segment.id.clone(),
                phase: segment.phase,
                rhythm_position: segment.rhythm_position,
                starts_at_epoch_ms: segment.actual_start_ms,
                ends_at_epoch_ms: timing.phase_end,
            },
            timing.running,
            timing.announced,
            run.planned_end_ms,
        ),
        copy,
    })
}

/// The phase of another device's run, shown under the same rules as a phase of this device. A
/// finished break that waits for the user there shows nothing.
fn followed_notification(
    followed: &FollowedFocusRun,
    now: i64,
    copy: FocusNotificationCopy,
    pause_lifts_blocking: bool,
) -> Result<Option<AcceptedNotification>, FocusExecutionError> {
    copy.validate()?;
    let running = followed.mode == FocusMode::Running;
    let resumable = followed.mode == FocusMode::ManualPause;
    let paused = matches!(
        followed.mode,
        FocusMode::ManualPause | FocusMode::IdlePause | FocusMode::Suspended
    );
    let remaining_ms = followed
        .paused_remaining_ms
        .unwrap_or_else(|| followed.phase_ends_at_ms.saturating_sub(now));
    if !(running || paused)
        || now >= followed.valid_until_ms
        || remaining_ms <= 0
        || followed.total_ms <= 0
    {
        return Ok(None);
    }
    let total_seconds = seconds(followed.total_ms);
    Ok(Some(AcceptedNotification {
        run_id: followed.run_id.clone(),
        event_id: followed.event_id.clone(),
        event_title: bounded_title(followed.event_title.as_deref()),
        event_date: followed.event_date.clone(),
        // A phase that stands still holds until its facts end. A running one ends by itself, so
        // the end of the run tells whether a finished break still has a focus phase to return to.
        event_ends_at_epoch_ms: if running {
            followed.run_ends_at_ms.max(followed.phase_ends_at_ms)
        } else {
            followed.phase_ends_at_ms
        },
        generated_at_epoch_ms: now,
        is_running: running,
        is_resumable: resumable,
        reminds_paused: resumable && followed.released,
        pause_lifts_blocking: paused && pause_lifts_blocking,
        remaining_seconds: seconds(remaining_ms).min(total_seconds),
        total_seconds,
        config_json: None,
        phases: shown_phases(
            AcceptedPhase {
                id: followed.phase_id.clone(),
                phase: followed.phase,
                rhythm_position: followed.rhythm_position,
                // The clock of the other device may be ahead of this one.
                starts_at_epoch_ms: followed.phase_started_at_ms.min(now),
                ends_at_epoch_ms: followed.phase_ends_at_ms,
            },
            running,
            followed.announced_next,
            followed.run_ends_at_ms,
        ),
        copy,
    }))
}

#[cfg(target_os = "android")]
/// What the notification depends on. The write time of the facts alone changes nothing shown.
fn displayed(followed: &FollowedFocusRun) -> FollowedFocusRun {
    FollowedFocusRun {
        updated_at_ms: 0,
        ..followed.clone()
    }
}

/// Canonical closed segments can deliver reminders even if their alarm was revoked first.
fn completion_notification(
    run: &FocusRunSnapshot,
    segment: &FocusSegmentSnapshot,
    now: i64,
    copy: FocusNotificationCopy,
) -> Result<AcceptedNotification, FocusExecutionError> {
    copy.validate()?;
    let ended_at = segment
        .actual_end_ms
        .ok_or_else(|| "Focus completion has no committed phase ending".to_owned())?;
    if segment.run_id != run.id
        || segment.status == FocusSegmentStatus::Active
        || ended_at <= segment.actual_start_ms
        || ended_at > now
        || ended_at > run.planned_end_ms
        || segment.chosen_duration_ms <= 0
    {
        return Err("Focus completion has no valid committed phase ending"
            .to_owned()
            .into());
    }
    notification_payload(
        run,
        segment,
        NotificationTiming {
            now: segment.actual_start_ms,
            phase_end: ended_at,
            remaining_ms: 0,
            running: false,
            resumable: false,
            pause_lifts_blocking: false,
            announced: None,
        },
        copy,
    )
}

/// Whether the run that this device shows waits for the user after a finished phase. The alert
/// that offers the return stays while it does.
fn waits_for_return(
    snapshot: &FocusExecutionSnapshot,
    followed: Option<&FollowedFocusRun>,
    now: i64,
) -> bool {
    match followed {
        Some(followed) => followed.mode == FocusMode::ReturnWait,
        None => {
            snapshot.mode == FocusMode::ReturnWait
                && snapshot
                    .run
                    .as_ref()
                    .is_some_and(|run| run.ended_at_ms.is_none() && now < run.planned_end_ms)
        }
    }
}

#[derive(Clone, PartialEq)]
struct PublishedPhase {
    generation: u64,
    revision: i64,
    run_id: Option<String>,
    phase_id: Option<String>,
    active: bool,
    followed: Option<FollowedFocusRun>,
}

/// A closed phase must follow a current accepted publication attempt, not old history.
fn newly_closed_phase<'a>(
    previous: Option<&PublishedPhase>,
    generation: u64,
    snapshot: &'a FocusExecutionSnapshot,
) -> Option<&'a FocusSegmentSnapshot> {
    let previous = previous?;
    let run = snapshot.run.as_ref()?;
    if !previous.active
        || previous.generation != generation
        || snapshot.revision <= previous.revision
        || previous.run_id.as_deref() != Some(run.id.as_str())
        || !matches!(
            snapshot.mode.kind(),
            FocusMode::Running | FocusMode::ReturnWait | FocusMode::Expired
        )
    {
        return None;
    }
    snapshot
        .segment
        .iter()
        .chain(snapshot.changed_segments.iter())
        .find(|segment| {
            Some(segment.id.as_str()) == previous.phase_id.as_deref()
                && segment.run_id == run.id
                && segment.status != FocusSegmentStatus::Active
                && segment
                    .actual_end_ms
                    .is_some_and(|end| end > segment.actual_start_ms)
        })
}

#[cfg(target_os = "android")]
#[derive(Default)]
pub(super) struct AndroidPresentation {
    copy: Option<FocusNotificationCopy>,
    published: Option<PublishedPhase>,
    last_attempted: Option<PublishedPhase>,
    pending_completion: Option<AcceptedNotification>,
    completion_captured_at: Option<std::time::Instant>,
    copy_changed: bool,
}

#[cfg(target_os = "android")]
impl AndroidPresentation {
    pub async fn configure_copy(
        &mut self,
        service: &super::FocusService,
        copy: FocusNotificationCopy,
    ) -> Result<(), FocusExecutionError> {
        copy.validate()?;
        if self.copy.as_ref() == Some(&copy) {
            return Ok(());
        }
        let host = std::sync::Arc::clone(&service.state.surroundings);
        let retained = copy.clone();
        service
            .state
            .vault
            .runtime()
            .spawn_blocking(move || host.configure_notification_copy(&retained))
            .await
            .map_err(|error| format!("Configure native Focus language: {error}"))??;
        self.copy = Some(copy);
        self.copy_changed = true;
        Ok(())
    }

    pub async fn apply(
        &mut self,
        service: &super::FocusService,
        projection: &super::FocusProjection,
        followed: Option<&FollowedFocusRun>,
        now: i64,
    ) -> Result<(), FocusExecutionError> {
        let Some(snapshot) = &projection.snapshot else {
            return Ok(());
        };
        if self.completion_captured_at.is_some_and(|captured| {
            captured.elapsed() >= std::time::Duration::from_millis(super::EFFECT_LEASE_MS as u64)
        }) {
            self.pending_completion = None;
            self.completion_captured_at = None;
        }
        let has_phase = matches!(
            snapshot.mode.kind(),
            FocusMode::Running
                | FocusMode::ManualPause
                | FocusMode::IdlePause
                | FocusMode::Suspended
        ) && snapshot
            .run
            .as_ref()
            .is_some_and(|run| run.ended_at_ms.is_none() && now < run.planned_end_ms)
            && (snapshot.mode != FocusMode::Running
                || snapshot
                    .phase_deadline_ms
                    .is_some_and(|deadline| now < deadline));
        let followed = followed.filter(|_| !has_phase);
        let waits = waits_for_return(snapshot, followed, now);
        let key = PublishedPhase {
            generation: projection.vault_generation,
            revision: snapshot.revision,
            run_id: snapshot.run.as_ref().map(|run| run.id.clone()),
            phase_id: snapshot.segment.as_ref().map(|segment| segment.id.clone()),
            active: has_phase,
            followed: followed.map(displayed),
        };
        if self.published.as_ref() == Some(&key) && !self.copy_changed {
            return Ok(());
        }
        let closed = newly_closed_phase(
            self.last_attempted.as_ref(),
            projection.vault_generation,
            snapshot,
        );
        let has_completion = closed.is_some() || self.pending_completion.is_some();
        if (has_phase || has_completion || followed.is_some()) && self.copy.is_none() {
            let host = std::sync::Arc::clone(&service.state.surroundings);
            self.copy = service
                .state
                .vault
                .runtime()
                .spawn_blocking(move || host.notification_copy())
                .await
                .map_err(|error| format!("Read native Focus language: {error}"))??;
        }
        let notification = if has_phase {
            accepted_notification(
                snapshot,
                now,
                self.copy
                    .clone()
                    .ok_or_else(|| "Focus notification language is not ready".to_owned())?,
                service
                    .state
                    .neighbors
                    .pause_lifts_blocking(snapshot.mode.kind()),
            )?
        } else if let Some(followed) = followed {
            followed_notification(
                followed,
                now,
                self.copy
                    .clone()
                    .ok_or_else(|| "Focus notification language is not ready".to_owned())?,
                service.state.neighbors.pause_lifts_blocking(followed.mode),
            )?
        } else {
            None
        };
        if let Some(closed) = closed.filter(|closed| {
            closed
                .actual_end_ms
                .is_some_and(|ended| now.saturating_sub(ended) < super::EFFECT_LEASE_MS)
        }) {
            self.pending_completion = Some(completion_notification(
                snapshot
                    .run
                    .as_ref()
                    .ok_or_else(|| "Focus completion has no canonical run".to_owned())?,
                closed,
                now,
                self.copy
                    .clone()
                    .ok_or_else(|| "Focus notification language is not ready".to_owned())?,
            )?);
            self.completion_captured_at = Some(std::time::Instant::now());
        }
        if matches!(
            snapshot.mode.kind(),
            FocusMode::Stopped | FocusMode::IdleFailed | FocusMode::Suspended
        ) || self
            .pending_completion
            .as_ref()
            .is_some_and(|completion| Some(&completion.run_id) != key.run_id.as_ref())
        {
            self.pending_completion = None;
        }
        let completion = self.pending_completion.clone();
        self.last_attempted = Some(key.clone());
        let publishing = service.clone();
        let vault_id = projection
            .vault_id
            .clone()
            .ok_or_else(|| "Focus notification has no vault".to_owned())?;
        let generation = projection.vault_generation;
        let revision = snapshot.revision;
        service
            .state
            .vault
            .runtime()
            .spawn_blocking(move || {
                if !publishing.accepts_presentation(generation, revision) {
                    return Err("Native Focus phase delivery was superseded or expired".to_owned());
                }
                if publishing.state.vault.vault_id()? != vault_id {
                    return Err("Focus notification belongs to an inactive vault".to_owned());
                }
                let host = &publishing.state.surroundings;
                let completed = completion.is_some();
                if let Some(completion) = completion {
                    host.complete_notification(&completion, generation, revision)?;
                }
                match notification {
                    Some(notification) => {
                        host.publish_notification(&notification, generation, revision)
                    }
                    None if completed => Ok(()),
                    None => host.cancel_notification(waits),
                }
            })
            .await
            .map_err(|error| format!("Publish accepted native Focus phase: {error}"))??;
        self.published = Some(key);
        self.pending_completion = None;
        self.completion_captured_at = None;
        self.copy_changed = false;
        Ok(())
    }

    pub async fn revoke(
        &mut self,
        service: &super::FocusService,
    ) -> Result<(), FocusExecutionError> {
        let host = std::sync::Arc::clone(&service.state.surroundings);
        service
            .state
            .vault
            .runtime()
            .spawn_blocking(move || host.cancel_notification(false))
            .await
            .map_err(|error| format!("Revoke native Focus phase: {error}"))??;
        self.published = None;
        self.last_attempted = None;
        self.pending_completion = None;
        self.completion_captured_at = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
