//! The join state machine: the one lifecycle a device moves through from an accepted
//! invitation to a usable shared space, or to the end that leaves nothing of it behind.
//!
//! The phases follow what the device can prove, never what another party claims. Enrollment is
//! seen only in a log the anchor sequenced. The checkpoint import is the engine's, which opens
//! only a checkpoint sealed to this device's certified key, for the invited charter, from a
//! builder the log authorizes. The space becomes usable only after an exchange with the anchor
//! that the imported log names, since the device that built the checkpoint may hold a log
//! prefix that a later removal ends. Every in-flight phase carries an attempt number, so a
//! result that arrives after a retry cannot move the newer attempt.

use crate::invitation::{InvitationId, SignedInvitation};
use ganbaru_sync_contracts::bounds::TLS_FINGERPRINT_BYTES;
use ganbaru_sync_contracts::{Digest32, SpaceId};

/// The anchor as the verified log names it: its device id and the TLS certificate fingerprint
/// its enrollment recorded. An invitation's anchor address only reaches the device that builds
/// the checkpoint; the confirming exchange goes to this identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogAnchor {
    /// Device id the selected log names as anchor.
    pub device_id: String,
    /// Fingerprint of the anchor's TLS certificate in the selected log.
    pub tls_fingerprint: [u8; TLS_FINGERPRINT_BYTES],
}

/// Where a join stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JoinPhase {
    /// The acceptance went out and the anchor has not yet sequenced the enrollment.
    AwaitingEnrollment,
    /// The log enrolls this device; the checkpoint is fetched and imported.
    Importing {
        /// The in-flight attempt.
        attempt: u32,
    },
    /// The checkpoint imported; the space waits for an exchange with the anchor of the
    /// imported log.
    Confirming {
        /// The in-flight attempt.
        attempt: u32,
        /// The anchor the exchange must reach.
        anchor: LogAnchor,
    },
    /// The space is usable.
    Joined,
    /// The join ended without a usable space, or a joined space was left.
    Ended(JoinEnd),
}

/// How a join ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinEnd {
    /// The invitation lapsed before the anchor enrolled this device.
    Lapsed,
    /// The import or the confirming exchange refused the space for good, for example a
    /// checkpoint for another charter or a log that does not enroll this device.
    Refused,
    /// The log removed this device or its person.
    Removed,
    /// The person left the space.
    Left,
}

/// Why an event did not move the join.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinError {
    /// The event belongs to an earlier attempt.
    Stale,
    /// The event does not apply in the current phase.
    OutOfOrder,
    /// The import reported another space or charter than the invitation names.
    WrongSpace,
    /// The exchange reached another device than the anchor the imported log names.
    WrongAnchor,
}

/// One device's join of one shared space.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Join {
    invitation: InvitationId,
    space: SpaceId,
    charter: Digest32,
    /// The last moment the anchor's enrollment may be seen: the invitation's expiry.
    enroll_by_ms: i64,
    /// The attempt the next in-flight phase takes.
    next_attempt: u32,
    phase: JoinPhase,
}

impl Join {
    /// A join of the space `invitation` offers, after its acceptance went out.
    pub fn accepted(invitation: &SignedInvitation) -> Self {
        let offered = &invitation.invitation;
        Self {
            invitation: offered.id,
            space: offered.space(),
            charter: offered.charter_digest(),
            enroll_by_ms: offered.expires_at_ms,
            next_attempt: 0,
            phase: JoinPhase::AwaitingEnrollment,
        }
    }

    /// The accepted invitation.
    pub fn invitation(&self) -> InvitationId {
        self.invitation
    }

    /// The joined space.
    pub fn space(&self) -> SpaceId {
        self.space
    }

    /// Hash of the invited charter, which the import must find.
    pub fn charter(&self) -> Digest32 {
        self.charter
    }

    /// The current phase.
    pub fn phase(&self) -> &JoinPhase {
        &self.phase
    }

    /// Whether the space may be shown and edited: only after the confirming exchange.
    pub fn is_usable(&self) -> bool {
        self.phase == JoinPhase::Joined
    }

    /// Whether the device may hold rows, log, or keys of the space that the caller must purge:
    /// a join that ended after its import began, or a left or removed space.
    pub fn needs_purge(&self) -> bool {
        matches!(
            self.phase,
            JoinPhase::Ended(JoinEnd::Refused | JoinEnd::Removed | JoinEnd::Left)
        )
    }

    /// The selected log enrolls this device: the import starts.
    pub fn enrollment_seen(&mut self) -> Result<u32, JoinError> {
        if self.phase != JoinPhase::AwaitingEnrollment {
            return Err(JoinError::OutOfOrder);
        }
        let attempt = self.take_attempt();
        self.phase = JoinPhase::Importing { attempt };
        Ok(attempt)
    }

    /// Ends a join whose enrollment is still unseen once `now_ms` passes the invitation's
    /// expiry. Returns whether it ended.
    pub fn lapse(&mut self, now_ms: i64) -> bool {
        if self.phase == JoinPhase::AwaitingEnrollment && now_ms > self.enroll_by_ms {
            self.phase = JoinPhase::Ended(JoinEnd::Lapsed);
            return true;
        }
        false
    }

    /// The import of `attempt` committed `space` with `charter`, whose log names `anchor`.
    pub fn imported(
        &mut self,
        attempt: u32,
        space: SpaceId,
        charter: Digest32,
        anchor: LogAnchor,
    ) -> Result<(), JoinError> {
        self.in_flight(attempt, |phase| {
            matches!(phase, JoinPhase::Importing { .. })
        })?;
        if space != self.space || charter != self.charter {
            return Err(JoinError::WrongSpace);
        }
        let attempt = self.take_attempt();
        self.phase = JoinPhase::Confirming { attempt, anchor };
        Ok(())
    }

    /// The exchange of `attempt` with `reached` completed. The space becomes usable only when
    /// `reached` is the anchor the imported log names.
    pub fn exchanged(&mut self, attempt: u32, reached: &LogAnchor) -> Result<(), JoinError> {
        self.in_flight(attempt, |phase| {
            matches!(phase, JoinPhase::Confirming { .. })
        })?;
        let JoinPhase::Confirming { anchor, .. } = &self.phase else {
            return Err(JoinError::OutOfOrder);
        };
        if anchor != reached {
            return Err(JoinError::WrongAnchor);
        }
        self.phase = JoinPhase::Joined;
        Ok(())
    }

    /// The log the device holds names `anchor` now, after a handover the confirming exchange
    /// follows. The exchange in flight no longer counts.
    pub fn anchor_moved(&mut self, anchor: LogAnchor) -> Result<u32, JoinError> {
        if !matches!(self.phase, JoinPhase::Confirming { .. }) {
            return Err(JoinError::OutOfOrder);
        }
        let attempt = self.take_attempt();
        self.phase = JoinPhase::Confirming { attempt, anchor };
        Ok(attempt)
    }

    /// The step of `attempt` failed. A transient failure starts a new attempt of the same
    /// phase and returns it; a final one ends the join as refused.
    pub fn failed(&mut self, attempt: u32, transient: bool) -> Result<Option<u32>, JoinError> {
        self.in_flight(attempt, |phase| {
            matches!(
                phase,
                JoinPhase::Importing { .. } | JoinPhase::Confirming { .. }
            )
        })?;
        if !transient {
            self.phase = JoinPhase::Ended(JoinEnd::Refused);
            return Ok(None);
        }
        let attempt = self.take_attempt();
        self.phase = match std::mem::replace(&mut self.phase, JoinPhase::AwaitingEnrollment) {
            JoinPhase::Confirming { anchor, .. } => JoinPhase::Confirming { attempt, anchor },
            _ => JoinPhase::Importing { attempt },
        };
        Ok(Some(attempt))
    }

    /// The log removed this device or its person. Whatever phase the join was in, it ends.
    pub fn removed(&mut self) {
        if !matches!(self.phase, JoinPhase::Ended(_)) {
            self.phase = JoinPhase::Ended(JoinEnd::Removed);
        }
    }

    /// The person left. Only a joined space, or one still joining, can be left.
    pub fn left(&mut self) -> Result<(), JoinError> {
        if matches!(self.phase, JoinPhase::Ended(_)) {
            return Err(JoinError::OutOfOrder);
        }
        self.phase = JoinPhase::Ended(JoinEnd::Left);
        Ok(())
    }

    fn take_attempt(&mut self) -> u32 {
        let attempt = self.next_attempt;
        self.next_attempt = self.next_attempt.saturating_add(1);
        attempt
    }

    /// Checks that `attempt` is the attempt in flight in a phase `accepts` admits.
    fn in_flight(
        &self,
        attempt: u32,
        accepts: impl Fn(&JoinPhase) -> bool,
    ) -> Result<(), JoinError> {
        if !accepts(&self.phase) {
            return Err(JoinError::OutOfOrder);
        }
        let current = match &self.phase {
            JoinPhase::Importing { attempt } | JoinPhase::Confirming { attempt, .. } => *attempt,
            _ => return Err(JoinError::OutOfOrder),
        };
        if current != attempt {
            return Err(JoinError::Stale);
        }
        Ok(())
    }
}
