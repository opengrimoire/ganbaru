//! Enrollment of a parent member's device into the child spaces the parent binds.
//!
//! A device live in a shared parent space reads, from the parent's selected log, each child
//! space that log binds whose charter this device has not installed. For each, it signs with
//! its person key a certificate of its own device, proves it with its device and TLS keys, and
//! sends the `PersonDevice` proposal for the child to the parent's anchor over the parent's
//! channel. The anchor gates it on the parent's log and the child's members, see the hub's
//! child enrollment gate, and sequences what passes. The device then fetches the child's
//! checkpoint from that anchor, which needs no invitation since the child's log now enrolls
//! the device, imports it against the charter digest the parent's bind names, and confirms
//! the join once its record exchange with the child's anchor reaches a head that extends the
//! imported one.
//!
//! Nothing here is stored: each pass reads the parent's binds and the child's join state
//! again, so a step cut short resumes from what the vault holds. A replayed enrollment is
//! answered with the revision that already enrolls the device. A child the anchor cannot be
//! asked for yet, or that failed, waits briefly, and a refusal waits longer, since the child's
//! member list may still change; each wait doubles with every attempt in a row that does not
//! succeed, up to a bound. A child whose join on this device ended is never asked for again.

use super::{SpaceLink, shared_session};
use crate::client::{PeerIds, SyncTransport, child_enroll};
use crate::hub::SPACE_CLOSED;
use crate::keys::SpaceKeys;
use crate::now_ms;
use crate::peers::admission::MemberRefusal;
use crate::records::{RecordExchange, RecordSession, peer_class};
use crate::service::host::SyncHost;
use crate::service::join::{anchor_of, reported_head};
use crate::service::{Session, acquire, blocking};
use ganbaru_handoff::pairing::PairingManager;
use ganbaru_handoff::protocol::{ControlMessage, PROTOCOL_VERSION};
use ganbaru_sync::{
    AuthorizationView, JoinConfirmation, Joiner, SpaceContext, SpaceKeyHolder, local,
};
use ganbaru_sync_contracts::{
    AdminPublicKey, DeviceCertificate, Digest32, Entry, PersonDevice, Proposal, ProposalRejection,
    SpaceId, sign_device_certificate, sign_device_proposal, tls_fingerprint,
};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

/// The first wait after a step that may succeed soon: the anchor is out of reach or catching
/// up, or the step failed. Tests settle in passes run back to back, so they wait for none.
const WAITING_BACKOFF: Duration = if cfg!(test) {
    Duration::ZERO
} else {
    Duration::from_secs(30)
};
/// The first wait after the anchor refused, the parent let this device go, or this device holds
/// no person key, which only a change elsewhere can turn around.
const REFUSED_BACKOFF: Duration = if cfg!(test) {
    Duration::ZERO
} else {
    Duration::from_secs(10 * 60)
};
/// The longest wait a child grows to; each further attempt that does not succeed doubles the
/// wait up to it.
const MAX_BACKOFF: Duration = Duration::from_secs(6 * 60 * 60);

/// Why a child is not enrolled on this pass, which sets how long it waits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Held {
    /// The anchor is out of reach, catching up, or not the anchor, or a step failed.
    Waiting,
    /// The anchor refused, the parent let this device go, or no person key is held here.
    Refused,
}

impl Held {
    /// How a rejection from the anchor waits.
    fn of(rejection: ProposalRejection) -> Self {
        match rejection {
            ProposalRejection::CatchingUp | ProposalRejection::NotAnchor => Self::Waiting,
            _ => Self::Refused,
        }
    }

    /// How a failed step waits: a failure naming the error code that says the parent let this
    /// device go or the space closed waits as a refusal, any other failure as a wait.
    fn of_failure(error: &str) -> Self {
        if error.contains(MemberRefusal::Removed.code()) || error.contains(SPACE_CLOSED) {
            Self::Refused
        } else {
            Self::Waiting
        }
    }

    fn first_wait(self) -> Duration {
        match self {
            Self::Waiting => WAITING_BACKOFF,
            Self::Refused => REFUSED_BACKOFF,
        }
    }
}

/// When each child space may be asked for again and how many attempts in a row did not
/// succeed, device-local and in memory only.
#[derive(Default)]
pub(in crate::service) struct ChildBackoff {
    until: BTreeMap<SpaceId, (Instant, u32)>,
}

impl ChildBackoff {
    fn waits(&self, child: SpaceId, now: Instant) -> bool {
        self.until
            .get(&child)
            .is_some_and(|(until, _)| *until > now)
    }

    /// Holds `child` back: the first wait `held` names, doubled for each earlier attempt in a
    /// row that did not succeed, up to [`MAX_BACKOFF`].
    fn hold(&mut self, child: SpaceId, now: Instant, held: Held) {
        let attempts = self.until.get(&child).map_or(0, |(_, attempts)| *attempts);
        let wait = grown(held.first_wait(), attempts);
        self.until
            .insert(child, (now + wait, attempts.saturating_add(1)));
    }

    /// Forgets the waits of `child` once a step succeeds.
    fn clear(&mut self, child: SpaceId) {
        self.until.remove(&child);
    }
}

/// The wait after `attempts` earlier attempts in a row that did not succeed: `first` doubled
/// once for each, up to [`MAX_BACKOFF`].
fn grown(first: Duration, attempts: u32) -> Duration {
    first
        .saturating_mul(2u32.saturating_pow(attempts.min(16)))
        .min(MAX_BACKOFF)
}

/// What this device enrolls with: its keys and the facts the parent's log holds for it.
struct OwnDevice {
    device_id: String,
    keys: SpaceKeys,
    fingerprint: [u8; 32],
    /// The live devices the personal log of this device enrolls, this one included.
    linked: BTreeSet<String>,
}

/// Runs one enrollment pass over the shared spaces `contexts` this device holds. `ended` names
/// the spaces whose join on this device ended. Returns whether a child was imported or
/// confirmed, so the caller runs another pass at once. A failure in one child is reported and
/// leaves the others running.
pub(in crate::service) async fn run<H: SyncHost>(
    personal: &Session<'_, H>,
    manager: &PairingManager,
    links: &[SpaceLink],
    records: &RecordExchange,
    contexts: &[SpaceContext],
    ended: &BTreeSet<SpaceId>,
    backoff: &mut ChildBackoff,
) -> Result<bool, String> {
    let held: BTreeMap<SpaceId, &SpaceContext> =
        contexts.iter().map(|ctx| (ctx.space, ctx)).collect();
    let mut wanted = Vec::new();
    for ctx in contexts {
        if ctx.space == personal.ctx.space {
            continue;
        }
        let session = shared_session(personal, ctx.clone())?;
        if session.joining().await? {
            continue;
        }
        let mut conn = acquire(&session.pool).await?;
        let Some(view) = session
            .engine
            .authorization(&mut conn, ctx)
            .await
            .map_err(|error| format!("read sync authorization: {error}"))?
        else {
            continue;
        };
        let children = local::bound_children(&mut conn, ctx.space)
            .await
            .map_err(|error| format!("read the children of a shared space: {error}"))?;
        for child in children {
            if !ended.contains(&child.space) {
                wanted.push((ctx.clone(), view.clone(), child));
            }
        }
    }
    if wanted.is_empty() {
        return Ok(false);
    }
    let linked = {
        let mut conn = acquire(&personal.pool).await?;
        personal
            .engine
            .authorization(&mut conn, &personal.ctx)
            .await
            .map_err(|error| format!("read sync authorization: {error}"))?
            .map(|view| {
                view.devices
                    .into_iter()
                    .filter(|device| device.removed_revision.is_none())
                    .map(|device| device.device_id)
                    .collect()
            })
            .unwrap_or_default()
    };
    let own = {
        let keys = personal.keys.clone();
        let vault_id = personal.files.vault_id.clone();
        OwnDevice {
            device_id: manager.device_id()?,
            keys: blocking(move || SpaceKeys::load(keys.as_ref(), &vault_id)).await?,
            fingerprint: tls_fingerprint(manager.certificate()?.as_ref()),
            linked,
        }
    };
    let mut progressed = false;
    for (parent, parent_view, child) in wanted {
        let outcome = match held.get(&child.space) {
            Some(child_ctx) if child.chartered => {
                confirm(personal, links, records, &own, child_ctx).await
            }
            Some(_) => Ok(false),
            None if child.chartered => Ok(false),
            None => {
                let now = Instant::now();
                if backoff.waits(child.space, now) {
                    continue;
                }
                let enrolled = enroll(
                    personal,
                    manager,
                    links,
                    records,
                    &own,
                    &parent,
                    &parent_view,
                    child.space,
                    child.charter_digest,
                )
                .await;
                match enrolled {
                    Ok(Ok(imported)) => {
                        backoff.clear(child.space);
                        Ok(imported)
                    }
                    Ok(Err(held)) => {
                        backoff.hold(child.space, now, held);
                        Ok(false)
                    }
                    Err(error) => {
                        backoff.hold(child.space, now, Held::of_failure(&error));
                        Err(error)
                    }
                }
            }
        };
        match outcome {
            Ok(done) => progressed |= done,
            Err(error) => eprintln!(
                "sync: enroll in child space {}: {error}",
                child.space.to_hex()
            ),
        }
    }
    Ok(progressed)
}

/// The link to `device_id`, when this pass reaches it.
fn link_to<'a>(links: &'a [SpaceLink], device_id: &str) -> Option<&'a SpaceLink> {
    links.iter().find(|link| link.device_id == device_id)
}

/// The ids `link` presents in `space`.
fn ids_in(link: &SpaceLink, space: SpaceId) -> PeerIds {
    PeerIds {
        space_id: space.to_hex(),
        vault_id: link.ids.vault_id.clone(),
        device_id: link.ids.device_id.clone(),
    }
}

/// Asks the parent's anchor to enroll this device in `child`, then fetches and imports the
/// child's checkpoint and tries to confirm the join. Returns whether the child was imported,
/// `Ok(Err(held))` when the anchor refused or the step cannot run yet, and `Err` on a failure.
/// The person key is read only once the parent's anchor is in reach, so a device that cannot
/// reach it, or holds no person key, does not read the keyring on every pass.
#[allow(clippy::too_many_arguments)]
async fn enroll<H: SyncHost>(
    personal: &Session<'_, H>,
    manager: &PairingManager,
    links: &[SpaceLink],
    records: &RecordExchange,
    own: &OwnDevice,
    parent: &SpaceContext,
    parent_view: &AuthorizationView,
    child: SpaceId,
    charter: Digest32,
) -> Result<Result<bool, Held>, String> {
    // A child is founded by the parent's anchor, which enrolls every device its personal log
    // holds, so a device linked to that anchor is in the child already and asks for nothing.
    if own.linked.contains(&parent_view.anchor_device_id) {
        return Ok(Ok(false));
    }
    let Some(enrolled) = parent_view
        .devices
        .iter()
        .find(|device| device.device_id == own.device_id && device.removed_revision.is_none())
    else {
        return Ok(Ok(false));
    };
    let device_key = own.keys.device_key();
    if enrolled.device_key != device_key.public_key() || enrolled.tls_fingerprint != own.fingerprint
    {
        return Ok(Ok(false));
    }
    let Some(link) = link_to(links, &parent_view.anchor_device_id) else {
        return Ok(Err(Held::Waiting));
    };
    // Only a device holding the person key signs its own certificate; a device without it
    // waits for one of the person's devices that holds it.
    let Some(person) = personal.host.person_key(&personal.ctx.person_key).await? else {
        return Ok(Err(Held::Refused));
    };
    let now = now_ms()?;
    let now_i64 = i64::try_from(now).map_err(|_| "the clock is out of range".to_string())?;
    let certificate = DeviceCertificate {
        person_key: person.public_key(),
        device_id: own.device_id.clone(),
        device_key: device_key.public_key(),
        tls_fingerprint: own.fingerprint,
        encryption_key: own.keys.public_key(),
        device_kind: enrolled.kind,
        issued_at_ms: now_i64,
    };
    let signed = sign_device_certificate(&certificate, &person)
        .map_err(|error| format!("sign a device certificate: {error}"))?;
    let tls = blocking({
        let manager = manager.clone();
        move || manager.identity().map(|(_, identity)| identity)
    })
    .await?;
    let proven = PersonDevice::prove(
        signed,
        tls.certificate.to_vec(),
        tls.private_key.secret_der(),
    )
    .map_err(|error| format!("prove the device certificate: {error}"))?;
    let proposal = sign_device_proposal(
        &Proposal {
            space: child,
            charter,
            author: AdminPublicKey::from_bytes(*device_key.public_key().as_bytes()),
            created_at_ms: now_i64,
            entry: Entry::PersonDevice(proven),
        },
        device_key,
    )
    .map_err(|error| format!("sign the person device proposal: {error}"))?;
    if let Err(rejection) =
        child_enroll(&link.transport, &ids_in(link, parent.space), &proposal).await?
    {
        return Ok(Err(Held::of(rejection)));
    }
    #[cfg(test)]
    cut::at(&cut::AFTER_ENROLL, child)?;
    #[cfg(test)]
    let transport = &cut::Fetch {
        inner: &link.transport,
        child,
    };
    #[cfg(not(test))]
    let transport = &link.transport;
    let bytes = crate::checkpoint::fetch_checkpoint(transport, &ids_in(link, child))
        .await
        .map_err(|refusal| format!("fetch the child checkpoint: {refusal:?}"))?;
    let imported = {
        let mut conn = acquire(&personal.pool).await?;
        personal
            .engine
            .import_checkpoint(
                &mut conn,
                &bytes,
                own.keys.encryption(),
                &charter,
                Joiner {
                    device_id: &own.device_id,
                    device_key: &device_key.public_key(),
                },
                now,
            )
            .await
            .map_err(|error| format!("import the child checkpoint: {error}"))?
    };
    #[cfg(test)]
    cut::at(&cut::AFTER_IMPORT, child)?;
    confirm(personal, links, records, own, &imported.ctx).await?;
    Ok(Ok(true))
}

/// Confirms the join of the imported child `ctx` while it is joining: exchanges records with
/// the anchor its imported log names and confirms the head the anchor reports when it extends
/// the imported one. Returns whether the join was confirmed.
async fn confirm<H: SyncHost>(
    personal: &Session<'_, H>,
    links: &[SpaceLink],
    records: &RecordExchange,
    own: &OwnDevice,
    ctx: &SpaceContext,
) -> Result<bool, String> {
    let session = shared_session(personal, ctx.clone())?;
    if !session.joining().await? {
        return Ok(false);
    }
    let view = {
        let mut conn = acquire(&session.pool).await?;
        session
            .engine
            .authorization(&mut conn, ctx)
            .await
            .map_err(|error| format!("read sync authorization: {error}"))?
    };
    let Some(anchor) = view.as_ref().and_then(anchor_of) else {
        return Ok(false);
    };
    let Some(link) = link_to(links, &anchor.device_id) else {
        return Ok(false);
    };
    let ids = ids_in(link, ctx.space);
    let class = {
        let mut conn = acquire(&session.pool).await?;
        peer_class(&session.engine, &mut conn, ctx, &anchor.device_id)
            .await
            .map_err(|error| error.to_string())?
    };
    RecordSession {
        transport: &link.transport,
        ids: &ids,
        engine: &session.engine,
        pool: &session.pool,
        ctx,
        state: records,
        peer: &anchor.device_id,
        peer_class: class,
    }
    .exchange()
    .await?;
    let answer = link
        .transport
        .request(ControlMessage::SyncLogHead {
            protocol_version: PROTOCOL_VERSION,
            space_id: ids.space_id.clone(),
            device_id: own.device_id.clone(),
        })
        .await?;
    let reported = reported_head(answer)?;
    let mut tx = session
        .pool
        .begin()
        .await
        .map_err(|error| format!("start a join confirmation: {error}"))?;
    let confirmation = session
        .engine
        .confirm_join(&mut tx, ctx.space, &reported)
        .await
        .map_err(|error| format!("confirm the join: {error}"))?;
    tx.commit()
        .await
        .map_err(|error| format!("commit the join confirmation: {error}"))?;
    Ok(confirmation == JoinConfirmation::Confirmed)
}

#[cfg(test)]
mod tests {
    use super::{Held, MAX_BACKOFF, grown};
    use ganbaru_sync_contracts::ProposalRejection;
    use std::time::Duration;

    #[test]
    fn a_wait_doubles_with_each_attempt_up_to_the_bound() {
        let first = Duration::from_secs(30);
        assert_eq!(grown(first, 0), first);
        assert_eq!(grown(first, 1), Duration::from_secs(60));
        assert_eq!(grown(first, 3), Duration::from_secs(240));
        assert_eq!(grown(first, 20), MAX_BACKOFF);
        assert_eq!(grown(first, u32::MAX), MAX_BACKOFF);
    }

    #[test]
    fn a_removal_or_closed_space_waits_as_a_refusal() {
        assert_eq!(Held::of(ProposalRejection::CatchingUp), Held::Waiting);
        assert_eq!(Held::of(ProposalRejection::NotAnchor), Held::Waiting);
        assert_eq!(Held::of(ProposalRejection::NotListed), Held::Refused);
        assert_eq!(Held::of_failure("member_removed"), Held::Refused);
        assert_eq!(Held::of_failure("space_closed"), Held::Refused);
        assert_eq!(
            Held::of_failure("fetch the child checkpoint: Refused(\"member_removed\")"),
            Held::Refused
        );
        assert_eq!(Held::of_failure("connection reset"), Held::Waiting);
    }
}

/// Points where a test cuts a child enrollment short, as a failure or crash there would,
/// named by the child space whose enrollment stops.
#[cfg(test)]
pub(in crate::service) mod cut {
    use crate::client::SyncTransport;
    use ganbaru_handoff::protocol::ControlMessage;
    use ganbaru_sync_contracts::SpaceId;
    use std::collections::BTreeSet;
    use std::sync::Mutex;

    /// Children whose enrollment stops after the anchor enrolled the device and before the
    /// checkpoint is fetched.
    pub(in crate::service) static AFTER_ENROLL: Mutex<BTreeSet<SpaceId>> =
        Mutex::new(BTreeSet::new());
    /// Children whose enrollment stops after the checkpoint imported and before the join is
    /// confirmed.
    pub(in crate::service) static AFTER_IMPORT: Mutex<BTreeSet<SpaceId>> =
        Mutex::new(BTreeSet::new());

    /// Fails when `point` names `child`.
    pub(super) fn at(point: &Mutex<BTreeSet<SpaceId>>, child: SpaceId) -> Result<(), String> {
        let cut = point
            .lock()
            .map_err(|_| "child enrollment cut lock poisoned".to_string())?
            .contains(&child);
        if cut {
            return Err("the child enrollment was cut short".to_string());
        }
        Ok(())
    }

    /// Children whose next checkpoint fetch loses the hub's first answer once, as a dropped
    /// connection would after the hub built the checkpoint.
    pub(in crate::service) static DURING_FETCH: Mutex<BTreeSet<SpaceId>> =
        Mutex::new(BTreeSet::new());

    /// The transport a child checkpoint is fetched over, cut once when [`DURING_FETCH`] names
    /// the child.
    pub(super) struct Fetch<'a, T> {
        pub(super) inner: &'a T,
        pub(super) child: SpaceId,
    }

    impl<T: SyncTransport + Sync> SyncTransport for Fetch<'_, T> {
        async fn request(&self, message: ControlMessage) -> Result<ControlMessage, String> {
            let answer = self.inner.request(message).await?;
            let cut = DURING_FETCH
                .lock()
                .map_err(|_| "child enrollment cut lock poisoned".to_string())?
                .remove(&self.child);
            if cut {
                return Err("the checkpoint fetch was cut short".to_string());
            }
            Ok(answer)
        }
    }
}
