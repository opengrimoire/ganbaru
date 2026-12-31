//! Device enrollment by certificate through the personal `device_enrollments` table.
//!
//! Three steps of a pass move a device of the person into a shared space it lacks, or deliver
//! the charter of a space that names it but never reached it:
//!
//! - A device that holds the person key and is live in a carried space issues: for each live
//!   device of the personal log that the space never named, or names live without a published
//!   encryption key, or that left the space with the person who is back in it, it writes the
//!   space's charter and a person-signed certificate of that device. A carried space is one the
//!   person founded, under any parent, one the person joined by invitation, or a child of
//!   another shared space, which the person is in as this device is.
//! - The device a row certifies installs the charter once a parent log it holds binds it and,
//!   unless the space already settled its place, proves the certificate with its own device and
//!   TLS keys and writes the signed `PersonDevice` proposal back. For a space the person joined
//!   by invitation it writes the proposal without the charter, and the join pass then drives
//!   the person's joined record on this device: it fetches the space's checkpoint from the
//!   anchor once the anchor sequences the proposal, as the accepting device did.
//! - A device live in the space forwards that proposal: the anchor sequences it, and any other
//!   device carries it to the anchor in its outbox. It forwards only a device the personal log
//!   holds live with the certified device key and TLS fingerprint, and the space's parent log
//!   too when this device holds it; a row for a device either log removed for good or names
//!   with other keys is deleted, and its proposal leaves the outbox.
//!
//! The rows stay in the personal space, so only the person's own devices read them. Nothing
//! here widens what the space admits: the anchor validates the proposal as it validates any
//! person device entry, which needs the person's signature over the certificate, the certified
//! device key's signature, and the TLS proof, and it sequences an entry certifying a device of
//! the owner only while its replica of the parent holds that device live with the same keys.

use super::shared_session;
use crate::now_ms;
use crate::outbox::{Outbox, OutboxState};
use crate::relay::relay_timely;
use crate::service::host::SyncHost;
use crate::service::{Session, acquire, blocking};
use crate::writer::ensure_device_key;
use ganbaru_collaboration::JoinStatus;
use ganbaru_sync::domains::enrollment::{
    EnrollmentIssue, decode_proposal, encode_hex, enrollment_key, person_device,
};
use ganbaru_sync::{AuthorizationView, SpaceContext, SyncError};
use ganbaru_sync_contracts::{
    AdminPublicKey, DeviceCertificate, Digest32, Entry, PersonDevice, PersonDeviceRemove, Proposal,
    SignedCharter, SignedProposal, SpaceId, SpaceKind, sign_device_certificate,
    sign_device_proposal, tls_fingerprint,
};
use ganbaru_sync_network::pairing::PairingManager;
use sqlx::SqlitePool;
use std::collections::BTreeSet;

/// One stored row of `device_enrollments`.
struct Row {
    key: String,
    charter: String,
    certificate: String,
    proposal: Option<String>,
}

impl Row {
    /// The decoded issue, when it decodes and its key is the one its space and device derive.
    fn issue(&self) -> Option<EnrollmentIssue> {
        EnrollmentIssue::decode(&self.charter, &self.certificate)
            .ok()
            .filter(|issue| issue.key() == self.key)
    }

    /// The stored proposal, when it decodes and proves exactly `issue`'s certificate for its
    /// space.
    fn proposal_for(&self, issue: &EnrollmentIssue) -> Option<SignedProposal> {
        let proposal = decode_proposal(self.proposal.as_deref()?).ok()?;
        let device = person_device(&proposal)?;
        (proposal.proposal.space == issue.space()
            && device.certificate == issue.certificate
            && device.verify().is_ok()
            && proposal.proposal.device_author() == Some(issue.certificate.certificate.device_key))
        .then_some(proposal)
    }
}

async fn read_rows(pool: &SqlitePool) -> Result<Vec<Row>, String> {
    let mut conn = acquire(pool).await?;
    let rows: Vec<(String, String, String, Option<String>)> = sqlx::query_as(
        "SELECT key, charter, certificate, proposal FROM device_enrollments ORDER BY key",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| format!("read device enrollments: {error}"))?;
    Ok(rows
        .into_iter()
        .map(|(key, charter, certificate, proposal)| Row {
            key,
            charter,
            certificate,
            proposal,
        })
        .collect())
}

async fn delete_row<H: SyncHost>(session: &Session<'_, H>, key: &str) -> Result<(), String> {
    let mut conn = acquire(&session.pool).await?;
    sqlx::query("DELETE FROM device_enrollments WHERE key = ?")
        .bind(key)
        .execute(&mut *conn)
        .await
        .map_err(|error| format!("delete a device enrollment: {error}"))?;
    Ok(())
}

/// Whether `view` settled the place of `device_id`, so no enrollment of it can be sequenced:
/// the space holds it live or removed it for good. A device that left with its person enrolls
/// again once the person is back, and until then the anchor refuses it.
fn settled(view: &AuthorizationView, device_id: &str) -> bool {
    view.devices.iter().any(|device| {
        device.device_id == device_id && (device.removed_revision.is_none() || !device.may_return)
    })
}

/// Whether `view` holds `device_id` live.
fn holds_live(view: &AuthorizationView, device_id: &str) -> bool {
    view.devices
        .iter()
        .any(|device| device.device_id == device_id && device.removed_revision.is_none())
}

/// The shared spaces the person joined by invitation, each with the charter digest its joined
/// record names. A join that ended, or still waits, names none.
async fn joined_charters(pool: &SqlitePool) -> Result<BTreeSet<(SpaceId, Digest32)>, String> {
    let records = crate::service::join::load_records(pool).await?;
    Ok(records
        .joins
        .values()
        .filter(|record| matches!(record.status, JoinStatus::Joined { .. }))
        .map(|record| (record.space, record.charter))
        .collect())
}

/// The shared spaces a stored request certifies `own_device_id` in. The join pass drives the
/// person's joined record of such a space on this device, which fetches the space's checkpoint
/// from its anchor once the log enrolls the device.
pub(in crate::service) async fn certified_spaces(
    pool: &SqlitePool,
    own_device_id: &str,
) -> Result<BTreeSet<SpaceId>, String> {
    Ok(read_rows(pool)
        .await?
        .iter()
        .filter_map(Row::issue)
        .filter(|issue| issue.certificate.certificate.device_id == own_device_id)
        .map(|issue| issue.space())
        .collect())
}

/// Whether the rows of the personal space `personal` carry the shared space `charter` founds
/// to the person's devices: a space the person founded, under any parent, a space among
/// `joined` the person joined with this charter, or a child of a shared space among `held`.
fn carried(
    charter: &SignedCharter,
    personal: &SpaceContext,
    held: &[SpaceContext],
    joined: &BTreeSet<(SpaceId, Digest32)>,
) -> bool {
    let SpaceKind::Shared { parent, .. } = charter.charter.kind else {
        return false;
    };
    charter.charter.founder == personal.person_key
        || joined.contains(&(charter.charter.space, charter.hash()))
        || (parent != personal.space && held.iter().any(|ctx| ctx.space == parent))
}

/// Whether `view` names `device_id` and the space no longer waits to deliver to it: the device
/// is removed there for good, or it published its encryption key, which it does only once it
/// holds the charter. A device that left with its person is delivered to again once the person
/// is back.
fn delivered(view: &AuthorizationView, device_id: &str) -> bool {
    view.devices.iter().any(|device| {
        device.device_id == device_id
            && match device.removed_revision {
                Some(_) => !device.may_return,
                None => device.encryption_key.is_some(),
            }
    })
}

/// Whether two certificates state the same device facts; the issue time may differ.
fn same_facts(left: &DeviceCertificate, right: &DeviceCertificate) -> bool {
    DeviceCertificate {
        issued_at_ms: right.issued_at_ms,
        ..left.clone()
    } == *right
}

/// Whether the proposal of the request `stored` for `device_id` was sequenced already and the
/// device left the space again since, as its person was removed. The log takes a proposal once,
/// so the device returns only through a request issued anew.
async fn spent<H: SyncHost>(
    session: &Session<'_, H>,
    view: &AuthorizationView,
    stored: Option<&Row>,
    device_id: &str,
) -> Result<bool, String> {
    if holds_live(view, device_id) {
        return Ok(false);
    }
    let Some(proposal) =
        stored.and_then(|row| row.issue().and_then(|issue| row.proposal_for(&issue)))
    else {
        return Ok(false);
    };
    let mut conn = acquire(&session.pool).await?;
    Ok(session
        .engine
        .proposal_position(&mut conn, &session.ctx, &proposal.hash())
        .await
        .map_err(|error| format!("read sync proposal revision: {error}"))?
        .is_some())
}

/// The issuing step. With the person key on this device, writes a request for every live
/// device of the personal log that a carried space never named or never delivered its charter
/// to, in every such space whose selected log holds this device live, and deletes the requests
/// the space already answered or whose device the personal log removed. A request whose facts
/// are current is left as it is, so the devices that issue agree on one row, unless its
/// proposal is [`spent`].
pub(super) async fn issue<H: SyncHost>(
    personal: &Session<'_, H>,
    own_device_id: &str,
    contexts: &[SpaceContext],
) -> Result<(), String> {
    let Some(person) = personal.host.person_key(&personal.ctx.person_key).await? else {
        return Ok(());
    };
    let personal_view = {
        let mut conn = acquire(&personal.pool).await?;
        personal
            .engine
            .authorization(&mut conn, &personal.ctx)
            .await
            .map_err(|error| format!("read sync authorization: {error}"))?
    };
    let Some(personal_view) = personal_view else {
        return Ok(());
    };
    let rows = read_rows(&personal.pool).await?;
    let joined = joined_charters(&personal.pool).await?;
    let now = i64::try_from(now_ms()?).map_err(|_| "the clock is out of range".to_string())?;
    for ctx in contexts {
        let session = shared_session(personal, ctx.clone())?;
        let (charter, view) = {
            let mut conn = acquire(&session.pool).await?;
            let charter = session
                .engine
                .charter(&mut conn, ctx)
                .await
                .map_err(|error| format!("read sync charter: {error}"))?;
            let view = session
                .engine
                .authorization(&mut conn, ctx)
                .await
                .map_err(|error| format!("read sync authorization: {error}"))?;
            (charter, view)
        };
        let (Some(charter), Some(view)) = (charter, view) else {
            continue;
        };
        if !carried(&charter, &personal.ctx, contexts, &joined) || !holds_live(&view, own_device_id)
        {
            continue;
        }
        for device in &personal_view.devices {
            let key = enrollment_key(&ctx.space, &device.device_id);
            let stored = rows.iter().find(|row| row.key == key);
            if delivered(&view, &device.device_id) || device.removed_revision.is_some() {
                if stored.is_some() {
                    delete_row(personal, &key).await?;
                }
                continue;
            }
            let Some(encryption_key) = device.encryption_key else {
                continue;
            };
            if device.device_id == own_device_id {
                continue;
            }
            let certificate = DeviceCertificate {
                person_key: person.public_key(),
                device_id: device.device_id.clone(),
                device_key: device.device_key,
                tls_fingerprint: device.tls_fingerprint,
                encryption_key,
                device_kind: device.kind,
                issued_at_ms: now,
            };
            let current = stored.and_then(Row::issue).is_some_and(|issued| {
                issued.charter == charter
                    && same_facts(&issued.certificate.certificate, &certificate)
            });
            if current && !spent(&session, &view, stored, &device.device_id).await? {
                continue;
            }
            let issued = EnrollmentIssue {
                charter: charter.clone(),
                certificate: sign_device_certificate(&certificate, &person)
                    .map_err(|error| format!("sign a device certificate: {error}"))?,
            };
            let (charter_text, certificate_text) = issued.encode();
            let mut conn = acquire(&personal.pool).await?;
            sqlx::query(
                "INSERT INTO device_enrollments (key, charter, certificate, proposal)
                 VALUES (?, ?, ?, NULL)
                 ON CONFLICT (key) DO UPDATE SET
                     charter = excluded.charter,
                     certificate = excluded.certificate,
                     proposal = NULL",
            )
            .bind(&key)
            .bind(charter_text)
            .bind(certificate_text)
            .execute(&mut *conn)
            .await
            .map_err(|error| format!("write a device enrollment: {error}"))?;
        }
    }
    Ok(())
}

/// The proving step. For each request that certifies this device, with its own person, device
/// key, and TLS fingerprint, in a shared space: installs the charter once a parent log this
/// device holds binds it, and writes the `PersonDevice` proposal signed by the device key and
/// proven with the TLS key, unless the row already holds one for this certificate that may
/// still travel over a relay or the space already settled the device's place, see
/// [`settled`]. A space the person joined by invitation, whose parent no device of the person
/// holds, gets the proposal without the charter: the join pass on this device fetches the
/// space's checkpoint from its anchor once the proposal is sequenced, and imports it against
/// the joined record's charter digest. A request for another device, a charter no parent log
/// here binds and no joined record names, or a certificate that names keys this device does
/// not hold is left alone. The charter is verified against its founder, who is another person
/// for a child space someone else founded; the parent's bind is what makes it trusted.
pub(super) async fn prove<H: SyncHost>(
    personal: &Session<'_, H>,
    manager: &PairingManager,
) -> Result<(), String> {
    let rows = read_rows(&personal.pool).await?;
    if rows.is_empty() {
        return Ok(());
    }
    let joined = joined_charters(&personal.pool).await?;
    let now = i64::try_from(now_ms()?).map_err(|_| "the clock is out of range".to_string())?;
    let own_device_id = manager.device_id()?;
    let own_fingerprint = tls_fingerprint(manager.certificate()?.as_ref());
    let keys = personal.keys.clone();
    let vault_id = personal.files.vault_id.clone();
    let device = blocking(move || ensure_device_key(keys.as_ref(), &vault_id)).await?;
    for row in &rows {
        let Some(issue) = row.issue() else {
            continue;
        };
        let certified = &issue.certificate.certificate;
        if certified.device_id != own_device_id
            || certified.person_key != personal.ctx.person_key
            || certified.device_key != device.public_key()
            || certified.tls_fingerprint != own_fingerprint
            || !matches!(issue.charter.charter.kind, SpaceKind::Shared { .. })
            || row
                .proposal_for(&issue)
                .is_some_and(|proven| relay_timely(proven.proposal.created_at_ms, now))
        {
            continue;
        }
        let ctx = SpaceContext {
            space: issue.space(),
            person_key: issue.charter.charter.founder,
        };
        let view = {
            let mut conn = acquire(&personal.pool).await?;
            match personal
                .engine
                .install_charter(&mut conn, &ctx, &issue.charter)
                .await
            {
                Ok(()) => {}
                // A joined space arrives with its checkpoint, which the join fetches once the
                // anchor sequences this proposal.
                Err(SyncError::UnknownSpace | SyncError::InvalidCharter)
                    if joined.contains(&(ctx.space, issue.charter.hash())) => {}
                // No parent log here binds the space yet.
                Err(SyncError::UnknownSpace | SyncError::InvalidCharter) => continue,
                Err(error) => return Err(format!("install shared charter: {error}")),
            }
            match personal.engine.authorization(&mut conn, &ctx).await {
                Ok(view) => view,
                Err(SyncError::UnknownSpace) => None,
                Err(error) => return Err(format!("read sync authorization: {error}")),
            }
        };
        if view.is_some_and(|view| settled(&view, &own_device_id)) {
            continue;
        }
        let tls = blocking({
            let manager = manager.clone();
            move || manager.identity().map(|(_, identity)| identity)
        })
        .await?;
        let proven = PersonDevice::prove(
            issue.certificate.clone(),
            tls.certificate.to_vec(),
            tls.private_key.secret_der(),
        )
        .map_err(|error| format!("prove the device certificate: {error}"))?;
        let proposal = sign_device_proposal(
            &Proposal {
                space: ctx.space,
                charter: issue.charter.hash(),
                author: AdminPublicKey::from_bytes(*device.public_key().as_bytes()),
                created_at_ms: now,
                entry: Entry::PersonDevice(proven),
            },
            &device,
        )
        .map_err(|error| format!("sign the person device proposal: {error}"))?;
        let mut conn = acquire(&personal.pool).await?;
        sqlx::query("UPDATE device_enrollments SET proposal = ? WHERE key = ? AND certificate = ?")
            .bind(encode_hex(&proposal.encode()))
            .bind(&row.key)
            .bind(&row.certificate)
            .execute(&mut *conn)
            .await
            .map_err(|error| format!("write the person device proposal: {error}"))?;
    }
    Ok(())
}

/// How the selected logs of the personal space and of a shared space's parent stand toward a
/// device a request certifies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Vouching {
    /// The log holds the device live with the certified device key and TLS fingerprint.
    Live,
    /// The log does not name the device yet, or the device left with its person and may come
    /// back under the same keys; this replica may still be catching up.
    Unnamed,
    /// The log removed the device for good or names it with other keys, which never comes
    /// back.
    Refused,
}

/// How `log`, a selected log, stands toward `certificate`.
fn vouching(log: &AuthorizationView, certificate: &DeviceCertificate) -> Vouching {
    let Some(device) = log
        .devices
        .iter()
        .find(|device| device.device_id == certificate.device_id)
    else {
        return Vouching::Unnamed;
    };
    if device.device_key != certificate.device_key
        || device.tls_fingerprint != certificate.tls_fingerprint
    {
        return Vouching::Refused;
    }
    match device.removed_revision {
        None => Vouching::Live,
        Some(_) if device.may_return => Vouching::Unnamed,
        Some(_) => Vouching::Refused,
    }
}

/// How the personal log `personal` and the parent log `parent`, when held, together stand
/// toward `certificate`: a refusal of either refuses, and the device is live only where every
/// held log holds it.
fn standing(
    personal: &AuthorizationView,
    parent: Option<&AuthorizationView>,
    certificate: &DeviceCertificate,
) -> Vouching {
    let parent = parent.map_or(Vouching::Live, |parent| vouching(parent, certificate));
    match (vouching(personal, certificate), parent) {
        (Vouching::Refused, _) | (_, Vouching::Refused) => Vouching::Refused,
        (Vouching::Live, Vouching::Live) => Vouching::Live,
        _ => Vouching::Unnamed,
    }
}

/// The selected log of the space the shared space of `session` was founded under, the personal
/// space of its founder or another shared space, when this device holds it; `None` for a
/// personal space or a parent not held here.
async fn parent_view<H: SyncHost>(
    session: &Session<'_, H>,
) -> Result<Option<AuthorizationView>, String> {
    let mut conn = acquire(&session.pool).await?;
    let charter = session
        .engine
        .charter(&mut conn, &session.ctx)
        .await
        .map_err(|error| format!("read sync charter: {error}"))?;
    let Some(SpaceKind::Shared { parent, .. }) = charter.map(|charter| charter.charter.kind) else {
        return Ok(None);
    };
    let ctx = SpaceContext {
        space: parent,
        person_key: session.ctx.person_key,
    };
    match session.engine.authorization(&mut conn, &ctx).await {
        Ok(view) => Ok(view),
        Err(SyncError::UnknownSpace) => Ok(None),
        Err(error) => Err(format!("read sync authorization: {error}")),
    }
}

/// The forwarding step of the shared space of `session`, whose selected log is `view` and
/// holds this device live, for the person whose personal log is `personal`. A request
/// certifying a device of this person forwards only while `personal` holds that device live
/// with the certified keys, and the log of the space's parent too when this device holds it,
/// which is what the anchor checks for a device of the space's owner. A space another person
/// owns under a parent this device does not hold, such as a top-level space the person joined,
/// forwards on the personal log alone, and so does one the person took over by transfer; a
/// space the person founded waits for its parent. A request
/// for a device a judging log removed for good or names with other keys is deleted, and so is
/// any proof of such a device still waiting in the outbox, so a removed device never reaches a
/// shared space through a request issued before its removal. Every other proven request for a
/// device whose place the space has not settled, see [`settled`], goes to the space's outbox,
/// which keeps one copy of each.
pub(super) async fn forward<H: SyncHost>(
    session: &Session<'_, H>,
    view: &AuthorizationView,
    personal: &AuthorizationView,
) -> Result<(), String> {
    let person = personal.owner;
    let parent = parent_view(session).await?;
    if parent.is_none() && view.owner == person && session.ctx.person_key == person {
        return Ok(());
    }
    let mut proposals = Vec::new();
    for row in read_rows(&session.pool).await? {
        let Some(issue) = row.issue() else {
            continue;
        };
        if issue.space() != session.ctx.space || issue.charter.hash() != view.charter {
            continue;
        }
        let certified = &issue.certificate.certificate;
        if certified.person_key != person {
            continue;
        }
        match standing(personal, parent.as_ref(), certified) {
            Vouching::Live => {}
            Vouching::Unnamed => continue,
            Vouching::Refused => {
                delete_row(session, &row.key).await?;
                continue;
            }
        }
        if settled(view, &certified.device_id) {
            continue;
        }
        if let Some(proposal) = row.proposal_for(&issue) {
            proposals.push(proposal);
        }
    }
    let personal = personal.clone();
    let path = session.space_files.outbox_path();
    blocking(move || {
        let mut outbox = Outbox::load(&path)?;
        let refused: Vec<_> = outbox
            .entries()
            .iter()
            .filter(|entry| entry.pending())
            .filter(|entry| {
                person_device(&entry.proposal).is_some_and(|device| {
                    let certified = &device.certificate.certificate;
                    certified.person_key == person
                        && standing(&personal, parent.as_ref(), certified) == Vouching::Refused
                })
            })
            .map(|entry| entry.proposal.hash())
            .collect();
        for hash in &refused {
            outbox.withdraw(hash)?;
        }
        for proposal in proposals {
            outbox.add(proposal)?;
        }
        Ok(())
    })
    .await
}

/// The removal step of a shared space another person owns, whose selected log is `view` and
/// holds this device live. For each device of this person that the space holds live and the
/// personal log of this device names as removed, places a `PersonDeviceRemove` signed by this
/// device's key in the space's outbox, once, so a device the person removed leaves every
/// space they joined. Nothing is proposed while this device is not live in its own personal
/// log, for a device that log never named, for the anchor, or in a space the person owns, whose
/// devices leave through the anchor's admin removal instead.
pub(super) async fn remove_dropped<H: SyncHost>(
    session: &Session<'_, H>,
    view: &AuthorizationView,
    personal: &AuthorizationView,
    own_device_id: &str,
) -> Result<(), String> {
    let person = personal.owner;
    if view.owner == person || !holds_live(personal, own_device_id) {
        return Ok(());
    }
    let access = {
        let mut conn = acquire(&session.pool).await?;
        session
            .engine
            .person_access(&mut conn, &session.ctx, &person)
            .await
            .map_err(|error| format!("read person access: {error}"))?
    };
    let Some(access) = access else {
        return Ok(());
    };
    let dropped = dropped_devices(personal, &access.devices, own_device_id, view);
    if dropped.is_empty() {
        return Ok(());
    }
    let keys = session.keys.clone();
    let vault_id = session.files.vault_id.clone();
    let device = blocking(move || ensure_device_key(keys.as_ref(), &vault_id)).await?;
    let created_at_ms =
        i64::try_from(now_ms()?).map_err(|_| "the clock is out of range".to_string())?;
    let space = session.ctx.space;
    let charter = view.charter;
    let path = session.space_files.outbox_path();
    blocking(move || {
        let mut outbox = Outbox::load(&path)?;
        for device_id in dropped {
            let entry = Entry::PersonDeviceRemove(PersonDeviceRemove {
                person_key: person,
                device_id,
            });
            if outbox
                .entries()
                .iter()
                .filter(|queued| !matches!(queued.state, OutboxState::Lapsed))
                .any(|queued| queued.proposal.proposal.entry == entry)
            {
                continue;
            }
            let proposal = sign_device_proposal(
                &Proposal {
                    space,
                    charter,
                    author: AdminPublicKey::from_bytes(*device.public_key().as_bytes()),
                    created_at_ms,
                    entry,
                },
                &device,
            )
            .map_err(|error| format!("sign the person device removal: {error}"))?;
            outbox.add(proposal)?;
        }
        Ok(())
    })
    .await
}

/// Places the person entries the collaboration commands requested for the space whose selected
/// log is `view` in its outbox: an unsigned entry is signed with this device's key against the
/// log's charter, and a request the outbox already carries, as [`already_placed`] judges it, is
/// not queued twice, so a retry after a rejection is proposed again. A signed proposal
/// for another charter is dropped, since the anchor would refuse it. Returns the outcome of each
/// request in order: placed or already queued, or why it was dropped.
#[cfg(desktop)]
pub(super) async fn place_requested<H: SyncHost>(
    session: &Session<'_, H>,
    view: &AuthorizationView,
    requested: Vec<crate::service::SpaceProposal>,
) -> Result<Vec<Result<(), String>>, String> {
    use crate::service::SpaceProposal;
    let keys = session.keys.clone();
    let vault_id = session.files.vault_id.clone();
    let device = blocking(move || ensure_device_key(keys.as_ref(), &vault_id)).await?;
    let created_at_ms =
        i64::try_from(now_ms()?).map_err(|_| "the clock is out of range".to_string())?;
    let space = session.ctx.space;
    let charter = view.charter;
    let path = session.space_files.outbox_path();
    blocking(move || {
        let mut outbox = Outbox::load(&path)?;
        let mut outcomes = Vec::with_capacity(requested.len());
        for request in requested {
            if already_placed(&outbox, &request) {
                outcomes.push(Ok(()));
                continue;
            }
            let proposal = match request {
                SpaceProposal::Signed(signed) => {
                    if signed.proposal.charter != charter {
                        outcomes.push(Err(
                            "the proposal names another charter of the space".to_string()
                        ));
                        continue;
                    }
                    signed
                }
                SpaceProposal::Sign(entry) => sign_device_proposal(
                    &Proposal {
                        space,
                        charter,
                        author: AdminPublicKey::from_bytes(*device.public_key().as_bytes()),
                        created_at_ms,
                        entry,
                    },
                    &device,
                )
                .map_err(|error| format!("sign the requested person entry: {error}"))?,
            };
            outbox.add(proposal)?;
            outcomes.push(Ok(()));
        }
        Ok(outcomes)
    })
    .await
}

/// Whether `outbox` already carries what `request` asks for, so placing it again would add
/// nothing. An entry to sign is a fresh change each time it is asked for: only an equal one
/// still waiting for the anchor makes it a repeat, since an equal one the log already holds may
/// have been overridden by a later change, as when a member is set back to an earlier level. A
/// person entry signed elsewhere, such as an invitation's admission or a withdrawal's removal,
/// repeats only as the same proposal: an equal entry signed anew invites or removes the person
/// again after the log moved on. Any other signed entry, such as a claim, is signed anew on each
/// request, so any equal one that did not end is enough.
#[cfg(desktop)]
fn already_placed(outbox: &Outbox, request: &crate::service::SpaceProposal) -> bool {
    use crate::service::SpaceProposal;
    outbox.entries().iter().any(|queued| {
        !queued.ended()
            && match request {
                SpaceProposal::Sign(entry) => {
                    queued.held().is_none() && queued.proposal.proposal.entry == *entry
                }
                SpaceProposal::Signed(signed) if signed.proposal.entry.person().is_some() => {
                    queued.proposal.hash() == signed.hash()
                }
                SpaceProposal::Signed(signed) => {
                    queued.proposal.proposal.entry == signed.proposal.entry
                }
            }
    })
}

/// The devices of this person, live in the space as `live` lists them, that `personal` names as
/// removed: never this device, the space's anchor, or a device `personal` never named.
fn dropped_devices(
    personal: &AuthorizationView,
    live: &[String],
    own_device_id: &str,
    view: &AuthorizationView,
) -> Vec<String> {
    live.iter()
        .filter(|device_id| *device_id != own_device_id && **device_id != view.anchor_device_id)
        .filter(|device_id| {
            personal
                .devices
                .iter()
                .any(|device| device.device_id == **device_id && device.removed_revision.is_some())
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ganbaru_contacts::PersonKeyPair;
    use ganbaru_sync_contracts::{DeviceKeyPair, DeviceKind, EncryptionKeyPair};

    fn certificate(issued_at_ms: i64) -> DeviceCertificate {
        DeviceCertificate {
            person_key: PersonKeyPair::from_seed(&[3; 32]).unwrap().public_key(),
            device_id: "device-phone".to_string(),
            device_key: DeviceKeyPair::from_seed(&[4; 32]).unwrap().public_key(),
            tls_fingerprint: [5; 32],
            encryption_key: EncryptionKeyPair::generate().unwrap().public_key(),
            device_kind: DeviceKind::Mobile,
            issued_at_ms,
        }
    }

    #[test]
    fn certificates_differing_only_in_issue_time_state_the_same_facts() {
        let first = certificate(1);
        let later = DeviceCertificate {
            issued_at_ms: 2,
            ..first.clone()
        };
        assert!(same_facts(&first, &later));
        let moved = DeviceCertificate {
            tls_fingerprint: [6; 32],
            ..later.clone()
        };
        assert!(!same_facts(&first, &moved));
        let other_kind = DeviceCertificate {
            device_kind: DeviceKind::Desktop,
            ..later
        };
        assert!(!same_facts(&first, &other_kind));
    }
}
