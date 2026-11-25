//! The device-local schedules of joins in flight: the regrant budget the inviting device keeps
//! for each invitation it issued, and the acceptances the accepting device resends until a grant
//! answers them.
//!
//! The rows never replicate. Acceptances are read back under the acceptance's own bound and
//! signature check; a row that no longer decodes is dropped, since this device wrote it and a
//! later acceptance replaces it.

use ganbaru_collaboration::{
    AcceptanceResend, CollaborationRecords, Honored, InvitationId, MAX_ACCEPTANCE_BYTES, Regrants,
    SignedAcceptance,
};
use ganbaru_contacts::PersonPublicKey;
use sqlx::SqlitePool;

/// What the inviting device does with an acceptance it received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AcceptanceAnswer {
    /// Forward the enrollment to the anchor and send the first checkpoint grant.
    First(ganbaru_sync_contracts::SignedProposal),
    /// Forward the enrollment again if the log lacks the device, and send another grant.
    Regrant(ganbaru_sync_contracts::SignedProposal),
    /// The same acceptance arrived again, but the regrant budget is spent or the last grant
    /// is too recent; forward the enrollment again if the log lacks the device, and send no grant.
    ForwardOnly(ganbaru_sync_contracts::SignedProposal),
}

impl AcceptanceAnswer {
    /// The enrollment proposal to forward.
    pub fn enrollment(&self) -> &ganbaru_sync_contracts::SignedProposal {
        match self {
            Self::First(enrollment) | Self::Regrant(enrollment) | Self::ForwardOnly(enrollment) => {
                enrollment
            }
        }
    }

    /// Whether the answer includes a checkpoint grant.
    pub fn grants(&self) -> bool {
        !matches!(self, Self::ForwardOnly(_))
    }
}

/// Honors `acceptance` in `records` at `now_ms` and decides whether a grant follows within the
/// regrant budget stored for the invitation. The caller saves `records` and, only once the grant
/// is sent, calls [`record_grant`].
pub async fn answer_acceptance(
    pool: &SqlitePool,
    records: &mut CollaborationRecords,
    acceptance: &SignedAcceptance,
    now_ms: i64,
) -> Result<AcceptanceAnswer, String> {
    let honored = records
        .ledger
        .accept(acceptance, now_ms)
        .map_err(|error| format!("the acceptance was refused: {error}"))?;
    Ok(match honored {
        Honored::First(enrollment) => AcceptanceAnswer::First(enrollment),
        Honored::Again(enrollment) => {
            let id = acceptance.acceptance.invitation_id;
            if load_regrants(pool, &id).await?.permits(now_ms) {
                AcceptanceAnswer::Regrant(enrollment)
            } else {
                AcceptanceAnswer::ForwardOnly(enrollment)
            }
        }
    })
}

/// The grants sent for the invitation `id`.
pub async fn load_regrants(pool: &SqlitePool, id: &InvitationId) -> Result<Regrants, String> {
    let row: Option<(i64, Option<i64>)> = sqlx::query_as(
        "SELECT sent, last_at_ms FROM collaboration_regrants WHERE invitation_id = ?",
    )
    .bind(id.as_bytes().as_slice())
    .fetch_optional(pool)
    .await
    .map_err(|error| format!("failed to read the regrant count: {error}"))?;
    Ok(match row {
        Some((sent, last_at_ms)) => Regrants {
            sent: u32::try_from(sent).unwrap_or(u32::MAX),
            last_at_ms,
        },
        None => Regrants::default(),
    })
}

/// Records a grant sent at `now_ms` for the invitation `id`.
pub async fn record_grant(pool: &SqlitePool, id: &InvitationId, now_ms: i64) -> Result<(), String> {
    let mut regrants = load_regrants(pool, id).await?;
    regrants.record(now_ms);
    sqlx::query(
        "INSERT INTO collaboration_regrants (invitation_id, sent, last_at_ms) VALUES (?, ?, ?)
         ON CONFLICT (invitation_id) DO UPDATE SET
           sent = excluded.sent, last_at_ms = excluded.last_at_ms",
    )
    .bind(id.as_bytes().as_slice())
    .bind(i64::from(regrants.sent))
    .bind(regrants.last_at_ms)
    .execute(pool)
    .await
    .map_err(|error| format!("failed to record a checkpoint grant: {error}"))?;
    Ok(())
}

/// One acceptance this device sent and resends until answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingAcceptance {
    /// The person whose mailbox receives it.
    pub inviter: PersonPublicKey,
    /// The signed acceptance, wrapped in a fresh mailbox message on every send.
    pub acceptance: SignedAcceptance,
    /// Its resend schedule.
    pub schedule: AcceptanceResend,
}

/// Keeps `acceptance`, addressed to `inviter`, due at once. A stored acceptance of the same
/// invitation is replaced.
pub async fn queue_acceptance(
    pool: &SqlitePool,
    inviter: &PersonPublicKey,
    acceptance: &SignedAcceptance,
    now_ms: i64,
) -> Result<(), String> {
    let schedule = AcceptanceResend::new(now_ms);
    sqlx::query(
        "INSERT INTO collaboration_acceptances
           (invitation_id, inviter_key, acceptance, attempts, next_at_ms) VALUES (?, ?, ?, ?, ?)
         ON CONFLICT (invitation_id) DO UPDATE SET
           inviter_key = excluded.inviter_key, acceptance = excluded.acceptance,
           attempts = excluded.attempts, next_at_ms = excluded.next_at_ms",
    )
    .bind(acceptance.acceptance.invitation_id.as_bytes().as_slice())
    .bind(inviter.as_bytes().as_slice())
    .bind(acceptance.encode())
    .bind(i64::from(schedule.attempts))
    .bind(schedule.next_at_ms)
    .execute(pool)
    .await
    .map_err(|error| format!("failed to keep an acceptance for resending: {error}"))?;
    Ok(())
}

/// One kept acceptance row: invitation id, inviter key, acceptance bytes, attempts, and next due time.
type AcceptanceRow = (Vec<u8>, Vec<u8>, Vec<u8>, i64, i64);

/// The kept acceptances due at `now_ms`. A row that no longer decodes is dropped.
pub async fn due_acceptances(
    pool: &SqlitePool,
    now_ms: i64,
) -> Result<Vec<PendingAcceptance>, String> {
    let rows: Vec<AcceptanceRow> = sqlx::query_as(
        "SELECT invitation_id, inviter_key, acceptance, attempts, next_at_ms
         FROM collaboration_acceptances WHERE next_at_ms <= ? ORDER BY next_at_ms",
    )
    .bind(now_ms)
    .fetch_all(pool)
    .await
    .map_err(|error| format!("failed to read kept acceptances: {error}"))?;
    let mut due = Vec::with_capacity(rows.len());
    for (id, inviter, acceptance, attempts, next_at_ms) in rows {
        match decode_pending(&id, &inviter, &acceptance, attempts, next_at_ms) {
            Some(pending) => due.push(pending),
            None => {
                sqlx::query("DELETE FROM collaboration_acceptances WHERE invitation_id = ?")
                    .bind(&id)
                    .execute(pool)
                    .await
                    .map_err(|error| format!("failed to drop a kept acceptance: {error}"))?;
            }
        }
    }
    Ok(due)
}

fn decode_pending(
    id: &[u8],
    inviter: &[u8],
    acceptance: &[u8],
    attempts: i64,
    next_at_ms: i64,
) -> Option<PendingAcceptance> {
    if acceptance.len() > MAX_ACCEPTANCE_BYTES {
        return None;
    }
    let acceptance = SignedAcceptance::decode(acceptance).ok()?;
    if acceptance.acceptance.invitation_id.as_bytes().as_slice() != id {
        return None;
    }
    Some(PendingAcceptance {
        inviter: PersonPublicKey::from_slice(inviter).ok()?,
        acceptance,
        schedule: AcceptanceResend {
            attempts: u32::try_from(attempts).ok()?,
            next_at_ms,
        },
    })
}

/// Records a send of the kept acceptance `id` at `now_ms` and schedules the next one.
pub async fn acceptance_sent(
    pool: &SqlitePool,
    pending: &PendingAcceptance,
    now_ms: i64,
) -> Result<(), String> {
    let mut schedule = pending.schedule;
    schedule.sent(now_ms);
    sqlx::query(
        "UPDATE collaboration_acceptances SET attempts = ?, next_at_ms = ?
         WHERE invitation_id = ?",
    )
    .bind(i64::from(schedule.attempts))
    .bind(schedule.next_at_ms)
    .bind(
        pending
            .acceptance
            .acceptance
            .invitation_id
            .as_bytes()
            .as_slice(),
    )
    .execute(pool)
    .await
    .map_err(|error| format!("failed to schedule an acceptance resend: {error}"))?;
    Ok(())
}

/// Stops resending the acceptance of invitation `id`, once a grant answered it or its join
/// ended.
pub async fn drop_acceptance(pool: &SqlitePool, id: &InvitationId) -> Result<(), String> {
    sqlx::query("DELETE FROM collaboration_acceptances WHERE invitation_id = ?")
        .bind(id.as_bytes().as_slice())
        .execute(pool)
        .await
        .map_err(|error| format!("failed to drop a kept acceptance: {error}"))?;
    Ok(())
}

#[cfg(test)]
mod tests;
