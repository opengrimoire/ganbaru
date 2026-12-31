//! Calendar Save shares the Focus owner queue, transaction and publication fence.

use super::*;
use ganbaru_calendar::events::commit::{
    CommitFailure, CommitReceipt, CommitReply, CommitRequest, DeletionLease,
};

const DELETE_UNDO_LIFETIME: Duration = Duration::from_secs(5);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DismissUndoRequest {
    vault_id: String,
    vault_generation: u64,
    delete_command_id: String,
}

/// One generation-fenced, monotonic process-local opportunity. A prospective
/// slot survives an uncertain COMMIT so the receipt can confirm its acceptance.
pub(super) struct UndoSlot {
    vault_id: String,
    generation: u64,
    delete_command_id: String,
    delete_intent_hash: String,
    window: UndoWindow,
    preimage: Arc<ganbaru_calendar::events::deletion::UndoPreimage>,
}

/// Whether the deletion that owns a slot is known to have committed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UndoArming {
    /// Installed before COMMIT with a capped lifetime. Every Undo still confirms the
    /// deletion receipt inside its own transaction.
    Prospective,
    /// The deletion's COMMIT returned; the full opportunity started then.
    Confirmed,
}

/// The monotonic and wall-clock bounds of one Undo opportunity and its arming phase.
#[derive(Clone, Copy, Debug)]
struct UndoWindow {
    arming: UndoArming,
    expires_at: Instant,
    started_wall_ms: i64,
}

impl UndoWindow {
    fn prospective(now: Instant, wall_ms: i64) -> Self {
        Self {
            arming: UndoArming::Prospective,
            expires_at: now + DELETE_UNDO_LIFETIME,
            started_wall_ms: wall_ms,
        }
    }

    /// The only move out of `Prospective`: starts the normal opportunity once the deletion
    /// commit is confirmed. Returns false when the window cannot be armed, which revokes it.
    /// A confirmed window never renews, so receipt retries cannot extend it.
    fn confirm(&mut self, now: Instant, wall_ms: Option<i64>) -> bool {
        if self.arming == UndoArming::Confirmed {
            return true;
        }
        let Some(wall_ms) = wall_ms else {
            return false;
        };
        *self = Self {
            arming: UndoArming::Confirmed,
            expires_at: now + DELETE_UNDO_LIFETIME,
            started_wall_ms: wall_ms,
        };
        true
    }

    fn remaining(&self, now: Instant, wall_ms: Option<i64>) -> Option<Duration> {
        undo_remaining(self.expires_at, self.started_wall_ms, now, wall_ms?)
    }
}

impl UndoSlot {
    pub(super) fn deadline(&self) -> Instant {
        self.window.expires_at
    }

    fn verify(
        &self,
        request: &CommitRequest,
        now: Instant,
        wall_ms: Option<i64>,
    ) -> Result<(), String> {
        self.remaining(now, wall_ms)
            .ok_or("Calendar Undo has expired or its native clock is unavailable")?;
        verify_undo_scope(
            request,
            &self.vault_id,
            self.generation,
            &self.delete_command_id,
            &self.preimage.review_revision,
            self.window.expires_at,
            now,
        )
    }

    fn remaining(&self, now: Instant, wall_ms: Option<i64>) -> Option<Duration> {
        self.window.remaining(now, wall_ms)
    }

    async fn prepare(
        &self,
        request: &CommitRequest,
        tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        wall_ms: Option<i64>,
    ) -> Result<ganbaru_calendar::events::commit::PreparedCommit, String> {
        self.verify(request, Instant::now(), wall_ms)?;
        confirm_delete_receipt(
            tx,
            &self.delete_command_id,
            &self.delete_intent_hash,
            &self.preimage.review_revision,
        )
        .await?;
        self.preimage
            .clone()
            .prepare(tx, request.command_id())
            .await
    }
}

/// Sync holds a deleted event as long as its Undo opportunity, on the wall clock sync seals by.
fn deletion_lease(now_ms: i64) -> Result<DeletionLease, String> {
    let now_ms = u64::try_from(now_ms).map_err(|_| "The system clock is before 1970")?;
    let lifetime = u64::try_from(DELETE_UNDO_LIFETIME.as_millis())
        .map_err(|_| "Calendar Undo lifetime is out of range")?;
    Ok(DeletionLease {
        now_ms,
        until_ms: now_ms.saturating_add(lifetime),
    })
}

/// A civil clock can shorten this lease, but cannot extend it across sleep or
/// clock rollback when the platform's monotonic clock does not include suspend.
fn undo_remaining(
    expires_at: Instant,
    started_wall_ms: i64,
    now: Instant,
    wall_ms: i64,
) -> Option<Duration> {
    let elapsed = wall_ms.checked_sub(started_wall_ms)?;
    let elapsed = Duration::from_millis(u64::try_from(elapsed).ok()?);
    let wall_remaining = DELETE_UNDO_LIFETIME.checked_sub(elapsed)?;
    let remaining = expires_at.checked_duration_since(now)?.min(wall_remaining);
    (!remaining.is_zero()).then_some(remaining)
}

fn verify_undo_scope(
    request: &CommitRequest,
    vault_id: &str,
    generation: u64,
    delete_command_id: &str,
    review_revision: &str,
    expires_at: Instant,
    now: Instant,
) -> Result<(), String> {
    if now >= expires_at {
        return Err("Calendar Undo has expired".into());
    }
    if request.vault_id != vault_id
        || request.vault_generation != generation
        || request.undo_target() != Some(delete_command_id)
    {
        return Err("Calendar Undo belongs to a different operation or vault generation".into());
    }
    request.verify_undo_review(review_revision)
}

async fn confirm_delete_receipt(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    command_id: &str,
    expected_hash: &str,
    review_revision: &str,
) -> Result<(), String> {
    let row: Option<(Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT
        CASE WHEN length(CAST(intent_hash AS BLOB))=64 THEN intent_hash END,
        CASE WHEN length(CAST(result_json AS BLOB))<=?2 THEN result_json END
        FROM calendar_edit_receipts WHERE command_id=?1",
    )
    .bind(command_id)
    .bind(ganbaru_calendar::events::commit::MAX_RECEIPT_BYTES as i64)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| format!("confirm Calendar deletion before Undo: {error}"))?;
    let Some((Some(hash), Some(result))) = row else {
        return Err("Calendar deletion has no readable accepted receipt; its preimage cannot authorize Undo".into());
    };
    // Decode only the acceptance identity. Unrelated result vectors cannot
    // inflate allocations while checking this bounded persisted receipt.
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct DeleteAcceptance {
        command_id: String,
        undo_review_revision: Option<String>,
    }
    let permit =
        receipt_worker_permit().map_err(|_| "Calendar deletion acceptance verification is busy")?;
    let worker = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        serde_json::from_str::<DeleteAcceptance>(&result)
            .map_err(|error| format!("decode Calendar deletion acceptance before Undo: {error}"))
    });
    let receipt = tokio::time::timeout(
        ganbaru_calendar::events::scope::SCOPE_WORKER_TIMEOUT,
        worker,
    )
    .await
    .map_err(|_| "Calendar deletion acceptance verification timed out")?
    .map_err(|error| format!("Calendar deletion acceptance worker: {error}"))??;
    if hash != expected_hash
        || receipt.command_id != command_id
        || receipt.undo_review_revision.as_deref() != Some(review_revision)
    {
        return Err("Calendar deletion receipt belongs to a different preimage".into());
    }
    Ok(())
}

impl FocusService {
    /// Dismiss only the named process-local opportunity; a delayed older toast
    /// cannot discard a newer deletion or mutate durable data.
    pub async fn dismiss_delete_undo(&self, request: DismissUndoRequest) -> Result<(), String> {
        ganbaru_calendar::events::commit::validate_command_id(&request.delete_command_id)?;
        if request.vault_id.is_empty()
            || request.vault_id.len() > 1_024
            || request.vault_id.chars().any(char::is_control)
            || request.vault_generation == 0
        {
            return Err("Invalid Calendar Undo dismissal scope".into());
        }
        self.request(Request::CalendarDismissUndo {
            vault_id: request.vault_id,
            generation: request.vault_generation,
            delete_command_id: request.delete_command_id,
        })
        .await
        .map(|_| ())
        .map_err(|error| error.message)
    }

    /// Capture the current owner and its effective clock, then let preview workers
    /// proceed independently. Recurrence CPU work never runs in the execution queue.
    pub async fn calendar_review_context(&self) -> Result<(String, u64, i64), String> {
        let projection = self
            .request(Request::CalendarReview)
            .await
            .map_err(|error| error.message)?
            .projection;
        let vault_id = projection
            .vault_id
            .ok_or("Calendar preview has no active vault")?;
        let clock = self.now_ms().map_err(|error| error.message)?.max(
            projection
                .snapshot
                .as_ref()
                .map_or(0, |snapshot| snapshot.observed_at_ms),
        );
        Ok((vault_id, projection.vault_generation, clock))
    }

    /// Backpressure precedes queueing. Dropping IPC cannot cancel an accepted write;
    /// its durable receipt resolves a retry after a lost response.
    pub async fn commit_calendar_edit(
        &self,
        request: CommitRequest,
    ) -> Result<CommitReply, CommitFailure> {
        request.validate()?;
        let (response, receive) = oneshot::channel();
        self.state
            .sender
            .try_send(Message {
                request: Request::CalendarEdit {
                    request: Box::new(request),
                    response,
                },
                response: None,
            })
            .map_err(|_| {
                CommitFailure::unknown(
                    "Native Focus command queue is busy; retry this Calendar save",
                )
            })?;
        receive.await.map_err(|_| {
            CommitFailure::unknown("Native Calendar owner stopped before returning its receipt")
        })?
    }
}

fn receipt_worker_permit() -> Result<tokio::sync::OwnedSemaphorePermit, CommitFailure> {
    ganbaru_calendar::events::scope::SCOPE_GATE
        .try_acquire()
        .map_err(|_| {
            CommitFailure::unknown("Calendar receipt verification is busy; retry this Save")
        })
}

impl Owner {
    pub(super) fn dismiss_calendar_undo(
        &mut self,
        vault_id: &str,
        generation: u64,
        command_id: &str,
    ) {
        if self.calendar_undo.as_ref().is_some_and(|slot| {
            dismissal_matches(
                &slot.vault_id,
                slot.generation,
                &slot.delete_command_id,
                vault_id,
                generation,
                command_id,
            )
        }) {
            self.calendar_undo = None;
        }
    }
    fn calendar_reply(&self, receipt: CommitReceipt) -> CommitReply {
        let undo_available_for_ms = self
            .calendar_undo
            .as_ref()
            .filter(|slot| {
                slot.delete_command_id == receipt.command_id
                    && slot.generation == self.projection.vault_generation
                    && self.projection.vault_id.as_deref() == Some(slot.vault_id.as_str())
                    && receipt.undo_review_revision.as_deref()
                        == Some(slot.preimage.review_revision.as_str())
                    && !self.frozen()
                    && !self.freeze_requested()
            })
            .and_then(|slot| slot.remaining(Instant::now(), self.service.now_ms().ok()))
            .and_then(|remaining| u64::try_from(remaining.as_millis()).ok())
            .filter(|remaining| *remaining > 0);
        CommitReply {
            receipt,
            undo_available_for_ms,
        }
    }

    pub(super) fn prune_calendar_undo(&mut self) {
        if self.calendar_undo.as_ref().is_some_and(|slot| {
            slot.remaining(Instant::now(), self.service.now_ms().ok())
                .is_none()
                || self.projection.vault_id.as_deref() != Some(slot.vault_id.as_str())
                || self.projection.vault_generation != slot.generation
                || self.frozen()
                || self.freeze_requested()
        }) {
            self.calendar_undo = None;
        }
    }

    pub(super) async fn calendar_edit(
        &mut self,
        request: CommitRequest,
    ) -> Result<CommitReply, CommitFailure> {
        // Only the authorized receipt lookup proves a failed retry did not already
        // commit, so every preflight failure leaves its outcome unknown.
        match self
            .calendar_preflight(&request)
            .await
            .map_err(CommitFailure::mark_uncertain)?
        {
            CalendarPreflight::Replayed(reply) => Ok(reply),
            CalendarPreflight::Fresh(fresh) => self.calendar_write(request, fresh).await,
        }
    }

    /// Opens the vault and looks up the request's receipt. A found receipt replays its
    /// committed reply; otherwise the write continues in the returned transaction.
    async fn calendar_preflight(
        &mut self,
        request: &CommitRequest,
    ) -> Result<CalendarPreflight, CommitFailure> {
        if self.frozen() || self.freeze_requested() {
            return Err("Calendar saving is suspended while the vault changes".into());
        }
        self.ensure_context(false)
            .await
            .map_err(|error| error.message)?;
        self.verify_authority().map_err(|error| error.message)?;
        if self.projection.vault_id.as_deref() != Some(&request.vault_id) {
            return Err("Calendar save belongs to a different vault".into());
        }
        let _permit = self
            .service
            .state
            .vault
            .write_fence()
            .acquire_managed_write()?;
        let pool = self
            .pool
            .as_ref()
            .cloned()
            .ok_or("Calendar vault is unavailable")?;
        let mut tx = pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(|error| format!("begin Calendar Save: {error}"))?;
        if let Some(receipt) = request
            .read_receipt(&mut tx)
            .await
            .map_err(CommitFailure::unknown)?
        {
            self.verify_authority()
                .map_err(|error| CommitFailure::unknown(error.message))?;
            tx.commit().await.map_err(|error| {
                CommitFailure::unknown(format!("finish Calendar retry: {error}"))
            })?;
            if request.undo_target().is_some_and(|target| {
                self.calendar_undo
                    .as_ref()
                    .is_some_and(|slot| slot.delete_command_id == target)
            }) {
                self.calendar_undo = None;
            }
            return Ok(CalendarPreflight::Replayed(self.calendar_reply(receipt)));
        }
        Ok(CalendarPreflight::Fresh(FreshCalendarWrite {
            _permit,
            pool,
            tx,
        }))
    }

    /// Writes a request whose receipt preflight proved it has not committed, so its
    /// failures are known to have left the vault unchanged until COMMIT itself.
    async fn calendar_write(
        &mut self,
        request: CommitRequest,
        fresh: FreshCalendarWrite,
    ) -> Result<CommitReply, CommitFailure> {
        let FreshCalendarWrite {
            _permit,
            pool,
            mut tx,
        } = fresh;
        if request.vault_generation != self.projection.vault_generation {
            return Err("Calendar save belongs to a previous vault generation".into());
        }
        if request.is_delete() {
            // Beginning a new deletion finalizes the previous opportunity.
            self.calendar_undo = None;
        }
        // Recovery can reconcile old execution. Finish preflight before recovery
        // opens its own transaction, then prepare against the recovered source.
        tx.rollback()
            .await
            .map_err(|error| format!("finish Calendar receipt preflight: {error}"))?;
        self.ensure_context(true)
            .await
            .map_err(|error| error.message)?;
        if request.vault_generation != self.projection.vault_generation || self.freeze_requested() {
            return Err("Calendar vault changed during recovery".into());
        }
        let now = self.logical_now(self.service.now_ms().map_err(|error| error.message)?);
        tx = pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(|error| format!("begin recovered Calendar Save: {error}"))?;
        let before = focus_read_execution_snapshot_tx(&mut tx, now)
            .await
            .map_err(|error| error.message)?;
        let prepared = if request.undo_target().is_some() {
            self.calendar_undo
                .as_ref()
                .ok_or("Calendar Undo is unavailable in this process")?
                .prepare(&request, &mut tx, self.service.now_ms().ok())
                .await?
        } else {
            request
                .prepare(self.service.state.surroundings.device_date(), &mut tx, now)
                .await?
        };
        let clock_fence = prepared.clock_fence;
        let completion_window = prepared.completion_window;
        let start_occurrence = prepared.start_occurrence.clone();
        let start_command = start_occurrence
            .as_ref()
            .map(|id| request.start_focus_command(id.clone(), &before))
            .transpose()?;
        // Explicit completion uses the acceptance clock for both durable domains.
        // Ordinary saves use a fresh clock so preparation cannot extend expiry.
        let now = if completion_window.is_some() {
            now
        } else {
            self.logical_now(self.service.now_ms().map_err(|error| error.message)?)
        };
        clock_fence
            .verify(self.service.state.surroundings.device_date(), now)
            .await?;
        let mut change = prepared.active_change(&before)?;
        let retarget_expiry = change
            .as_ref()
            .and_then(|_| before.run.as_ref().map(|run| run.planned_end_ms));
        if let Some(command) = prepared.stop_focus_command(&request, &before)? {
            let calendar = calendar::resolve(
                &mut tx,
                now,
                before.run.as_ref().map(|run| run.occurrence_id.as_str()),
            )
            .await
            .map_err(|error| error.message)?;
            let context = FocusExecutionContext {
                now_ms: now,
                platform: platform(),
                foreground: self.foreground,
                device_id: Some(self.device_id()?),
                peer_runs: self.peers.clone(),
                commitment: calendar.commitment,
                local_time: Some(Arc::new(local_time::NativeLocalTime(self.service.clone()))),
                planned_blocks: calendar
                    .planned_blocks
                    .into_iter()
                    .map(local_time::planned_block)
                    .collect(),
            };
            focus_execute_command_tx(&mut tx, &command, &context)
                .await
                .map_err(|error| error.message)?;
        }
        let (prepared, mut undo) = prepared.into_write();
        let receipt = prepared
            .write_held(
                &mut tx,
                deletion_lease(self.service.now_ms().map_err(|error| error.message)?)?,
            )
            .await?;
        self.refresh_foreground();
        let (snapshot, next_boundary) = if receipt.changed {
            let calendar = calendar::resolve(
                &mut tx,
                now,
                start_occurrence.as_deref().or_else(|| {
                    change
                        .as_ref()
                        .map(|change| change.target_occurrence_id.as_str())
                }),
            )
            .await
            .map_err(|error| error.message)?;
            if completion_window.is_none()
                && let (Some(change), Some(commitment)) = (&mut change, &calendar.commitment)
            {
                change.target_event_date.clone_from(&commitment.event_date);
            }
            let context = FocusExecutionContext {
                now_ms: now,
                platform: platform(),
                foreground: self.foreground,
                device_id: Some(self.device_id()?),
                peer_runs: self.peers.clone(),
                commitment: calendar.commitment,
                local_time: Some(Arc::new(local_time::NativeLocalTime(self.service.clone()))),
                planned_blocks: calendar
                    .planned_blocks
                    .into_iter()
                    .map(local_time::planned_block)
                    .collect(),
            };
            let snapshot = if let Some(command) = start_command {
                focus_execute_command_tx(&mut tx, &command, &context).await
            } else if let Some(change) = change {
                if let Some((start_ms, end_ms)) = completion_window {
                    focus_complete_calendar_tx(
                        &mut tx,
                        before.revision,
                        &FocusCalendarCompletion {
                            reference: change,
                            start_ms,
                            end_ms,
                        },
                        &context,
                    )
                    .await
                } else {
                    focus_retarget_calendar_tx(&mut tx, before.revision, &change, &context).await
                }
            } else {
                focus_apply_observation_tx(&mut tx, &FocusObservation::CalendarChanged, &context)
                    .await
            }
            .map_err(|error| error.message)?;
            (snapshot, calendar.next_boundary_ms)
        } else {
            (before, self.next_boundary_ms)
        };
        request.record_receipt(&mut tx, &receipt, now).await?;
        if let Some(undo) = &mut undo {
            undo.seal(&mut tx).await?;
        }
        self.verify_authority().map_err(|error| error.message)?;
        if self.freeze_requested() {
            return Err("Calendar vault began freezing before commit".into());
        }
        let accepted_now = self.logical_now(self.service.now_ms().map_err(|error| error.message)?);
        if completion_window.is_none()
            && retarget_expiry.is_some_and(|deadline| accepted_now >= deadline)
        {
            return Err(
                "Focus expired during Calendar Save; refresh before changing its reference".into(),
            );
        }
        clock_fence
            .verify(self.service.state.surroundings.device_date(), accepted_now)
            .await?;
        self.verify_authority().map_err(|error| error.message)?;
        if self.freeze_requested() {
            return Err("Calendar vault began freezing before commit".into());
        }
        if self.foreground != self.service.state.foreground.borrow().foreground {
            return Err("Calendar protection or application foreground changed before commit; retry after refresh".into());
        }
        if request.undo_target().is_some() {
            self.calendar_undo
                .as_ref()
                .ok_or("Calendar Undo expired during restoration")?
                .verify(&request, Instant::now(), self.service.now_ms().ok())?;
        }
        if let Some(preimage) = undo {
            self.calendar_undo = Some(UndoSlot {
                vault_id: request.vault_id.clone(),
                generation: request.vault_generation,
                delete_command_id: request.command_id().to_owned(),
                delete_intent_hash: request.receipt_identity()?,
                window: UndoWindow::prospective(
                    Instant::now(),
                    self.service.now_ms().map_err(|error| error.message)?,
                ),
                preimage: Arc::new(preimage),
            });
        }
        tx.commit()
            .await
            .map_err(|error| CommitFailure::unknown(format!("commit Calendar Save: {error}")))?;
        if request.undo_target().is_some() {
            self.calendar_undo = None;
        } else if request.is_delete()
            && let Some(slot) = &mut self.calendar_undo
            && !slot
                .window
                .confirm(Instant::now(), self.service.now_ms().ok())
        {
            self.calendar_undo = None;
        }
        self.next_boundary_ms = next_boundary;
        // The edit may create a current commitment; probe again until an observation resolves it.
        self.calendar_commitment = true;
        // Probe right away, while the Save input is still fresh enough to admit a current event.
        self.next_activity_ms = 0;
        if let Err(error) = self.publish_committed(snapshot, now).await {
            self.record_failure(error);
        }
        self.effects.invalidate_preferences();
        Ok(self.calendar_reply(receipt))
    }
}

/// Outcome of the receipt preflight of one Calendar save.
enum CalendarPreflight {
    /// The request already committed; this is its replayed reply.
    Replayed(CommitReply),
    /// The request has not committed and continues under the held write permit.
    Fresh(FreshCalendarWrite),
}

struct FreshCalendarWrite {
    _permit: ganbaru_vault::write_fence::ManagedVaultWritePermit,
    pool: sqlx::SqlitePool,
    tx: sqlx::Transaction<'static, sqlx::Sqlite>,
}

fn dismissal_matches(
    slot_vault: &str,
    slot_generation: u64,
    slot_command: &str,
    vault: &str,
    generation: u64,
    command: &str,
) -> bool {
    slot_vault == vault && slot_generation == generation && slot_command == command
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_delayed_dismissal_cannot_revoke_a_newer_operation_or_vault_generation() {
        assert!(dismissal_matches(
            "vault", 2, "delete", "vault", 2, "delete"
        ));
        for (vault, generation, command) in [
            ("other", 2, "delete"),
            ("vault", 3, "delete"),
            ("vault", 2, "previous"),
        ] {
            assert!(!dismissal_matches(
                "vault", 2, "delete", vault, generation, command
            ));
        }
    }

    #[test]
    fn an_undo_window_confirms_once_and_never_renews() {
        let start = Instant::now();
        let mut window = UndoWindow::prospective(start, 1_000);
        assert_eq!(window.arming, UndoArming::Prospective);

        let later = start + Duration::from_secs(2);
        assert!(window.confirm(later, Some(3_000)));
        assert_eq!(window.arming, UndoArming::Confirmed);
        assert_eq!(window.expires_at, later + DELETE_UNDO_LIFETIME);
        assert_eq!(window.started_wall_ms, 3_000);

        let retry = later + Duration::from_secs(1);
        assert!(window.confirm(retry, Some(4_000)));
        assert_eq!(window.expires_at, later + DELETE_UNDO_LIFETIME);
        assert_eq!(window.started_wall_ms, 3_000);
    }

    #[test]
    fn an_undo_window_without_a_wall_clock_cannot_be_armed() {
        let start = Instant::now();
        let mut window = UndoWindow::prospective(start, 1_000);
        assert!(!window.confirm(start, None));
        assert_eq!(window.arming, UndoArming::Prospective);
        assert_eq!(window.expires_at, start + DELETE_UNDO_LIFETIME);
    }

    #[test]
    fn undo_cannot_gain_time_from_suspend_clock_rollback_or_delayed_replies() {
        let start = Instant::now();
        let deadline = start + DELETE_UNDO_LIFETIME;
        let wall_start = 100_000;
        assert_eq!(
            undo_remaining(
                deadline,
                wall_start,
                start + Duration::from_secs(2),
                wall_start + 1_000
            ),
            Some(Duration::from_secs(3))
        );
        assert_eq!(
            undo_remaining(
                deadline,
                wall_start,
                start + Duration::from_secs(1),
                wall_start + 3_000
            ),
            Some(Duration::from_secs(2))
        );
        assert!(undo_remaining(deadline, wall_start, start, wall_start + 5_000).is_none());
        assert!(undo_remaining(deadline, wall_start, start, wall_start - 1).is_none());
        assert!(undo_remaining(deadline, wall_start, deadline, wall_start).is_none());
    }

    #[test]
    fn undo_scope_expires_on_monotonic_time_and_rejects_other_vaults_generations_or_preimages() {
        let revision = "a".repeat(64);
        let start = Instant::now();
        let deadline = start + DELETE_UNDO_LIFETIME;
        let request_value = json!({ "vaultId":"vault", "vaultGeneration":3, "commandId":"undo",
            "reviewRevision":revision, "edit":{"kind":"undo_delete", "deleteCommandId":"delete"} });
        let request: CommitRequest = serde_json::from_value(request_value.clone()).unwrap();
        assert!(
            verify_undo_scope(
                &request,
                "vault",
                3,
                "delete",
                &revision,
                deadline,
                deadline - Duration::from_nanos(1)
            )
            .is_ok()
        );
        assert!(
            verify_undo_scope(
                &request, "vault", 3, "delete", &revision, deadline, deadline
            )
            .unwrap_err()
            .contains("expired")
        );
        for (field, value) in [
            ("vaultId", json!("other")),
            ("vaultGeneration", json!(4)),
            ("reviewRevision", json!("b".repeat(64))),
        ] {
            let mut changed = request_value.clone();
            changed[field] = value;
            let changed: CommitRequest = serde_json::from_value(changed).unwrap();
            assert!(
                verify_undo_scope(&changed, "vault", 3, "delete", &revision, deadline, start)
                    .is_err()
            );
        }
        let mut changed = request_value;
        changed["edit"]["deleteCommandId"] = json!("previous-delete");
        let changed: CommitRequest = serde_json::from_value(changed).unwrap();
        assert!(
            verify_undo_scope(&changed, "vault", 3, "delete", &revision, deadline, start).is_err()
        );
    }

    #[test]
    fn prospective_undo_requires_the_exact_readable_accepted_deletion_receipt() {
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let pool = sqlx::sqlite::SqlitePoolOptions::new()
                .max_connections(1)
                .connect("sqlite::memory:")
                .await
                .unwrap();
            ganbaru_db::test_support::apply_migrated_template(&pool)
                .await
                .unwrap();
            let hash = "a".repeat(64);
            let revision = "b".repeat(64);
            let mut tx = pool.begin().await.unwrap();
            assert!(
                confirm_delete_receipt(&mut tx, "delete", &hash, &revision)
                    .await
                    .is_err()
            );
            sqlx::query("INSERT INTO calendar_edit_receipts VALUES ('delete', ?1, ?2, 1)")
                .bind(&hash)
                .bind(
                    json!({ "commandId":"delete", "editedId":"source", "changed":true,
                    "preservedIds":[], "undoReviewRevision":revision })
                    .to_string(),
                )
                .execute(&mut *tx)
                .await
                .unwrap();
            assert!(
                confirm_delete_receipt(&mut tx, "delete", &hash, &revision)
                    .await
                    .is_ok()
            );
            assert!(
                confirm_delete_receipt(&mut tx, "delete", &"c".repeat(64), &revision)
                    .await
                    .is_err()
            );
            assert!(
                confirm_delete_receipt(&mut tx, "delete", &hash, &"d".repeat(64))
                    .await
                    .is_err()
            );
            for malformed in ["{", "{}"] {
                sqlx::query("UPDATE calendar_edit_receipts SET result_json=?")
                    .bind(malformed)
                    .execute(&mut *tx)
                    .await
                    .unwrap();
                assert!(
                    confirm_delete_receipt(&mut tx, "delete", &hash, &revision)
                        .await
                        .is_err()
                );
            }
            tx.rollback().await.unwrap();
        });
    }
}
