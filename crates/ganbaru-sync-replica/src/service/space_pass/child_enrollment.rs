//! Enrollment of a parent member's device into the child spaces the parent binds or adopted.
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
//! A space shared earlier and later adopted into the parent is linked only by the space parent
//! entry of its own log, which a device outside it cannot read. A device that reaches the
//! parent's anchor on the LAN therefore asks it, at most once every [`LIST_INTERVAL`], which
//! spaces it anchors that were adopted into the parent, and enrolls in each the same way,
//! importing against the charter digest the anchor lists. A device that reaches the anchor only
//! through the relay does not learn of adopted spaces.
//!
//! A device that does not reach the parent's anchor on the LAN asks through the relay
//! instead, see [`crate::service::child_relay`]: it queues the same proposal for the mailbox of
//! the person whose device anchors the parent, and once that person's grant arrives it fetches
//! the checkpoint once through the relay the parent's log names and imports it against the same
//! charter digest. The import stays joining until the child's anchor confirms it, over the LAN
//! or with a head it signed for this device and left at the child's relay, as an invitation
//! join through a relay grant does.
//!
//! Nothing here is stored: each pass reads the parent's binds and the child's join state
//! again, so a step cut short resumes from what the vault holds. A replayed enrollment is
//! answered with the revision that already enrolls the device. A child the anchor cannot be
//! asked for yet, or that failed, waits briefly, as does one whose anchor is still to admit the
//! person. A child whose own member list leaves the person out is asked for at least every ten
//! minutes, since its admins can add the person later or open it to the whole parent. Rows of it
//! that the device still holds from when the whole parent had the child are removed at that answer.
//! Any other refusal waits longer. Each wait doubles with every attempt in a row that does not
//! succeed, up to a bound. A child whose log removes this device is deleted here and then asked for
//! as one that leaves the person out. Its anchor lets the device back only into a chat channel that
//! admits the person again, so any other child the person was removed from stays refused. A refused
//! or lapsed invitation to a child changes nothing here, since the parent's log gives the access.

use super::{SpaceLink, shared_session};
use crate::client::{PeerIds, SyncTransport, adopted_children, child_enroll};
use crate::hub::SPACE_CLOSED;
use crate::keys::SpaceKeys;
use crate::now_ms;
use crate::peers::admission::MemberRefusal;
use crate::records::{RecordExchange, RecordSession, peer_class};
use crate::relay::head::{Confirming, HeadAsk, ReportedHead, confirm_reported, quarantined};
use crate::relay::{RelayCheckpoint, RelayTarget, fetch_relay_checkpoint};
use crate::service::child_relay::OutgoingChildEnroll;
use crate::service::host::SyncHost;
use crate::service::join::{anchor_of, purge_held_space, purge_refusal_message, reported_head};
use crate::service::{RELAY_LOOPBACK, RuntimeState, Session, acquire, blocking};
use ganbaru_collaboration::ChildEnrollRequest;
use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync::{
    AuthorizationView, DomainChanges, JoinConfirmation, Joiner, SelectedHead, SpaceContext,
    SpaceKeyHolder, local, local::BoundChild,
};
use ganbaru_sync_contracts::{
    AdminPublicKey, DeviceCertificate, DeviceKind, Digest32, Entry, PersonDevice, Proposal,
    ProposalRejection, SignedProposal, SpaceId, SpaceKind, SpaceMembership,
    sign_device_certificate, sign_device_proposal, tls_fingerprint,
};
use ganbaru_sync_network::pairing::PairingManager;
use ganbaru_sync_network::protocol::relay::{RelayCheckpointLocator, RelayCheckpointSecret};
use ganbaru_sync_network::protocol::{ControlMessage, PROTOCOL_VERSION};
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
/// How often a parent's anchor is asked which spaces were adopted into the parent. Tests settle
/// in passes run back to back, so they ask on every pass.
const LIST_INTERVAL: Duration = if cfg!(test) {
    Duration::ZERO
} else {
    Duration::from_secs(10 * 60)
};
/// The failure an imported child gives when neither its charter nor its own log links it to the
/// parent it was enrolled through, so it was removed again.
const NOT_LINKED: &str = "child_not_linked";
/// The longest wait a child grows to; each further attempt that does not succeed doubles the
/// wait up to it.
const MAX_BACKOFF: Duration = Duration::from_secs(6 * 60 * 60);
/// The longest wait of a child whose own member list does not name this person. Its admins can
/// add a person later, so the anchor is asked again at least this often.
const NOT_LISTED_MAX_BACKOFF: Duration = Duration::from_secs(10 * 60);

/// Why a child is not enrolled on this pass, which sets how long it waits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Held {
    /// The anchor is out of reach, catching up, or not the anchor, or a step failed.
    Waiting,
    /// The child's own member list does not name this person, and its anchor waits to admit
    /// someone else at most, so this device keeps nothing of the child.
    NotListed,
    /// The anchor refused, the parent let this device go, or no person key is held here.
    Refused,
}

impl Held {
    /// How a rejection from the anchor waits.
    fn of(rejection: ProposalRejection) -> Self {
        match rejection {
            ProposalRejection::CatchingUp | ProposalRejection::NotAnchor => Self::Waiting,
            ProposalRejection::NotListed => Self::NotListed,
            _ => Self::Refused,
        }
    }

    /// How a failed step waits: a failure naming the error code that says the parent let this
    /// device go, the space closed, or the imported space is not linked to the parent waits as a
    /// refusal, any other failure as a wait.
    fn of_failure(error: &str) -> Self {
        if error.contains(MemberRefusal::Removed.code())
            || error.contains(SPACE_CLOSED)
            || error.contains(NOT_LINKED)
        {
            Self::Refused
        } else {
            Self::Waiting
        }
    }

    fn first_wait(self) -> Duration {
        match self {
            Self::Waiting | Self::NotListed => WAITING_BACKOFF,
            Self::Refused => REFUSED_BACKOFF,
        }
    }

    fn max_wait(self) -> Duration {
        match self {
            Self::Waiting | Self::Refused => MAX_BACKOFF,
            Self::NotListed => NOT_LISTED_MAX_BACKOFF,
        }
    }
}

/// When each child space may be asked for again and how many attempts in a row did not
/// succeed, device-local and in memory only.
pub(in crate::service) struct ChildBackoff {
    until: BTreeMap<SpaceId, (Instant, u32)>,
    /// When each parent's anchor was last asked for the spaces adopted into the parent.
    asked: BTreeMap<SpaceId, Instant>,
    /// The spaces each parent's anchor last listed as adopted, with their charter digests,
    /// kept until the next answer replaces them.
    listed: BTreeMap<SpaceId, Vec<(SpaceId, Digest32)>>,
    /// How often a parent's anchor is asked, [`LIST_INTERVAL`] outside unit tests of the
    /// schedule.
    list_interval: Duration,
}

impl Default for ChildBackoff {
    fn default() -> Self {
        Self {
            until: BTreeMap::new(),
            asked: BTreeMap::new(),
            listed: BTreeMap::new(),
            list_interval: LIST_INTERVAL,
        }
    }
}

impl ChildBackoff {
    /// Whether the anchor of `parent` may be asked for its adopted spaces now, at most once
    /// every list interval; asking records the time.
    fn lists(&mut self, parent: SpaceId, now: Instant) -> bool {
        if self
            .asked
            .get(&parent)
            .is_some_and(|asked| now.saturating_duration_since(*asked) < self.list_interval)
        {
            return false;
        }
        self.asked.insert(parent, now);
        true
    }

    /// Keeps `children`, the anchor's latest answer for `parent`, in place of the one before.
    fn remember_list(&mut self, parent: SpaceId, children: Vec<(SpaceId, Digest32)>) {
        self.listed.insert(parent, children);
    }

    /// The spaces the anchor of `parent` last listed as adopted, empty before any answer.
    fn listed_children(&self, parent: SpaceId) -> &[(SpaceId, Digest32)] {
        self.listed.get(&parent).map_or(&[], Vec::as_slice)
    }

    fn waits(&self, child: SpaceId, now: Instant) -> bool {
        self.until
            .get(&child)
            .is_some_and(|(until, _)| *until > now)
    }

    /// Holds `child` back: the first wait `held` names, doubled for each earlier attempt in a
    /// row that did not succeed, up to the longest wait `held` names.
    fn hold(&mut self, child: SpaceId, now: Instant, held: Held) {
        let attempts = self.until.get(&child).map_or(0, |(_, attempts)| *attempts);
        let wait = grown(held.first_wait(), attempts, held.max_wait());
        self.until
            .insert(child, (now + wait, attempts.saturating_add(1)));
    }

    /// Forgets the waits of `child` once a step succeeds.
    fn clear(&mut self, child: SpaceId) {
        self.until.remove(&child);
    }
}

/// The wait after `attempts` earlier attempts in a row that did not succeed: `first` doubled
/// once for each, up to `max`.
fn grown(first: Duration, attempts: u32, max: Duration) -> Duration {
    first
        .saturating_mul(2u32.saturating_pow(attempts.min(16)))
        .min(max)
}

/// What this device enrolls with: its keys and the facts the parent's log holds for it.
struct OwnDevice {
    device_id: String,
    keys: SpaceKeys,
    fingerprint: [u8; 32],
    /// The live devices the personal log of this device enrolls, this one included.
    enrolled: BTreeSet<String>,
}

/// Runs one enrollment pass over the shared spaces `contexts` this device holds. `lost` names
/// the spaces the person was removed from or left. Returns whether a child was imported or
/// confirmed, so the caller runs another pass at once. A failure in one child is reported and
/// leaves the others running. `runtime` carries the relay requests and grants, and keeps the
/// people whose grants the next pass reads.
#[allow(clippy::too_many_arguments)]
pub(in crate::service) async fn run<H: SyncHost>(
    personal: &Session<'_, H>,
    manager: &PairingManager,
    links: &[SpaceLink],
    records: &RecordExchange,
    runtime: &RuntimeState,
    contexts: &[SpaceContext],
    lost: &BTreeSet<SpaceId>,
    backoff: &mut ChildBackoff,
) -> Result<bool, String> {
    let mut senders = BTreeSet::new();
    let progressed = enroll_children(
        personal,
        manager,
        links,
        records,
        runtime,
        contexts,
        lost,
        backoff,
        &mut senders,
    )
    .await;
    runtime.set_child_grant_senders(senders);
    progressed
}

/// The pass [`run`] describes, adding to `senders` the anchoring person of each parent whose
/// child this device asks for over the relay.
#[allow(clippy::too_many_arguments)]
async fn enroll_children<H: SyncHost>(
    personal: &Session<'_, H>,
    manager: &PairingManager,
    links: &[SpaceLink],
    records: &RecordExchange,
    runtime: &RuntimeState,
    contexts: &[SpaceContext],
    lost: &BTreeSet<SpaceId>,
    backoff: &mut ChildBackoff,
    senders: &mut BTreeSet<PersonPublicKey>,
) -> Result<bool, String> {
    let held: BTreeMap<SpaceId, &SpaceContext> =
        contexts.iter().map(|ctx| (ctx.space, ctx)).collect();
    let enrolled = enrolled_devices(personal).await?;
    let mut adopted_by_parent = {
        let mut conn = acquire(&personal.pool).await?;
        local::adopted_by_parent(&mut conn)
            .await
            .map_err(|error| format!("read the spaces adopted into shared spaces: {error}"))?
    };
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
        let mut children = local::bound_children(&mut conn, ctx.space)
            .await
            .map_err(|error| format!("read the children of a shared space: {error}"))?;
        drop(conn);
        let adopted = adopted_by_parent.remove(&ctx.space).unwrap_or_default();
        children.extend(adopted.into_iter().map(|adopted| BoundChild {
            space: adopted.space,
            membership: adopted.membership,
            charter_digest: adopted.charter_digest,
            chartered: true,
            founder_device_id: None,
            anchor_device_id: None,
        }));
        let link = link_to(links, &view.anchor_device_id);
        if let Some(link) = link.filter(|_| !enrolled.contains(&view.anchor_device_id))
            && backoff.lists(ctx.space, Instant::now())
        {
            match adopted_children(&link.transport, &ids_in(link, ctx.space)).await {
                Ok(listed) => backoff.remember_list(ctx.space, listed),
                Err(error) => eprintln!(
                    "sync: list the spaces adopted into {}: {error}",
                    ctx.space.to_hex()
                ),
            }
        }
        // The last list stays between asks, so a child the anchor was not ready to admit
        // retries on its own wait rather than on the list's.
        children.extend(
            backoff
                .listed_children(ctx.space)
                .iter()
                .filter(|(space, _)| !held.contains_key(space))
                .map(|(space, charter_digest)| BoundChild {
                    space: *space,
                    membership: SpaceMembership::Inherit,
                    charter_digest: *charter_digest,
                    chartered: false,
                    founder_device_id: None,
                    anchor_device_id: None,
                }),
        );
        let mut seen = BTreeSet::new();
        for child in children {
            if child.space != ctx.space && !lost.contains(&child.space) && seen.insert(child.space)
            {
                wanted.push((ctx.clone(), view.clone(), child));
            }
        }
    }
    if wanted.is_empty() {
        return Ok(false);
    }
    let own = {
        let keys = personal.keys.clone();
        let vault_id = personal.files.vault_id.clone();
        OwnDevice {
            device_id: manager.device_id()?,
            keys: blocking(move || SpaceKeys::load(keys.as_ref(), &vault_id)).await?,
            fingerprint: tls_fingerprint(manager.certificate()?.as_ref()),
            enrolled,
        }
    };
    let mut progressed = false;
    for (parent, parent_view, child) in wanted {
        let outcome =
            match held.get(&child.space) {
                Some(child_ctx) if child.chartered => {
                    match purge_removed(personal, &own, &parent, child_ctx).await {
                        Ok(false) => confirm(personal, links, records, &own, child_ctx).await,
                        purged => purged,
                    }
                }
                Some(_) => Ok(false),
                None if child.chartered => Ok(false),
                // A child this device founded as a member finishes through its kept founding.
                None if child.founder_device_id.as_deref() == Some(own.device_id.as_str()) => {
                    Ok(false)
                }
                None => {
                    // The anchoring person is kept as a grant sender while the child waits, so a
                    // grant arriving during the wait is not dropped, and is read at once.
                    let anchor_device = child
                        .anchor_device_id
                        .as_deref()
                        .unwrap_or(&parent_view.anchor_device_id);
                    let relay_anchor =
                        match relay_anchor(personal, &own, &parent, &parent_view, anchor_device)
                            .await
                        {
                            Ok(anchor) => anchor,
                            Err(error) => {
                                eprintln!(
                                    "sync: find the anchor of child space {}: {error}",
                                    child.space.to_hex()
                                );
                                None
                            }
                        };
                    if let Some(anchor) = &relay_anchor {
                        senders.insert(*anchor);
                        // The wait set when the request left stands, since a request costs both
                        // mailboxes a message.
                        if refused_over_relay(runtime, &own, anchor, parent.space, child.space)? {
                            if let Err(error) = drop_unlisted(personal, child.space).await {
                                eprintln!(
                                    "sync: enroll in child space {}: {error}",
                                    child.space.to_hex()
                                );
                            }
                            continue;
                        }
                    }
                    let now = Instant::now();
                    if backoff.waits(child.space, now) && !runtime.holds_child_grant(child.space) {
                        continue;
                    }
                    let enrolled = enroll(
                        Enrolling {
                            personal,
                            manager,
                            links,
                            records,
                            runtime,
                            own: &own,
                        },
                        &parent,
                        &parent_view,
                        ChildTarget {
                            space: child.space,
                            charter: child.charter_digest,
                            anchor_device,
                        },
                        relay_anchor,
                    )
                    .await;
                    match enrolled {
                        Ok(Ok(imported)) => {
                            backoff.clear(child.space);
                            Ok(imported)
                        }
                        Ok(Err(held)) => {
                            backoff.hold(child.space, now, held);
                            match held {
                                Held::NotListed => drop_unlisted(personal, child.space).await,
                                Held::Waiting | Held::Refused => Ok(()),
                            }
                            .map(|()| false)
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

/// The live devices the personal log of this device enrolls, this one included.
async fn enrolled_devices<H: SyncHost>(
    personal: &Session<'_, H>,
) -> Result<BTreeSet<String>, String> {
    let mut conn = acquire(&personal.pool).await?;
    Ok(personal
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
        .unwrap_or_default())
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

/// What one child enrollment runs with.
struct Enrolling<'s, 'a, H: SyncHost> {
    personal: &'s Session<'a, H>,
    manager: &'s PairingManager,
    links: &'s [SpaceLink],
    records: &'s RecordExchange,
    runtime: &'s RuntimeState,
    own: &'s OwnDevice,
}

/// The person whose device `anchor` anchors a child of `parent`, the parent's anchor or the
/// member who founded the child, when this device may ask for the child over the relay: the
/// anchor is not enrolled with this device and the parent's log names a relay.
async fn relay_anchor<H: SyncHost>(
    personal: &Session<'_, H>,
    own: &OwnDevice,
    parent: &SpaceContext,
    parent_view: &AuthorizationView,
    anchor: &str,
) -> Result<Option<PersonPublicKey>, String> {
    if own.enrolled.contains(anchor) || RelayTarget::of(parent_view).is_none() {
        return Ok(None);
    }
    let mut conn = acquire(&personal.pool).await?;
    personal
        .engine
        .device_person(&mut conn, parent, anchor)
        .await
        .map_err(|error| format!("read sync authorization: {error}"))
}

/// Whether `anchor` answered this device over the relay that `child` of `parent` does not list
/// its person. A grant that waits for the child wins over the refusal, which is read either way.
fn refused_over_relay(
    runtime: &RuntimeState,
    own: &OwnDevice,
    anchor: &PersonPublicKey,
    parent: SpaceId,
    child: SpaceId,
) -> Result<bool, String> {
    let now = i64::try_from(now_ms()?).map_err(|_| "the clock is out of range".to_string())?;
    let device_key = own.keys.device_key().public_key();
    let refused = runtime.take_child_refusal(anchor, parent, child, &device_key, now);
    Ok(refused && !runtime.holds_child_grant(child))
}

/// The child space one enrollment asks for, with the charter digest its bind names and the
/// device that anchors it.
struct ChildTarget<'a> {
    space: SpaceId,
    charter: Digest32,
    anchor_device: &'a str,
}

/// Asks the child's anchor, over the parent's channel, to enroll this device in `child`, then
/// fetches and imports the child's checkpoint and tries to confirm the join. Returns whether the child was imported,
/// `Ok(Err(held))` when the anchor refused or the step cannot run yet, and `Err` on a failure.
/// The person key is read only once the child's anchor is in reach, so a device that cannot
/// reach it, or holds no person key, does not read the keyring on every pass. When
/// `relay_anchor` names the person to ask through the relay, a held grant, a missing LAN link
/// to the anchor, or an enrollment request that fails in transit takes the relay path instead.
async fn enroll<H: SyncHost>(
    with: Enrolling<'_, '_, H>,
    parent: &SpaceContext,
    parent_view: &AuthorizationView,
    target: ChildTarget<'_>,
    relay_anchor: Option<PersonPublicKey>,
) -> Result<Result<bool, Held>, String> {
    let own = with.own;
    let ChildTarget {
        space: child,
        charter,
        anchor_device,
    } = target;
    // A device enrolled with the child's anchor is a device of that anchor's person, which the
    // personal enrollment rows carry into the child (see `enrollment`), so it asks for nothing.
    if own.enrolled.contains(anchor_device) {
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
    let relay = async |anchor: PersonPublicKey| {
        enroll_over_relay(
            &with,
            parent,
            parent_view,
            enrolled.kind,
            child,
            charter,
            anchor,
        )
        .await
    };
    let link = link_to(with.links, anchor_device)
        .filter(|_| relay_anchor.is_none() || !with.runtime.holds_child_grant(child));
    let Some(link) = link else {
        return match relay_anchor {
            Some(anchor) => relay(anchor).await,
            None => Ok(Err(Held::Waiting)),
        };
    };
    let Some(proposal) = sign_enrollment(&with, enrolled.kind, child, charter).await? else {
        return Ok(Err(Held::Refused));
    };
    match child_enroll(&link.transport, &ids_in(link, parent.space), &proposal).await {
        Ok(Ok(_)) => {}
        Ok(Err(rejection)) => return Ok(Err(Held::of(rejection))),
        Err(error) => {
            let Some(anchor) = relay_anchor else {
                return Err(error);
            };
            eprintln!("sync: enroll in child space {child} on the LAN: {error}");
            return relay(anchor).await;
        }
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
    let imported = import(&with, parent, &bytes, &charter).await?;
    #[cfg(test)]
    cut::at(&cut::AFTER_IMPORT, child)?;
    confirm(with.personal, with.links, with.records, own, &imported).await?;
    Ok(Ok(true))
}

/// Enrolls this device in `child` through the relay: imports the checkpoint of a grant the
/// person `anchor` sent for this device, spending it, or else queues a request for that
/// person's mailbox and waits. The import stays joining until [`confirm`] hears from the child's
/// anchor.
async fn enroll_over_relay<H: SyncHost>(
    with: &Enrolling<'_, '_, H>,
    parent: &SpaceContext,
    parent_view: &AuthorizationView,
    kind: DeviceKind,
    child: SpaceId,
    charter: Digest32,
    anchor: PersonPublicKey,
) -> Result<Result<bool, Held>, String> {
    let Some(target) = RelayTarget::of(parent_view) else {
        return Ok(Err(Held::Waiting));
    };
    let now = i64::try_from(now_ms()?).map_err(|_| "the clock is out of range".to_string())?;
    let device_key = with.own.keys.device_key().public_key();
    let grant = with
        .runtime
        .take_child_grant(&anchor, parent.space, child, &device_key, now);
    if let Some(grant) = grant {
        // A grant is single use, so it is spent whatever the fetch does, and a failure asks
        // again after the wait.
        let checkpoint = RelayCheckpoint {
            locator: RelayCheckpointLocator::from_bytes(grant.locator),
            secret: RelayCheckpointSecret::from_bytes(grant.secret),
            digest: grant.digest,
            size: grant.size,
        };
        let bytes = fetch_relay_checkpoint(&target, RELAY_LOOPBACK, &checkpoint)
            .await
            .map_err(|error| format!("fetch the child checkpoint through the relay: {error}"))?;
        #[cfg(test)]
        cut::at(&cut::AFTER_RELAY_FETCH, child)?;
        import(with, parent, &bytes, &charter).await?;
        return Ok(Ok(true));
    }
    let Some(proposal) = sign_enrollment(with, kind, child, charter).await? else {
        return Ok(Err(Held::Refused));
    };
    with.runtime.queue_child_enroll(OutgoingChildEnroll {
        anchor,
        request: ChildEnrollRequest {
            parent: parent.space,
            proposal,
        },
    })?;
    Ok(Err(Held::Waiting))
}

/// The `PersonDevice` proposal enrolling this device of kind `kind` in `child` under
/// `charter`: a certificate its person key signs, proven with its device and TLS keys, and
/// signed with its device key. `None` when this device holds no person key, since only a
/// device holding it signs its own certificate; it waits for one of the person's devices that
/// holds it.
async fn sign_enrollment<H: SyncHost>(
    with: &Enrolling<'_, '_, H>,
    kind: DeviceKind,
    child: SpaceId,
    charter: Digest32,
) -> Result<Option<SignedProposal>, String> {
    let personal = with.personal;
    let own = with.own;
    let Some(person) = personal.host.person_key(&personal.ctx.person_key).await? else {
        return Ok(None);
    };
    let device_key = own.keys.device_key();
    let now = i64::try_from(now_ms()?).map_err(|_| "the clock is out of range".to_string())?;
    let certificate = DeviceCertificate {
        person_key: person.public_key(),
        device_id: own.device_id.clone(),
        device_key: device_key.public_key(),
        tls_fingerprint: own.fingerprint,
        encryption_key: own.keys.public_key(),
        device_kind: kind,
        issued_at_ms: now,
    };
    let signed = sign_device_certificate(&certificate, &person)
        .map_err(|error| format!("sign a device certificate: {error}"))?;
    let tls = blocking({
        let manager = with.manager.clone();
        move || manager.identity().map(|(_, identity)| identity)
    })
    .await?;
    let proven = PersonDevice::prove(
        signed,
        tls.certificate.to_vec(),
        tls.private_key.secret_der(),
    )
    .map_err(|error| format!("prove the device certificate: {error}"))?;
    sign_device_proposal(
        &Proposal {
            space: child,
            charter,
            author: AdminPublicKey::from_bytes(*device_key.public_key().as_bytes()),
            created_at_ms: now,
            entry: Entry::PersonDevice(proven),
        },
        device_key,
    )
    .map(Some)
    .map_err(|error| format!("sign the person device proposal: {error}"))
}

/// Imports the child checkpoint `bytes` against the charter digest `charter` the parent's
/// bind or the anchor's adopted list names, as the device the child's log enrolled, and returns
/// the child's context. The imported child must be linked to `parent`, by a charter founded
/// under it or by its own log's space parent entry. A digest from the adopted list is the
/// anchor's word alone, so a child linked to neither is purged again and fails with
/// [`NOT_LINKED`].
async fn import<H: SyncHost>(
    with: &Enrolling<'_, '_, H>,
    parent: &SpaceContext,
    bytes: &[u8],
    charter: &Digest32,
) -> Result<SpaceContext, String> {
    let personal = with.personal;
    let own = with.own;
    let now = now_ms()?;
    let mut conn = acquire(&personal.pool).await?;
    // Boxed: the engine future is about 12 KB in debug builds, see `crate::authority`.
    let imported = Box::pin(personal.engine.import_checkpoint(
        &mut conn,
        bytes,
        own.keys.encryption(),
        charter,
        Joiner {
            device_id: &own.device_id,
            device_key: &own.keys.device_key().public_key(),
        },
        now,
    ))
    .await
    .map_err(|error| format!("import the child checkpoint: {error}"))?;
    let ctx = imported.ctx;
    personal.report_changes(imported.changes).await;
    let read = |error: ganbaru_sync::SyncError| format!("read the imported child: {error}");
    let founded_under = personal
        .engine
        .charter(&mut conn, &ctx)
        .await
        .map_err(read)?
        .is_some_and(|charter| {
            matches!(charter.charter.kind, SpaceKind::Shared { parent: founded, .. } if founded == parent.space)
        });
    let adopted_into = personal
        .engine
        .space_parent(&mut conn, &ctx)
        .await
        .map_err(read)?
        .is_some_and(|link| link.parent == parent.space);
    drop(conn);
    if founded_under || adopted_into {
        return Ok(ctx);
    }
    let mut changes = DomainChanges::default();
    let purged = purge_held_space(
        &personal.pool,
        &personal.engine,
        &personal.files,
        &own.device_id,
        ctx.space,
        &mut changes,
    )
    .await;
    personal.report_changes(changes).await;
    purged?.map_err(|refusal| {
        format!(
            "purge an unlinked child: {}",
            purge_refusal_message(refusal)
        )
    })?;
    Err(format!(
        "{NOT_LINKED}: space {} is not linked to {}",
        ctx.space.to_hex(),
        parent.space.to_hex()
    ))
}

/// Purges the held child `ctx` once its selected log removed this device, as when an admin of a
/// private channel removes its person while they stay in the parent: the device keeps no copy
/// of a space it was let go from, and `parent` still names the child, so the device asks for it
/// again as a child that does not list its person. A child this device anchors stays, as the
/// engine requires. Returns whether the child was purged.
async fn purge_removed<H: SyncHost>(
    personal: &Session<'_, H>,
    own: &OwnDevice,
    parent: &SpaceContext,
    ctx: &SpaceContext,
) -> Result<bool, String> {
    let view = {
        let mut conn = acquire(&personal.pool).await?;
        personal
            .engine
            .authorization(&mut conn, ctx)
            .await
            .map_err(|error| format!("read sync authorization: {error}"))?
    };
    let removed = view.is_some_and(|view| {
        view.anchor_device_id != own.device_id
            && crate::hub::log_refusal(&view, &own.device_id) == Some(MemberRefusal::Removed)
    });
    if !removed {
        return Ok(false);
    }
    let mut changes = DomainChanges::default();
    let purged = purge_held_space(
        &personal.pool,
        &personal.engine,
        &personal.files,
        &own.device_id,
        ctx.space,
        &mut changes,
    )
    .await;
    personal.report_changes(changes).await;
    purged?.map_err(|refusal| {
        format!(
            "purge a child space that removed this device: {}",
            purge_refusal_message(refusal)
        )
    })?;
    {
        let mut conn = acquire(&personal.pool).await?;
        personal
            .engine
            .record_bound_child(&mut conn, parent.space, ctx.space)
            .await
            .map_err(|error| format!("record a child space again: {error}"))?;
    }
    eprintln!(
        "sync: purged child space {}, whose log removed this device",
        ctx.space.to_hex()
    );
    Ok(true)
}

/// Removes the rows this device still holds of `child` from the time it was open to the whole
/// parent, once the anchor answered that the child does not list this person: a channel made
/// private without them. The parent's log keeps the operations, so an admission later brings the
/// rows back.
async fn drop_unlisted<H: SyncHost>(
    personal: &Session<'_, H>,
    child: SpaceId,
) -> Result<(), String> {
    let mut conn = acquire(&personal.pool).await?;
    let dropped = personal
        .engine
        .drop_kept_base(&mut conn, child)
        .await
        .map_err(|error| format!("drop a child that does not list this person: {error}"))?;
    drop(conn);
    match dropped {
        None => Ok(()),
        Some(Ok(report)) => {
            let mut changes = DomainChanges::default();
            changes.tables.extend(report.tables);
            personal.report_changes(changes).await;
            eprintln!(
                "sync: dropped the rows of child space {}, which does not list this person",
                child.to_hex()
            );
            Ok(())
        }
        Some(Err(refusal)) => Err(format!(
            "drop a child that does not list this person: {}",
            purge_refusal_message(refusal)
        )),
    }
}

/// Confirms the join of the imported child `ctx` while it is joining: exchanges records with
/// the anchor its imported log names, or with the relay that log names when the anchor is out of
/// reach, and confirms the head the anchor reports when it extends the imported one. Returns
/// whether the join was confirmed.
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
    let direct = match link_to(links, &anchor.device_id) {
        Some(link) => direct_head(&session, link, records, &anchor.device_id, ctx)
            .await
            .map(Some),
        None => Ok(None),
    };
    let reported = match direct {
        Ok(Some(head)) => ReportedHead::Direct(head),
        unreached => {
            let ask = HeadAsk {
                engine: &session.engine,
                pool: &session.pool,
                ctx,
                own_device_id: &own.device_id,
                records,
                keys: &own.keys,
                quarantine: session.files.quarantine_path(),
                loopback: RELAY_LOOPBACK,
            };
            match (ask.ask().await, unreached) {
                (Ok(Some(head)), _) => ReportedHead::Attested(Box::new(head)),
                (Ok(None), Err(direct)) => return Err(direct),
                (Ok(None), Ok(_)) => return Ok(false),
                (Err(error), Err(direct)) => {
                    return Err(format!("{direct}; relay log head: {error}"));
                }
                (Err(error), Ok(_)) => return Err(format!("relay log head: {error}")),
            }
        }
    };
    let quarantined = quarantined(session.files.quarantine_path()).await?;
    let now = i64::try_from(now_ms()?).map_err(|_| "the clock is out of range".to_string())?;
    let mut tx = session
        .pool
        .begin()
        .await
        .map_err(|error| format!("start a join confirmation: {error}"))?;
    let by = Confirming {
        engine: &session.engine,
        ctx,
        own_device_id: &own.device_id,
        quarantined: &quarantined,
    };
    let confirmation = confirm_reported(by, &mut tx, &reported, now).await?;
    tx.commit()
        .await
        .map_err(|error| format!("commit the join confirmation: {error}"))?;
    Ok(confirmation == JoinConfirmation::Confirmed)
}

/// Exchanges records of the child `ctx` with `anchor` over `link` and asks it for the head of
/// its log.
async fn direct_head<H: SyncHost>(
    session: &Session<'_, H>,
    link: &SpaceLink,
    records: &RecordExchange,
    anchor: &str,
    ctx: &SpaceContext,
) -> Result<SelectedHead, String> {
    let ids = ids_in(link, ctx.space);
    let class = {
        let mut conn = acquire(&session.pool).await?;
        peer_class(&session.engine, &mut conn, ctx, anchor)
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
        peer: anchor,
        peer_class: class,
    }
    .exchange()
    .await?;
    let answer = link
        .transport
        .request(ControlMessage::SyncLogHead {
            protocol_version: PROTOCOL_VERSION,
            space_id: ids.space_id.clone(),
            device_id: ids.device_id.clone(),
        })
        .await?;
    reported_head(answer)
}

#[cfg(test)]
mod tests {
    use super::{ChildBackoff, Held, MAX_BACKOFF, NOT_LISTED_MAX_BACKOFF, grown};
    use ganbaru_sync_contracts::{ProposalRejection, SpaceId};
    use std::time::{Duration, Instant};

    #[test]
    fn a_listed_child_retries_on_its_own_wait_between_list_asks() {
        let mut backoff = ChildBackoff {
            list_interval: Duration::from_secs(600),
            ..ChildBackoff::default()
        };
        let parent = SpaceId::from_bytes([1; 16]);
        let child = SpaceId::from_bytes([2; 16]);
        let digest = [3; 32];
        let start = Instant::now();
        assert!(backoff.lists(parent, start));
        assert!(backoff.listed_children(parent).is_empty());
        backoff.remember_list(parent, vec![(child, digest)]);
        backoff.hold(child, start, Held::Waiting);
        let first_wait = Held::Waiting.first_wait();
        let retry = start + first_wait + Duration::from_secs(1);
        assert!(!backoff.lists(parent, retry));
        assert_eq!(backoff.listed_children(parent), &[(child, digest)]);
        assert!(!backoff.waits(child, retry));
        let next = start + Duration::from_secs(601);
        assert!(backoff.lists(parent, next));
        backoff.remember_list(parent, Vec::new());
        assert!(backoff.listed_children(parent).is_empty());
    }

    #[test]
    fn a_wait_doubles_with_each_attempt_up_to_the_bound() {
        let first = Duration::from_secs(30);
        assert_eq!(grown(first, 0, MAX_BACKOFF), first);
        assert_eq!(grown(first, 1, MAX_BACKOFF), Duration::from_secs(60));
        assert_eq!(grown(first, 3, MAX_BACKOFF), Duration::from_secs(240));
        assert_eq!(grown(first, 20, MAX_BACKOFF), MAX_BACKOFF);
        assert_eq!(grown(first, u32::MAX, MAX_BACKOFF), MAX_BACKOFF);
        assert_eq!(
            grown(first, 20, Held::NotListed.max_wait()),
            NOT_LISTED_MAX_BACKOFF
        );
    }

    #[test]
    fn a_removal_or_closed_space_waits_as_a_refusal() {
        assert_eq!(Held::of(ProposalRejection::CatchingUp), Held::Waiting);
        assert_eq!(Held::of(ProposalRejection::NotAnchor), Held::Waiting);
        assert_eq!(Held::of(ProposalRejection::NotListed), Held::NotListed);
        assert_eq!(Held::of(ProposalRejection::NotPermitted), Held::Refused);
        assert_eq!(Held::of_failure("member_removed"), Held::Refused);
        assert_eq!(Held::of_failure("space_closed"), Held::Refused);
        assert_eq!(
            Held::of_failure("fetch the child checkpoint: Refused(\"member_removed\")"),
            Held::Refused
        );
        assert_eq!(
            Held::of_failure("child_not_linked: space 01 is not linked to 02"),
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
    use ganbaru_sync_contracts::SpaceId;
    use ganbaru_sync_network::protocol::ControlMessage;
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
    /// Children whose relay enrollment stops after the grant's checkpoint was fetched and
    /// before it is imported, which spends the grant without enrolling.
    pub(in crate::service) static AFTER_RELAY_FETCH: Mutex<BTreeSet<SpaceId>> =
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
