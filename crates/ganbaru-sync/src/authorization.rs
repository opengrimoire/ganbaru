//! The authorization log: the space charter, authorization entries in the anchor's writer chain, chain
//! selection, and the device and writer state derived from the selected chain.
//!
//! Every authorization record envelope, writer certificate, and fork evidence envelope that
//! passes its intrinsic checks is kept in the record store (`records`). Selection walks the tree
//! of stored records whose rules hold at their parent, whose anchor sequence lies below its
//! writer's horizon, and whose anchor is bound by a stored certificate of a carrier, and keeps
//! the effective entry of highest rank; `sync_auth_selected`, `sync_devices`, and the writer
//! states of removed devices are recomputed from the selected chain whenever the store grows, so
//! a reselection reverts what a superseded chain set.
//!
//! A handover is taken: the target device's admin key signs it, or the kit key, or an installed
//! recovery key. Each epoch instance resolves its handovers before the head is chosen. Two
//! handovers out of one instance, or an entry of it that revokes a handover's signer or target,
//! contest it; a kit handover's ancestry pins the winner, a lone candidate wins, a yield that
//! every other contestant signed accepts one, and otherwise the instance freezes. A kit or
//! recovery handover demotes every other admin and resets the recovery key to the kit key. A
//! provable fork of a writer that carries an instance's records freezes the instance at the last
//! record that writer carries below the fork. While the selected instance is frozen, devices
//! that an ineffective entry past the freeze removes are held: their operations are stored but
//! not applied.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync_contracts::bounds::DISCOVERY_KEY_BYTES;
use ganbaru_sync_contracts::{
    AdminPublicKey, AuthorizationRecord, Capabilities, ChainLink, ChildAnchor, ChildSpace, Content,
    DeviceCertificate, DeviceKind, DevicePublicKey, DeviceRole, Digest32, EncryptionPublicKey,
    Entry, Envelope, KeyEnvelope, KeyEpoch, KeyId, Proposal, ProposalRejection, ScopeKind,
    ScopeRoot, Seq, Sequencing, Server, SetRole, SignedCharter, SignedProposal, SpaceId, SpaceKind,
    SpaceMembership, SpaceParent, VersionVector, WriterId, device_id_matches,
};
use sqlx::SqliteConnection;

use crate::error::{SyncError, SyncResult, corrupt};
use crate::exclusion;
use crate::log::{self, seq_i64, stored_u64};
use crate::records;

mod child_pointer;
mod contest;
mod contest_view;
mod engine;
mod exchange;
mod key_epoch;
mod recipient;
mod selection;
pub use engine::{MAX_MIRRORED_PER_PASS, StopSharing};

pub use contest::ContestRejection;
pub use contest_view::{
    CandidateKind, ContestAction, ContestCandidate, ContestCause, ContestEntry, ContestInstance,
    ContestObjection, ContestRole, ContestView, ContestYield, ContestsView, KitPoint,
    KitPointPlace, LosingRemoval,
};
#[cfg(test)]
pub(crate) use engine::MAX_COVERED_AHEAD;
use engine::{follow_with_rotation, removal_cutoffs};
pub(crate) use engine::{orphaned_channel, record_charter};
pub use exchange::{
    AuthorizationStorage, AuthorizationTotals, ForkedWriter, LaneBounds, LaneItem, LaneTier,
    RECORD_CLASSES, RecordAdmission, RecordClass, RecordCursor, RecordEnvelope, RecordPage,
    RecordRole, RecordWants,
};
pub use key_epoch::KeyEpochStanding;
pub(crate) use key_epoch::key_epoch_standing;
pub use selection::{ChildAnchorProof, HandoverPoint};
pub(crate) use selection::{EnrolledCache, Selection, enrolled_on_any_chain, select};
use selection::{Outcome, Resolution, Stored, Walk};
#[cfg(test)]
pub(crate) use selection::{
    ReversalCheck, SelectedHead, check_after, reversal_in_records, select_records, tour_spans,
};

/// An enrolled device as the selected chain leaves it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnrolledDevice {
    /// Device id.
    pub device_id: String,
    /// Key that certifies the device's writers.
    pub device_key: DevicePublicKey,
    /// SHA-256 fingerprint of its TLS certificate.
    pub tls_fingerprint: [u8; 32],
    /// Label the enrollment recorded, if any.
    pub label: Option<String>,
    /// Form factor.
    pub kind: DeviceKind,
    /// Role, with the admin key of an admin.
    pub role: DeviceRole,
    /// Revision that enrolled it; 0 for the charter's anchor.
    pub enrolled_revision: u64,
    /// Revision that removed it.
    pub removed_revision: Option<u64>,
    /// Whether the device left with its person's last grant, so a person device entry may
    /// enroll it again once the person holds one. Any other removal is final.
    pub may_return: bool,
    /// Whether a frozen contest holds the device: a stored branch that is not effective removes
    /// it, so it stays enrolled and is served authorization records only.
    pub held: bool,
    /// The encryption key its latest device key entry published.
    pub encryption_key: Option<EncryptionPublicKey>,
}

/// The selected authorization state of a space.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorizationView {
    /// Epoch of the selected head.
    pub epoch: u32,
    /// Revision of the selected head; 0 when only the charter is known.
    pub revision: u64,
    /// Entry hash of the selected head; the charter hash when only the charter is known.
    pub entry_hash: Digest32,
    /// Device id of the current anchor.
    pub anchor_device_id: String,
    /// Revision past which the epoch is frozen because a writer of its anchor forked or
    /// handovers out of it are contested; only a handover continues the log then.
    pub frozen_at: Option<u64>,
    /// The old anchor's stored vector the handover that opened this epoch carried. The new
    /// anchor must know every writer it names before it sequences a removal.
    pub catch_up: Option<VersionVector>,
    /// Hash of the charter the selected chain starts from, which every proposal names.
    pub charter: Digest32,
    /// The recovery admin key the selected chain names: the kit key, or a recovery key the
    /// anchor installed.
    pub recovery_admin_key: AdminPublicKey,
    /// The admin key the printed recovery kit derives, which only a rotation the kit key signs
    /// replaces.
    pub kit_admin_key: AdminPublicKey,
    /// Every device the selected chain enrolled, removed ones included, by device id.
    pub devices: Vec<EnrolledDevice>,
    /// Admin keys the selected chain took away without removing a device: a device's admin key
    /// a role change replaced, and recovery and kit keys a rotation or kit handover replaced. A
    /// key stays here when a later entry names it again, so readers subtract the live set.
    pub retired_admin_keys: BTreeSet<AdminPublicKey>,
    /// Admin keys the live desktops of a Chat channel space offered for a take. A candidate's
    /// desktop signs the relay's admin commands with its key once it takes the anchor, so the
    /// anchor keeps these keys in the relay's admin set ahead of a take.
    pub offered_admin_keys: BTreeSet<AdminPublicKey>,
    /// The discovery key devices advertise under now: the charter's, replaced by each removal.
    pub discovery_key: [u8; DISCOVERY_KEY_BYTES],
    /// The key the latest removal replaced, which devices that have not applied it yet still
    /// advertise under.
    pub previous_discovery_key: Option<[u8; DISCOVERY_KEY_BYTES]>,
    /// The space key epoch of the selected head; 0 before the first recovery key.
    pub key_epoch: u32,
    /// The encryption key of the recovery kit the latest recovery key entry published.
    pub recovery_encryption_key: Option<EncryptionPublicKey>,
    /// First device a removal at the head names, which leaves once the anchor's key epoch
    /// follows it. A person removal names every device of the person, which
    /// [`Engine::pending_removal_devices`](crate::Engine::pending_removal_devices) lists.
    pub pending_removal: Option<String>,
    /// The sync server the latest server configuration names.
    pub server: Option<Server>,
    /// Revision of the entry that closed the space, after which no entry follows and the space
    /// exchanges authorization records only.
    pub closed_revision: Option<u64>,
    /// The person who owns the space at the head: the founder until a transfer of ownership.
    pub owner: PersonPublicKey,
}

/// What one person holds in a space as the selected chain leaves it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonAccessView {
    /// Whether the person is a member: the owner, or a person holding a grant.
    pub member: bool,
    /// What the person holds: every bit for the owner, the union of their grants for anyone
    /// else, and nothing for a person who is not a member.
    pub capabilities: Capabilities,
    /// When the person's access ends; `None` for the owner, for access that never ends, and
    /// for a person who is not a member.
    pub expires_at_ms: Option<i64>,
    /// Revision of the direct `PersonAdmit` behind the person's direct grant; `None` for the
    /// owner, for a person holding only an inherited grant, and for a person who is not a
    /// member. An unenrolled deadline names it, see [`UnenrolledDeadline`].
    pub admitted_revision: Option<u64>,
    /// Ids of the person's enrolled devices that no sequenced removal names.
    pub devices: Vec<String>,
}

/// The admins of a Chat channel space as the selected chain leaves it: the owner and every
/// live person whose direct grant holds [`Capabilities::CHANNEL_ADMIN`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelAdmins {
    /// The owner, who anchors the channel.
    pub owner: PersonPublicKey,
    /// Every admin, the owner included, in key order.
    pub admins: Vec<PersonPublicKey>,
    /// The admins who may take the anchor: those whose admin grant never ends.
    pub candidates: Vec<PersonPublicKey>,
    /// The admin key each live desktop offered for a take, with its person, by device id.
    pub offered: BTreeMap<String, OfferedKey>,
    /// The desktop that takes the anchor while the channel is orphaned: of the first candidate
    /// in key order with a live desktop that offered a key, that person's first such desktop
    /// in device id order.
    pub successor: Option<String>,
    /// Whether the owner left the parent: the parent removed them and they do not own it.
    /// Unknown, so `false`, while the parent is not held here.
    pub orphaned: bool,
}

/// An admin key a live desktop of a Chat channel space offered for a take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OfferedKey {
    /// The person the desktop belongs to.
    pub person: PersonPublicKey,
    /// The admin key the desktop offered.
    pub key: AdminPublicKey,
}

/// The deadline by which a person admitted directly must enroll a device, tied to the
/// admission it was issued for. A deadline of an earlier admission never removes a person
/// admitted again, and a person who enrolled any device under this admission is never removed
/// by it, even after removing that device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnenrolledDeadline {
    /// Revision of the direct `PersonAdmit` the deadline belongs to.
    pub admitted_revision: u64,
    /// The last moment a device may be enrolled, in Unix milliseconds of the anchor's clock.
    pub deadline_ms: i64,
}

/// A device in derived state.
#[derive(Debug, Clone)]
struct DeviceState {
    device_key: DevicePublicKey,
    tls_fingerprint: [u8; 32],
    label: Option<String>,
    kind: DeviceKind,
    role: DeviceRole,
    enrolled: u64,
    removed: Option<u64>,
    /// Whether the removal took the device out with its person's last grant, see
    /// [`AuthState::returns`].
    may_return: bool,
    /// Cutoffs of the removal, by writer.
    cutoffs: BTreeMap<WriterId, Seq>,
    /// The revision no operation of a writer of the device that no narrowing names may claim to
    /// be older than: its enrollment, 0 for a device its owner enrolled while owning the space,
    /// or the latest narrowing of its person.
    floor: u64,
    /// Whether the device's person owned the space when the device was enrolled. Such a device
    /// writes nothing it held no capability for before its enrollment, so its enrollment
    /// excludes nothing and its floor starts at 0, an ownership transfer later included.
    by_owner: bool,
    /// What the first narrowing of the device's person that named a writer fixed for it, by
    /// writer.
    narrowed: BTreeMap<WriterId, Narrowed>,
    /// The encryption key its latest device key entry published.
    encryption_key: Option<EncryptionPublicKey>,
    /// The admin key its latest device key entry offered for a take of a Chat channel space,
    /// see [`AuthState::offered_take`].
    offered_admin_key: Option<AdminPublicKey>,
    /// The encryption key the person certificate of a person device names, which a checkpoint
    /// for the device is sealed to before the device publishes a device key entry.
    certified_encryption_key: Option<EncryptionPublicKey>,
    /// The person the device belongs to: the owner for the charter anchor and enrolled devices,
    /// the certified person for a person device.
    person: PersonPublicKey,
}

impl DeviceState {
    /// A live device of `person` enrolled at `enrolled`, with no removal or narrowing, where
    /// `owner` owns the space.
    #[allow(clippy::too_many_arguments)]
    fn enrolled(
        device_key: DevicePublicKey,
        tls_fingerprint: [u8; 32],
        label: Option<String>,
        kind: DeviceKind,
        role: DeviceRole,
        enrolled: u64,
        person: PersonPublicKey,
        owner: &PersonPublicKey,
    ) -> Self {
        let by_owner = person == *owner;
        Self {
            device_key,
            tls_fingerprint,
            label,
            kind,
            role,
            enrolled,
            removed: None,
            may_return: false,
            cutoffs: BTreeMap::new(),
            floor: if by_owner { 0 } else { enrolled },
            by_owner,
            narrowed: BTreeMap::new(),
            encryption_key: None,
            offered_admin_key: None,
            certified_encryption_key: None,
            person,
        }
    }

    /// The device `before`, which its person's removal took away, enrolled again as `self`. The
    /// removal becomes a narrowing of every writer it or an earlier narrowing named, so each
    /// stays cut where it was, and the floor of any other writer rises to this enrollment, for
    /// the device of a person who owns the space by now too.
    fn returned(mut self, before: &DeviceState) -> Self {
        let removal = before.removed.unwrap_or(self.enrolled);
        self.floor = self.enrolled;
        self.by_owner = false;
        self.narrowed = before
            .narrowed
            .keys()
            .chain(before.cutoffs.keys())
            .map(|writer| {
                let cutoff = before.cutoffs.get(writer).copied().unwrap_or(0);
                let earlier = before.narrowed.get(writer).copied();
                let narrowed = earlier
                    .filter(|earlier| (earlier.cutoff, earlier.revision) <= (cutoff, removal))
                    .unwrap_or(Narrowed {
                        revision: removal,
                        cutoff,
                        floor: before.writer_floor(earlier),
                    });
                (*writer, narrowed)
            })
            .collect();
        self
    }
}

/// What a narrowing fixed for one writer it named: operations past `cutoff` are excluded with
/// `revision`, and those up to it may claim no revision older than `floor`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Narrowed {
    /// Revision of the narrowing.
    pub(crate) revision: u64,
    /// The writer's last sequence the narrowing keeps.
    pub(crate) cutoff: Seq,
    /// The device's floor before the narrowing.
    pub(crate) floor: u64,
}

/// Capabilities granted to a person, and when they end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Grant {
    /// What the grant allows, unknown bits kept.
    pub(crate) capabilities: Capabilities,
    /// When the grant ends in Unix milliseconds; `None` keeps it until changed. Only the anchor
    /// reads the clock, proposing the removal once the time passes; replicas read only the log.
    pub(crate) expires_at_ms: Option<i64>,
}

/// The earlier of two grant ends, where `None` never ends.
fn earlier_end(first: Option<i64>, second: Option<i64>) -> Option<i64> {
    match (first, second) {
        (Some(first), Some(second)) => Some(first.min(second)),
        (end, None) | (None, end) => end,
    }
}

/// A person the chain names other than the owner.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct PersonState {
    /// The grant the space's own entries set.
    pub(crate) direct: Option<Grant>,
    /// The grant the anchor mirrors from the parent space of an inheriting child.
    pub(crate) inherited: Option<Grant>,
    /// Revision of the entry that last admitted the person while they held no grant.
    pub(crate) admitted: u64,
    /// Revision of the entry that took the last grant away, while none is held.
    pub(crate) removed: Option<u64>,
    /// Revision of the direct `PersonAdmit` that set the held direct grant, while one is held.
    pub(crate) direct_admitted: Option<u64>,
    /// Revision of the latest `PersonDevice` entry that enrolled a device of the person, whether
    /// or not that device was removed since.
    pub(crate) last_device_enrolled: Option<u64>,
    /// The effective capabilities from each revision that changed them, and whether the person
    /// held a grant, so was a member, from that revision.
    pub(crate) history: Vec<(u64, Capabilities, bool)>,
}

impl PersonState {
    /// Whether the person holds a grant.
    pub(crate) fn live(&self) -> bool {
        self.direct.is_some() || self.inherited.is_some()
    }

    /// The union of both grants: the broadest grant wins.
    pub(crate) fn capabilities(&self) -> Capabilities {
        [self.direct, self.inherited]
            .into_iter()
            .flatten()
            .fold(Capabilities::NONE, |held, grant| {
                held.union(grant.capabilities)
            })
    }

    /// When the person's access ends: the latest end of a held grant, `None` when a held grant
    /// never ends or none is held.
    fn access_end(&self) -> Option<i64> {
        let grants: Vec<Grant> = [self.direct, self.inherited]
            .into_iter()
            .flatten()
            .collect();
        if grants.iter().any(|grant| grant.expires_at_ms.is_none()) {
            return None;
        }
        grants.iter().filter_map(|grant| grant.expires_at_ms).max()
    }

    /// The grant an entry with this inheritance changes.
    fn grant(&self, inherited: bool) -> Option<Grant> {
        if inherited {
            self.inherited
        } else {
            self.direct
        }
    }
}

/// What the owner holds: every bit, unknown bits included, so no grant is above the owner.
pub(crate) const OWNER_CAPABILITIES: Capabilities = Capabilities::from_bits(u32::MAX);

/// What nobody holds in an opened private channel through its parent: deciding who belongs to
/// it, and whether it stays open. Its owner and the admins they named keep both, so a project
/// cannot take over a channel that its people chose to open.
const PRIVATE_AUTHORITY: Capabilities = Capabilities::INVITE
    .union(Capabilities::MANAGE_MEMBERS)
    .union(Capabilities::MANAGE_SPACE);

/// A scope root the chain binds to a space, from a child space or scope bind entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BindState {
    /// The space the root moves into.
    pub(crate) space: SpaceId,
    /// The root row.
    pub(crate) root: ScopeRoot,
    /// Membership a child space entry declares; `None` for a scope bind.
    pub(crate) membership: Option<SpaceMembership>,
    /// Hash of the charter a child space entry names; `None` for a scope bind.
    pub(crate) charter_digest: Option<Digest32>,
    /// The bind's cutoffs, by writer of the log's space.
    pub(crate) cutoffs: BTreeMap<WriterId, Seq>,
    /// When the proposal was created.
    pub(crate) created_at_ms: i64,
    /// The member whose device founded and anchors a member child space, with that device;
    /// `None` for a child space the log's anchor founded and for a scope bind.
    pub(crate) founder: Option<BindFounder>,
    /// The device a child anchor entry last pointed the member child space at, with the
    /// child's epoch it names; `None` while the founding device anchors it.
    pub(crate) anchor: Option<ChildAnchorPointer>,
}

/// The device that anchors a member child space after a handover in the child's own log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ChildAnchorPointer {
    /// The anchoring device.
    pub(crate) device_id: String,
    /// The child's epoch its handover opened.
    pub(crate) epoch: u32,
    /// The revision of this log that recorded the pointer.
    pub(crate) recorded: u64,
}

/// The person and device that founded a member child space.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BindFounder {
    /// The founding member.
    pub(crate) person: PersonPublicKey,
    /// The founding device, which the child's charter names as its anchor.
    pub(crate) device_id: String,
}

/// A space key rotation the anchor seals as the entry right after the one that needs it: a
/// removal, or a recovery change, in a space with a key epoch, and the first recovery key.
#[derive(Debug, Clone)]
struct PendingRotation {
    /// The removal that takes effect with the key epoch, if a removal needs it.
    removal: Option<PendingRemoval>,
}

/// A removal waiting for its key epoch: one device, or every live device of a removed person.
#[derive(Debug, Clone)]
struct PendingRemoval {
    device_ids: Vec<String>,
    /// Whether the entry removed the devices' person rather than one device.
    with_person: bool,
    revision: u64,
    cutoffs: BTreeMap<WriterId, Seq>,
    discovery_key: Option<[u8; DISCOVERY_KEY_BYTES]>,
}

impl PendingRemoval {
    fn of(device_ids: Vec<String>, record: &AuthorizationRecord) -> Self {
        let (cutoffs, discovery_key) = match record.sequencing.removal() {
            Some((cutoffs, discovery_key)) => {
                (cutoffs.iter().copied().collect(), Some(*discovery_key))
            }
            None => (BTreeMap::new(), None),
        };
        Self {
            device_ids,
            with_person: matches!(record.proposal.proposal.entry, Entry::PersonRemove(_)),
            revision: record.revision,
            cutoffs,
            discovery_key,
        }
    }

    fn names(&self, device_id: &str) -> bool {
        self.device_ids.iter().any(|named| named == device_id)
    }
}

/// The key material one key epoch of the selected chain publishes: its chain link, and the
/// envelopes of its key epoch entry followed by those device key entries of the epoch carry.
#[derive(Debug, Clone)]
pub(crate) struct EpochKeys {
    epoch: u32,
    revision: u64,
    wrapped_previous: Option<ChainLink>,
    envelopes: Vec<KeyEnvelope>,
}

/// One key epoch of the selected chain as `sync_space_keys` stores it for the local device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredSpaceKey {
    /// The key epoch.
    pub epoch: u32,
    /// The previous epoch's key sealed under this epoch's key; `None` for epoch 1.
    pub wrapped_previous: Option<ChainLink>,
    /// The envelope of this epoch's key to the local device's published encryption key.
    pub own_envelope: Option<KeyEnvelope>,
    /// Revision of the key epoch entry.
    pub sequenced_revision: u64,
}

/// Authorization state after some prefix of the log. It depends only on the entries from the
/// charter through that prefix.
#[derive(Debug, Clone)]
pub(crate) struct AuthState {
    space: SpaceId,
    epoch: u32,
    revision: u64,
    entry_hash: Digest32,
    /// Entry hash that opened the current epoch instance: the charter hash for epoch 0.
    epoch_root: Digest32,
    /// Hash of the charter, which every proposal of the space names.
    charter: Digest32,
    anchor_device_id: String,
    /// The kit-lineage recovery key: the charter's, or the one a rotation it signed installed.
    /// Only a `SetRole::Recovery` this key signs replaces it.
    kit_key: AdminPublicKey,
    /// The recovery key the current recovery kit derives: the kit key, or a key the anchor
    /// installed from Settings, see [`Self::recovery_admits`].
    recovery_admin_key: AdminPublicKey,
    /// Device that installed `recovery_admin_key` when it is not the kit key.
    installer: Option<String>,
    /// Root of the epoch instance a handover the installed recovery key signed opened.
    recovery_opened: Option<Digest32>,
    /// Handovers on the chain that the kit key signed and no rotation vetoed.
    kit_handovers: u32,
    devices: BTreeMap<String, DeviceState>,
    /// The person who owns the space and holds every capability: the charter's founder until
    /// an ownership transfer names another, see [`Self::transfers_to`].
    owner: PersonPublicKey,
    /// The owner from each revision that changed it, the founder from revision 0 first.
    owners: Arc<Vec<(u64, PersonPublicKey)>>,
    /// Whether the space is the personal space, whose ownership never moves.
    personal: bool,
    /// Whether the space hangs from a Chat channel, whose admins hold
    /// [`Capabilities::CHANNEL_ADMIN`] and may take its anchor, see [`Self::offered_take`].
    channel: bool,
    /// Every other person the chain names, removed people included.
    people: Arc<BTreeMap<PersonPublicKey, PersonState>>,
    /// Admin keys the chain took away without removing a device, see
    /// [`AuthorizationView::retired_admin_keys`].
    retired_admin_keys: Arc<BTreeSet<AdminPublicKey>>,
    /// Revision past which the selected epoch is frozen. Only a selected head carries it, so
    /// the walk never reads it.
    frozen_at: Option<u64>,
    /// Kit rotations and kit handovers the stored tree vetoes, see [`Vetoes`].
    vetoes: Arc<Vetoes>,
    /// The old anchor's stored vector from the handover that opened the current epoch.
    catch_up: Option<Arc<VersionVector>>,
    /// The current discovery key and the one the latest removal replaced.
    discovery_key: [u8; DISCOVERY_KEY_BYTES],
    previous_discovery_key: Option<[u8; DISCOVERY_KEY_BYTES]>,
    /// Hashes of the proposals the chain holds, so a chain never orders one proposal twice.
    proposals: Arc<BTreeSet<Digest32>>,
    /// The space key epoch: 0 until the first recovery key, then the latest key epoch entry's.
    key_epoch: u32,
    /// The recovery kit's encryption key, which every key epoch seals an envelope to.
    recovery_encryption_key: Option<EncryptionPublicKey>,
    /// The rotation the head waits for: only the anchor's key epoch entry may follow it.
    pending: Option<PendingRotation>,
    /// The sync server the latest server configuration names.
    server: Option<Server>,
    /// Scope roots the chain binds, by the revision of the entry that binds each.
    binds: Arc<BTreeMap<u64, BindState>>,
    /// Revisions of the person entries that narrowed a person's access.
    narrowings: Arc<BTreeSet<u64>>,
    /// Revision of the entry that closed the space, see [`AuthorizationView::closed_revision`].
    closed: Option<u64>,
    /// The parent a space parent entry named, which replaces the charter's parent as the space
    /// the anchor mirrors people from, see [`Self::parent_link`].
    parent_link: Option<SpaceParent>,
    /// Who belongs to this Chat channel by its latest space membership entry, with that entry's
    /// revision; `None` while its bind alone says so.
    membership_change: Option<(SpaceMembership, u64)>,
}

/// Selection order of a chain head, see [`AuthState::rank`].
type Rank = (
    u32,
    u32,
    std::cmp::Reverse<Digest32>,
    u64,
    std::cmp::Reverse<Digest32>,
);

/// A revocation an entry carries. An entry of an epoch instance that revokes the signer key or
/// the target of a handover out of it objects to that handover, and kit rotations veto the kit
/// handovers and rotations of the key they replace, see [`Walk`].
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Revocation {
    /// A device removed, or demoted from admin to member.
    Device(String),
    /// An admin key revoked or replaced, recovery keys included.
    Key(AdminPublicKey),
    /// A rotation away from a kit key that the key itself signed.
    KitRotation(AdminPublicKey),
}

/// Kit rotations and kit handovers the stored tree vetoes, computed from every stored rotation
/// before the walk that selects, see [`Walk`].
#[derive(Debug, Default, PartialEq, Eq)]
struct Vetoes {
    /// Kit keys with two stored rotations away from them, neither an ancestor of the other. Their
    /// rotations are refused.
    conflicted: BTreeSet<AdminPublicKey>,
    /// Hashes of kit handovers that stay valid but neither pin nor count in rank.
    kit_handovers: BTreeSet<Digest32>,
}

/// Who signed a handover.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Signer {
    /// The admin key its target holds.
    Take,
    /// The kit key.
    Kit,
    /// A recovery key the anchor installed.
    Recovery,
}

impl AuthState {
    /// State at revision 0: the charter enrolls its anchor as an admin desktop.
    fn from_charter(charter: &SignedCharter, vetoes: Arc<Vetoes>) -> Self {
        let body = &charter.charter;
        let hash = charter.hash();
        let anchor = DeviceState::enrolled(
            body.anchor_device_key,
            body.anchor_tls_fingerprint,
            None,
            DeviceKind::Desktop,
            DeviceRole::Admin(body.anchor_admin_key),
            0,
            body.founder,
            &body.founder,
        );
        Self {
            space: body.space,
            epoch: 0,
            revision: 0,
            entry_hash: hash,
            epoch_root: hash,
            charter: hash,
            anchor_device_id: body.anchor_device_id.clone(),
            kit_key: body.recovery_admin_key,
            recovery_admin_key: body.recovery_admin_key,
            installer: None,
            recovery_opened: None,
            kit_handovers: 0,
            devices: BTreeMap::from([(body.anchor_device_id.clone(), anchor)]),
            owner: body.founder,
            owners: Arc::new(vec![(0, body.founder)]),
            personal: matches!(body.kind, SpaceKind::Personal),
            channel: matches!(&body.kind, SpaceKind::Shared { root, .. } if root.kind == ScopeKind::ChatChannel),
            people: Arc::default(),
            retired_admin_keys: Arc::default(),
            frozen_at: None,
            vetoes,
            catch_up: None,
            discovery_key: body.discovery_key,
            previous_discovery_key: None,
            proposals: Arc::default(),
            key_epoch: 0,
            recovery_encryption_key: None,
            pending: None,
            server: None,
            binds: Arc::default(),
            narrowings: Arc::default(),
            closed: None,
            parent_link: None,
            membership_change: None,
        }
    }

    /// Scope roots the chain binds, by the revision of the entry that binds each.
    pub(crate) fn binds(&self) -> &BTreeMap<u64, BindState> {
        &self.binds
    }

    /// The membership this log's bind declares for the child `space` under `charter`, `None`
    /// when the log binds no such child.
    fn bound_membership(&self, space: SpaceId, charter: &Digest32) -> Option<SpaceMembership> {
        self.binds
            .values()
            .find(|bind| bind.space == space && bind.charter_digest == Some(*charter))
            .and_then(|bind| bind.membership)
    }

    /// The encryption keys a key epoch that completes `pending` seals envelopes to, by key id:
    /// every live device's published key except those the pending removal names, and the
    /// recovery kit's key.
    fn rotation_recipients(
        &self,
        pending: &PendingRotation,
    ) -> BTreeMap<KeyId, EncryptionPublicKey> {
        let removed = |device_id: &str| {
            pending
                .removal
                .as_ref()
                .is_some_and(|removal| removal.names(device_id))
        };
        self.devices
            .iter()
            .filter(|(device_id, device)| device.removed.is_none() && !removed(device_id))
            .filter_map(|(_, device)| device.encryption_key)
            .chain(self.recovery_encryption_key)
            .map(|key| (key.key_id(), key))
            .collect()
    }

    /// Marks the devices of `removal` removed and rotates the discovery key it names. Writer ids
    /// are unique, so every removed device keeps the whole cutoff list and reads its own writers.
    fn apply_removal(&mut self, removal: PendingRemoval) {
        for device_id in &removal.device_ids {
            if let Some(device) = self.devices.get_mut(device_id) {
                device.removed = Some(removal.revision);
                device.may_return = removal.with_person;
                device.cutoffs = removal.cutoffs.clone();
            }
        }
        if let Some(discovery_key) = removal.discovery_key
            && discovery_key != self.discovery_key
        {
            self.previous_discovery_key = Some(self.discovery_key);
            self.discovery_key = discovery_key;
        }
    }

    /// Records a rotation the anchor must seal next; in a space without a key epoch only the
    /// first recovery key starts one, and a removal applies at once.
    fn rotate(&mut self, removal: Option<PendingRemoval>, first: bool) {
        if self.key_epoch == 0 && !first {
            if let Some(removal) = removal {
                self.apply_removal(removal);
            }
            return;
        }
        self.pending = Some(PendingRotation { removal });
    }

    /// The kit key, an installed recovery key where [`Self::recovery_admits`] it, and every
    /// enrolled admin key whose device is not removed and belongs to the owner. The admin key of
    /// a transfer candidate, see [`Self::transfers_to`], signs only the take of its own device.
    fn is_admin(&self, key: &AdminPublicKey) -> bool {
        *key == self.kit_key
            || self.recovery_admits(key)
            || self.devices.values().any(|device| {
                device.removed.is_none()
                    && device.person == self.owner
                    && device.role == DeviceRole::Admin(*key)
            })
    }

    /// Whether a live device holds `key` as its admin key.
    fn held_by_device(&self, key: &AdminPublicKey) -> bool {
        self.devices
            .values()
            .any(|device| device.removed.is_none() && device.role == DeviceRole::Admin(*key))
    }

    /// Whether `person` may receive the space's ownership: in a shared space, a live person
    /// other than the owner whose direct grant holds every capability this build knows and
    /// never ends. In a Chat channel space the channel's own authority is enough, see
    /// [`Self::candidate_grant`]. An inherited grant mirrors another space's decision, so it
    /// never qualifies.
    fn transfer_candidate(&self, person: &PersonPublicKey) -> bool {
        !self.personal
            && *person != self.owner
            && self.people.get(person).is_some_and(|held| {
                held.direct.is_some_and(|grant| {
                    self.candidate_grant(grant.capabilities, grant.expires_at_ms)
                })
            })
    }

    /// Whether a direct grant of `capabilities` ending at `expires_at_ms` makes its person a
    /// transfer candidate: every capability this build knows, or in a Chat channel space
    /// [`Capabilities::CHANNEL_ADMIN`], with no end.
    fn candidate_grant(&self, capabilities: Capabilities, expires_at_ms: Option<i64>) -> bool {
        let required = if self.channel {
            Capabilities::CHANNEL_ADMIN
        } else {
            Capabilities::ALL
        };
        required.within(capabilities) && expires_at_ms.is_none()
    }

    /// Whether `author` signs a take of `target` with the admin key the target offered in its
    /// device key entry. Only a Chat channel space admits such a take, and only to a live
    /// desktop of a transfer candidate: any admin of a channel may take its anchor without an
    /// offer the current anchor sequences, so the channel outlives a founder who left the
    /// project or lost every desktop.
    fn offered_take(&self, target: &DeviceState, author: &AdminPublicKey) -> bool {
        self.channel
            && target.removed.is_none()
            && target.kind.may_be_admin()
            && target.offered_admin_key == Some(*author)
            && self.transfer_candidate(&target.person)
    }

    /// The person a take in `record` transfers the space's ownership to: the target's person,
    /// when the target is not the owner's device and its own admin key signed the take.
    fn transfers_to(&self, record: &AuthorizationRecord) -> Option<PersonPublicKey> {
        let Entry::Handover(handover) = &record.proposal.proposal.entry else {
            return None;
        };
        let target = self.devices.get(&handover.new_anchor_device_id)?;
        (target.person != self.owner && self.signer(record) == Some(Signer::Take))
            .then_some(target.person)
    }

    /// Whether `key` is a recovery key the anchor installed and an admin here: in a state its
    /// installer anchors, or in the epoch instance its own handover opened.
    fn recovery_admits(&self, key: &AdminPublicKey) -> bool {
        *key == self.recovery_admin_key
            && self.installer.as_ref().is_some_and(|installer| {
                *installer == self.anchor_device_id || self.recovery_opened == Some(self.epoch_root)
            })
    }

    /// Whether `entry` may be sequenced while a rotation is pending: the key epoch that completes
    /// it, and the anchor's own device key. An anchor that a handover or the kit made before it
    /// published an encryption key can seal no key epoch, so it publishes first, sealing the
    /// current key to itself from an envelope it opens, such as the recovery envelope.
    fn admits_while_pending(&self, entry: &Entry) -> bool {
        match entry {
            Entry::KeyEpoch(_) => true,
            Entry::DeviceKey(device_key) => device_key.device_id == self.anchor_device_id,
            _ => false,
        }
    }

    /// Admin key of the live anchor device.
    fn anchor_admin_key(&self) -> Option<AdminPublicKey> {
        self.devices
            .get(&self.anchor_device_id)
            .filter(|device| device.removed.is_none())
            .and_then(|device| match device.role {
                DeviceRole::Admin(key) => Some(key),
                DeviceRole::Member => None,
            })
    }

    fn live_device(&self, device_id: &str) -> Result<&DeviceState, ProposalRejection> {
        let device = self
            .devices
            .get(device_id)
            .ok_or(ProposalRejection::UnknownDevice)?;
        if device.removed.is_some() {
            return Err(ProposalRejection::DeviceRemoved);
        }
        Ok(device)
    }

    /// Who signed `record` when it is a handover this state admits.
    fn signer(&self, record: &AuthorizationRecord) -> Option<Signer> {
        let proposal = &record.proposal.proposal;
        let Entry::Handover(handover) = &proposal.entry else {
            return None;
        };
        let author = proposal.author;
        if author == self.kit_key {
            return Some(Signer::Kit);
        }
        let target = self.devices.get(&handover.new_anchor_device_id)?;
        if target.role == DeviceRole::Admin(author) || self.offered_take(target, &author) {
            return Some(Signer::Take);
        }
        self.recovery_admits(&author).then_some(Signer::Recovery)
    }

    /// Whether `record` may follow this state, whatever other entries the tree stores.
    pub(crate) fn check(&self, record: &AuthorizationRecord) -> Result<(), ProposalRejection> {
        let proposal = &record.proposal.proposal;
        if proposal.space != self.space || proposal.charter != self.charter {
            return Err(ProposalRejection::WrongSpace);
        }
        if record.revision != self.revision + 1 || record.previous_entry_hash != self.entry_hash {
            return Err(ProposalRejection::Malformed);
        }
        // The anchor orders each proposal once, so a replayed one, such as an old recovery key
        // or admin role after a later entry replaced it, is refused. This covers the walked
        // chain; the anchor refuses an entry a stored abandoned branch reversed when it sequences.
        if self.proposals.contains(&record.proposal.hash()) {
            return Err(ProposalRejection::Malformed);
        }
        // A closed space keeps its rows and records, and its log ends at the closure.
        if self.closed.is_some() {
            return Err(ProposalRejection::SpaceClosed);
        }
        // A handover names its signer through its target, see `signer`, which admits only admin
        // keys, so it is checked before the admin check that would refuse a transfer.
        if let Entry::Handover(handover) = &proposal.entry {
            if record.epoch != self.epoch.wrapping_add(1) || self.epoch == u32::MAX {
                return Err(ProposalRejection::HandoverConflict);
            }
            let device = self.live_device(&handover.new_anchor_device_id)?;
            // A handover continues past a pending rotation, whose key epoch the new anchor
            // seals, but never to the device the pending removal names.
            let pending_removal = self
                .pending
                .as_ref()
                .and_then(|pending| pending.removal.as_ref());
            if pending_removal.is_some_and(|removal| removal.names(&handover.new_anchor_device_id))
            {
                return Err(ProposalRejection::DeviceRemoved);
            }
            // A handover is a take, signed by the admin key its target holds, unless the kit key
            // or an admitted installed recovery key signed it: those name any live desktop or
            // server, because the anchor that would sequence its promotion to admin may be lost.
            let Some(signer) = self.signer(record) else {
                return Err(ProposalRejection::NotAdmin);
            };
            // The anchor sequences every entry, so only a device of the owner anchors, unless
            // the take transfers the ownership: the candidate's own key signs it, the person
            // still holds full access, and no rotation waits, so the old owner's anchor seals
            // every key epoch its own entries opened.
            if device.person != self.owner {
                if signer != Signer::Take || !self.transfer_candidate(&device.person) {
                    return Err(ProposalRejection::NotPermitted);
                }
                if self.pending.is_some() {
                    return Err(ProposalRejection::RotationPending);
                }
            }
            if !device.kind.may_be_admin() {
                return Err(ProposalRejection::AdminNotDesktop);
            }
            return Ok(());
        }
        // A device-signed entry is signed by a device key, which its arm checks.
        if proposal.device_author().is_none() && !self.is_admin(&proposal.author) {
            return Err(ProposalRejection::NotAdmin);
        }
        if record.epoch != self.epoch || record.anchor_device_id != self.anchor_device_id {
            return Err(ProposalRejection::NotAnchor);
        }
        if self
            .frozen_at
            .is_some_and(|frozen| record.revision > frozen)
        {
            return Err(ProposalRejection::EpochFrozen);
        }
        if self.pending.is_some() && !self.admits_while_pending(&proposal.entry) {
            return Err(ProposalRejection::RotationPending);
        }
        match &proposal.entry {
            Entry::Enroll(enroll) => {
                // An id commits to its certificate, so an entry cannot take another device's id.
                if !device_id_matches(&enroll.device_id, &enroll.tls_fingerprint) {
                    return Err(ProposalRejection::Malformed);
                }
                if self.devices.contains_key(&enroll.device_id) {
                    return Err(ProposalRejection::AlreadyEnrolled);
                }
                // A certificate names one device for the life of the log, removed or not, so
                // enrolling and removing a decoy cannot refuse the device that holds it.
                if self.device_identity_used(&enroll.device_key, &enroll.tls_fingerprint, None) {
                    return Err(ProposalRejection::AlreadyEnrolled);
                }
                if matches!(enroll.role, DeviceRole::Admin(_)) && !enroll.device_kind.may_be_admin()
                {
                    return Err(ProposalRejection::AdminNotDesktop);
                }
            }
            Entry::Remove(remove) => {
                self.live_device(&remove.device_id)?;
                if remove.device_id == self.anchor_device_id {
                    return Err(ProposalRejection::NamesAnchor);
                }
            }
            Entry::SetRole(SetRole::Device { device_id, role }) => {
                let device = self.live_device(device_id)?;
                // The anchor is never demoted, and only its own key, the kit, or an admitted
                // recovery key names its admin key: another admin naming a key it holds would
                // take the anchor's objection, recovery key installation, and removal. The kit
                // and recovery cases promote the device a forced handover made anchor.
                if *device_id == self.anchor_device_id {
                    let author = proposal.author;
                    let keeps_authority = self.anchor_admin_key() == Some(author)
                        || author == self.kit_key
                        || self.recovery_admits(&author);
                    if *role == DeviceRole::Member || !keeps_authority {
                        return Err(ProposalRejection::NamesAnchor);
                    }
                }
                if matches!(role, DeviceRole::Admin(_)) && !device.kind.may_be_admin() {
                    return Err(ProposalRejection::AdminNotDesktop);
                }
                // An admin key is the owner's authority, so only a device of the owner holds one,
                // apart from the offer of a transfer: the anchor's own key names an admin key for
                // a device of a transfer candidate, which then signs only the take of its device.
                if matches!(role, DeviceRole::Admin(_))
                    && device.person != self.owner
                    && (self.anchor_admin_key() != Some(proposal.author)
                        || !self.transfer_candidate(&device.person))
                {
                    return Err(ProposalRejection::NotPermitted);
                }
                // The offered key is the candidate's own: one the chain ever named for another
                // role would let its holder sign the candidate's take.
                if let DeviceRole::Admin(key) = role
                    && device.person != self.owner
                    && (self.held_by_device(key)
                        || *key == self.kit_key
                        || *key == self.recovery_admin_key
                        || self.retired_admin_keys.contains(key))
                {
                    return Err(ProposalRejection::NotPermitted);
                }
            }
            // Only the kit key rotates the kit, and a rotation the stored tree vetoes is
            // refused. Otherwise only the anchor installs a recovery key.
            Entry::SetRole(SetRole::Recovery { recovery_admin_key }) => {
                if proposal.author == self.kit_key {
                    if *recovery_admin_key != self.kit_key
                        && self.vetoes.conflicted.contains(&self.kit_key)
                    {
                        return Err(ProposalRejection::HandoverConflict);
                    }
                } else if self.anchor_admin_key() != Some(proposal.author) {
                    return Err(ProposalRejection::NotAdmin);
                }
            }
            Entry::Yield(_) | Entry::Unknown { .. } => {}
            // Person entries are device-signed, so the admin check above skips them and
            // `check_person` checks the signing device's person instead.
            Entry::PersonAdmit(_)
            | Entry::PersonAccess(_)
            | Entry::PersonRemove(_)
            | Entry::PersonDevice(_)
            | Entry::PersonDeviceRemove(_) => self.check_person(record)?,
            Entry::SpaceClose => self.check_close(record)?,
            Entry::SpaceParent(link) => self.check_parent(record, link)?,
            Entry::SpaceMembership(membership) => self.check_membership(record, *membership)?,
            Entry::ChildAnchor(pointer) => self.check_child_anchor(record, pointer)?,
            // A claim carries a child anchor to the anchor, which sequences the child anchor.
            Entry::ChildAnchorClaim(_) => return Err(ProposalRejection::Malformed),
            Entry::ResolveLate(resolve) => {
                if !self.excludes_with(resolve.removal_revision) {
                    return Err(ProposalRejection::UnknownRemoval);
                }
            }
            Entry::Handover(_) => return Err(ProposalRejection::HandoverConflict),
            Entry::DeviceKey(device_key) => {
                let device = self.live_device(&device_key.device_id)?;
                if proposal.device_author() != Some(device.device_key) {
                    return Err(ProposalRejection::NotAdmin);
                }
                if let Some(key) = &device_key.admin_key {
                    self.check_offered_key(&device_key.device_id, device, key)?;
                }
                // In a space with a key epoch the anchor seals the current key to the new
                // encryption key; before the first one there is nothing to seal.
                let sealed = matches!(
                    record.sequencing,
                    Sequencing::DeviceKey { envelope: Some(_) }
                );
                if sealed != (self.key_epoch > 0) {
                    return Err(ProposalRejection::Malformed);
                }
            }
            Entry::KeyEpoch(key_epoch) => self.check_key_epoch(proposal, key_epoch)?,
            Entry::RecoveryKey(_) => {
                if proposal.author != self.kit_key
                    && self.anchor_admin_key() != Some(proposal.author)
                {
                    return Err(ProposalRejection::NotAdmin);
                }
            }
            Entry::ServerConfig(_) => {}
            // A space hangs from one root, a root belongs to one space, and a log never binds a
            // root of its own space to itself.
            Entry::ChildSpace(_) | Entry::MemberChild(_) | Entry::ScopeBind(_) => {
                if let Entry::MemberChild(child) = &proposal.entry {
                    self.check_member_child(record, child)?;
                }
                let Some((space, root)) = proposal.entry.binding() else {
                    return Err(ProposalRejection::Malformed);
                };
                if space == self.space
                    || self
                        .binds
                        .values()
                        .any(|bind| bind.space == space || bind.root == *root)
                {
                    return Err(ProposalRejection::ScopeTaken);
                }
            }
        }
        Ok(())
    }

    /// Whether the desktop `device_id` may offer `key` for a take: only in a Chat channel space,
    /// and only a key that no other device holds or offered, that is no kit or recovery key,
    /// and that the chain never retired, so the offer names a key of the desktop's own.
    fn check_offered_key(
        &self,
        device_id: &str,
        device: &DeviceState,
        key: &AdminPublicKey,
    ) -> Result<(), ProposalRejection> {
        if !self.channel {
            return Err(ProposalRejection::NotPermitted);
        }
        if !device.kind.may_be_admin() {
            return Err(ProposalRejection::AdminNotDesktop);
        }
        let named_elsewhere = self.devices.iter().any(|(other_id, other)| {
            other_id != device_id
                && (other.role == DeviceRole::Admin(*key) || other.offered_admin_key == Some(*key))
        });
        if named_elsewhere
            || *key == self.kit_key
            || *key == self.recovery_admin_key
            || self.retired_admin_keys.contains(key)
        {
            return Err(ProposalRejection::NotPermitted);
        }
        Ok(())
    }

    /// Whether any device the chain names other than `except`, removed or not, holds
    /// `device_key` or presents `tls_fingerprint`. A device identity names one device for the
    /// life of the log, so a removed device's key or certificate never comes back under another
    /// id.
    fn device_identity_used(
        &self,
        device_key: &DevicePublicKey,
        tls_fingerprint: &[u8; 32],
        except: Option<&str>,
    ) -> bool {
        self.devices.iter().any(|(device_id, device)| {
            except != Some(device_id.as_str())
                && (device.device_key == *device_key || device.tls_fingerprint == *tls_fingerprint)
        })
    }

    /// Whether `certificate` brings back a device that left with its person's last grant: the
    /// same person, device key, and TLS certificate under the same id. The removal ended the
    /// person's access and says nothing against the device, so a person who is admitted again
    /// returns on it. The writers the removal cut stay cut, and the device takes a fresh one.
    fn returns(&self, certificate: &DeviceCertificate) -> bool {
        self.devices
            .get(&certificate.device_id)
            .is_some_and(|device| {
                device.may_return
                    && device.person == certificate.person_key
                    && device.device_key == certificate.device_key
                    && device.tls_fingerprint == certificate.tls_fingerprint
            })
    }

    /// Whether this chain names `device_id`, live or removed.
    pub(crate) fn names_device(&self, device_id: &str) -> bool {
        self.devices.contains_key(device_id)
    }

    /// Whether this chain, as the parent of a shared space, vouches for `certificate`: it names
    /// the certified device live, of the certified person, with the certified device key and
    /// TLS fingerprint. A device the chain removed, or names in a removal still waiting for its
    /// key rotation, or of a person other than the owner who holds no grant here, is refused with
    /// [`ProposalRejection::DeviceRemoved`], one it names with other keys or of another person
    /// with [`ProposalRejection::UnknownDevice`], and one it does not name yet waits with
    /// [`ProposalRejection::CatchingUp`] until this replica of the parent catches up.
    pub(crate) fn vouches_for(
        &self,
        certificate: &DeviceCertificate,
    ) -> Result<(), ProposalRejection> {
        let device = self
            .devices
            .get(&certificate.device_id)
            .ok_or(ProposalRejection::CatchingUp)?;
        let removing = self
            .pending_removal_devices()
            .contains(&certificate.device_id);
        let person_live = device.person == self.owner
            || self
                .people
                .get(&device.person)
                .is_some_and(PersonState::live);
        if device.removed.is_some() || removing || !person_live {
            return Err(ProposalRejection::DeviceRemoved);
        }
        if device.person != certificate.person_key
            || device.device_key != certificate.device_key
            || device.tls_fingerprint != certificate.tls_fingerprint
        {
            return Err(ProposalRejection::UnknownDevice);
        }
        Ok(())
    }

    /// The people other than the owner who hold a direct grant here and no inherited one and
    /// whom `parent` names without a grant, because the parent removed them. The anchor ends each
    /// direct grant, so a person removed from the parent leaves a child they entered through it,
    /// and admitting them to the parent again does not give the child back. A person who still
    /// inherits a grant waits for the mirror to remove it, so the two removals of one person are
    /// never the same signed proposal within one pass, which would answer as a replay.
    pub(crate) fn removed_people_in(&self, parent: &AuthState) -> Vec<PersonPublicKey> {
        self.people
            .iter()
            .filter(|(person, held)| {
                **person != self.owner
                    && held.direct.is_some()
                    && held.inherited.is_none()
                    && parent
                        .people
                        .get(*person)
                        .is_some_and(|there| !there.live() && there.removed.is_some())
            })
            .map(|(person, _)| *person)
            .collect()
    }

    /// The direct grants here that hold more than `parent` grants the same person, each with
    /// the grant narrowed to it: the capabilities both hold and the earlier of the two ends, a
    /// grant that never ends yielding to one that does. The owner here, the parent's owner, and
    /// people the parent names without a grant or not at all are left out, as nothing in the
    /// parent bounds them or [`Self::removed_people_in`] ends them instead. In a Chat channel
    /// space the parent never bounds [`Capabilities::CHANNEL_ADMIN`], which the channel grants.
    pub(crate) fn narrowed_to(&self, parent: &AuthState) -> Vec<(PersonPublicKey, Grant)> {
        self.people
            .iter()
            .filter(|(person, _)| **person != self.owner && **person != parent.owner)
            .filter_map(|(person, held)| {
                let direct = held.direct?;
                let there = parent.people.get(person).filter(|there| there.live())?;
                // A channel's admins hold its authority whatever they hold in the parent.
                let bound = if self.channel {
                    there.capabilities().union(Capabilities::CHANNEL_ADMIN)
                } else {
                    there.capabilities()
                };
                let narrowed = Grant {
                    capabilities: direct.capabilities.intersection(bound),
                    expires_at_ms: earlier_end(direct.expires_at_ms, there.access_end()),
                };
                (narrowed != direct).then_some((*person, narrowed))
            })
            .collect()
    }

    /// The ids of the live devices here, other than the anchor, that `parent` removed as a
    /// device of the same person. The anchor removes them so a removal in the parent reaches
    /// this space too, for the owner and for a member who enrolled through the parent alike.
    pub(crate) fn removed_in(&self, parent: &AuthState) -> Vec<String> {
        self.devices
            .iter()
            .filter(|(device_id, device)| {
                device.removed.is_none()
                    && **device_id != self.anchor_device_id
                    && parent
                        .devices
                        .get(*device_id)
                        .is_some_and(|held| held.removed.is_some() && held.person == device.person)
            })
            .map(|(device_id, _)| device_id.clone())
            .collect()
    }

    /// The devices of [`Self::removed_in`] for the project `parent` a space parent entry adopted
    /// this space into, less those of people who hold a direct grant here: such a person entered
    /// the space on its own before the project, so the project ending their membership or
    /// removing a device ends only what they inherit, which the mirror removes.
    pub(crate) fn removed_in_link(&self, parent: &AuthState) -> Vec<String> {
        self.removed_in(parent)
            .into_iter()
            .filter(|device_id| {
                self.devices
                    .get(device_id)
                    .is_none_or(|device| !self.holds_direct_grant(&device.person))
            })
            .collect()
    }

    /// Whether `person` holds a grant the space's own entries set, which no parent ends.
    pub(crate) fn holds_direct_grant(&self, person: &PersonPublicKey) -> bool {
        self.people
            .get(person)
            .is_some_and(|held| held.direct.is_some())
    }

    /// The person of the enrolled device `device_id`, removed or not; `None` for a device the
    /// state never enrolled.
    pub(crate) fn person_of_device(&self, device_id: &str) -> Option<PersonPublicKey> {
        self.devices.get(device_id).map(|device| device.person)
    }

    /// What `person` holds: every bit for the owner, the union of their grants for anyone else,
    /// and nothing for a person the chain does not name or removed.
    pub(crate) fn capabilities_of(&self, person: &PersonPublicKey) -> Capabilities {
        if *person == self.owner {
            return OWNER_CAPABILITIES;
        }
        self.people
            .get(person)
            .map_or(Capabilities::NONE, PersonState::capabilities)
    }

    /// The device key and person of `device_id` when the state enrolls it, has not removed it,
    /// and no removal pending at the head names it, as a person removal names every device of
    /// the person before the anchor's key epoch completes it.
    pub(crate) fn enrolled_device(
        &self,
        device_id: &str,
    ) -> Option<(DevicePublicKey, PersonPublicKey)> {
        if self
            .pending_removal_devices()
            .iter()
            .any(|pending| pending == device_id)
        {
            return None;
        }
        self.devices
            .get(device_id)
            .filter(|device| device.removed.is_none())
            .map(|device| (device.device_key, device.person))
    }

    /// The encryption key a checkpoint for `device_id` is sealed to: the key of its latest
    /// device key entry, else the key its person certificate names, while
    /// [`Self::enrolled_device`] admits it.
    pub(crate) fn checkpoint_recipient(&self, device_id: &str) -> Option<EncryptionPublicKey> {
        self.enrolled_device(device_id)?;
        let device = self.devices.get(device_id)?;
        device.encryption_key.or(device.certified_encryption_key)
    }

    /// The admins of a Chat channel space, `None` for any other space. `parent` is the selected
    /// state of the space's effective parent, when held here.
    pub(crate) fn channel_admins(&self, parent: Option<&AuthState>) -> Option<ChannelAdmins> {
        if !self.channel {
            return None;
        }
        let mut admins: Vec<PersonPublicKey> = self
            .people
            .keys()
            .filter(|person| self.administers_channel(person))
            .copied()
            .chain(std::iter::once(self.owner))
            .collect();
        admins.sort();
        admins.dedup();
        let candidates: Vec<PersonPublicKey> = admins
            .iter()
            .filter(|person| self.transfer_candidate(person))
            .copied()
            .collect();
        let offered: BTreeMap<String, OfferedKey> = self
            .devices
            .iter()
            .filter(|(_, device)| device.removed.is_none() && device.kind.may_be_admin())
            .filter_map(|(id, device)| {
                let key = device.offered_admin_key?;
                Some((
                    id.clone(),
                    OfferedKey {
                        person: device.person,
                        key,
                    },
                ))
            })
            .collect();
        let successor = candidates.iter().find_map(|person| {
            offered
                .iter()
                .find(|(_, offer)| offer.person == *person)
                .map(|(id, _)| id.clone())
        });
        let orphaned = parent.is_some_and(|parent| {
            parent.owner != self.owner
                && parent
                    .people
                    .get(&self.owner)
                    .is_some_and(|there| !there.live() && there.removed.is_some())
        });
        Some(ChannelAdmins {
            owner: self.owner,
            admins,
            candidates,
            offered,
            successor,
            orphaned,
        })
    }

    /// What `person` holds here and which of their devices are enrolled.
    pub(crate) fn person_access(&self, person: &PersonPublicKey) -> PersonAccessView {
        let member = self.person_live(person);
        PersonAccessView {
            member,
            capabilities: self.capabilities_of(person),
            expires_at_ms: if member {
                self.access_end(person)
            } else {
                None
            },
            admitted_revision: self
                .people
                .get(person)
                .filter(|_| member)
                .and_then(|held| held.direct_admitted),
            devices: self.live_devices_of(person),
        }
    }

    /// Whether `person` is a member: the owner, or a person holding a grant.
    fn person_live(&self, person: &PersonPublicKey) -> bool {
        *person == self.owner || self.people.get(person).is_some_and(PersonState::live)
    }

    /// When `person`'s access ends; `None` for the owner and for access that never ends.
    fn access_end(&self, person: &PersonPublicKey) -> Option<i64> {
        if *person == self.owner {
            return None;
        }
        self.people.get(person).and_then(PersonState::access_end)
    }

    /// The live device whose device key signed `proposal`, with its id.
    fn signing_device(
        &self,
        proposal: &Proposal,
    ) -> Result<(&str, &DeviceState), ProposalRejection> {
        let key = proposal
            .device_author()
            .ok_or(ProposalRejection::NotPermitted)?;
        let (device_id, device) = self
            .devices
            .iter()
            .find(|(_, device)| device.device_key == key)
            .ok_or(ProposalRejection::UnknownDevice)?;
        if device.removed.is_some() {
            return Err(ProposalRejection::DeviceRemoved);
        }
        if !self.person_live(&device.person) {
            return Err(ProposalRejection::UnknownPerson);
        }
        Ok((device_id.as_str(), device))
    }

    /// Whether `record`, a person entry, follows from what its signing device's person holds.
    ///
    /// A direct entry is signed by a live device of a live person. Admitting needs `invite`;
    /// admitting a person the log already names, changing or removing another person, and
    /// removing another person's device need `manage_members`, a person may always remove a
    /// device of their own, and a person may always leave by removing their own direct grant.
    /// Nobody admits themselves or changes their own access, so an inherited or ending grant
    /// never becomes a lasting direct one. A grant is never
    /// above the signer's own capabilities or end date, never grants `manage_members` or
    /// `manage_space` without the signer holding `manage_members`, and names `manage_space` only
    /// with `manage_members`. Nobody changes a person who holds more than they do, and nobody
    /// names the owner. An inherited entry is the anchor mirroring the parent space, so only the
    /// live anchor device signs it, and it changes only the inherited grant. A person device
    /// entry is signed by the device key its certificate names, for a live person, with a device
    /// id that derives from the proven TLS certificate, and with an id, key, and TLS fingerprint
    /// the log never held, or those of a device that left only with its person, see
    /// [`Self::returns`]. A removal carries cutoffs exactly when it takes the person's last
    /// grant away, and any other grant entry carries narrowing cutoffs exactly when it drops a
    /// capability the person holds.
    fn check_person(&self, record: &AuthorizationRecord) -> Result<(), ProposalRejection> {
        let proposal = &record.proposal.proposal;
        if let Entry::PersonDevice(device) = &proposal.entry {
            let certificate = &device.certificate.certificate;
            if proposal.device_author() != Some(certificate.device_key) {
                return Err(ProposalRejection::NotPermitted);
            }
            // Decoding verified the TLS proof already; an entry built in memory is held to it
            // the same way, so a fingerprint enters the log only together with its key.
            if device.verify().is_err()
                || !device_id_matches(&certificate.device_id, &certificate.tls_fingerprint)
            {
                return Err(ProposalRejection::Malformed);
            }
            if !self.person_live(&certificate.person_key) {
                return Err(ProposalRejection::UnknownPerson);
            }
            let named = self.names_device(&certificate.device_id);
            if (named && !self.returns(certificate))
                || self.device_identity_used(
                    &certificate.device_key,
                    &certificate.tls_fingerprint,
                    Some(&certificate.device_id),
                )
            {
                return Err(ProposalRejection::AlreadyEnrolled);
            }
            return Ok(());
        }
        let inherited = record.sequencing.inherited();
        let (signer_id, signer) = self.signing_device(proposal)?;
        if inherited && signer_id != self.anchor_device_id {
            return Err(ProposalRejection::NotAnchor);
        }
        let held = self.capabilities_of(&signer.person);
        let held_end = self.access_end(&signer.person);
        let Some(target) = proposal.entry.person() else {
            return Err(ProposalRejection::Malformed);
        };
        let state = self.people.get(target);
        let current = state.and_then(|person| person.grant(inherited));
        // Changing someone who holds more than the signer would hand the signer their authority.
        let above_signer = !self.capabilities_of(target).within(held);
        // Granting to oneself would turn an inherited or ending grant into a lasting direct one.
        let grants_self = !inherited && *target == signer.person;
        match &proposal.entry {
            Entry::PersonAdmit(admit) => {
                if *target == self.owner {
                    return Err(ProposalRejection::NamesOwner);
                }
                if grants_self {
                    return Err(ProposalRejection::NotPermitted);
                }
                if current.is_some() {
                    return Err(ProposalRejection::PersonAdmitted);
                }
                check_grant_shape(admit.capabilities)?;
                if !inherited {
                    // Inviting adds someone new. Admitting a person the log already names, one a
                    // removal took away or one holding only an inherited grant, undoes or
                    // outlasts a membership decision, which is managing members.
                    let required = if state.is_some() {
                        Capabilities::MANAGE_MEMBERS
                    } else {
                        Capabilities::INVITE
                    };
                    check_grant(
                        held,
                        held_end,
                        admit.capabilities,
                        admit.expires_at_ms,
                        required,
                    )?;
                }
            }
            Entry::PersonAccess(access) => {
                if *target == self.owner {
                    return Err(ProposalRejection::NamesOwner);
                }
                if grants_self {
                    return Err(ProposalRejection::NotPermitted);
                }
                if current.is_none() {
                    return Err(ProposalRejection::UnknownPerson);
                }
                check_grant_shape(access.capabilities)?;
                if !inherited {
                    check_grant(
                        held,
                        held_end,
                        access.capabilities,
                        access.expires_at_ms,
                        Capabilities::MANAGE_MEMBERS,
                    )?;
                    if above_signer {
                        return Err(ProposalRejection::AboveOwnAccess);
                    }
                }
            }
            Entry::PersonRemove(_) => {
                if *target == self.owner {
                    return Err(ProposalRejection::NamesOwner);
                }
                if current.is_none() {
                    return Err(ProposalRejection::UnknownPerson);
                }
                // Leaving takes only the signer's own direct grant away and widens nothing, so a
                // person may always remove themselves.
                if !inherited && *target != signer.person {
                    if !held.grants(Capabilities::MANAGE_MEMBERS) {
                        return Err(ProposalRejection::NotPermitted);
                    }
                    if above_signer {
                        return Err(ProposalRejection::AboveOwnAccess);
                    }
                }
                let remains = state.is_some_and(|person| person.grant(!inherited).is_some());
                if record.sequencing.removal().is_some() == remains {
                    return Err(ProposalRejection::Malformed);
                }
            }
            Entry::PersonDeviceRemove(remove) => {
                let device = self.live_device(&remove.device_id)?;
                if device.person != *target {
                    return Err(ProposalRejection::UnknownDevice);
                }
                if remove.device_id == self.anchor_device_id {
                    return Err(ProposalRejection::NamesAnchor);
                }
                // The owner's devices leave only through an admin's removal entry, so a
                // device-signed entry never takes an admin device away.
                if device.person == self.owner {
                    return Err(ProposalRejection::NamesOwner);
                }
                if !inherited && device.person != signer.person {
                    if !held.grants(Capabilities::MANAGE_MEMBERS) {
                        return Err(ProposalRejection::NotPermitted);
                    }
                    if above_signer {
                        return Err(ProposalRejection::AboveOwnAccess);
                    }
                }
            }
            _ => return Err(ProposalRejection::Malformed),
        }
        // A narrowing ends the person's current writers, so the anchor fixes their cutoffs
        // exactly when the entry drops a capability and no removal ends them already.
        let narrows = self.narrows(target, inherited, &proposal.entry);
        if record.sequencing.narrowing().is_some()
            != (narrows && record.sequencing.removal().is_none())
        {
            return Err(ProposalRejection::Malformed);
        }
        Ok(())
    }

    /// Whether `record`, a space closure, may follow: a shared space whose only remaining person
    /// is the owner, closed by a live device of a person holding `manage_space`. Stop sharing
    /// removes everyone else first, so the closure never takes access from anyone.
    fn check_close(&self, record: &AuthorizationRecord) -> Result<(), ProposalRejection> {
        if self.personal {
            return Err(ProposalRejection::NotPermitted);
        }
        if record.sequencing != Sequencing::Empty {
            return Err(ProposalRejection::Malformed);
        }
        let (_, signer) = self.signing_device(&record.proposal.proposal)?;
        if !self
            .capabilities_of(&signer.person)
            .grants(Capabilities::MANAGE_SPACE)
        {
            return Err(ProposalRejection::NotPermitted);
        }
        if self
            .people
            .iter()
            .any(|(person, held)| *person != self.owner && held.live())
        {
            return Err(ProposalRejection::PeopleRemain);
        }
        Ok(())
    }

    /// The people other than the owner who hold a grant, with whether that grant is inherited:
    /// the direct grant when a person holds both.
    pub(crate) fn others(&self) -> Vec<(PersonPublicKey, bool)> {
        self.people
            .iter()
            .filter(|(person, held)| **person != self.owner && held.live())
            .map(|(person, held)| (*person, held.direct.is_none()))
            .collect()
    }

    /// Revision of the entry that closed the space, if one did.
    pub(crate) fn closed(&self) -> Option<u64> {
        self.closed
    }

    /// Whether `record`, a space parent entry, may follow: a shared space that no earlier space
    /// parent entry made a child, named under a parent other than itself by a live device of a
    /// person holding `manage_space`. The anchor also checks what only the parent's log shows,
    /// see `engine::parent_refusal`.
    fn check_parent(
        &self,
        record: &AuthorizationRecord,
        link: &SpaceParent,
    ) -> Result<(), ProposalRejection> {
        if self.personal || self.parent_link.is_some() || self.membership_change.is_some() {
            return Err(ProposalRejection::NotPermitted);
        }
        if record.sequencing != Sequencing::Empty || link.parent == self.space {
            return Err(ProposalRejection::Malformed);
        }
        let (_, signer) = self.signing_device(&record.proposal.proposal)?;
        if !self
            .capabilities_of(&signer.person)
            .grants(Capabilities::MANAGE_SPACE)
        {
            return Err(ProposalRejection::NotPermitted);
        }
        Ok(())
    }

    /// Whether `record`, a space membership entry, may follow: in a Chat channel no space parent
    /// entry moved, naming a membership other than the one that holds, by a live device of one of
    /// the channel's admins. A project's managers hold nothing here, since opening a private
    /// channel shows its whole history. The anchor also checks what only the parent's log shows,
    /// see `engine::membership_refusal`.
    fn check_membership(
        &self,
        record: &AuthorizationRecord,
        membership: SpaceMembership,
    ) -> Result<(), ProposalRejection> {
        if self.personal || !self.channel || self.parent_link.is_some() {
            return Err(ProposalRejection::NotPermitted);
        }
        // The bind of a channel these entries follow always gives it a member list of its own.
        let current = self
            .membership_change()
            .unwrap_or(SpaceMembership::Explicit);
        if record.sequencing != Sequencing::Empty || membership == current {
            return Err(ProposalRejection::Malformed);
        }
        let (_, signer) = self.signing_device(&record.proposal.proposal)?;
        if !self.administers_channel(&signer.person) {
            return Err(ProposalRejection::NotPermitted);
        }
        Ok(())
    }

    /// Whether `person` is an admin of this Chat channel: its owner, or a person whose direct
    /// grant holds [`Capabilities::CHANNEL_ADMIN`]. What a person inherits never counts.
    fn administers_channel(&self, person: &PersonPublicKey) -> bool {
        *person == self.owner
            || self.people.get(person).is_some_and(|held| {
                held.direct
                    .is_some_and(|grant| Capabilities::CHANNEL_ADMIN.within(grant.capabilities))
            })
    }

    /// Who belongs to the space by its latest space membership entry, `None` while its bind
    /// alone says so.
    pub(crate) fn membership_change(&self) -> Option<SpaceMembership> {
        self.membership_change.map(|(membership, _)| membership)
    }

    /// Whether `record`, a member child space entry, follows from what its signing device's
    /// person holds: a live device of a live member founds a restricted child of a shared space,
    /// a channel only with `manage_channels`, and a direct conversation as any member. Other
    /// roots stay with the anchor's child space entry.
    fn check_member_child(
        &self,
        record: &AuthorizationRecord,
        child: &ChildSpace,
    ) -> Result<(), ProposalRejection> {
        if self.personal {
            return Err(ProposalRejection::NotPermitted);
        }
        if child.membership != SpaceMembership::Explicit {
            return Err(ProposalRejection::Malformed);
        }
        let (device_id, signer) = self.signing_device(&record.proposal.proposal)?;
        if self
            .pending_removal_devices()
            .iter()
            .any(|pending| pending == device_id)
        {
            return Err(ProposalRejection::DeviceRemoved);
        }
        let needed = match child.root.kind {
            ScopeKind::ChatChannel => Capabilities::MANAGE_CHANNELS,
            ScopeKind::ChatConversation => Capabilities::NONE,
            ScopeKind::Project | ScopeKind::NotesFolder | ScopeKind::NotesPage => {
                return Err(ProposalRejection::NotPermitted);
            }
        };
        if !self.capabilities_of(&signer.person).grants(needed) {
            return Err(ProposalRejection::NotPermitted);
        }
        Ok(())
    }

    /// Whether `record`, a child anchor entry, follows: a member child space this log binds is
    /// pointed at a live device of a live member, for a child epoch above the one the bind points
    /// at, by that device or by a live device of the person the bind points at now. Whether the
    /// child's log hands its anchor to the device, and which of the two signs, is the anchor's
    /// question when it sequences the entry, see [`verify_child_anchor_claim`].
    fn check_child_anchor(
        &self,
        record: &AuthorizationRecord,
        pointer: &ChildAnchor,
    ) -> Result<(), ProposalRejection> {
        if record.sequencing != Sequencing::Empty {
            return Err(ProposalRejection::Malformed);
        }
        let (device_id, signer) = self.signing_device(&record.proposal.proposal)?;
        let bind = self
            .member_child_bind(&pointer.space)
            .ok_or(ProposalRejection::ChildNotBound)?;
        let by_holder = self
            .child_holder(&pointer.space)
            .is_some_and(|(holder, _)| holder == signer.person);
        if device_id != pointer.device_id && !by_holder {
            return Err(ProposalRejection::NotOwnDevice);
        }
        if self.member_device(&pointer.device_id).is_none() {
            return Err(ProposalRejection::HandoverConflict);
        }
        if bind
            .anchor
            .as_ref()
            .is_some_and(|current| current.epoch >= pointer.epoch)
        {
            return Err(ProposalRejection::HandoverConflict);
        }
        Ok(())
    }

    /// The bind of the member child space `space`, `None` when the log binds no such child.
    pub(crate) fn member_child_bind(&self, space: &SpaceId) -> Option<&BindState> {
        self.binds
            .values()
            .find(|bind| bind.space == *space && bind.founder.is_some())
    }

    /// The person and device whose device key signed `proposal`, enrolled or removed since.
    pub(crate) fn bind_founder(&self, proposal: &Proposal) -> Option<BindFounder> {
        let key = proposal.device_author()?;
        self.devices
            .iter()
            .find(|(_, device)| device.device_key == key)
            .map(|(device_id, device)| BindFounder {
                person: device.person,
                device_id: device_id.clone(),
            })
    }

    /// The parent a space parent entry named, which the anchor mirrors people from in place of
    /// the charter's parent.
    pub(crate) fn parent_link(&self) -> Option<&SpaceParent> {
        self.parent_link.as_ref()
    }

    /// Sets the grant of `person` that an entry with this inheritance changes, records the
    /// effective capabilities at `revision`, and returns whether the person lost their last
    /// grant.
    fn set_grant(
        &mut self,
        person: &PersonPublicKey,
        inherited: bool,
        grant: Option<Grant>,
        revision: u64,
    ) -> bool {
        let people = Arc::make_mut(&mut self.people);
        let state = people.entry(*person).or_default();
        let was_live = state.live();
        if inherited {
            state.inherited = grant;
        } else {
            state.direct = grant;
            if grant.is_none() {
                state.direct_admitted = None;
            }
        }
        if state.live() && !was_live {
            state.admitted = revision;
            state.removed = None;
        }
        let ended = was_live && !state.live();
        if ended {
            state.removed = Some(revision);
        }
        let capabilities = state.capabilities();
        let live = state.live();
        state.history.push((revision, capabilities, live));
        ended
    }

    /// Whether `entry`, a grant entry with this inheritance, drops any capability `target`
    /// holds: their effective capabilities after it are not a superset of those before. A
    /// grant only added, or an end date alone, narrows nothing; the end passing is a removal of
    /// its own.
    fn narrows(&self, target: &PersonPublicKey, inherited: bool, entry: &Entry) -> bool {
        let grant = match entry {
            Entry::PersonAdmit(admit) => Some(Grant {
                capabilities: admit.capabilities,
                expires_at_ms: admit.expires_at_ms,
            }),
            Entry::PersonAccess(access) => Some(Grant {
                capabilities: access.capabilities,
                expires_at_ms: access.expires_at_ms,
            }),
            Entry::PersonRemove(_) => None,
            _ => return false,
        };
        let mut state = self.people.get(target).cloned().unwrap_or_default();
        let before = state.capabilities();
        if inherited {
            state.inherited = grant;
        } else {
            state.direct = grant;
        }
        !before.within(state.capabilities())
    }

    /// Applies the narrowing `record` carries, if any, to every live device of `person`: each
    /// writer it names that no earlier narrowing named keeps its operations through its cutoff,
    /// held to the device's floor before the narrowing, and the device's floor rises to the
    /// narrowing, so every writer it does not name seals at the narrowed level.
    fn narrow(&mut self, person: &PersonPublicKey, record: &AuthorizationRecord) {
        let Some(cutoffs) = record.sequencing.narrowing() else {
            return;
        };
        Arc::make_mut(&mut self.narrowings).insert(record.revision);
        for device in self
            .devices
            .values_mut()
            .filter(|device| device.removed.is_none() && device.person == *person)
        {
            for (writer, cutoff) in cutoffs {
                device.narrowed.entry(*writer).or_insert(Narrowed {
                    revision: record.revision,
                    cutoff: *cutoff,
                    floor: device.floor,
                });
            }
            device.floor = record.revision;
        }
    }

    /// Whether operations excluded with `revision` come from an entry of the chain: a removal, a
    /// narrowing, or the enrollment of a person device whose writer claimed an older revision.
    fn excludes_with(&self, revision: u64) -> bool {
        self.narrowings.contains(&revision)
            || self.devices.values().any(|device| {
                device.removed == Some(revision)
                    || (!device.by_owner && device.enrolled == revision)
            })
    }

    /// The live devices of `person`.
    fn live_devices_of(&self, person: &PersonPublicKey) -> Vec<String> {
        self.devices
            .iter()
            .filter(|(_, device)| device.removed.is_none() && device.person == *person)
            .map(|(device_id, _)| device_id.clone())
            .collect()
    }

    /// The owner of the space.
    pub(crate) fn owner(&self) -> &PersonPublicKey {
        &self.owner
    }

    /// Every person the chain names other than the owner, removed people included.
    pub(crate) fn people(&self) -> &BTreeMap<PersonPublicKey, PersonState> {
        &self.people
    }

    /// Whether `key_epoch`, which `proposal` carries, completes the pending rotation: the next
    /// epoch, signed by the live anchor's device key, with one envelope to each key of
    /// [`Self::rotation_recipients`] and no other.
    fn check_key_epoch(
        &self,
        proposal: &Proposal,
        key_epoch: &KeyEpoch,
    ) -> Result<(), ProposalRejection> {
        let Some(pending) = &self.pending else {
            return Err(ProposalRejection::Malformed);
        };
        if Some(key_epoch.key_epoch) != self.key_epoch.checked_add(1) {
            return Err(ProposalRejection::Malformed);
        }
        let anchor = self.live_device(&self.anchor_device_id)?;
        if proposal.device_author() != Some(anchor.device_key) {
            return Err(ProposalRejection::NotAnchor);
        }
        let expected: BTreeSet<KeyId> = self.rotation_recipients(pending).into_keys().collect();
        let sealed: BTreeSet<KeyId> = key_epoch
            .envelopes
            .iter()
            .map(|envelope| envelope.recipient)
            .collect();
        if sealed != expected || sealed.len() != key_epoch.envelopes.len() {
            return Err(ProposalRejection::Malformed);
        }
        Ok(())
    }

    /// Applies a record that passed [`Self::check`].
    fn advance(&mut self, record: &AuthorizationRecord, hash: Digest32) {
        let author = record.proposal.proposal.author;
        let signer = self.signer(record);
        let transfer = self.transfers_to(record);
        self.revision = record.revision;
        self.entry_hash = hash;
        Arc::make_mut(&mut self.proposals).insert(record.proposal.hash());
        match &record.proposal.proposal.entry {
            Entry::Handover(handover) => {
                if signer == Some(Signer::Kit) && !self.vetoes.kit_handovers.contains(&hash) {
                    self.kit_handovers = self.kit_handovers.saturating_add(1);
                }
                self.epoch = record.epoch;
                self.epoch_root = hash;
                self.anchor_device_id = handover.new_anchor_device_id.clone();
                self.catch_up = match &record.sequencing {
                    Sequencing::Handover {
                        old_anchor_vector: Some(vector),
                    } => Some(Arc::new(vector.clone())),
                    _ => None,
                };
                // A kit or recovery handover leaves no admin but its target, so no other
                // device, planted or former anchor, can take the new instance from it.
                if matches!(signer, Some(Signer::Kit | Signer::Recovery)) {
                    let mut demoted = Vec::new();
                    for (device_id, device) in &mut self.devices {
                        if *device_id != handover.new_anchor_device_id && device.removed.is_none() {
                            if let DeviceRole::Admin(key) = device.role {
                                demoted.push(key);
                            }
                            device.role = DeviceRole::Member;
                        }
                    }
                    self.retire(demoted);
                }
                match signer {
                    Some(Signer::Kit) => self.reset_recovery(),
                    Some(Signer::Recovery) => self.recovery_opened = Some(hash),
                    _ => {}
                }
                if let Some(owner) = transfer {
                    self.transfer(
                        owner,
                        &handover.new_anchor_device_id,
                        author,
                        record.revision,
                    );
                }
            }
            Entry::Enroll(enroll) => {
                self.devices.insert(
                    enroll.device_id.clone(),
                    DeviceState::enrolled(
                        enroll.device_key,
                        enroll.tls_fingerprint,
                        Some(enroll.label.clone()),
                        enroll.device_kind,
                        enroll.role,
                        record.revision,
                        self.owner,
                        &self.owner,
                    ),
                );
            }
            // In a space with a key epoch a removal takes effect only with the key epoch the
            // anchor seals right after it, so the removed device gets no envelope to it.
            Entry::Remove(remove) => {
                self.rotate(
                    Some(PendingRemoval::of(vec![remove.device_id.clone()], record)),
                    false,
                );
            }
            Entry::PersonAdmit(admit) => {
                let grant = Grant {
                    capabilities: admit.capabilities,
                    expires_at_ms: admit.expires_at_ms,
                };
                let inherited = record.sequencing.inherited();
                self.narrow(&admit.person_key, record);
                self.set_grant(&admit.person_key, inherited, Some(grant), record.revision);
                if !inherited
                    && let Some(admitted) =
                        Arc::make_mut(&mut self.people).get_mut(&admit.person_key)
                {
                    admitted.direct_admitted = Some(record.revision);
                }
            }
            Entry::PersonAccess(access) => {
                let grant = Grant {
                    capabilities: access.capabilities,
                    expires_at_ms: access.expires_at_ms,
                };
                let inherited = record.sequencing.inherited();
                self.narrow(&access.person_key, record);
                self.set_grant(&access.person_key, inherited, Some(grant), record.revision);
            }
            // A person who loses their last grant loses every device with it, and the space
            // key rotates past all of them at once.
            Entry::PersonRemove(remove) => {
                let inherited = record.sequencing.inherited();
                self.narrow(&remove.person_key, record);
                if self.set_grant(&remove.person_key, inherited, None, record.revision) {
                    let devices = self.live_devices_of(&remove.person_key);
                    self.rotate(Some(PendingRemoval::of(devices, record)), false);
                }
            }
            Entry::PersonDevice(device) => {
                let certificate = &device.certificate.certificate;
                let mut enrolled = DeviceState::enrolled(
                    certificate.device_key,
                    certificate.tls_fingerprint,
                    None,
                    certificate.device_kind,
                    DeviceRole::Member,
                    record.revision,
                    certificate.person_key,
                    &self.owner,
                );
                enrolled.certified_encryption_key = Some(certificate.encryption_key);
                if let Some(person) =
                    Arc::make_mut(&mut self.people).get_mut(&certificate.person_key)
                {
                    person.last_device_enrolled = Some(record.revision);
                }
                if let Some(before) = self.devices.remove(&certificate.device_id) {
                    enrolled = enrolled.returned(&before);
                    // Operations excluded with the removal or the earlier enrollment keep an
                    // entry of the chain to name.
                    let narrowings = Arc::make_mut(&mut self.narrowings);
                    narrowings.extend(before.removed);
                    narrowings.extend((!before.by_owner).then_some(before.enrolled));
                    if let DeviceRole::Admin(key) = before.role {
                        self.retire([key]);
                    }
                }
                self.devices.insert(certificate.device_id.clone(), enrolled);
            }
            Entry::PersonDeviceRemove(remove) => {
                self.rotate(
                    Some(PendingRemoval::of(vec![remove.device_id.clone()], record)),
                    false,
                );
            }
            Entry::SetRole(SetRole::Device { device_id, role }) => {
                if let Some(device) = self.devices.get_mut(device_id) {
                    let replaced = match device.role {
                        DeviceRole::Admin(key) if device.role != *role => Some(key),
                        _ => None,
                    };
                    device.role = *role;
                    self.retire(replaced);
                }
            }
            Entry::SetRole(SetRole::Recovery { recovery_admin_key }) => {
                if author == self.kit_key {
                    let replaced = self.kit_key;
                    self.kit_key = *recovery_admin_key;
                    self.reset_recovery();
                    self.retire((replaced != self.kit_key).then_some(replaced));
                } else {
                    let replaced = self.recovery_admin_key;
                    self.retire((replaced != *recovery_admin_key).then_some(replaced));
                    self.recovery_admin_key = *recovery_admin_key;
                    self.installer = (*recovery_admin_key != self.kit_key)
                        .then(|| self.anchor_device_id.clone());
                    self.recovery_opened = None;
                }
                self.rotate(None, false);
            }
            Entry::RecoveryKey(recovery) => {
                self.recovery_encryption_key = Some(recovery.encryption_key);
                self.rotate(None, true);
            }
            Entry::KeyEpoch(key_epoch) => {
                if let Some(removal) = self.pending.take().and_then(|pending| pending.removal) {
                    self.apply_removal(removal);
                }
                self.key_epoch = key_epoch.key_epoch;
            }
            Entry::DeviceKey(device_key) => {
                if let Some(device) = self.devices.get_mut(&device_key.device_id) {
                    device.encryption_key = Some(device_key.encryption_key);
                    device.offered_admin_key = device_key.admin_key;
                }
            }
            Entry::ServerConfig(config) => self.server = config.server.clone(),
            Entry::ChildSpace(_) | Entry::MemberChild(_) | Entry::ScopeBind(_) => {
                let proposal = &record.proposal.proposal;
                if let Some((space, root)) = proposal.entry.binding() {
                    let (membership, charter_digest) = match &proposal.entry {
                        Entry::ChildSpace(child) | Entry::MemberChild(child) => {
                            (Some(child.membership), Some(child.charter_digest))
                        }
                        _ => (None, None),
                    };
                    let cutoffs = match &record.sequencing {
                        Sequencing::Bind { cutoffs } => cutoffs.iter().copied().collect(),
                        _ => BTreeMap::new(),
                    };
                    let founder = match &proposal.entry {
                        Entry::MemberChild(_) => self.bind_founder(proposal),
                        _ => None,
                    };
                    Arc::make_mut(&mut self.binds).insert(
                        record.revision,
                        BindState {
                            space,
                            root: root.clone(),
                            membership,
                            charter_digest,
                            cutoffs,
                            created_at_ms: proposal.created_at_ms,
                            founder,
                            anchor: None,
                        },
                    );
                }
            }
            Entry::ResolveLate(_) | Entry::Yield(_) | Entry::Unknown { .. } => {}
            Entry::SpaceParent(link) => self.parent_link = Some(link.clone()),
            Entry::SpaceMembership(membership) => {
                self.membership_change = Some((*membership, record.revision));
            }
            Entry::ChildAnchor(pointer) => {
                let binds = Arc::make_mut(&mut self.binds);
                if let Some(bind) = binds.values_mut().find(|bind| bind.space == pointer.space) {
                    bind.anchor = Some(ChildAnchorPointer {
                        device_id: pointer.device_id.clone(),
                        epoch: pointer.epoch,
                        recorded: record.revision,
                    });
                }
            }
            Entry::ChildAnchorClaim(_) => {}
            Entry::SpaceClose => self.closed = Some(record.revision),
        }
    }

    /// Makes the kit key the recovery key again, dropping an installed one.
    fn reset_recovery(&mut self) {
        let replaced = self.recovery_admin_key;
        self.recovery_admin_key = self.kit_key;
        self.installer = None;
        self.recovery_opened = None;
        self.retire((replaced != self.kit_key).then_some(replaced));
    }

    /// Moves the space's ownership to `owner` with the take of their device `target`, signed with
    /// `target_key`, at `revision`. That key becomes the only admin key and the kit key, until the
    /// new anchor rotates the kit to the new owner's own; every other admin is demoted and the
    /// previous kit and recovery keys retire, so nothing of the previous owner's authority
    /// signs again. The previous recovery encryption key receives no later key epoch, and the
    /// previous owner keeps a direct full access grant that never ends.
    fn transfer(
        &mut self,
        owner: PersonPublicKey,
        target: &str,
        target_key: AdminPublicKey,
        revision: u64,
    ) {
        // The take's own key becomes the target's role, which a take with an offered key, see
        // `offered_take`, names for the first time.
        let Some(device) = self.devices.get_mut(target) else {
            return;
        };
        let previous_role = std::mem::replace(&mut device.role, DeviceRole::Admin(target_key));
        let mut retired = vec![self.kit_key, self.recovery_admin_key];
        if let DeviceRole::Admin(key) = previous_role
            && key != target_key
        {
            retired.push(key);
        }
        for (device_id, device) in &mut self.devices {
            if device_id != target && device.removed.is_none() {
                if let DeviceRole::Admin(key) = device.role {
                    retired.push(key);
                }
                device.role = DeviceRole::Member;
            }
        }
        self.kit_key = target_key;
        self.recovery_admin_key = target_key;
        self.installer = None;
        self.recovery_opened = None;
        self.recovery_encryption_key = None;
        self.retire(retired);
        let previous = std::mem::replace(&mut self.owner, owner);
        Arc::make_mut(&mut self.owners).push((revision, owner));
        if let Some(held) = Arc::make_mut(&mut self.people).get_mut(&owner) {
            held.direct = None;
            held.inherited = None;
            held.removed = None;
        }
        let full = Grant {
            capabilities: Capabilities::ALL,
            expires_at_ms: None,
        };
        self.set_grant(&previous, false, Some(full), revision);
    }

    /// Records admin keys the chain took away without removing a device. A key a live device
    /// still holds stays that device's: after a transfer the anchor's admin key is also the kit
    /// key until the kit rotates away from it.
    fn retire(&mut self, keys: impl IntoIterator<Item = AdminPublicKey>) {
        let keys: Vec<AdminPublicKey> = keys
            .into_iter()
            .filter(|key| !self.held_by_device(key))
            .collect();
        if !keys.is_empty() {
            Arc::make_mut(&mut self.retired_admin_keys).extend(keys);
        }
    }

    /// The revocations `record`, which this state admits, carries: removed and demoted devices,
    /// revoked or replaced admin and recovery keys, and rotations away from the kit key that it
    /// signed, and the admin keys offered to a transfer candidate the record leaves without a
    /// candidate's grant.
    fn revocations(&self, record: &AuthorizationRecord) -> Vec<Revocation> {
        let mut revoked = self.entry_revocations(record);
        revoked.extend(self.candidacy_revocations(record));
        revoked
    }

    /// The admin keys of the live devices of a transfer candidate whose direct grant `record`
    /// narrows, ends, or gives an end date, so it no longer makes a candidate, see
    /// [`Self::candidate_grant`], with the keys those devices offered in a Chat channel space.
    /// Such a record objects to a concurrent take signed with a key offered to that
    /// person, as a removal does, so the narrowing is never lost to the take's higher epoch.
    /// An inherited grant never makes a candidate, so a mirrored entry changes nothing here, and
    /// a candidate's direct grant is live, so no admission replaces it.
    fn candidacy_revocations(&self, record: &AuthorizationRecord) -> Vec<Revocation> {
        let (person, grant) = match &record.proposal.proposal.entry {
            Entry::PersonAccess(access) => (
                access.person_key,
                Some((access.capabilities, access.expires_at_ms)),
            ),
            Entry::PersonRemove(remove) => (remove.person_key, None),
            _ => return Vec::new(),
        };
        let keeps = grant.is_some_and(|(capabilities, expires_at_ms)| {
            self.candidate_grant(capabilities, expires_at_ms)
        });
        if record.sequencing.inherited() || keeps || !self.transfer_candidate(&person) {
            return Vec::new();
        }
        // In a Chat channel space the keys the person's devices offered sign a take too.
        self.devices
            .values()
            .filter(|device| device.removed.is_none() && device.person == person)
            .flat_map(|device| {
                let role = match device.role {
                    DeviceRole::Admin(key) => Some(key),
                    DeviceRole::Member => None,
                };
                let offered = device.offered_admin_key.filter(|_| self.channel);
                role.into_iter().chain(offered).map(Revocation::Key)
            })
            .collect()
    }

    /// The revocations the entry of `record` carries by its own kind.
    fn entry_revocations(&self, record: &AuthorizationRecord) -> Vec<Revocation> {
        let proposal = &record.proposal.proposal;
        let role = |device_id: &str| self.devices.get(device_id).map(|device| device.role);
        match &proposal.entry {
            Entry::Remove(remove) => {
                let mut revoked = vec![Revocation::Device(remove.device_id.clone())];
                if let Some(DeviceRole::Admin(key)) = role(&remove.device_id) {
                    revoked.push(Revocation::Key(key));
                }
                revoked
            }
            Entry::SetRole(SetRole::Device {
                device_id,
                role: next,
            }) => match role(device_id) {
                Some(DeviceRole::Admin(key)) if *next == DeviceRole::Member => {
                    vec![Revocation::Device(device_id.clone()), Revocation::Key(key)]
                }
                Some(DeviceRole::Admin(key)) if *next != DeviceRole::Admin(key) => {
                    vec![Revocation::Key(key)]
                }
                _ => Vec::new(),
            },
            Entry::SetRole(SetRole::Recovery { recovery_admin_key }) => {
                let mut revoked = Vec::new();
                if self.recovery_admin_key != self.kit_key
                    && *recovery_admin_key != self.recovery_admin_key
                {
                    revoked.push(Revocation::Key(self.recovery_admin_key));
                }
                if proposal.author == self.kit_key && *recovery_admin_key != self.kit_key {
                    // The anchor key a transfer made the kit key stays the anchor's.
                    if !self.held_by_device(&self.kit_key) {
                        revoked.push(Revocation::Key(self.kit_key));
                    }
                    revoked.push(Revocation::KitRotation(self.kit_key));
                }
                revoked
            }
            // A transfer retires the previous owner's kit as a rotation away from it does, so
            // a handover that kit signs outside the transfer's ancestry is vetoed.
            Entry::Handover(_) if self.transfers_to(record).is_some() => {
                let mut revoked = vec![
                    Revocation::Key(self.kit_key),
                    Revocation::KitRotation(self.kit_key),
                ];
                if self.recovery_admin_key != self.kit_key {
                    revoked.push(Revocation::Key(self.recovery_admin_key));
                }
                revoked
            }
            // Only the owner's devices hold admin keys, and person entries never remove those.
            Entry::PersonDeviceRemove(remove) => vec![Revocation::Device(remove.device_id.clone())],
            Entry::PersonRemove(remove) if record.sequencing.removal().is_some() => self
                .live_devices_of(&remove.person_key)
                .into_iter()
                .map(Revocation::Device)
                .collect(),
            _ => Vec::new(),
        }
    }

    /// Selection order of a chain head: more unvetoed kit handovers, then the higher epoch, then
    /// the lower hash of the handover that opened it, then the higher revision, then the lower
    /// head hash.
    fn rank(&self) -> Rank {
        (
            self.kit_handovers,
            self.epoch,
            std::cmp::Reverse(self.epoch_root),
            self.revision,
            std::cmp::Reverse(self.entry_hash),
        )
    }

    /// Device id of the anchor of the current epoch.
    pub(crate) fn anchor_device_id(&self) -> &str {
        &self.anchor_device_id
    }

    /// The view of this state. A state alone does not know the holds of a contest, so every
    /// device is unheld here; [`Selection::view`] marks them.
    pub(crate) fn view(&self) -> AuthorizationView {
        AuthorizationView {
            epoch: self.epoch,
            revision: self.revision,
            entry_hash: self.entry_hash,
            anchor_device_id: self.anchor_device_id.clone(),
            frozen_at: self.frozen_at,
            catch_up: self.catch_up.as_deref().cloned(),
            charter: self.charter,
            recovery_admin_key: self.recovery_admin_key,
            kit_admin_key: self.kit_key,
            retired_admin_keys: (*self.retired_admin_keys).clone(),
            offered_admin_keys: self
                .devices
                .values()
                .filter(|device| device.removed.is_none())
                .filter_map(|device| device.offered_admin_key)
                .collect(),
            devices: self
                .devices
                .iter()
                .map(|(device_id, device)| EnrolledDevice {
                    device_id: device_id.clone(),
                    device_key: device.device_key,
                    tls_fingerprint: device.tls_fingerprint,
                    label: device.label.clone(),
                    kind: device.kind,
                    role: device.role,
                    enrolled_revision: device.enrolled,
                    removed_revision: device.removed,
                    may_return: device.may_return,
                    held: false,
                    encryption_key: device.encryption_key,
                })
                .collect(),
            discovery_key: self.discovery_key,
            previous_discovery_key: self.previous_discovery_key,
            key_epoch: self.key_epoch,
            recovery_encryption_key: self.recovery_encryption_key,
            pending_removal: self.pending_removal_devices().first().cloned(),
            server: self.server.clone(),
            closed_revision: self.closed,
            owner: self.owner,
        }
    }

    /// Every device the removal at the head names, all devices of a removed person included;
    /// empty when no removal is pending.
    pub(crate) fn pending_removal_devices(&self) -> &[String] {
        self.pending
            .as_ref()
            .and_then(|pending| pending.removal.as_ref())
            .map_or(&[], |removal| removal.device_ids.as_slice())
    }
}

/// Adds the key material `record`, the next entry of a chain, publishes to the chain's key
/// epochs: a key epoch entry opens one, and a device key entry's envelope joins the latest.
fn push_epoch_keys(key_epochs: &mut Vec<EpochKeys>, record: &AuthorizationRecord) {
    match (&record.proposal.proposal.entry, &record.sequencing) {
        (Entry::KeyEpoch(key_epoch), _) => key_epochs.push(EpochKeys {
            epoch: key_epoch.key_epoch,
            revision: record.revision,
            wrapped_previous: key_epoch.wrapped_previous.clone(),
            envelopes: key_epoch.envelopes.clone(),
        }),
        (
            Entry::DeviceKey(_),
            Sequencing::DeviceKey {
                envelope: Some(envelope),
            },
        ) => {
            if let Some(keys) = key_epochs.last_mut() {
                keys.envelopes.push(envelope.clone());
            }
        }
        _ => {}
    }
}

/// Refuses a grant that names `manage_space` without `manage_members`: changing the space
/// itself includes changing who is in it.
fn check_grant_shape(capabilities: Capabilities) -> Result<(), ProposalRejection> {
    let space = capabilities.bits() & Capabilities::MANAGE_SPACE.bits() != 0;
    let members = capabilities.bits() & Capabilities::MANAGE_MEMBERS.bits() != 0;
    if space && !members {
        return Err(ProposalRejection::Malformed);
    }
    Ok(())
}

/// Whether a signer holding `held` until `held_end` may make a grant of `capabilities` until
/// `expires_at_ms` with an entry that needs `required`: the signer holds `required`, the grant
/// is within the signer's own bits, unknown ones included, and ends no later than the signer's
/// access, and a grant of `manage_members` or `manage_space` needs the signer to hold
/// `manage_members`.
fn check_grant(
    held: Capabilities,
    held_end: Option<i64>,
    capabilities: Capabilities,
    expires_at_ms: Option<i64>,
    required: Capabilities,
) -> Result<(), ProposalRejection> {
    if !held.grants(required) {
        return Err(ProposalRejection::NotPermitted);
    }
    let management = Capabilities::MANAGE_MEMBERS.union(Capabilities::MANAGE_SPACE);
    if capabilities.bits() & management.bits() != 0 && !held.grants(Capabilities::MANAGE_MEMBERS) {
        return Err(ProposalRejection::NotPermitted);
    }
    if !capabilities.within(held) {
        return Err(ProposalRejection::AboveOwnAccess);
    }
    if let Some(end) = held_end
        && expires_at_ms.is_none_or(|expires| expires > end)
    {
        return Err(ProposalRejection::AboveOwnAccess);
    }
    Ok(())
}

fn kind_text(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::Desktop => "desktop",
        DeviceKind::Mobile => "mobile",
        DeviceKind::Server => "server",
    }
}

/// Verifies the proof a child anchor claim carries against `parent`, the state the anchor
/// sequences in, and returns the child anchor proposal to sequence. The claim and the proposal
/// share one space, charter, and author; the proof's charter is the one the member child bind
/// names; every record follows from that charter under the child's own rules; and the last one
/// is the handover the pointer names, to a device that the child and the parent hold with the
/// same key and that is live in the parent.
///
/// A log cut short at an older handover also follows from the charter, so the proof alone does
/// not tell who anchors the child now. The signer therefore has to be one that
/// [`AuthState::may_point_child`] names. A claim of another person who held the child in the
/// proof conflicts with the pointer and waits, because the holder's own claim or departure can
/// settle it. The proof is read here and kept nowhere, so the log never names the child's
/// people.
pub(crate) fn verify_child_anchor_claim<'a>(
    parent: &AuthState,
    claim: &'a SignedProposal,
) -> Result<&'a SignedProposal, ProposalRejection> {
    let Entry::ChildAnchorClaim(carried) = &claim.proposal.entry else {
        return Err(ProposalRejection::Malformed);
    };
    let anchor = carried.anchor.as_ref();
    let Entry::ChildAnchor(pointer) = &anchor.proposal.entry else {
        return Err(ProposalRejection::Malformed);
    };
    if claim.proposal.space != anchor.proposal.space
        || claim.proposal.charter != anchor.proposal.charter
        || claim.proposal.author != anchor.proposal.author
    {
        return Err(ProposalRejection::Malformed);
    }
    if anchor.proposal.space != parent.space || anchor.proposal.charter != parent.charter {
        return Err(ProposalRejection::WrongSpace);
    }
    let bind = parent
        .member_child_bind(&pointer.space)
        .ok_or(ProposalRejection::ChildNotBound)?;
    if bind.charter_digest != Some(carried.charter.hash())
        || carried.charter.charter.space != pointer.space
    {
        return Err(ProposalRejection::Malformed);
    }
    let mut child = AuthState::from_charter(&carried.charter, Arc::default());
    for record in &carried.records {
        child
            .check(record)
            .map_err(|_| ProposalRejection::NotPermitted)?;
        child.advance(record, record.hash());
    }
    let handover = carried.records.last().ok_or(ProposalRejection::Malformed)?;
    let Entry::Handover(moved) = &handover.proposal.proposal.entry else {
        return Err(ProposalRejection::NotPermitted);
    };
    if moved.new_anchor_device_id != pointer.device_id
        || handover.epoch != pointer.epoch
        || handover.hash() != pointer.handover_hash
    {
        return Err(ProposalRejection::NotPermitted);
    }
    let target = parent
        .member_device(&pointer.device_id)
        .ok_or(ProposalRejection::HandoverConflict)?;
    let held = child
        .devices
        .get(&pointer.device_id)
        .is_some_and(|device| device.device_key == target.device_key);
    if !held {
        return Err(ProposalRejection::NotOwnDevice);
    }
    let (signer_id, signer) = parent.signing_device(&anchor.proposal)?;
    if !parent.may_point_child(&pointer.space, signer_id, &pointer.device_id) {
        let held_child = child
            .owners
            .iter()
            .any(|(_, owner)| *owner == signer.person);
        return Err(if held_child {
            ProposalRejection::HandoverConflict
        } else {
            ProposalRejection::NotOwnDevice
        });
    }
    Ok(anchor)
}

/// The record of an authorization envelope.
pub(crate) fn record_of(bytes: &[u8]) -> Option<AuthorizationRecord> {
    let operation = Envelope::decode(bytes).ok()?.operation().ok()?;
    match operation.content {
        Content::Authorization(record) => Some(*record),
        _ => None,
    }
}

/// Whether the anchor device id `charter` names derives from the certificate it names.
pub(crate) fn names_derived_anchor(charter: &SignedCharter) -> bool {
    let charter = &charter.charter;
    device_id_matches(&charter.anchor_device_id, &charter.anchor_tls_fingerprint)
}

/// The stored charter of a space.
pub(crate) async fn load_charter(
    conn: &mut SqliteConnection,
    space: SpaceId,
) -> SyncResult<Option<SignedCharter>> {
    charter_bytes(conn, space)
        .await?
        .as_deref()
        .map(decode_charter)
        .transpose()
}

/// The stored encoding of the charter of `space`, `None` before one is installed.
pub(crate) async fn charter_bytes(
    conn: &mut SqliteConnection,
    space: SpaceId,
) -> SyncResult<Option<Vec<u8>>> {
    let bytes: Option<Option<Vec<u8>>> =
        sqlx::query_scalar("SELECT charter FROM sync_spaces WHERE space_id = ?")
            .bind(space.as_bytes().as_slice())
            .fetch_optional(&mut *conn)
            .await?;
    Ok(bytes.flatten())
}

/// The charter a stored encoding holds.
pub(crate) fn decode_charter(bytes: &[u8]) -> SyncResult<SignedCharter> {
    SignedCharter::decode(bytes).map_err(|_| corrupt("stored charter does not decode"))
}

/// Revision an operation's authorization revision must not exceed to be applied: the highest
/// revision any stored chain reaches, selected or not.
///
/// This guarantees that the receiver stored every entry the author had applied when it sealed
/// the operation, not that the selected chain covers them: a superseded chain can satisfy it.
/// Requiring the selected chain instead would leave an operation sealed against a superseded
/// entry waiting forever. Once a stored chain reaches the revision a fork froze its epoch at,
/// every revision is reachable, since the forked copies' later entries are kept nowhere.
pub(crate) async fn readiness_revision(
    conn: &mut SqliteConnection,
    space: SpaceId,
) -> SyncResult<u64> {
    let revision: Option<i64> =
        sqlx::query_scalar("SELECT reachable_revision FROM sync_spaces WHERE space_id = ?")
            .bind(space.as_bytes().as_slice())
            .fetch_optional(&mut *conn)
            .await?;
    revision.map_or(Ok(0), |revision| stored_u64(revision, "revision"))
}

/// Highest revision of the selected chain, 0 with only the charter or none.
pub(crate) async fn selected_revision(
    conn: &mut SqliteConnection,
    space: SpaceId,
) -> SyncResult<u64> {
    let revision: Option<i64> =
        sqlx::query_scalar("SELECT max(revision) FROM sync_auth_selected WHERE space_id = ?")
            .bind(space.as_bytes().as_slice())
            .fetch_one(&mut *conn)
            .await?;
    revision.map_or(Ok(0), |revision| stored_u64(revision, "revision"))
}

/// The revision `writer`'s next content operation is sealed against: the selected revision, but
/// never below what the writer's own stored operations were sealed against. A freeze or a
/// reselection can lower the selected revision under an anchor that already sequenced past it,
/// and fork evidence is provable only when no forked operation claims a revision below the
/// shared operation before it, so a writer's revisions never decrease.
pub(crate) async fn sealing_revision(
    conn: &mut SqliteConnection,
    space: SpaceId,
    writer: WriterId,
) -> SyncResult<u64> {
    let selected = selected_revision(conn, space).await?;
    let own: Option<i64> = sqlx::query_scalar(
        "SELECT max(authorization_revision) FROM sync_ops WHERE space_id = ? AND writer_id = ?",
    )
    .bind(space.as_bytes().as_slice())
    .bind(writer.as_bytes().as_slice())
    .fetch_one(&mut *conn)
    .await?;
    let own = own.map_or(Ok(0), |revision| {
        stored_u64(revision, "authorization revision")
    })?;
    Ok(selected.max(own))
}

/// Whether a writer of `carrier_device` may carry `record`: only writers of the device the record
/// names as anchor carry entries, and only well-formed ones.
pub(crate) fn carries(carrier_device: &str, record: &AuthorizationRecord) -> bool {
    carrier_device == record.anchor_device_id && record.validate().is_ok()
}

/// Selects the chain and writes what it derives: the selected flags, `sync_devices` with the
/// devices held for data, the reachable revision, the anchor, and the writer state of removed devices. Writers of a removed
/// device become revoked at the cutoff the removal lists, or 0 when it lists none, and every
/// writer of a removed device, retired and forked ones included, gets that cutoff as its removal
/// cutoff; revoked writers of a device that is no longer removed become active again. Retired
/// and forked writers keep their state, and writers of devices the chain does not enroll are left
/// as they are. Anchor marks are cleared when the anchor changes, since they confirm what the
/// previous anchor stored.
pub(crate) async fn rederive(
    conn: &mut SqliteConnection,
    space: SpaceId,
) -> SyncResult<Option<Selection>> {
    let Some(selection) = select(conn, space).await? else {
        return Ok(None);
    };
    let previous_anchor: Option<String> =
        sqlx::query_scalar("SELECT anchor_device_id FROM sync_spaces WHERE space_id = ?")
            .bind(space.as_bytes().as_slice())
            .fetch_one(&mut *conn)
            .await?;
    if previous_anchor.as_deref() != Some(selection.anchor()) {
        sqlx::query("DELETE FROM sync_anchor_marks WHERE space_id = ?")
            .bind(space.as_bytes().as_slice())
            .execute(&mut *conn)
            .await?;
    }
    // A membership entry the selection left behind gives way to the bind's again, which is a
    // member list of its own for every space such an entry follows.
    let changed = selection.state.membership_change;
    sqlx::query(
        "UPDATE sync_spaces SET reachable_revision = ?1, anchor_device_id = ?2,
            membership = CASE
                WHEN ?3 IS NOT NULL THEN ?3
                WHEN membership_revision IS NOT NULL THEN 'explicit'
                ELSE membership END,
            membership_revision = ?4
         WHERE space_id = ?5",
    )
    .bind(seq_i64(selection.reachable)?)
    .bind(selection.anchor())
    .bind(changed.map(|(membership, _)| membership.as_str()))
    .bind(changed.map(|(_, revision)| seq_i64(revision)).transpose()?)
    .bind(space.as_bytes().as_slice())
    .execute(&mut *conn)
    .await?;
    sqlx::query("DELETE FROM sync_auth_selected WHERE space_id = ?")
        .bind(space.as_bytes().as_slice())
        .execute(&mut *conn)
        .await?;
    for entry in &selection.path {
        sqlx::query(
            "INSERT INTO sync_auth_selected
                 (space_id, revision, epoch, entry_hash, proposal_hash, envelope_hash)
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(space.as_bytes().as_slice())
        .bind(seq_i64(entry.revision)?)
        .bind(i64::from(entry.epoch))
        .bind(entry.entry_hash.as_slice())
        .bind(entry.proposal_hash.as_slice())
        .bind(entry.envelope_hash.as_slice())
        .execute(&mut *conn)
        .await?;
    }
    if let Some(charter) = load_charter(conn, space).await? {
        records::walked(conn, space, &charter.hash()).await?;
    }
    sqlx::query("DELETE FROM sync_narrowing_cutoffs WHERE space_id = ?")
        .bind(space.as_bytes().as_slice())
        .execute(&mut *conn)
        .await?;
    sqlx::query("DELETE FROM sync_devices WHERE space_id = ?")
        .bind(space.as_bytes().as_slice())
        .execute(&mut *conn)
        .await?;
    for (device_id, device) in &selection.state.devices {
        let (role, admin_key) = match device.role {
            DeviceRole::Member => ("member", None),
            DeviceRole::Admin(key) => ("admin", Some(key.as_bytes().to_vec())),
        };
        sqlx::query(
            "INSERT INTO sync_devices
                (space_id, device_id, device_key, tls_fingerprint, label, kind, role, admin_key,
                 enrolled_revision, removed_revision, held, person_key, floor_revision)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(space.as_bytes().as_slice())
        .bind(device_id.as_str())
        .bind(device.device_key.as_bytes().as_slice())
        .bind(device.tls_fingerprint.as_slice())
        .bind(device.label.as_deref())
        .bind(kind_text(device.kind))
        .bind(role)
        .bind(admin_key)
        .bind(seq_i64(device.enrolled)?)
        .bind(device.removed.map(seq_i64).transpose()?)
        .bind(i64::from(selection.held.contains(device_id)))
        .bind(device.person.as_bytes().as_slice())
        .bind(seq_i64(device.writer_floor(None))?)
        .execute(&mut *conn)
        .await?;
        for (writer, narrowed) in &device.narrowed {
            sqlx::query(
                "INSERT INTO sync_narrowing_cutoffs
                    (space_id, device_id, writer_id, revision, cutoff_seq, floor_revision)
                 VALUES (?, ?, ?, ?, ?, ?)",
            )
            .bind(space.as_bytes().as_slice())
            .bind(device_id.as_str())
            .bind(writer.as_bytes().as_slice())
            .bind(seq_i64(narrowed.revision)?)
            .bind(seq_i64(narrowed.cutoff)?)
            .bind(seq_i64(narrowed.floor)?)
            .execute(&mut *conn)
            .await?;
        }
    }
    write_people(conn, space, &selection.state).await?;
    write_closure(conn, space, &selection.state).await?;
    crate::bind::write_binds(conn, space, &selection.state).await?;
    write_space_keys(conn, space, &selection).await?;
    for writer in log::writers(conn, space).await? {
        // A device the selected chain does not name has no cut, so its writer is active as a
        // replica storing it fresh holds it, and the unnamed-writer bound applies.
        let cut = match selection.state.devices.get(&writer.device_id) {
            Some(device) => {
                let narrowed = device.narrowed.get(&writer.id).copied();
                let floor = device.writer_floor(narrowed);
                let below = below_floor(conn, space, writer.id, floor).await?;
                device.cut(writer.id, narrowed, below)
            }
            None => None,
        };
        let cut = log::run_aligned(conn, space, writer.id, cut, None).await?;
        log::settle_state(conn, space, &writer, cut).await?;
    }
    Ok(Some(selection))
}

/// The cut of the first operation of `writer` that changes rows and claims a revision older
/// than `floor`: it ends the writer just before that operation, with the floor's revision. An
/// operation held for a newer format or manifest is never cut, as this build cannot read the
/// revision it claims.
async fn below_floor(
    conn: &mut SqliteConnection,
    space: SpaceId,
    writer: WriterId,
    floor: u64,
) -> SyncResult<Option<log::Cut>> {
    if floor == 0 {
        return Ok(None);
    }
    let first: Option<i64> = sqlx::query_scalar(
        "SELECT min(seq) FROM sync_ops
         WHERE space_id = ? AND writer_id = ? AND kind = ? AND authorization_revision < ?
            AND NOT (state = 'held' AND hold_reason IN ('newer_format', 'newer_manifest'))",
    )
    .bind(space.as_bytes().as_slice())
    .bind(writer.as_bytes().as_slice())
    .bind(i64::from(
        ganbaru_sync_contracts::OperationKind::Changes.as_u8(),
    ))
    .bind(seq_i64(floor)?)
    .fetch_one(&mut *conn)
    .await?;
    first
        .map(|seq| {
            Ok(log::Cut {
                seq: stored_u64(seq, "operation sequence")?.saturating_sub(1),
                revision: floor,
            })
        })
        .transpose()
}

impl DeviceState {
    /// The floor of a writer of the device that `narrowed` names, or of one no narrowing names
    /// when `None`: the revision no operation of it that changes rows may claim to be older
    /// than, see [`DeviceState::floor`].
    fn writer_floor(&self, narrowed: Option<Narrowed>) -> u64 {
        narrowed.map_or(self.floor, |narrowed| narrowed.floor)
    }

    /// Where the selected chain ends `writer` of the device, see [`log::Cut`]: the lowest of the
    /// removal's cutoff, 0 when the removal does not name it, the first narrowing's that named
    /// it, and `below`, the cut of its first operation below its floor.
    fn cut(
        &self,
        writer: WriterId,
        narrowed: Option<Narrowed>,
        below: Option<log::Cut>,
    ) -> Option<log::Cut> {
        let removal = self.removed.map(|revision| log::Cut {
            seq: self.cutoffs.get(&writer).copied().unwrap_or(0),
            revision,
        });
        let narrowing = narrowed.map(|narrowed| log::Cut {
            seq: narrowed.cutoff,
            revision: narrowed.revision,
        });
        [removal, narrowing, below].into_iter().flatten().min()
    }
}

/// Rewrites `sync_space_closures` of `space` from `state`, so a closure a later selection drops
/// reopens the space.
async fn write_closure(
    conn: &mut SqliteConnection,
    space: SpaceId,
    state: &AuthState,
) -> SyncResult<()> {
    sqlx::query("DELETE FROM sync_space_closures WHERE space_id = ?")
        .bind(space.as_bytes().as_slice())
        .execute(&mut *conn)
        .await?;
    if let Some(revision) = state.closed {
        sqlx::query("INSERT INTO sync_space_closures (space_id, revision) VALUES (?, ?)")
            .bind(space.as_bytes().as_slice())
            .bind(seq_i64(revision)?)
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}

/// Rewrites `sync_people` and `sync_person_access` from `state`: the owner, then every other
/// person with their grants, and the effective capabilities and membership from each revision that
/// changed them.
async fn write_people(
    conn: &mut SqliteConnection,
    space: SpaceId,
    state: &AuthState,
) -> SyncResult<()> {
    sqlx::query("DELETE FROM sync_people WHERE space_id = ?")
        .bind(space.as_bytes().as_slice())
        .execute(&mut *conn)
        .await?;
    sqlx::query("DELETE FROM sync_space_owners WHERE space_id = ?")
        .bind(space.as_bytes().as_slice())
        .execute(&mut *conn)
        .await?;
    if !state.people.contains_key(&state.owner) {
        sqlx::query(
            "INSERT INTO sync_people (space_id, person_key, is_owner, admitted_revision)
             VALUES (?, ?, 1, 0)",
        )
        .bind(space.as_bytes().as_slice())
        .bind(state.owner.as_bytes().as_slice())
        .execute(&mut *conn)
        .await?;
    }
    for (revision, owner) in state.owners.iter() {
        sqlx::query(
            "INSERT INTO sync_space_owners (space_id, revision, person_key) VALUES (?, ?, ?)",
        )
        .bind(space.as_bytes().as_slice())
        .bind(seq_i64(*revision)?)
        .bind(owner.as_bytes().as_slice())
        .execute(&mut *conn)
        .await?;
    }
    // An owner a transfer named keeps the history of what they held before it, which judges
    // their operations sealed under an earlier revision.
    for (person, held) in state.people.iter() {
        let bits = |grant: Option<Grant>| grant.map(|grant| i64::from(grant.capabilities.bits()));
        let ends = |grant: Option<Grant>| grant.and_then(|grant| grant.expires_at_ms);
        sqlx::query(
            "INSERT INTO sync_people
                (space_id, person_key, is_owner, direct_capabilities, direct_expires_at_ms,
                 inherited_capabilities, inherited_expires_at_ms, admitted_revision,
                 removed_revision)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(space.as_bytes().as_slice())
        .bind(person.as_bytes().as_slice())
        .bind(i64::from(*person == state.owner))
        .bind(bits(held.direct))
        .bind(ends(held.direct))
        .bind(bits(held.inherited))
        .bind(ends(held.inherited))
        .bind(seq_i64(held.admitted)?)
        .bind(held.removed.map(seq_i64).transpose()?)
        .execute(&mut *conn)
        .await?;
        for (revision, capabilities, member) in &held.history {
            sqlx::query(
                "INSERT INTO sync_person_access
                    (space_id, person_key, revision, capabilities, member)
                 VALUES (?, ?, ?, ?, ?)",
            )
            .bind(space.as_bytes().as_slice())
            .bind(person.as_bytes().as_slice())
            .bind(seq_i64(*revision)?)
            .bind(i64::from(capabilities.bits()))
            .bind(i64::from(*member))
            .execute(&mut *conn)
            .await?;
        }
    }
    Ok(())
}

/// One `sync_space_keys` row: epoch, wrapped previous key, own envelope, and sequenced revision.
type SpaceKeyRow = (i64, Option<Vec<u8>>, Option<Vec<u8>>, i64);

/// Rewrites `sync_space_keys` from the key epochs of `selection`: each epoch's chain link and
/// the latest envelope to the encryption key the local device published, so a reselection drops
/// what a superseded chain sealed. Rows that already match are left alone, so a pass that reads
/// the keys of an unchanged log writes nothing and its commit does not wake the sync service.
pub(crate) async fn write_space_keys(
    conn: &mut SqliteConnection,
    space: SpaceId,
    selection: &Selection,
) -> SyncResult<()> {
    let own_key = exclusion::local_device(conn, space)
        .await?
        .and_then(|device_id| selection.state.devices.get(&device_id)?.encryption_key)
        .map(|key| key.key_id());
    let mut wanted: Vec<SpaceKeyRow> = selection
        .key_epochs
        .iter()
        .map(|keys| {
            let own_envelope = own_key.and_then(|id| {
                keys.envelopes
                    .iter()
                    .rev()
                    .find(|envelope| envelope.recipient == id)
            });
            Ok((
                i64::from(keys.epoch),
                keys.wrapped_previous
                    .as_ref()
                    .map(|link| link.to_bytes().to_vec()),
                own_envelope.map(|envelope| envelope.to_bytes().to_vec()),
                seq_i64(keys.revision)?,
            ))
        })
        .collect::<SyncResult<_>>()?;
    wanted.sort_by_key(|row| row.0);
    let stored: Vec<SpaceKeyRow> = sqlx::query_as(
        "SELECT epoch, wrapped_previous, own_envelope, sequenced_revision
         FROM sync_space_keys WHERE space_id = ? ORDER BY epoch",
    )
    .bind(space.as_bytes().as_slice())
    .fetch_all(&mut *conn)
    .await?;
    if stored == wanted {
        return Ok(());
    }
    sqlx::query("DELETE FROM sync_space_keys WHERE space_id = ?")
        .bind(space.as_bytes().as_slice())
        .execute(&mut *conn)
        .await?;
    for (epoch, wrapped_previous, own_envelope, revision) in wanted {
        sqlx::query(
            "INSERT INTO sync_space_keys
                 (space_id, epoch, wrapped_previous, own_envelope, sequenced_revision)
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(space.as_bytes().as_slice())
        .bind(epoch)
        .bind(wrapped_previous)
        .bind(own_envelope)
        .bind(revision)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// The key epochs `sync_space_keys` holds for the local device, in epoch order.
async fn stored_space_keys(
    conn: &mut SqliteConnection,
    space: SpaceId,
) -> SyncResult<Vec<StoredSpaceKey>> {
    let rows: Vec<SpaceKeyRow> = sqlx::query_as(
        "SELECT epoch, wrapped_previous, own_envelope, sequenced_revision
         FROM sync_space_keys WHERE space_id = ? ORDER BY epoch",
    )
    .bind(space.as_bytes().as_slice())
    .fetch_all(&mut *conn)
    .await?;
    rows.into_iter()
        .map(|(epoch, wrapped_previous, own_envelope, revision)| {
            Ok(StoredSpaceKey {
                epoch: u32::try_from(epoch).map_err(|_| corrupt("stored key epoch is invalid"))?,
                wrapped_previous: wrapped_previous
                    .map(|bytes| {
                        ChainLink::from_slice(&bytes)
                            .ok_or_else(|| corrupt("stored key chain link does not decode"))
                    })
                    .transpose()?,
                own_envelope: own_envelope
                    .map(|bytes| {
                        KeyEnvelope::from_slice(&bytes)
                            .ok_or_else(|| corrupt("stored key envelope does not decode"))
                    })
                    .transpose()?,
                sequenced_revision: stored_u64(revision, "key epoch revision")?,
            })
        })
        .collect()
}

/// How the selected chain knows the device a genesis names.
pub(crate) enum Enrollment {
    /// The device is enrolled with this key and not removed.
    Enrolled,
    /// The device is enrolled with another key.
    WrongKey,
    /// The device was removed; the key is the one it was enrolled with.
    Removed,
    /// The space has no charter, or the device is not enrolled.
    Absent,
}

/// Whether `device_id` is enrolled with `device_key` and not removed.
pub(crate) async fn enrollment(
    conn: &mut SqliteConnection,
    space: SpaceId,
    device_id: &str,
    device_key: &DevicePublicKey,
) -> SyncResult<Enrollment> {
    let row: Option<(Vec<u8>, Option<i64>)> = sqlx::query_as(
        "SELECT device_key, removed_revision FROM sync_devices
         WHERE space_id = ? AND device_id = ?",
    )
    .bind(space.as_bytes().as_slice())
    .bind(device_id)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(match row {
        None => Enrollment::Absent,
        Some((key, Some(_))) if key == device_key.as_bytes() => Enrollment::Removed,
        Some((key, None)) if key == device_key.as_bytes() => Enrollment::Enrolled,
        Some(_) => Enrollment::WrongKey,
    })
}

/// The cutoff the selected removal of `device_id` lists for `writer`, 0 when it names none.
pub(crate) async fn removal_cutoff(
    conn: &mut SqliteConnection,
    space: SpaceId,
    device_id: &str,
    writer: WriterId,
) -> SyncResult<Seq> {
    let envelope: Option<Vec<u8>> = sqlx::query_scalar(
        "SELECT r.envelope
         FROM sync_devices d
         JOIN sync_auth_selected s
            ON s.space_id = d.space_id AND s.revision = d.removed_revision
         JOIN sync_auth_envelopes r
            ON r.space_id = s.space_id AND r.role = 'record' AND r.envelope_hash = s.envelope_hash
         WHERE d.space_id = ? AND d.device_id = ?
         LIMIT 1",
    )
    .bind(space.as_bytes().as_slice())
    .bind(device_id)
    .fetch_optional(&mut *conn)
    .await?;
    let cutoff = envelope
        .as_deref()
        .and_then(record_of)
        .and_then(|record| {
            record.sequencing.removal().and_then(|(cutoffs, _)| {
                cutoffs
                    .iter()
                    .find(|(named, _)| *named == writer)
                    .map(|(_, seq)| *seq)
            })
        })
        .unwrap_or(0);
    Ok(cutoff)
}

/// Where the selected chain ends `writer` of `device_id` for a genesis stored now: the lowest of
/// the removal's cutoff and the cutoff of the first narrowing that named the writer. A genesis
/// changes no rows, so a floor cuts only at later operations.
pub(crate) async fn genesis_cut(
    conn: &mut SqliteConnection,
    space: SpaceId,
    device_id: &str,
    writer: WriterId,
) -> SyncResult<Option<log::Cut>> {
    let removed: Option<Option<i64>> = sqlx::query_scalar(
        "SELECT removed_revision FROM sync_devices WHERE space_id = ? AND device_id = ?",
    )
    .bind(space.as_bytes().as_slice())
    .bind(device_id)
    .fetch_optional(&mut *conn)
    .await?;
    let removal = match removed.flatten() {
        Some(revision) => Some(log::Cut {
            seq: removal_cutoff(conn, space, device_id, writer).await?,
            revision: stored_u64(revision, "removal revision")?,
        }),
        None => None,
    };
    let narrowed: Option<(i64, i64)> = sqlx::query_as(
        "SELECT revision, cutoff_seq FROM sync_narrowing_cutoffs
         WHERE space_id = ? AND device_id = ? AND writer_id = ?",
    )
    .bind(space.as_bytes().as_slice())
    .bind(device_id)
    .bind(writer.as_bytes().as_slice())
    .fetch_optional(&mut *conn)
    .await?;
    let narrowing = narrowed
        .map(|(revision, cutoff)| {
            Ok::<_, SyncError>(log::Cut {
                seq: stored_u64(cutoff, "narrowing cutoff")?,
                revision: stored_u64(revision, "narrowing revision")?,
            })
        })
        .transpose()?;
    Ok([removal, narrowing].into_iter().flatten().min())
}

/// The floor of `writer` of `device_id` the selected chain derives: no operation of it that
/// changes rows may claim an older revision. `None` when the chain does not name the device; 0
/// for the owner's devices.
pub(crate) async fn writer_floor(
    conn: &mut SqliteConnection,
    space: SpaceId,
    device_id: &str,
    writer: WriterId,
) -> SyncResult<Option<u64>> {
    let floor: Option<i64> = sqlx::query_scalar(
        "SELECT coalesce(
            (SELECT n.floor_revision FROM sync_narrowing_cutoffs n
             WHERE n.space_id = d.space_id AND n.device_id = d.device_id AND n.writer_id = ?3),
            d.floor_revision)
         FROM sync_devices d WHERE d.space_id = ?1 AND d.device_id = ?2",
    )
    .bind(space.as_bytes().as_slice())
    .bind(device_id)
    .bind(writer.as_bytes().as_slice())
    .fetch_optional(&mut *conn)
    .await?;
    floor
        .map(|floor| stored_u64(floor, "writer floor"))
        .transpose()
}

/// Fails with [`SyncError::ResetRequired`] when the space holds a writer certificate in a format
/// this build cannot read.
pub(crate) async fn refuse_unreadable_writers(
    conn: &mut SqliteConnection,
    space: SpaceId,
) -> SyncResult<()> {
    let certificates: Vec<Vec<u8>> =
        sqlx::query_scalar("SELECT certificate FROM sync_writers WHERE space_id = ?")
            .bind(space.as_bytes().as_slice())
            .fetch_all(&mut *conn)
            .await?;
    if certificates
        .iter()
        .any(|bytes| ganbaru_sync_contracts::SignedCertificate::decode(bytes).is_err())
    {
        return Err(SyncError::ResetRequired(
            "a writer certificate uses a retired format",
        ));
    }
    Ok(())
}
