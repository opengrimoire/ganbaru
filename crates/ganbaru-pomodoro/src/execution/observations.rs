use sqlx::{Sqlite, Transaction};

use super::decisions::*;
use super::models::*;
use super::mutations::{Continuation, Session, expect_one_row};
use super::peers::{LocalRun, PeerAdmission, peer_admission, yields_to_peer};
use super::persistence::*;

const ACTIVITY_OBSERVATION_MAX_AGE_MS: i64 = 15_000;

impl Session {
    pub(super) async fn observe(
        &mut self,
        tx: &mut Transaction<'_, Sqlite>,
        observation: &FocusObservation,
        context: &FocusExecutionContext,
    ) -> Result<bool, FocusExecutionError> {
        let now_ms = context.now_ms;
        if matches!(observation, FocusObservation::Recover) {
            return self.recover(tx, context).await;
        }
        if matches!(observation, FocusObservation::Release) {
            return self.release(tx, now_ms).await;
        }
        // Suspend evidence is recorded before expiry, excluding the away interval.
        if let FocusObservation::Suspend {
            started_at_ms,
            returned_at_ms,
        } = observation
        {
            return self
                .suspend(tx, *started_at_ms, *returned_at_ms, now_ms)
                .await;
        }
        let expired = self.expire(tx, now_ms).await?;
        let reconciled = if expired {
            false
        } else {
            self.reconcile_calendar(tx, context).await?
        };
        // A run that another device keeps ends here like an expired one: nothing below acts on it.
        let expired = expired || self.yield_to_peer(tx, context).await?;
        // The run that continues a released one arrives with other synced rows, which the
        // runtime reports as one of these observations.
        let expired = expired
            || (matches!(
                observation,
                FocusObservation::CalendarChanged | FocusObservation::PeerRunsChanged
            ) && self.yield_to_successor(tx, now_ms).await?);
        match observation {
            FocusObservation::AutomaticAdmission(activity) => {
                if self
                    .run
                    .as_ref()
                    .is_some_and(|run| run.ended_at_ms.is_none())
                    || self.state.automatic_admission_suppressed
                {
                    return Ok(expired || reconciled);
                }
                let Some(commitment) = &context.commitment else {
                    return Ok(expired || reconciled);
                };
                let admission = peer_admission(
                    &context.peer_runs,
                    &commitment.occurrence_id,
                    context.platform,
                    now_ms,
                );
                // A run on another device shows that the user started the occurrence again, so
                // a dismissal counts only while no device runs it.
                let dismissed = self.state.dismissed_occurrence_id.as_deref()
                    == Some(&commitment.occurrence_id);
                if admission == PeerAdmission::Defer
                    || (admission == PeerAdmission::Free && dismissed)
                {
                    return Ok(expired || reconciled);
                }
                // Desktop needs input after the event began; on Android the open
                // application is the presence evidence, so a due event starts while
                // it is in the foreground and never from the background.
                let present = match context.platform {
                    FocusPlatform::Desktop => {
                        is_fresh_observation(activity, now_ms)
                            && crate::admission::automatic_start_allowed(
                                self.state.last_transition_at_ms.max(commitment.start_ms),
                                activity.observed_at_ms,
                                activity.idle_ms.and_then(|value| u64::try_from(value).ok()),
                            )
                    }
                    FocusPlatform::Android => {
                        context.foreground && is_recent_observation(activity, now_ms)
                    }
                };
                if !present {
                    return Ok(expired || reconciled);
                }
                let (trigger, continuation) = match admission {
                    PeerAdmission::Defer => return Ok(expired || reconciled),
                    PeerAdmission::TakeOver(peer) => (
                        "reconfigure",
                        Some(peer.continuation(&commitment.configuration, now_ms)),
                    ),
                    PeerAdmission::Free => {
                        // A stop is a stop on every device, also on one that opens later.
                        if occurrence_was_stopped(tx, &commitment.occurrence_id).await? {
                            self.state.dismissed_occurrence_id =
                                Some(commitment.occurrence_id.clone());
                            return Ok(true);
                        }
                        match self.adjacent_continuation(commitment, now_ms)? {
                            Some(continuation) => ("block_transition", Some(continuation)),
                            None => ("block_auto", None),
                        }
                    }
                };
                self.start_run(tx, commitment, now_ms, trigger, continuation)
                    .await?;
                Ok(true)
            }
            FocusObservation::PeerRunsChanged => Ok(expired || reconciled),
            FocusObservation::PeerRunEnded { occurrence_id } => {
                let commits = context
                    .commitment
                    .as_ref()
                    .is_some_and(|commitment| &commitment.occurrence_id == occurrence_id);
                let is_open = self
                    .run
                    .as_ref()
                    .is_some_and(|run| run.ended_at_ms.is_none());
                let is_dismissed =
                    self.state.dismissed_occurrence_id.as_ref() == Some(occurrence_id);
                // The session ended for the user on every device, so this one starts no run of
                // the occurrence by itself.
                if commits && !is_open && !is_dismissed {
                    self.state.dismissed_occurrence_id = Some(occurrence_id.clone());
                    return Ok(true);
                }
                Ok(expired || reconciled)
            }
            FocusObservation::CalendarChanged => {
                if expired {
                    return Ok(true);
                }
                Ok(reconciled)
            }
            FocusObservation::Activity(activity) => {
                if expired {
                    return Ok(true);
                }
                Ok(self.observe_activity(tx, activity, context).await? || reconciled)
            }
            FocusObservation::IdleOverlayVisible {
                run_id,
                segment_id,
                detected_at_ms,
            } => {
                let matches_episode = self.state.run_id.as_ref() == Some(run_id)
                    && self.state.segment_id.as_ref() == Some(segment_id)
                    && *detected_at_ms <= now_ms;
                let FocusModeState::IdlePause {
                    idle_detected_at_ms,
                    idle_overlay_visible_at_ms: visible @ None,
                    ..
                } = &mut self.state.mode
                else {
                    return Ok(expired || reconciled);
                };
                if expired || !matches_episode || *idle_detected_at_ms != *detected_at_ms {
                    return Ok(expired || reconciled);
                }
                *visible = Some(now_ms);
                Ok(true)
            }
            FocusObservation::IdleGraceElapsed {
                run_id,
                segment_id,
                visible_at_ms,
                elapsed_ms,
            } => {
                let FocusModeState::IdlePause {
                    idle_started_at_ms,
                    idle_detected_at_ms,
                    idle_overlay_visible_at_ms: Some(shown_at_ms),
                    paused_prompts_dismissed,
                } = self.state.mode
                else {
                    return Ok(expired || reconciled);
                };
                if expired
                    || self.state.run_id.as_ref() != Some(run_id)
                    || self.state.segment_id.as_ref() != Some(segment_id)
                    || shown_at_ms != *visible_at_ms
                    || *elapsed_ms < FOCUS_IDLE_FAILURE_GRACE_MS
                {
                    return Ok(expired || reconciled);
                }
                let failed_at_ms = idle_started_at_ms;
                self.close_segment(
                    tx,
                    failed_at_ms,
                    FocusSegmentStatus::Interrupted,
                    "focus_failed",
                )
                .await?;
                self.enter_mode(FocusModeState::IdleFailed {
                    idle_started_at_ms,
                    idle_detected_at_ms,
                    focus_failed_at_ms: failed_at_ms,
                    paused_prompts_dismissed,
                })?;
                Ok(true)
            }
            FocusObservation::Deadline | FocusObservation::ForegroundChanged { .. } => {
                if expired {
                    return Ok(true);
                }
                if self.state.mode == FocusMode::Running {
                    let segment = self.active_segment()?;
                    if now_ms >= segment.planned_end_ms {
                        // The phase ended while the application was away. Opening it is not
                        // acceptance of the next focus phase.
                        if context.platform == FocusPlatform::Android
                            && matches!(observation, FocusObservation::ForegroundChanged { .. })
                        {
                            self.complete_unattended(tx, now_ms).await?;
                        } else {
                            self.advance(tx, now_ms, false, context).await?;
                        }
                        return Ok(true);
                    }
                }
                Ok(reconciled)
            }
            FocusObservation::Heartbeat => {
                if !expired {
                    if let Some(run) = self.run.as_ref().filter(|run| run.ended_at_ms.is_none()) {
                        let beat = sqlx::query("UPDATE pomodoro_runs SET last_heartbeat = ? WHERE id = ? AND ended_at IS NULL")
                            .bind(format_timestamp(now_ms)?).bind(&run.id).execute(&mut **tx).await
                            .map_err(|error| format!("Persist native Focus heartbeat: {error}"))?;
                        expect_one_row(beat, "Persist native Focus heartbeat")?;
                    }
                }
                Ok(expired || reconciled)
            }
            FocusObservation::Recover
            | FocusObservation::Release
            | FocusObservation::Suspend { .. } => {
                unreachable!("handled before expiry")
            }
        }
    }

    /// Closes the open run when another device keeps the run of the same occurrence; see
    /// [`yields_to_peer`]. The run closes like a reconfigured one, because the session goes on.
    async fn yield_to_peer(
        &mut self,
        tx: &mut Transaction<'_, Sqlite>,
        context: &FocusExecutionContext,
    ) -> Result<bool, FocusExecutionError> {
        let Some(run) = self.run.as_ref().filter(|run| run.ended_at_ms.is_none()) else {
            return Ok(false);
        };
        let Some(device_id) = context.device_id.as_deref() else {
            return Ok(false);
        };
        let local = LocalRun {
            occurrence_id: &run.occurrence_id,
            mode: self.state.mode.kind(),
            released: self.state.releases(Some(run)),
            platform: context.platform,
            device_id,
        };
        if !yields_to_peer(&context.peer_runs, local, context.now_ms) {
            return Ok(false);
        }
        self.close_run(
            tx,
            context.now_ms,
            "reconfigured",
            "reconfigured",
            "reconfigure",
            FocusModeState::Stopped,
        )
        .await?;
        Ok(true)
    }

    /// Closes the released open run when a run of another device continues it. That run can be
    /// closed already, so no activity row names it and [`Self::yield_to_peer`] cannot see it.
    async fn yield_to_successor(
        &mut self,
        tx: &mut Transaction<'_, Sqlite>,
        now_ms: i64,
    ) -> Result<bool, FocusExecutionError> {
        let Some(run) = self.run.as_ref().filter(|run| run.ended_at_ms.is_none()) else {
            return Ok(false);
        };
        if !self.state.releases(Some(run))
            || continued_at_ms(tx, &run.occurrence_id, &run.id)
                .await?
                .is_none()
        {
            return Ok(false);
        }
        self.close_run(
            tx,
            now_ms,
            "reconfigured",
            "reconfigured",
            "reconfigure",
            FocusModeState::Stopped,
        )
        .await?;
        Ok(true)
    }

    /// Hands the open run to the user when the application quits in order. Focus time stops,
    /// because nobody is known to work, and a break goes on, because rest needs no application.
    /// The run stays open and released, so this device continues it after a restart and any
    /// other device does on request.
    async fn release(
        &mut self,
        tx: &mut Transaction<'_, Sqlite>,
        now_ms: i64,
    ) -> Result<bool, FocusExecutionError> {
        if self
            .run
            .as_ref()
            .is_none_or(|run| run.ended_at_ms.is_some())
        {
            return Ok(false);
        }
        if self.expire(tx, now_ms).await? {
            return Ok(true);
        }
        if self.state.mode == FocusMode::Running {
            let segment = self.active_segment()?;
            if now_ms >= segment.planned_end_ms {
                self.complete_unattended(tx, now_ms).await?;
            } else if segment.phase == FocusPhase::Focus {
                self.pause(tx, now_ms, now_ms, "manual").await?;
                self.enter_mode(FocusModeState::ManualPause {
                    paused_prompts_dismissed: false,
                })?;
            }
        }
        // A run whose user left is open to any present device already; see `peer_admission`.
        if !matches!(
            self.state.mode.kind(),
            FocusMode::Running | FocusMode::ManualPause | FocusMode::ReturnWait
        ) {
            return Ok(false);
        }
        let run_id = self.live_run()?.id.clone();
        if self.state.released_run_id.as_ref() == Some(&run_id) {
            return Ok(false);
        }
        self.state.released_run_id = Some(run_id);
        Ok(true)
    }

    async fn observe_activity(
        &mut self,
        tx: &mut Transaction<'_, Sqlite>,
        activity: &FocusActivityObservation,
        context: &FocusExecutionContext,
    ) -> Result<bool, FocusExecutionError> {
        let unavailable = activity.idle_ms.is_none_or(|idle| idle < 0)
            || !is_fresh_observation(activity, context.now_ms);
        let changed = self.state.activity_source_unavailable != unavailable;
        self.state.activity_source_unavailable = unavailable;
        if unavailable
            || self.state.mode != FocusMode::Running
            || activity.webcam_in_use
            || context.platform != FocusPlatform::Desktop
        {
            return Ok(changed);
        }
        let Some(run) = self.run.as_ref().filter(|run| run.ended_at_ms.is_none()) else {
            return Ok(changed);
        };
        let timeout_minutes = if self.state.idle_timeout_override_set {
            self.state.idle_timeout_override_minutes
        } else {
            run.configuration.idle_timeout_minutes
        };
        let Some(timeout_minutes) = timeout_minutes else {
            return Ok(changed);
        };
        if self.active_segment()?.phase != FocusPhase::Focus {
            return Ok(changed);
        }
        let Some(idle_ms) = activity.idle_ms else {
            return Ok(changed);
        };
        if idle_ms < timeout_minutes.saturating_mul(60_000) {
            return Ok(changed);
        }
        let pause_started_at_ms = self
            .pause(
                tx,
                activity.observed_at_ms.saturating_sub(idle_ms),
                context.now_ms,
                "idle",
            )
            .await?;
        self.record_event(
            tx,
            "idle_detected",
            context.now_ms,
            Some("idle"),
            Some(context.now_ms.saturating_sub(pause_started_at_ms)),
        )
        .await?;
        self.enter_mode(FocusModeState::IdlePause {
            idle_started_at_ms: pause_started_at_ms,
            idle_detected_at_ms: context.now_ms,
            idle_overlay_visible_at_ms: None,
            paused_prompts_dismissed: false,
        })?;
        Ok(true)
    }

    async fn suspend(
        &mut self,
        tx: &mut Transaction<'_, Sqlite>,
        started_at_ms: i64,
        returned_at_ms: i64,
        now_ms: i64,
    ) -> Result<bool, FocusExecutionError> {
        if started_at_ms < 0 || returned_at_ms < started_at_ms || returned_at_ms > now_ms {
            return Err(invalid_state("Native Focus suspend observation is invalid"));
        }
        if self
            .run
            .as_ref()
            .is_none_or(|run| run.ended_at_ms.is_some())
        {
            return Ok(false);
        }
        let end_ms = self.live_run()?.planned_end_ms;
        // An absence that ended before this segment started says nothing about the segment.
        let precedes_segment = self
            .segment
            .as_ref()
            .is_some_and(|segment| returned_at_ms <= segment.actual_start_ms);
        if self.state.mode != FocusMode::Running || precedes_segment {
            return self.expire(tx, now_ms).await;
        }
        let pause_started_at_ms = self
            .pause(
                tx,
                started_at_ms.min(end_ms),
                returned_at_ms.min(end_ms),
                "suspend",
            )
            .await?;
        self.record_event(
            tx,
            "suspend_detected",
            pause_started_at_ms,
            Some("suspend"),
            Some(returned_at_ms.saturating_sub(pause_started_at_ms)),
        )
        .await?;
        self.enter_mode(FocusModeState::Suspended {
            suspend_started_at_ms: pause_started_at_ms,
            suspend_returned_at_ms: returned_at_ms,
            paused_prompts_dismissed: false,
        })?;
        self.expire(tx, now_ms).await?;
        Ok(true)
    }

    pub(super) async fn reconcile_calendar(
        &mut self,
        tx: &mut Transaction<'_, Sqlite>,
        context: &FocusExecutionContext,
    ) -> Result<bool, FocusExecutionError> {
        let Some(run) = self.run.as_ref().filter(|run| run.ended_at_ms.is_none()) else {
            return Ok(false);
        };
        let Some(commitment) = context
            .commitment
            .as_ref()
            .filter(|commitment| commitment.occurrence_id == run.occurrence_id)
        else {
            self.close_run(
                tx,
                context.now_ms,
                "interrupted",
                "stopped",
                "stop",
                FocusModeState::Stopped,
            )
            .await?;
            return Ok(true);
        };
        if commitment.end_ms <= context.now_ms {
            self.close_run(
                tx,
                commitment.end_ms,
                "completed",
                "event_expired",
                "complete",
                FocusModeState::Expired,
            )
            .await?;
            return Ok(true);
        }
        validate_commitment(commitment, context.now_ms)?;
        let deadline_changed = run.planned_end_ms != commitment.end_ms;
        let config_changed = self
            .state
            .calendar_configuration
            .as_ref()
            .unwrap_or(&run.configuration)
            != &commitment.configuration;
        if deadline_changed {
            let refreshed = sqlx::query(
                "UPDATE pomodoro_runs SET planned_end = ? WHERE id = ? AND ended_at IS NULL",
            )
            .bind(format_timestamp(commitment.end_ms)?)
            .bind(&run.id)
            .execute(&mut **tx)
            .await
            .map_err(|error| format!("Refresh canonical Focus event deadline: {error}"))?;
            expect_one_row(refreshed, "Refresh canonical Focus event deadline")?;
            self.run
                .as_mut()
                .ok_or_else(|| invalid_state("Focus run disappeared"))?
                .planned_end_ms = commitment.end_ms;
        }
        if !config_changed
            || matches!(
                self.state.mode.kind(),
                FocusMode::ReturnWait | FocusMode::IdleFailed
            )
        {
            if deadline_changed
                && self
                    .segment
                    .as_ref()
                    .is_some_and(|segment| segment.status == FocusSegmentStatus::Active)
            {
                self.update_deadline(tx, context.now_ms).await?;
            }
            return Ok(deadline_changed);
        }
        let segment = self.active_segment()?;
        let run = self.live_run()?;
        let elapsed_ms = segment_elapsed_ms(segment, context.now_ms)?
            .saturating_add(inherited_phase_ms(run, segment));
        let position = normalize_position(&commitment.configuration, segment.rhythm_position);
        let prior_mode = self.state.mode.clone();
        let mut continuation = Continuation {
            run_id: Some(run.id.clone()),
            phase: segment.phase,
            position,
            focus_elapsed_ms: if segment.phase == FocusPhase::Focus {
                elapsed_ms
            } else {
                0
            },
            phase_elapsed_ms: elapsed_ms,
            awaits_return: false,
        };
        let due =
            elapsed_ms >= phase_duration_ms(&commitment.configuration, segment.phase, position);
        if due && segment.phase == FocusPhase::Focus {
            continuation.phase = break_phase(&commitment.configuration, position);
            continuation.phase_elapsed_ms = 0;
        } else if due {
            // A shorter break ends the already accepted phase. The next focus is
            // still gated by explicit return; no zero-duration phase is fabricated.
            self.close_segment(
                tx,
                context.now_ms,
                FocusSegmentStatus::Completed,
                "completed",
            )
            .await?;
            self.enter_mode(FocusModeState::ReturnWait {
                return_started_at_ms: context.now_ms,
                paused_prompts_dismissed: false,
            })?;
            return Ok(true);
        }
        self.close_run(
            tx,
            context.now_ms,
            "reconfigured",
            "reconfigured",
            "reconfigure",
            FocusModeState::Stopped,
        )
        .await?;
        self.start_run(
            tx,
            commitment,
            context.now_ms,
            "reconfigure",
            Some(continuation),
        )
        .await?;
        if !due
            && let Some((reason, carried)) =
                prior_mode.carried_into_reconfigured_run(context.now_ms)
        {
            self.pause(tx, context.now_ms, context.now_ms, reason)
                .await?;
            self.enter_mode(carried)?;
        }
        Ok(true)
    }

    fn adjacent_continuation(
        &self,
        commitment: &FocusCommitment,
        now_ms: i64,
    ) -> Result<Option<Continuation>, FocusExecutionError> {
        let Some(run) = &self.run else {
            return Ok(None);
        };
        let Some(segment) = &self.segment else {
            return Ok(None);
        };
        if run.occurrence_id == commitment.occurrence_id
            || run.planned_end_ms < commitment.start_ms
            || self.state.mode != FocusMode::Expired
            || segment.phase != FocusPhase::Focus
        {
            return Ok(None);
        }
        let elapsed_ms =
            segment_elapsed_ms(segment, now_ms)?.saturating_add(inherited_phase_ms(run, segment));
        let position = normalize_position(&commitment.configuration, segment.rhythm_position);
        let due =
            elapsed_ms >= phase_duration_ms(&commitment.configuration, FocusPhase::Focus, position);
        Ok(Some(Continuation {
            run_id: Some(run.id.clone()),
            phase: if due {
                break_phase(&commitment.configuration, position)
            } else {
                FocusPhase::Focus
            },
            position,
            focus_elapsed_ms: elapsed_ms,
            phase_elapsed_ms: if due { 0 } else { elapsed_ms },
            awaits_return: false,
        }))
    }

    async fn recover(
        &mut self,
        tx: &mut Transaction<'_, Sqlite>,
        context: &FocusExecutionContext,
    ) -> Result<bool, FocusExecutionError> {
        // Visibility belongs to the live controller, never a previous process or device.
        if let FocusModeState::IdlePause {
            idle_overlay_visible_at_ms,
            ..
        } = &mut self.state.mode
        {
            *idle_overlay_visible_at_ms = None;
        }
        let released = self.state.releases(self.run.as_ref());
        if released && self.yield_to_successor(tx, context.now_ms).await? {
            return Ok(true);
        }
        let Some(run) = self.run.as_ref().filter(|run| run.ended_at_ms.is_none()) else {
            return Ok(false);
        };
        // A released run closed in order, so it is no crash and its user decides what follows.
        if context.platform == FocusPlatform::Desktop && !released {
            let heartbeat = sqlx::query_scalar::<_, String>(
                "SELECT last_heartbeat FROM pomodoro_runs WHERE id = ?",
            )
            .bind(&run.id)
            .fetch_one(&mut **tx)
            .await
            .map_err(|error| format!("Read Focus recovery heartbeat: {error}"))?;
            let cutoff = parse_timestamp_ms(&heartbeat)?
                .max(run.started_at_ms)
                .min(context.now_ms)
                .min(run.planned_end_ms);
            self.close_run(
                tx,
                cutoff,
                "interrupted",
                "crash_recovery",
                "crash_recovery",
                FocusModeState::Stopped,
            )
            .await?;
            return Ok(true);
        }
        if self.expire(tx, context.now_ms).await? {
            return Ok(true);
        }
        if self.segment.is_none() {
            self.close_run(
                tx,
                context.now_ms,
                "interrupted",
                "crash_recovery",
                "crash_recovery",
                FocusModeState::Stopped,
            )
            .await?;
            return Ok(true);
        }
        if self.state.mode == FocusMode::Running {
            let segment = self.active_segment()?;
            if context.now_ms >= segment.planned_end_ms {
                self.complete_unattended(tx, context.now_ms).await?;
            }
        }
        Ok(true)
    }
}

/// An observation taken no later than now and at most `ACTIVITY_OBSERVATION_MAX_AGE_MS` ago.
fn is_recent_observation(activity: &FocusActivityObservation, now_ms: i64) -> bool {
    activity.observed_at_ms <= now_ms
        && now_ms.saturating_sub(activity.observed_at_ms) <= ACTIVITY_OBSERVATION_MAX_AGE_MS
}

fn is_fresh_observation(activity: &FocusActivityObservation, now_ms: i64) -> bool {
    is_recent_observation(activity, now_ms)
        && activity
            .idle_ms
            .is_some_and(|idle| idle >= 0 && idle <= activity.observed_at_ms)
}
