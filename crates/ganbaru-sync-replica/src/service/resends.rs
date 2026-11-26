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
use ganbaru_sync::{Engine, PersonAccessView, SpaceContext};
use sqlx::SqlitePool;

/// What the inviting device does with an acceptance it received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AcceptanceAnswer {
    /// The first acceptance of the invitation: forward the enrollment to the anchor. No grant
    /// follows yet, since a checkpoint can only be built once the log enrolls the device.
    First(ganbaru_sync_contracts::SignedProposal),
    /// The same acceptance arrived again and the log does not enroll its device yet: forward
    /// the enrollment again.
    ForwardOnly(ganbaru_sync_contracts::SignedProposal),
    /// The same acceptance arrived again although the log enrolls its device, so the invitee
    /// could not fetch its checkpoint from the anchor, and the regrant budget permits a grant:
    /// upload the checkpoint of `device` to the space's relay and send the grant.
    Grant {
        /// The enrolled device the checkpoint is built for.
        device: ganbaru_sync_contracts::DeviceCertificate,
    },
    /// The same acceptance arrived again, the log enrolls its device, and the regrant budget
    /// is spent or the last grant is too recent: nothing to send.
    Settled,
}

impl AcceptanceAnswer {
    /// The enrollment proposal to forward, if any.
    pub fn enrollment(&self) -> Option<&ganbaru_sync_contracts::SignedProposal> {
        match self {
            Self::First(enrollment) | Self::ForwardOnly(enrollment) => Some(enrollment),
            Self::Grant { .. } | Self::Settled => None,
        }
    }
}

/// Honors `acceptance` in `records` at `now_ms` and decides whether it is forwarded or answered
/// with a grant within the regrant budget stored for the invitation. The caller saves `records`
/// and, before a grant is uploaded, calls [`record_grant_attempt`], then, only once it is
/// sent, [`record_grant`].
///
/// The invitee must hold access in the invitation's space as this device's selected log leaves
/// it, so a person removed after admission, or never admitted, gets no enrollment forwarded and
/// no grant. The check runs before the ledger records the acceptance, so an acceptance that
/// arrives before the admission reaches this device is answered when it is resent.
///
/// An invitee resends its acceptance until its join confirms, so a repeat after the log enrolls
/// the device means the device could not reach the anchor, which is when a relay grant helps.
pub async fn answer_acceptance(
    pool: &SqlitePool,
    records: &mut CollaborationRecords,
    acceptance: &SignedAcceptance,
    now_ms: i64,
) -> Result<AcceptanceAnswer, String> {
    let access = invitee_access(pool, records, acceptance).await?;
    if !access.member {
        return Err("the acceptance was refused: the invitee holds no access in the space".into());
    }
    let honored = records
        .ledger
        .accept(acceptance, now_ms)
        .map_err(|error| format!("the acceptance was refused: {error}"))?;
    Ok(match honored {
        Honored::First(enrollment) => AcceptanceAnswer::First(enrollment),
        Honored::Again(enrollment) => {
            let id = acceptance.acceptance.invitation_id;
            let enrolled = acceptance
                .acceptance
                .device_certificate()
                .map(|device| &device.certificate)
                .filter(|device| access.devices.contains(&device.device_id));
            match enrolled {
                None => AcceptanceAnswer::ForwardOnly(enrollment),
                Some(device) if load_regrants(pool, &id).await?.permits(now_ms) => {
                    AcceptanceAnswer::Grant {
                        device: device.clone(),
                    }
                }
                Some(_) => AcceptanceAnswer::Settled,
            }
        }
    })
}

/// What the invitee of `acceptance` holds in the space of the invitation it answers. An
/// acceptance of an invitation this ledger did not issue, or of a space without a log here, is
/// refused.
async fn invitee_access(
    pool: &SqlitePool,
    records: &CollaborationRecords,
    acceptance: &SignedAcceptance,
) -> Result<PersonAccessView, String> {
    let answer = &acceptance.acceptance;
    let issued = records
        .ledger
        .get(&answer.invitation_id)
        .ok_or("the acceptance was refused: the invitation is unknown")?;
    let invitee = issued.invitation.invitation.invitee;
    let ctx = SpaceContext {
        space: issued.invitation.invitation.space(),
        person_key: issued.invitation.invitation.charter.charter.founder,
    };
    let mut conn = pool
        .acquire()
        .await
        .map_err(|error| format!("acquire sync connection: {error}"))?;
    Engine::vault()
        .person_access(&mut conn, &ctx, &invitee)
        .await
        .map_err(|error| format!("failed to read the invitee's access: {error}"))?
        .ok_or_else(|| "the acceptance was refused: the space has no log here".to_string())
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

/// Records a grant attempted at `now_ms` for the invitation `id`, before its checkpoint is
/// uploaded, so the spacing applies to attempts and a delivery that keeps failing never
/// uploads a checkpoint more often than [`Regrants::permits`] allows.
pub async fn record_grant_attempt(
    pool: &SqlitePool,
    id: &InvitationId,
    now_ms: i64,
) -> Result<(), String> {
    let mut regrants = load_regrants(pool, id).await?;
    regrants.attempt(now_ms);
    store_regrants(pool, id, regrants).await
}

/// Records a grant delivered at `now_ms` for the invitation `id`.
pub async fn record_grant(pool: &SqlitePool, id: &InvitationId, now_ms: i64) -> Result<(), String> {
    let mut regrants = load_regrants(pool, id).await?;
    regrants.record(now_ms);
    store_regrants(pool, id, regrants).await
}

/// Writes the regrant budget of the invitation `id`.
async fn store_regrants(
    pool: &SqlitePool,
    id: &InvitationId,
    regrants: Regrants,
) -> Result<(), String> {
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

/// The invitations this device accepted and still keeps an acceptance of, whatever device the
/// person's join record names. A row whose id does not have the id length is left out.
pub async fn kept_invitations(
    pool: &SqlitePool,
) -> Result<std::collections::BTreeSet<InvitationId>, String> {
    let ids: Vec<(Vec<u8>,)> =
        sqlx::query_as("SELECT invitation_id FROM collaboration_acceptances")
            .fetch_all(pool)
            .await
            .map_err(|error| format!("failed to read kept acceptances: {error}"))?;
    Ok(ids
        .into_iter()
        .filter_map(|(id,)| id.try_into().ok().map(InvitationId::from_bytes))
        .collect())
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
