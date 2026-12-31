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
//!
//! A person who was removed from a space and invited again joins it again, on the same device
//! too. A device that was offline for the removal still holds the copy of its earlier join when
//! it accepts, so the new join starts out confirming over that copy. The removal in the held log
//! then belongs to the earlier join: only the caller, which knows which join brought the copy,
//! reports it through [`Join::removed`].

use crate::invitation::{InvitationId, SignedInvitation};
use ganbaru_sync_contracts::bounds::TLS_FINGERPRINT_BYTES;
use ganbaru_sync_contracts::{Digest32, ScopeKind, SpaceId};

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
    /// The log removed the person.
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

/// Where a join stands for the person, as every device of the person records it. The in-flight
/// phases belong to the device that runs them and record as waiting, so a device that restarts
/// mid-import resumes with a fresh attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JoinStatus {
    /// The join has not reached a usable space yet.
    Waiting,
    /// The space is usable, confirmed by an exchange with `anchor`.
    Joined {
        /// The anchor the confirming exchange reached, as the verified log names it.
        anchor: LogAnchor,
    },
    /// The join ended, or the joined space was left or lost.
    Ended(JoinEnd),
}

impl JoinStatus {
    /// Merge rank: a later status outranks an earlier one, so concurrent writes by two devices
    /// of the person never move a join back.
    pub fn rank(&self) -> u8 {
        match self {
            Self::Waiting => 0,
            Self::Joined { .. } => 1,
            Self::Ended(_) => 2,
        }
    }
}

/// The person's record of one join: the joined-spaces registry entry once it is joined.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinRecord {
    /// The accepted invitation, which keys the record.
    pub invitation: InvitationId,
    /// Device id of the device that accepted. Another device of the person drives the
    /// join too when it holds its own acceptance of the invitation or the space.
    pub device: String,
    /// The shared space.
    pub space: SpaceId,
    /// Hash of the invited charter.
    pub charter: Digest32,
    /// Kind of row the space hangs from.
    pub scope: Option<ScopeKind>,
    /// The last moment the anchor's enrollment may be seen.
    pub enroll_by_ms: i64,
    /// Where the join stands.
    pub status: JoinStatus,
}

/// One device's join of one shared space.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Join {
    invitation: InvitationId,
    /// Device id of the device that accepted and drives the join.
    device: String,
    space: SpaceId,
    charter: Digest32,
    /// The last moment the anchor's enrollment may be seen: the invitation's expiry.
    enroll_by_ms: i64,
    /// Kind of row the space hangs from.
    scope: Option<ScopeKind>,
    /// The anchor the confirming exchange reached.
    anchor: Option<LogAnchor>,
    /// Whether this device may hold the space: its import committed, or the device held the
    /// space when the join resumed.
    holds_space: bool,
    /// The attempt the next in-flight phase takes.
    next_attempt: u32,
    phase: JoinPhase,
}

impl Join {
    /// A join of the space `invitation` offers, after `device` sent its acceptance.
    pub fn accepted(invitation: &SignedInvitation, device: &str) -> Self {
        let offered = &invitation.invitation;
        Self {
            invitation: offered.id,
            device: device.to_owned(),
            space: offered.space(),
            charter: offered.charter_digest(),
            enroll_by_ms: offered.expires_at_ms,
            scope: offered.scope_kind(),
            anchor: None,
            holds_space: false,
            next_attempt: 0,
            phase: JoinPhase::AwaitingEnrollment,
        }
    }

    /// The join `device` resumes from the person's `record`, or `None` when another device of
    /// the person accepted and drives it; the others only show it.
    ///
    /// `held_anchor` is `Some` whenever this device holds the space, carrying the anchor its
    /// selected log names; the caller reads it from that log, never from the record or a
    /// checkpoint server. It stays `Some` while a removal of this device or its person is
    /// pending, since that removal reaches the join through [`Self::removed`] and must leave a
    /// purge behind. The in-flight phases record as waiting, so
    /// a waiting record of a held space means the import committed before a restart, or that an
    /// earlier join brought the copy: the join resumes confirming with that anchor instead of
    /// importing again over the held space. A
    /// waiting record of a space not held waits for its enrollment again, which the next log
    /// exchange shows if the anchor already sequenced it. The record alone never makes a space
    /// usable: a joined record resumes joined only while the space is held, and otherwise waits
    /// to import again.
    pub fn resume(
        record: &JoinRecord,
        device: &str,
        held_anchor: Option<&LogAnchor>,
    ) -> Option<Self> {
        if record.device != device {
            return None;
        }
        let mut next_attempt = 0;
        let (phase, anchor) = match (&record.status, held_anchor) {
            (JoinStatus::Waiting, Some(held)) => {
                next_attempt = 1;
                (
                    JoinPhase::Confirming {
                        attempt: 0,
                        anchor: held.clone(),
                    },
                    None,
                )
            }
            (JoinStatus::Waiting, None) => (JoinPhase::AwaitingEnrollment, None),
            (JoinStatus::Joined { anchor }, Some(_)) => (JoinPhase::Joined, Some(anchor.clone())),
            (JoinStatus::Joined { .. }, None) => (JoinPhase::AwaitingEnrollment, None),
            (JoinStatus::Ended(end), _) => (JoinPhase::Ended(*end), None),
        };
        Some(Self {
            invitation: record.invitation,
            device: record.device.clone(),
            space: record.space,
            charter: record.charter,
            enroll_by_ms: record.enroll_by_ms,
            scope: record.scope,
            anchor,
            holds_space: held_anchor.is_some(),
            next_attempt,
            phase,
        })
    }

    /// The person's record of this join.
    pub fn record(&self) -> JoinRecord {
        let status = match (&self.phase, &self.anchor) {
            (JoinPhase::Joined, Some(anchor)) => JoinStatus::Joined {
                anchor: anchor.clone(),
            },
            (JoinPhase::Ended(end), _) => JoinStatus::Ended(*end),
            _ => JoinStatus::Waiting,
        };
        JoinRecord {
            invitation: self.invitation,
            device: self.device.clone(),
            space: self.space,
            charter: self.charter,
            scope: self.scope,
            enroll_by_ms: self.enroll_by_ms,
            status,
        }
    }

    /// The anchor the confirming exchange reached, once the space is joined.
    pub fn anchor(&self) -> Option<&LogAnchor> {
        self.anchor.as_ref()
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
    /// a join that ended after its import began, a left or removed space, or a lapsed join whose
    /// space this device holds anyway.
    pub fn needs_purge(&self) -> bool {
        match self.phase {
            JoinPhase::Ended(JoinEnd::Refused | JoinEnd::Removed | JoinEnd::Left) => true,
            JoinPhase::Ended(JoinEnd::Lapsed) => self.holds_space,
            _ => false,
        }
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

    /// Ends a confirming join over the copy of an earlier join once `now_ms` passes the
    /// invitation's expiry. Returns whether it ended. The caller asks for this only while the
    /// held log does not name this device live, since the end purges the copy: an invitation
    /// alone never takes away a copy the device still has access to.
    pub fn lapse_unenrolled(&mut self, now_ms: i64) -> bool {
        if matches!(self.phase, JoinPhase::Confirming { .. }) && now_ms > self.enroll_by_ms {
            self.phase = JoinPhase::Ended(JoinEnd::Lapsed);
            return true;
        }
        false
    }

    /// The person was removed and holds access again through another device's join, and the
    /// caller purged the copy this device held: the joined space waits to import again. The
    /// record goes back to waiting, which never outranks the stored joined one.
    pub fn readmitted(&mut self) -> Result<(), JoinError> {
        if self.phase != JoinPhase::Joined {
            return Err(JoinError::OutOfOrder);
        }
        self.anchor = None;
        self.holds_space = false;
        self.phase = JoinPhase::AwaitingEnrollment;
        Ok(())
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
        self.holds_space = true;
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
        self.anchor = Some(reached.clone());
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

    /// The log removed the person. Whatever phase the join was in, it ends, and every device of
    /// the person sees it end. A removal of this device alone is not an end of the person's
    /// join: the device purges its own copy, and the record stays as it is.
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
