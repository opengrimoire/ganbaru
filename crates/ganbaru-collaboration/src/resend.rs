//! How often each side repeats itself while a join waits: the invitee resends its acceptance
//! with a growing backoff, and the inviter answers the same acceptance again with a checkpoint
//! grant a bounded number of times, spaced apart.
//!
//! Both counts are device-local. Only the device that issued an invitation honors it, and only
//! the device that accepted resends, so no other device needs them; the caller persists them so
//! a restart neither resets the regrant budget nor forgets a pending resend.

use crate::limits::{
    FIRST_ACCEPTANCE_RESEND_MS, MAX_ACCEPTANCE_RESEND_MS, MAX_REGRANTS, MIN_REGRANT_SPACING_MS,
};

/// The checkpoint grants the inviter has sent for one accepted invitation. Every grant answers
/// a repeated acceptance, since the first acceptance only forwards the enrollment.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Regrants {
    /// Grants delivered to the invitee's mailbox.
    pub sent: u32,
    /// When the last grant was attempted, delivered or not, in Unix milliseconds.
    pub last_at_ms: Option<i64>,
}

impl Regrants {
    /// Whether another grant may be attempted at `now_ms`: fewer than [`MAX_REGRANTS`] were
    /// delivered, and at least [`MIN_REGRANT_SPACING_MS`] passed since the last attempt. A
    /// clock that moved back before the last attempt waits as if no time had passed.
    pub fn permits(&self, now_ms: i64) -> bool {
        if self.sent >= MAX_REGRANTS {
            return false;
        }
        match self.last_at_ms {
            None => true,
            Some(last) => now_ms >= last.saturating_add(MIN_REGRANT_SPACING_MS),
        }
    }

    /// Records a grant attempted at `now_ms`, before its upload and delivery, so a failing
    /// delivery still waits the spacing before the next attempt.
    pub fn attempt(&mut self, now_ms: i64) {
        self.last_at_ms = Some(now_ms);
    }

    /// Records a grant delivered at `now_ms`.
    pub fn record(&mut self, now_ms: i64) {
        self.sent = self.sent.saturating_add(1);
        self.last_at_ms = Some(now_ms);
    }
}

/// The resend schedule of one acceptance the invitee sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AcceptanceResend {
    /// Sends so far, the first one included.
    pub attempts: u32,
    /// When the next send is due, in Unix milliseconds.
    pub next_at_ms: i64,
}

impl AcceptanceResend {
    /// A schedule whose first send is due at once, so a restart before the first deposit still
    /// sends it.
    pub fn new(now_ms: i64) -> Self {
        Self {
            attempts: 0,
            next_at_ms: now_ms,
        }
    }

    /// Whether a send is due at `now_ms`.
    pub fn due(&self, now_ms: i64) -> bool {
        now_ms >= self.next_at_ms
    }

    /// Records a send at `now_ms` and schedules the next one, doubling the wait from
    /// [`FIRST_ACCEPTANCE_RESEND_MS`] up to [`MAX_ACCEPTANCE_RESEND_MS`].
    pub fn sent(&mut self, now_ms: i64) {
        let wait = FIRST_ACCEPTANCE_RESEND_MS
            .checked_shl(self.attempts.min(16))
            .unwrap_or(MAX_ACCEPTANCE_RESEND_MS)
            .min(MAX_ACCEPTANCE_RESEND_MS);
        self.attempts = self.attempts.saturating_add(1);
        self.next_at_ms = now_ms.saturating_add(wait);
    }
}
