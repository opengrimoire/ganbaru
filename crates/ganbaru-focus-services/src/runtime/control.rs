//! Control between the devices of a vault. The owner answers the requests that target this device
//! through the same execution path as a local command, and follows the request this device made
//! until it ends.

use super::*;

/// What this device asks another device to do with the run it executes.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RemoteControlRequest {
    pub target_device_id: String,
    pub run_id: String,
    pub intent: FocusControlIntent,
    #[serde(default)]
    pub seconds: Option<i64>,
    /// Write time of the activity row that the user saw.
    pub seen_updated_at_ms: i64,
}

/// The request this device made last. Only the owner moves it between states.
#[derive(Clone, Debug, Default)]
pub enum OutgoingControl {
    /// The stored request of the active vault was not read yet.
    #[default]
    Unread,
    Idle,
    /// The request waits in the vault for the other device.
    Pending(FocusControlRequest),
    /// The request ended without effect and left the vault. It counts while the other device stays
    /// in the state it had then.
    Failed {
        request: FocusControlRequest,
        failure: FocusControlFailure,
        state_changed_at_ms: Option<i64>,
    },
}

/// Why a request had no effect.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FocusControlFailure {
    Rejected(FocusControlRejection),
    TimedOut,
}

/// What the views show about the request this device made.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(
    tag = "state",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum FocusControlStatus {
    Pending {
        intent: FocusControlIntent,
        request_id: String,
        expires_at_ms: i64,
    },
    Rejected {
        intent: FocusControlIntent,
        code: FocusControlRejection,
    },
    TimedOut {
        intent: FocusControlIntent,
    },
}

impl FocusControlStatus {
    fn failed(intent: FocusControlIntent, failure: FocusControlFailure) -> Self {
        match failure {
            FocusControlFailure::Rejected(code) => Self::Rejected { intent, code },
            FocusControlFailure::TimedOut => Self::TimedOut { intent },
        }
    }
}

/// The failure that `settlement` leaves for the user, if any.
fn failure_of(settlement: FocusControlSettlement) -> Option<FocusControlFailure> {
    match settlement {
        FocusControlSettlement::Applied | FocusControlSettlement::RunEnded => None,
        FocusControlSettlement::Rejected(code) => Some(FocusControlFailure::Rejected(code)),
        FocusControlSettlement::TimedOut => Some(FocusControlFailure::TimedOut),
    }
}

impl OutgoingControl {
    /// The status of the request for the run that `activity` shows. A pending request is judged by
    /// the same rule as in the owner, so a view that reads first already sees the outcome.
    pub fn status_for(
        &self,
        activity: &FocusDeviceActivity,
        now_ms: i64,
    ) -> Option<FocusControlStatus> {
        let targets = |request: &FocusControlRequest| {
            request.target_device_id == activity.device_id
                && activity.run_id.as_deref() == Some(&request.run_id)
        };
        match self {
            Self::Pending(request) if targets(request) => {
                let settled = focus_settle_control_request(
                    request,
                    activity.run_id.as_deref(),
                    activity.companion.as_ref(),
                    now_ms,
                );
                match settled {
                    None => Some(FocusControlStatus::Pending {
                        intent: request.intent,
                        request_id: request.request_id.clone(),
                        expires_at_ms: request
                            .requested_at_ms
                            .saturating_add(FOCUS_CONTROL_TIMEOUT_MS),
                    }),
                    Some(settlement) => failure_of(settlement)
                        .map(|failure| FocusControlStatus::failed(request.intent, failure)),
                }
            }
            Self::Failed {
                request,
                failure,
                state_changed_at_ms,
            } if targets(request)
                && *state_changed_at_ms == state_changed_at(activity.companion.as_ref()) =>
            {
                Some(FocusControlStatus::failed(request.intent, *failure))
            }
            _ => None,
        }
    }
}

fn state_changed_at(companion: Option<&FocusCompanion>) -> Option<i64> {
    companion.map(|companion| companion.state_changed_at_ms)
}

/// Whether the state of the run, and not this device or its vault, refused a command.
fn is_refusal(code: &FocusErrorCode) -> bool {
    match code {
        FocusErrorCode::InvalidIntent
        | FocusErrorCode::InvalidState
        | FocusErrorCode::IneligibleCommitment
        | FocusErrorCode::CommandIdentityConflict => true,
        FocusErrorCode::StaleRevision
        | FocusErrorCode::Persistence
        | FocusErrorCode::Unavailable
        | FocusErrorCode::Busy
        | FocusErrorCode::StaleGeneration
        | FocusErrorCode::ReadOnly => false,
    }
}

impl FocusService {
    /// Asks another device to change the run it executes. The answer arrives through sync and
    /// shows in the activity of that device.
    pub async fn request_remote_control(
        &self,
        request: RemoteControlRequest,
    ) -> Result<(), FocusExecutionError> {
        self.request(Request::RemoteControl(request))
            .await
            .map(|_| ())
    }

    /// The request this device made last, as the owner knows it.
    pub fn outgoing_control(&self) -> OutgoingControl {
        self.state
            .outgoing_control
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    fn set_outgoing_control(&self, control: OutgoingControl) {
        *self
            .state
            .outgoing_control
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = control;
    }
}

impl Owner {
    /// Forgets the request of a vault that is not attached any more.
    pub(super) fn detach_control(&mut self) {
        self.service.set_outgoing_control(OutgoingControl::Unread);
        self.next_control_ms = 0;
    }

    /// Settles the own request and answers those of other devices when either is due. A failure
    /// here is no failure of the local run, so its effects continue and the work repeats later.
    pub(super) async fn follow_control(&mut self) {
        let Ok(now) = self.service.now_ms() else {
            return;
        };
        if now < self.next_control_ms {
            return;
        }
        let settled = self.settle_outgoing(now).await;
        let answered = self.answer_control_requests().await;
        self.next_control_ms = match settled.and_then(|next| answered.map(|()| next)) {
            Ok(next) => next,
            Err(error) => {
                eprintln!("Focus control between devices: {error}");
                now.saturating_add(ERROR_RETRY_INTERVAL_MS)
            }
        };
    }

    /// Returns when the request must be looked at again without a wake from sync.
    async fn settle_outgoing(&mut self, now: i64) -> Result<i64, FocusExecutionError> {
        self.verify_authority()?;
        let pool = self.control_pool()?;
        let device_id = self.device_id()?;
        let mut connection = pool.acquire().await.map_err(|error| error.to_string())?;
        if matches!(self.service.outgoing_control(), OutgoingControl::Unread) {
            let stored = focus_read_own_control_request(&mut connection, &device_id).await?;
            self.service.set_outgoing_control(
                stored.map_or(OutgoingControl::Idle, OutgoingControl::Pending),
            );
        }
        let OutgoingControl::Pending(request) = self.service.outgoing_control() else {
            return Ok(i64::MAX);
        };
        let settled = focus_read_control_settlement(&mut connection, &request, now).await?;
        let Some((settlement, state_changed_at_ms)) = settled else {
            return Ok(request
                .requested_at_ms
                .saturating_add(FOCUS_CONTROL_TIMEOUT_MS));
        };
        drop(connection);
        let _permit = self
            .service
            .state
            .vault
            .write_fence()
            .acquire_managed_write()?;
        let mut tx = pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(|error| error.to_string())?;
        focus_clear_control_request_tx(&mut tx, &request, now).await?;
        self.verify_authority()?;
        tx.commit()
            .await
            .map_err(|error| format!("Withdraw the Focus control request: {error}"))?;
        self.service
            .set_outgoing_control(match failure_of(settlement) {
                None => OutgoingControl::Idle,
                Some(failure) => OutgoingControl::Failed {
                    request,
                    failure,
                    state_changed_at_ms,
                },
            });
        self.next_follow_ms = 0;
        Ok(i64::MAX)
    }

    /// Writes the request of this device. The other device has to publish that run as open and
    /// has to answer requests.
    pub(super) async fn send_control_request(
        &mut self,
        wanted: RemoteControlRequest,
    ) -> Result<(), FocusExecutionError> {
        let now = self.service.now_ms()?;
        self.settle_outgoing(now).await?;
        if matches!(self.service.outgoing_control(), OutgoingControl::Pending(_)) {
            return Err(error(
                FocusErrorCode::Busy,
                "Another device still has to answer the previous Focus request",
            ));
        }
        let device_id = self.device_id()?;
        let pool = self.control_pool()?;
        let _permit = self
            .service
            .state
            .vault
            .write_fence()
            .acquire_managed_write()?;
        let mut tx = pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(|error| error.to_string())?;
        let target = focus_read_other_device_activity(&mut tx, &device_id, now)
            .await?
            .into_iter()
            .find(|activity| {
                activity.device_id == wanted.target_device_id
                    && activity.run_id.as_deref() == Some(&wanted.run_id)
                    && activity.companion.is_some()
            })
            .ok_or_else(|| {
                error(
                    FocusErrorCode::InvalidState,
                    "The other device has no open Focus run that accepts requests",
                )
            })?;
        let request_id: String =
            sqlx::query_scalar("SELECT 'control-' || lower(hex(randomblob(16)))")
                .fetch_one(&mut *tx)
                .await
                .map_err(|error| format!("Create a Focus control request id: {error}"))?;
        let request = FocusControlRequest {
            device_id,
            request_id,
            target_device_id: wanted.target_device_id,
            run_id: wanted.run_id,
            intent: wanted.intent,
            seconds: wanted.seconds,
            // The view cannot have seen a row that this device does not hold yet.
            seen_updated_at_ms: wanted.seen_updated_at_ms.min(target.updated_at_ms),
            requested_at_ms: now,
        };
        focus_write_control_request_tx(&mut tx, &request).await?;
        self.verify_authority()?;
        tx.commit()
            .await
            .map_err(|error| format!("Commit the Focus control request: {error}"))?;
        self.next_control_ms = self
            .next_control_ms
            .min(now.saturating_add(FOCUS_CONTROL_TIMEOUT_MS));
        self.service
            .set_outgoing_control(OutgoingControl::Pending(request));
        self.next_follow_ms = 0;
        Ok(())
    }

    async fn answer_control_requests(&mut self) -> Result<(), FocusExecutionError> {
        let has_open_run = self.projection.snapshot.as_ref().is_some_and(|snapshot| {
            snapshot
                .run
                .as_ref()
                .is_some_and(|run| run.ended_at_ms.is_none())
        });
        if !has_open_run {
            return Ok(());
        }
        let device_id = self.device_id()?;
        let mut connection = self
            .control_pool()?
            .acquire()
            .await
            .map_err(|error| error.to_string())?;
        let requests = focus_read_control_requests(&mut connection, &device_id).await?;
        drop(connection);
        for request in requests {
            self.answer_control_request(&request).await?;
        }
        Ok(())
    }

    async fn answer_control_request(
        &mut self,
        request: &FocusControlRequest,
    ) -> Result<(), FocusExecutionError> {
        let Some(command) = self.decide_control_request(request).await? else {
            return Ok(());
        };
        let now = self.service.now_ms().map(|now| self.logical_now(now));
        let generation = self.projection.vault_generation;
        match self
            .execute_for(&command, now, Some(generation), Some(request))
            .await
        {
            Ok(_) => Ok(()),
            Err(failure) if is_refusal(&failure.code) => {
                self.reject_control_request(request, FocusControlRejection::NotAllowed)
                    .await
            }
            // The state is judged again on the next attempt.
            Err(failure) => Err(failure),
        }
    }

    /// The command to run for `request`, or `None` when it was refused or needs no answer.
    async fn decide_control_request(
        &mut self,
        request: &FocusControlRequest,
    ) -> Result<Option<FocusCommand>, FocusExecutionError> {
        self.verify_authority()?;
        let now = self.logical_now(self.service.now_ms()?);
        let mut tx = self
            .control_pool()?
            .begin()
            .await
            .map_err(|error| error.to_string())?;
        let snapshot = focus_read_execution_snapshot_tx(&mut tx, now).await?;
        let decision = focus_decide_control_request_tx(&mut tx, request, &snapshot).await?;
        tx.rollback()
            .await
            .map_err(|error| format!("Finish reading a Focus control request: {error}"))?;
        match decision {
            FocusControlDecision::Execute(command) => Ok(Some(command)),
            FocusControlDecision::Ignore => Ok(None),
            FocusControlDecision::Reject(code) => {
                self.reject_control_request(request, code).await?;
                Ok(None)
            }
        }
    }

    async fn reject_control_request(
        &mut self,
        request: &FocusControlRequest,
        code: FocusControlRejection,
    ) -> Result<(), FocusExecutionError> {
        let now = self.logical_now(self.service.now_ms()?);
        let device_id = self.device_id()?;
        let _permit = self
            .service
            .state
            .vault
            .write_fence()
            .acquire_managed_write()?;
        let mut tx = self
            .control_pool()?
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(|error| error.to_string())?;
        focus_record_control_outcome_tx(
            &mut tx,
            &device_id,
            handled(request, FocusControlOutcome::Rejected { code }, now),
        )
        .await?;
        self.verify_authority()?;
        tx.commit()
            .await
            .map_err(|error| format!("Commit a Focus control outcome: {error}"))?;
        Ok(())
    }

    fn control_pool(&self) -> Result<SqlitePool, FocusExecutionError> {
        self.pool
            .clone()
            .ok_or_else(|| error(FocusErrorCode::Unavailable, "Focus vault is unavailable"))
    }
}

/// The report of `request` with its `outcome`.
pub(super) fn handled(
    request: &FocusControlRequest,
    outcome: FocusControlOutcome,
    now_ms: i64,
) -> FocusHandledRequest {
    FocusHandledRequest {
        device_id: request.device_id.clone(),
        request_id: request.request_id.clone(),
        outcome,
        handled_at_ms: now_ms,
    }
}
