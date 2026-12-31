//! The engine entry points of the authorization log: installing the charter, reading the
//! selected state, and the anchor sequencing proposals, handovers, and the key epochs that
//! removals and recovery changes wait for.

use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync_contracts::bounds::DISCOVERY_KEY_BYTES;
use ganbaru_sync_contracts::{
    AdminPublicKey, AuthorizationRecord, Capabilities, ChainLink, DeviceCertificate, Digest32,
    Entry, KeyEnvelope, KeyEpoch, PersonAccess, PersonAdmit, PersonRemoval, PersonRemove, Proposal,
    ProposalRejection, ScopeKind, Seq, Sequencing, SignedCharter, SignedProposal, SpaceId,
    SpaceKey, SpaceKind, SpaceMembership, SpaceParent, VersionVector, WriterId,
    sign_device_proposal,
};
use sqlx::{Connection, SqliteConnection};
use std::collections::BTreeMap;

use crate::apply::{self, Constrained};
use crate::error::{SyncError, SyncResult, corrupt, failpoint};
use crate::log::{self, stored_u64};
use crate::merge::Batch;
use crate::seal::{SealReport, SealSlot};
use crate::{Engine, LocalWriter, SpaceContext, SpaceKeyHolder, exclusion, local, sql};

#[cfg(doc)]
use super::ContestAction;
use super::selection::{
    ChildAnchorProof, child_anchor_proof, handover_point, kit_point, select_for_sequencing,
};
use super::{
    AuthState, AuthorizationView, ChannelAdmins, ContestEntry, EpochKeys, HandoverPoint,
    OWNER_CAPABILITIES, PRIVATE_AUTHORITY, PersonAccessView, Signer, StoredSpaceKey,
    UnenrolledDeadline, load_charter, names_derived_anchor, rederive, refuse_unreadable_writers,
    select, stored_space_keys, write_space_keys,
};

/// Person entries one [`Engine::mirror_inherited`] pass sequences into an inheriting child.
pub const MAX_MIRRORED_PER_PASS: usize = 32;

/// Where one [`Engine::stop_sharing`] step left the space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopSharing {
    /// People remain, or a removal waits for its key epoch, so a later step continues.
    Removing,
    /// Nobody holds a grant of the space itself other than its owner.
    Stopped,
}

/// Opens the key of `state`'s key epoch with `holder` from any envelope of that epoch in
/// `key_epochs`, the chain `state` heads: `None` before the first key epoch, and
/// [`ProposalRejection::KeyUnavailable`] when the holder opens none, as for an anchor that a
/// handover or the kit made before its own envelope reached it and that holds no recovery key.
fn open_current(
    state: &AuthState,
    key_epochs: &[EpochKeys],
    holder: Option<&dyn SpaceKeyHolder>,
) -> Result<Option<SpaceKey>, ProposalRejection> {
    if state.key_epoch == 0 {
        return Ok(None);
    }
    let holder = holder.ok_or(ProposalRejection::KeyUnavailable)?;
    key_epochs
        .iter()
        .rev()
        .find(|keys| keys.epoch == state.key_epoch)
        .and_then(|keys| {
            keys.envelopes
                .iter()
                .find_map(|envelope| holder.open(&state.space, state.key_epoch, envelope))
        })
        .map(Some)
        .ok_or(ProposalRejection::KeyUnavailable)
}

/// The key epoch entry that completes the rotation `state` waits for, sealed by the anchor
/// with a fresh space key: one envelope to each of [`AuthState::rotation_recipients`], the
/// previous key `current` wrapped under the new one, and the new relay access key. Refuses with
/// [`ProposalRejection::KeyUnavailable`] unless the holder is the anchor's device and holds the
/// encryption key the anchor published, so the anchor can always open what it seals, and
/// unless it opened the current key, so the new epoch never breaks the chain.
fn rotation_record(
    state: &AuthState,
    current: Option<&SpaceKey>,
    holder: Option<&dyn SpaceKeyHolder>,
    now_ms: u64,
) -> SyncResult<Result<(AuthorizationRecord, SpaceKey), ProposalRejection>> {
    let Some(pending) = &state.pending else {
        return Err(corrupt("a key epoch was sealed without a pending rotation"));
    };
    let Some(holder) = holder else {
        return Ok(Err(ProposalRejection::KeyUnavailable));
    };
    let device_key = holder.device_key().public_key();
    let held = state
        .devices
        .get(&state.anchor_device_id)
        .is_some_and(|anchor| {
            anchor.device_key == device_key
                && anchor.encryption_key == Some(holder.encryption_key())
        });
    if !held || (state.key_epoch > 0) != current.is_some() {
        return Ok(Err(ProposalRejection::KeyUnavailable));
    }
    let Some(epoch) = state.key_epoch.checked_add(1) else {
        return Ok(Err(ProposalRejection::Malformed));
    };
    let next = SpaceKey::generate(epoch).map_err(SyncError::Crypto)?;
    let wrapped_previous = current
        .map(|previous| ChainLink::seal(&state.space, &next, previous))
        .transpose()
        .map_err(SyncError::Crypto)?;
    let envelopes = state
        .rotation_recipients(pending)
        .values()
        .map(|recipient| KeyEnvelope::seal(&state.space, &next, recipient))
        .collect::<Result<Vec<_>, _>>()
        .map_err(SyncError::Crypto)?;
    let relay_access_key = next
        .relay_access_public_key(&state.space)
        .map_err(SyncError::Crypto)?;
    let proposal = Proposal {
        space: state.space,
        charter: state.charter,
        author: AdminPublicKey::from_bytes(*device_key.as_bytes()),
        created_at_ms: i64::try_from(now_ms).unwrap_or(i64::MAX),
        entry: Entry::KeyEpoch(KeyEpoch {
            key_epoch: epoch,
            wrapped_previous,
            envelopes,
            relay_access_key,
        }),
    };
    let signed = sign_device_proposal(&proposal, holder.device_key())
        .map_err(|error| corrupt(format!("key epoch does not sign: {error}")))?;
    let record = AuthorizationRecord {
        epoch: state.epoch,
        revision: state.revision + 1,
        previous_entry_hash: state.entry_hash,
        anchor_device_id: state.anchor_device_id.clone(),
        proposal: signed,
        sequencing: Sequencing::Empty,
    };
    Ok(Ok((record, next)))
}

/// Appends the key epoch that the last of `records`, which `state` admits as its parent, makes
/// pending, so the removal or recovery change and its key epoch seal as consecutive revisions
/// in one transaction. `current` is a key epoch already opened or sealed for `state`.
pub(super) fn follow_with_rotation(
    state: &AuthState,
    records: &mut Vec<AuthorizationRecord>,
    key_epochs: &[EpochKeys],
    current: Option<SpaceKey>,
    holder: Option<&dyn SpaceKeyHolder>,
    now_ms: u64,
) -> SyncResult<Result<(), ProposalRejection>> {
    let Some(last) = records.last() else {
        return Ok(Ok(()));
    };
    let mut next = state.clone();
    next.advance(last, last.hash());
    if next.pending.is_none() {
        return Ok(Ok(()));
    }
    let current = match current {
        Some(key) => Some(key),
        None => match open_current(&next, key_epochs, holder) {
            Ok(key) => key,
            Err(rejection) => return Ok(Err(rejection)),
        },
    };
    let (rotation, _) = match rotation_record(&next, current.as_ref(), holder, now_ms)? {
        Ok(sealed) => sealed,
        Err(rejection) => return Ok(Err(rejection)),
    };
    if let Err(rejection) = next.check(&rotation) {
        return Ok(Err(rejection));
    }
    records.push(rotation);
    Ok(Ok(()))
}

/// The revision at which the selected chain holds a proposal.
async fn selected_proposal_revision(
    conn: &mut SqliteConnection,
    space: SpaceId,
    proposal_hash: &Digest32,
) -> SyncResult<Option<u64>> {
    let revision: Option<i64> = sqlx::query_scalar(
        "SELECT revision FROM sync_auth_selected WHERE space_id = ? AND proposal_hash = ?",
    )
    .bind(space.as_bytes().as_slice())
    .bind(proposal_hash.as_slice())
    .fetch_optional(&mut *conn)
    .await?;
    revision
        .map(|revision| stored_u64(revision, "revision"))
        .transpose()
}

async fn selected_proposal_position(
    conn: &mut SqliteConnection,
    space: SpaceId,
    proposal_hash: &Digest32,
) -> SyncResult<Option<(u32, u64)>> {
    let row: Option<(i64, i64)> = sqlx::query_as(
        "SELECT epoch, revision FROM sync_auth_selected WHERE space_id = ? AND proposal_hash = ?",
    )
    .bind(space.as_bytes().as_slice())
    .bind(proposal_hash.as_slice())
    .fetch_optional(&mut *conn)
    .await?;
    row.map(|(epoch, revision)| {
        let epoch =
            u32::try_from(epoch).map_err(|_| corrupt("authorization epoch is out of range"))?;
        Ok((epoch, stored_u64(revision, "revision")?))
    })
    .transpose()
}

/// Records `charter` as revision 0 of the log of `space`, which holds no charter yet, and
/// derives the state it founds. The caller has verified the charter and decided to trust it.
pub(crate) async fn record_charter(
    conn: &mut SqliteConnection,
    space: SpaceId,
    charter: &SignedCharter,
) -> SyncResult<()> {
    sqlx::query("UPDATE sync_spaces SET charter = ? WHERE space_id = ?")
        .bind(charter.encode())
        .bind(space.as_bytes().as_slice())
        .execute(&mut *conn)
        .await?;
    refuse_unreadable_writers(conn, space).await?;
    rederive(conn, space).await?;
    Ok(())
}

impl Engine {
    /// Installs the space charter, revision 0 of the authorization log, after verifying it with
    /// the context's person key. Installing the same charter again does nothing; a different one
    /// is refused, as is one whose anchor device id does not derive from its certificate. A
    /// shared space charter installs only when its parent's log binds its digest, because the
    /// space id leaves out the anchor admin key: any holder of the person key can sign another
    /// charter with the same id, and only the bind tells the founded one apart.
    pub async fn install_charter(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
        charter: &SignedCharter,
    ) -> SyncResult<()> {
        if charter.charter.space != ctx.space
            || charter.verify(&ctx.person_key).is_err()
            || !names_derived_anchor(charter)
        {
            return Err(SyncError::InvalidCharter);
        }
        let mut tx = conn.begin().await?;
        log::ensure_space(&mut tx, ctx.space).await?;
        match load_charter(&mut tx, ctx.space).await? {
            Some(existing) if existing == *charter => return Ok(()),
            Some(_) => return Err(SyncError::InvalidCharter),
            None => {}
        }
        if let SpaceKind::Shared { parent, .. } = &charter.charter.kind
            && !local::bound_charter_digests(&mut tx, *parent, ctx.space)
                .await?
                .contains(&charter.hash())
        {
            return Err(SyncError::InvalidCharter);
        }
        record_charter(&mut tx, ctx.space, charter).await?;
        tx.commit().await?;
        Ok(())
    }

    /// The installed charter of the space.
    pub async fn charter(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
    ) -> SyncResult<Option<SignedCharter>> {
        log::ensure_space(conn, ctx.space).await?;
        load_charter(conn, ctx.space).await
    }

    /// The selected authorization state, or `None` without a charter.
    pub async fn authorization(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
    ) -> SyncResult<Option<AuthorizationView>> {
        log::ensure_space(conn, ctx.space).await?;
        Ok(select(conn, ctx.space)
            .await?
            .map(|selection| selection.view()))
    }

    /// The space parent link the selected chain sequenced, which makes a top-level shared space
    /// a child of another; `None` without one or without a charter. Only a sequenced entry sets
    /// it, so a proposal still in an outbox, or one the anchor refused, leaves it unset.
    pub async fn space_parent(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
    ) -> SyncResult<Option<SpaceParent>> {
        log::ensure_space(conn, ctx.space).await?;
        Ok(select(conn, ctx.space)
            .await?
            .and_then(|selection| selection.state.parent_link().cloned()))
    }

    /// The admins of a Chat channel space and who takes its anchor once its owner left the
    /// parent, as the selected chains leave them; `None` without a charter or for any other
    /// space.
    pub async fn channel_admins(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
    ) -> SyncResult<Option<ChannelAdmins>> {
        log::ensure_space(conn, ctx.space).await?;
        let Some(selection) = select(conn, ctx.space).await? else {
            return Ok(None);
        };
        let parent = match effective_parent(conn, ctx.space).await? {
            Some(parent) => select(conn, parent).await?,
            None => None,
        };
        Ok(selection
            .state
            .channel_admins(parent.as_ref().map(|parent| &parent.state)))
    }

    /// What `person` holds in the space and which of their devices are enrolled, as the
    /// selected chain leaves it, or `None` without a charter.
    pub async fn person_access(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
        person: &PersonPublicKey,
    ) -> SyncResult<Option<PersonAccessView>> {
        log::ensure_space(conn, ctx.space).await?;
        Ok(select(conn, ctx.space)
            .await?
            .map(|selection| selection.state.person_access(person)))
    }

    /// The person whose certificate enrolled the live device `device_id` at the selected head;
    /// `None` without a charter, for an unknown or removed device, or for one a pending removal
    /// names. The relay path uses it to address the parent's anchor and to recognize its
    /// answers.
    pub async fn device_person(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
        device_id: &str,
    ) -> SyncResult<Option<PersonPublicKey>> {
        log::ensure_space(conn, ctx.space).await?;
        Ok(select(conn, ctx.space).await?.and_then(|selection| {
            selection
                .state
                .enrolled_device(device_id)
                .map(|(_, person)| person)
        }))
    }

    /// Every device the removal at the selected head names, which leave once the anchor's key
    /// epoch follows it: one for a device removal, every device of the person for a person
    /// removal. Empty without a pending removal or a charter.
    pub async fn pending_removal_devices(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
    ) -> SyncResult<Vec<String>> {
        log::ensure_space(conn, ctx.space).await?;
        Ok(select(conn, ctx.space)
            .await?
            .map(|selection| selection.state.pending_removal_devices().to_vec())
            .unwrap_or_default())
    }

    /// The key epochs of the selected chain for the local device, in epoch order, after
    /// rebuilding `sync_space_keys` from the stored record set, so a snapshot copy, which
    /// carries none, gets them back at service start. The service opens the newest envelope it
    /// holds and walks the chain links back from it.
    pub async fn space_keys(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
    ) -> SyncResult<Vec<StoredSpaceKey>> {
        let mut tx = conn.begin().await?;
        log::ensure_space(&mut tx, ctx.space).await?;
        if let Some(selection) = select(&mut tx, ctx.space).await? {
            write_space_keys(&mut tx, ctx.space, &selection).await?;
        }
        let keys = stored_space_keys(&mut tx, ctx.space).await?;
        tx.commit().await?;
        Ok(keys)
    }

    /// The revision at which the selected chain holds the proposal with `proposal_hash`, if it
    /// does. An outbox drops a proposal once its own replica holds it.
    pub async fn proposal_revision(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
        proposal_hash: &Digest32,
    ) -> SyncResult<Option<u64>> {
        log::ensure_space(conn, ctx.space).await?;
        selected_proposal_revision(conn, ctx.space, proposal_hash).await
    }

    /// The epoch and revision at which the selected chain holds the proposal with
    /// `proposal_hash`, if it does. An outbox keeps a held proposal until a later epoch kept it,
    /// because a handover from an earlier revision would supersede it.
    pub async fn proposal_position(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
        proposal_hash: &Digest32,
    ) -> SyncResult<Option<(u32, u64)>> {
        log::ensure_space(conn, ctx.space).await?;
        selected_proposal_position(conn, ctx.space, proposal_hash).await
    }

    /// Fails with [`SyncError::ResetRequired`] when the space holds a writer certificate in a
    /// format this build cannot read.
    pub async fn refuse_unreadable_writers(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
    ) -> SyncResult<()> {
        log::ensure_space(conn, ctx.space).await?;
        refuse_unreadable_writers(conn, ctx.space).await
    }

    /// Orders an admin-signed proposal as the next revision and seals it in the local writer's
    /// chain. The local device must be the anchor of the selected chain. Returns the revision, or
    /// why the proposal was rejected; a proposal already in the selected chain returns its
    /// revision without sealing again. A removal takes `discovery_key` as the rotated key.
    ///
    /// This sequences `enroll`, `remove`, `set_role`, and `resolve_late`; handovers go through
    /// [`Self::seal_handover`] and unknown kinds are rejected as unsupported.
    pub async fn sequence_proposal(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
        proposal: &SignedProposal,
        discovery_key: [u8; DISCOVERY_KEY_BYTES],
        writer: &mut LocalWriter<'_>,
        now_ms: u64,
    ) -> SyncResult<Result<u64, ProposalRejection>> {
        self.sequence_proposal_covering(
            conn,
            ctx,
            proposal,
            discovery_key,
            &VersionVector::new(),
            writer,
            now_ms,
        )
        .await
    }

    /// [`Self::sequence_proposal`] on an anchor that may store less than other replicas, such
    /// as an enrolled anchor that quarantined a device: a removal's cutoff of each writer is at
    /// least what `covered` holds, the stored vector the coordinator last reported, so
    /// operations the coordinator and members already applied do not become late changes.
    #[allow(clippy::too_many_arguments)]
    pub async fn sequence_proposal_covering(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
        proposal: &SignedProposal,
        discovery_key: [u8; DISCOVERY_KEY_BYTES],
        covered: &VersionVector,
        writer: &mut LocalWriter<'_>,
        now_ms: u64,
    ) -> SyncResult<Result<u64, ProposalRejection>> {
        self.sequence(
            conn,
            ctx,
            proposal,
            Ordering::Anchor {
                discovery_key,
                covered,
                inherited: false,
            },
            writer,
            now_ms,
        )
        .await
    }

    /// Seals the key epoch the selected head waits for when the local writer is its anchor, as
    /// after a handover that continued past a removal or recovery change. Sequencing seals it
    /// too before the next proposal; this seals it without one. Returns its revision, `None`
    /// when no rotation is pending, or why the anchor cannot seal it, such as
    /// [`ProposalRejection::KeyUnavailable`] while it opens no envelope of the current epoch.
    pub async fn complete_rotation(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
        writer: &mut LocalWriter<'_>,
        now_ms: u64,
    ) -> SyncResult<Result<Option<u64>, ProposalRejection>> {
        let mut tx = conn.begin().await?;
        log::ensure_space(&mut tx, ctx.space).await?;
        let Some(selection) = select(&mut tx, ctx.space).await? else {
            return Err(SyncError::ResetRequired("the space has no charter"));
        };
        let state = &selection.state;
        if state.pending.is_none() {
            return Ok(Ok(None));
        }
        if writer.certificate.certificate.device_id != state.anchor_device_id {
            return Ok(Err(ProposalRejection::NotAnchor));
        }
        if selection.handed_over {
            return Ok(Err(ProposalRejection::HandoverConflict));
        }
        let current = match open_current(state, &selection.key_epochs, writer.keys) {
            Ok(key) => key,
            Err(rejection) => return Ok(Err(rejection)),
        };
        let (record, _) = match rotation_record(state, current.as_ref(), writer.keys, now_ms)? {
            Ok(sealed) => sealed,
            Err(rejection) => return Ok(Err(rejection)),
        };
        if let Err(rejection) = state.check(&record) {
            return Ok(Err(rejection));
        }
        let revision = record.revision;
        self.seal_records(&mut tx, ctx, state.charter, vec![record], writer, now_ms)
            .await?;
        failpoint!("complete_rotation.before_commit");
        sql::set_applying(&mut tx, false).await?;
        tx.commit().await?;
        Ok(Ok(Some(revision)))
    }

    /// The live devices in this shared space, other than its anchor, that the selected
    /// log of the parent space removed; empty for a personal space or while the parent is not
    /// held here. The anchor removes each with an admin removal entry, the only way an owner's
    /// device leaves, so a device removed from the parent, the owner's or a member's that
    /// enrolled through it, leaves the child too. A space adopted into another through a space
    /// parent entry follows both parents, the one its charter names and the one the entry
    /// names, since a member's device enrolls in it through the latter; the latter never removes
    /// a device of a person holding a direct grant here, see [`AuthState::removed_in_link`].
    pub async fn removed_in_parent(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
    ) -> SyncResult<Vec<String>> {
        log::ensure_space(conn, ctx.space).await?;
        let Some(charter) = load_charter(conn, ctx.space).await? else {
            return Ok(Vec::new());
        };
        let SpaceKind::Shared { parent, .. } = charter.charter.kind else {
            return Ok(Vec::new());
        };
        let Some(child) = select(conn, ctx.space).await? else {
            return Ok(Vec::new());
        };
        let mut removed = std::collections::BTreeSet::new();
        if let Some(parent) = select(conn, parent).await? {
            removed.extend(child.state.removed_in(&parent.state));
        }
        if let Some(link) = child.state.parent_link()
            && link.parent != parent
            && let Some(project) = select(conn, link.parent).await?
        {
            removed.extend(child.state.removed_in_link(&project.state));
        }
        Ok(removed.into_iter().collect())
    }

    /// The parents whose removal of `device_id` ends its place in this shared space: the one
    /// its charter names, and the project a space parent entry adopted the space into unless the
    /// device belongs to a person holding a direct grant here, whose own entry admitted them
    /// before the project did. A device the space never enrolled answers to both. Empty for a
    /// personal space or without a charter.
    pub async fn parents_of_device(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
        device_id: &str,
    ) -> SyncResult<Vec<SpaceId>> {
        log::ensure_space(conn, ctx.space).await?;
        let Some(charter) = load_charter(conn, ctx.space).await? else {
            return Ok(Vec::new());
        };
        let SpaceKind::Shared { parent, .. } = charter.charter.kind else {
            return Ok(Vec::new());
        };
        let mut parents = vec![parent];
        if let Some(child) = select(conn, ctx.space).await?
            && let Some(link) = child.state.parent_link()
            && link.parent != parent
            && !child
                .state
                .person_of_device(device_id)
                .is_some_and(|person| child.state.holds_direct_grant(&person))
        {
            parents.push(link.parent);
        }
        Ok(parents)
    }

    /// Mirrors the members of the parent space into this inheriting child space, on its anchor:
    /// each person live in the parent, its owner with every capability, holds an inherited grant
    /// here of what they hold there, with no end date of its own, and an inherited grant of a
    /// person the parent no longer names, or of a child the parent no longer binds with
    /// inherited membership, is removed. A space parent entry names the parent in place of the
    /// charter's and its bind, inheriting exactly when it says so and while the parent passes
    /// the checks the anchor makes before it sequences one, which a parent that changed hands
    /// or closed no longer passes. A Chat channel bound with its own member list inherits while
    /// its latest space membership entry says so, and then nobody inherits [`PRIVATE_AUTHORITY`].
    /// The child's owner is never mirrored. Each change is a person entry the anchor's device
    /// signs and sequences; a removal that ends a membership takes the next of
    /// `discovery_keys`. One pass sequences at most [`MAX_MIRRORED_PER_PASS`] entries, removals
    /// first, so a large parent never holds the anchor's write transaction for long; a pass that
    /// returns that many revisions leaves more for the next one. Returns the revisions sequenced,
    /// none when the space is closed or not an inheriting child or nothing changed, or why the
    /// anchor cannot sequence them.
    pub async fn mirror_inherited(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
        writer: &mut LocalWriter<'_>,
        now_ms: u64,
        discovery_keys: &mut (dyn FnMut() -> [u8; DISCOVERY_KEY_BYTES] + Send),
    ) -> SyncResult<Result<Vec<u64>, ProposalRejection>> {
        log::ensure_space(conn, ctx.space).await?;
        let Some(charter) = load_charter(conn, ctx.space).await? else {
            return Err(SyncError::ResetRequired("the space has no charter"));
        };
        let SpaceKind::Shared { parent, .. } = charter.charter.kind else {
            return Ok(Ok(Vec::new()));
        };
        let Some(child) = select(conn, ctx.space).await? else {
            return Err(SyncError::ResetRequired("the space has no charter"));
        };
        if child.state.closed().is_some() {
            return Ok(Ok(Vec::new()));
        }
        if writer.certificate.certificate.device_id != child.state.anchor_device_id {
            return Ok(Err(ProposalRejection::NotAnchor));
        }
        // A space parent entry replaces the charter's parent and its bind: the child inherits
        // exactly when the entry says so, and only while the parent passes what the anchor
        // checks before it sequences one, as followers cannot check it and an anchor that
        // sequenced it may have been hostile, or the parent may have changed hands or closed.
        let source = match child.state.parent_link().cloned() {
            Some(link) => (link.membership == SpaceMembership::Inherit
                && parent_refusal(conn, ctx.space, &child.state, &link)
                    .await?
                    .is_none())
            .then_some(link.parent),
            None => Some(parent),
        };
        let linked = child.state.parent_link().is_some();
        let mut desired = BTreeMap::new();
        if let Some(source) = source
            && let Some(parent) = select(conn, source).await?
            && let Some(bound) = if linked {
                Some(SpaceMembership::Inherit)
            } else {
                parent.state.bound_membership(ctx.space, &charter.hash())
            }
            && child.state.membership_change().unwrap_or(bound) == SpaceMembership::Inherit
        {
            // The people a channel kept to itself run it after it opens too, so nobody holds
            // authority over it through the parent.
            let withheld = match bound {
                SpaceMembership::Explicit => PRIVATE_AUTHORITY,
                SpaceMembership::Inherit => Capabilities::NONE,
            };
            desired.insert(*parent.state.owner(), OWNER_CAPABILITIES.without(withheld));
            for (person, held) in parent.state.people() {
                if held.live() {
                    desired.insert(*person, held.capabilities().without(withheld));
                }
            }
        }
        desired.remove(child.state.owner());
        // Removals go first, so a pass the bound cuts short still takes access away before it
        // adds any.
        let mut entries = Vec::new();
        for (person, held) in child.state.people() {
            if held.inherited.is_some() && !desired.contains_key(person) {
                entries.push(Entry::PersonRemove(PersonRemove {
                    person_key: *person,
                }));
            }
        }
        for (person, capabilities) in &desired {
            let current = child
                .state
                .people()
                .get(person)
                .and_then(|held| held.inherited);
            match current {
                None => entries.push(Entry::PersonAdmit(PersonAdmit {
                    person_key: *person,
                    capabilities: *capabilities,
                    expires_at_ms: None,
                })),
                Some(grant)
                    if grant.capabilities != *capabilities || grant.expires_at_ms.is_some() =>
                {
                    entries.push(Entry::PersonAccess(PersonAccess {
                        person_key: *person,
                        capabilities: *capabilities,
                        expires_at_ms: None,
                    }));
                }
                Some(_) => {}
            }
        }
        entries.truncate(MAX_MIRRORED_PER_PASS);
        let charter = child.state.charter;
        self.sequence_own(
            conn,
            ctx,
            charter,
            entries,
            true,
            writer,
            now_ms,
            discovery_keys,
        )
        .await
    }

    /// Ends the direct grants whose end date `now_ms` reached, on the anchor of the space: each
    /// becomes a direct person removal the anchor's device signs and sequences, and one that
    /// ends a membership takes the next of `discovery_keys`. Only the anchor reads the clock
    /// here; every replica reads only the removal in the log, so a replica whose clock is wrong
    /// changes nothing. Returns the revisions sequenced, or why the anchor cannot sequence them.
    pub async fn end_expired(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
        writer: &mut LocalWriter<'_>,
        now_ms: u64,
        discovery_keys: &mut (dyn FnMut() -> [u8; DISCOVERY_KEY_BYTES] + Send),
    ) -> SyncResult<Result<Vec<u64>, ProposalRejection>> {
        log::ensure_space(conn, ctx.space).await?;
        let Some(selection) = select(conn, ctx.space).await? else {
            return Err(SyncError::ResetRequired("the space has no charter"));
        };
        if selection.state.closed().is_some() {
            return Ok(Ok(Vec::new()));
        }
        if writer.certificate.certificate.device_id != selection.state.anchor_device_id {
            return Ok(Err(ProposalRejection::NotAnchor));
        }
        let now = i64::try_from(now_ms).unwrap_or(i64::MAX);
        let entries = selection
            .state
            .people()
            .iter()
            .filter(|(_, held)| {
                held.direct
                    .and_then(|grant| grant.expires_at_ms)
                    .is_some_and(|expires| expires <= now)
            })
            .map(|(person, _)| {
                Entry::PersonRemove(PersonRemove {
                    person_key: *person,
                })
            })
            .collect();
        let charter = selection.state.charter;
        self.sequence_own(
            conn,
            ctx,
            charter,
            entries,
            false,
            writer,
            now_ms,
            discovery_keys,
        )
        .await
    }

    /// Ends the direct grants of the people the parent of this shared space removed, on the
    /// anchor of the space: each becomes a direct person removal the anchor's device signs and
    /// sequences, which also removes every device of the person, and one that ends a membership
    /// takes the next of `discovery_keys`. A restricted child keeps its own member list, so
    /// without this a person removed from the parent and admitted to it again would find their
    /// grant in the child waiting. Returns the revisions sequenced, none for a personal space,
    /// a closed space, or while the parent is not held here, or why the anchor cannot sequence
    /// them.
    pub async fn end_parent_removed(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
        writer: &mut LocalWriter<'_>,
        now_ms: u64,
        discovery_keys: &mut (dyn FnMut() -> [u8; DISCOVERY_KEY_BYTES] + Send),
    ) -> SyncResult<Result<Vec<u64>, ProposalRejection>> {
        log::ensure_space(conn, ctx.space).await?;
        let Some(charter) = load_charter(conn, ctx.space).await? else {
            return Err(SyncError::ResetRequired("the space has no charter"));
        };
        let SpaceKind::Shared { parent, .. } = charter.charter.kind else {
            return Ok(Ok(Vec::new()));
        };
        let (Some(child), Some(parent)) =
            (select(conn, ctx.space).await?, select(conn, parent).await?)
        else {
            return Ok(Ok(Vec::new()));
        };
        if child.state.closed().is_some() {
            return Ok(Ok(Vec::new()));
        }
        if writer.certificate.certificate.device_id != child.state.anchor_device_id {
            return Ok(Err(ProposalRejection::NotAnchor));
        }
        let entries = child
            .state
            .removed_people_in(&parent.state)
            .into_iter()
            .map(|person_key| Entry::PersonRemove(PersonRemove { person_key }))
            .collect();
        let charter = child.state.charter;
        self.sequence_own(
            conn,
            ctx,
            charter,
            entries,
            false,
            writer,
            now_ms,
            discovery_keys,
        )
        .await
    }

    /// Narrows the direct grants of an explicit Chat channel or conversation child of a shared
    /// space to what each person still holds in the parent, on the anchor of the child: a person
    /// whose parent grant lost capabilities or gained an earlier end gets a direct access change
    /// the anchor's device signs and sequences, holding the capabilities of both grants and the
    /// earlier end. A private channel or direct conversation admits a project member with no
    /// more than they hold in the project, so a project that narrows or ends that access reaches
    /// the child too. A restricted page or folder, where the owner may raise a person above the
    /// project, keeps its direct grants. The change never widens a grant, and it is derived from
    /// the charter and the two selected logs alone, so every anchor reaches the same entries.
    /// The parent's owner, a person the parent no longer names with a grant (whose removal
    /// [`Self::end_parent_removed`] sequences), and a space that inherits or that a space parent
    /// entry adopted, whose direct grants stand on their own, are left as they are. Returns the
    /// revisions sequenced, none for a personal space, another root kind, a closed space, or
    /// while the parent or its bind of this space is not held here, or why the anchor cannot
    /// sequence them.
    pub async fn narrow_to_parent(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
        writer: &mut LocalWriter<'_>,
        now_ms: u64,
        discovery_keys: &mut (dyn FnMut() -> [u8; DISCOVERY_KEY_BYTES] + Send),
    ) -> SyncResult<Result<Vec<u64>, ProposalRejection>> {
        log::ensure_space(conn, ctx.space).await?;
        let Some(charter) = load_charter(conn, ctx.space).await? else {
            return Err(SyncError::ResetRequired("the space has no charter"));
        };
        let SpaceKind::Shared { parent, root } = &charter.charter.kind else {
            return Ok(Ok(Vec::new()));
        };
        if !matches!(
            root.kind,
            ScopeKind::ChatChannel | ScopeKind::ChatConversation
        ) {
            return Ok(Ok(Vec::new()));
        }
        let (Some(child), Some(parent)) =
            (select(conn, ctx.space).await?, select(conn, *parent).await?)
        else {
            return Ok(Ok(Vec::new()));
        };
        if child.state.closed().is_some() {
            return Ok(Ok(Vec::new()));
        }
        if writer.certificate.certificate.device_id != child.state.anchor_device_id {
            return Ok(Err(ProposalRejection::NotAnchor));
        }
        let digest = charter.hash();
        let explicit = child.state.parent_link().is_none()
            && parent.state.binds().values().any(|bind| {
                bind.space == ctx.space
                    && bind.membership == Some(SpaceMembership::Explicit)
                    && bind.charter_digest == Some(digest)
            });
        if !explicit {
            return Ok(Ok(Vec::new()));
        }
        let entries = child
            .state
            .narrowed_to(&parent.state)
            .into_iter()
            .map(|(person_key, grant)| {
                Entry::PersonAccess(PersonAccess {
                    person_key,
                    capabilities: grant.capabilities,
                    expires_at_ms: grant.expires_at_ms,
                })
            })
            .take(MAX_MIRRORED_PER_PASS)
            .collect();
        let charter = child.state.charter;
        self.sequence_own(
            conn,
            ctx,
            charter,
            entries,
            false,
            writer,
            now_ms,
            discovery_keys,
        )
        .await
    }

    /// Removes the people admitted directly who enrolled no device by their deadline, on the
    /// anchor of the space. Each live person `deadlines` names becomes a direct person removal
    /// the anchor's device signs and sequences when `now_ms` reached the deadline, the direct
    /// grant still comes from the admission the deadline names, and no device of the person was
    /// enrolled since that admission; one that ends a membership takes the next of
    /// `discovery_keys`. The deadlines come from the anchor's own records of what it issued,
    /// and only the anchor reads the clock, as for [`Self::end_expired`]. A person who enrolled
    /// a device under the admission stays even after removing it, as does a person with only an
    /// inherited grant or one admitted again, whose earlier deadline no longer applies. Returns
    /// the revisions sequenced, or why the anchor cannot sequence them.
    pub async fn end_unenrolled(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
        writer: &mut LocalWriter<'_>,
        now_ms: u64,
        deadlines: &BTreeMap<PersonPublicKey, UnenrolledDeadline>,
        discovery_keys: &mut (dyn FnMut() -> [u8; DISCOVERY_KEY_BYTES] + Send),
    ) -> SyncResult<Result<Vec<u64>, ProposalRejection>> {
        log::ensure_space(conn, ctx.space).await?;
        let Some(selection) = select(conn, ctx.space).await? else {
            return Err(SyncError::ResetRequired("the space has no charter"));
        };
        let state = &selection.state;
        if state.closed().is_some() {
            return Ok(Ok(Vec::new()));
        }
        if writer.certificate.certificate.device_id != state.anchor_device_id {
            return Ok(Err(ProposalRejection::NotAnchor));
        }
        let now = i64::try_from(now_ms).unwrap_or(i64::MAX);
        let entries = deadlines
            .iter()
            .filter(|(person, deadline)| {
                deadline.deadline_ms <= now
                    && state.people().get(*person).is_some_and(|held| {
                        held.direct.is_some()
                            && held.direct_admitted == Some(deadline.admitted_revision)
                            && held
                                .last_device_enrolled
                                .is_none_or(|enrolled| enrolled < deadline.admitted_revision)
                    })
                    && state.person_access(person).devices.is_empty()
            })
            .take(MAX_MIRRORED_PER_PASS)
            .map(|(person, _)| {
                Entry::PersonRemove(PersonRemove {
                    person_key: *person,
                })
            })
            .collect();
        let charter = state.charter;
        self.sequence_own(
            conn,
            ctx,
            charter,
            entries,
            false,
            writer,
            now_ms,
            discovery_keys,
        )
        .await
    }

    /// Stops sharing the space, on its anchor: removes every person the space itself admitted,
    /// other than the owner. A space with no open parent it inherits from keeps nobody else; an
    /// inheriting child keeps the people its parent gives it, whom the mirror removes once the
    /// parent stops sharing too. A removal that waits for a key epoch ends the step with
    /// [`StopSharing::Removing`]; the anchor seals the key epoch and calls again, so each call is
    /// bounded and a later one resumes where the log stands. The space stays open with its rows and
    /// its owner, so the owner's devices keep syncing it and sharing it again is one admission. A
    /// closed space has already stopped.
    pub async fn stop_sharing(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
        writer: &mut LocalWriter<'_>,
        now_ms: u64,
        discovery_keys: &mut (dyn FnMut() -> [u8; DISCOVERY_KEY_BYTES] + Send),
    ) -> SyncResult<Result<StopSharing, ProposalRejection>> {
        log::ensure_space(conn, ctx.space).await?;
        for _ in 0..=MAX_MIRRORED_PER_PASS {
            let Some(selection) = select(conn, ctx.space).await? else {
                return Err(SyncError::ResetRequired("the space has no charter"));
            };
            let state = &selection.state;
            if state.closed().is_some() {
                return Ok(Ok(StopSharing::Stopped));
            }
            if writer.certificate.certificate.device_id != state.anchor_device_id {
                return Ok(Err(ProposalRejection::NotAnchor));
            }
            if state.pending.is_some() {
                return Ok(Ok(StopSharing::Removing));
            }
            let Some(person) = state
                .others()
                .into_iter()
                .find_map(|(person, inherited)| (!inherited).then_some(person))
            else {
                return Ok(Ok(StopSharing::Stopped));
            };
            let charter = state.charter;
            if let Err(rejection) = self
                .sequence_own(
                    conn,
                    ctx,
                    charter,
                    vec![Entry::PersonRemove(PersonRemove { person_key: person })],
                    false,
                    writer,
                    now_ms,
                    discovery_keys,
                )
                .await?
            {
                return Ok(Err(rejection));
            }
        }
        Ok(Ok(StopSharing::Removing))
    }

    /// Signs each of `entries` with the local anchor's device key and sequences it in order,
    /// as inherited entries when `inherited`. Stops at the first rejection.
    #[allow(clippy::too_many_arguments)]
    async fn sequence_own(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
        charter: Digest32,
        entries: Vec<Entry>,
        inherited: bool,
        writer: &mut LocalWriter<'_>,
        now_ms: u64,
        discovery_keys: &mut (dyn FnMut() -> [u8; DISCOVERY_KEY_BYTES] + Send),
    ) -> SyncResult<Result<Vec<u64>, ProposalRejection>> {
        let mut revisions = Vec::new();
        for entry in entries {
            let Some(holder) = writer.keys else {
                return Ok(Err(ProposalRejection::KeyUnavailable));
            };
            let device_key = holder.device_key();
            let proposal = Proposal {
                space: ctx.space,
                charter,
                author: AdminPublicKey::from_bytes(*device_key.public_key().as_bytes()),
                created_at_ms: i64::try_from(now_ms).unwrap_or(i64::MAX),
                entry,
            };
            let signed = sign_device_proposal(&proposal, device_key)
                .map_err(|error| corrupt(format!("person entry does not sign: {error}")))?;
            let ordering = Ordering::Anchor {
                discovery_key: discovery_keys(),
                covered: &VersionVector::new(),
                inherited,
            };
            match self
                .sequence(conn, ctx, &signed, ordering, writer, now_ms)
                .await?
            {
                Ok(revision) => revisions.push(revision),
                Err(rejection) => return Ok(Err(rejection)),
            }
        }
        Ok(Ok(revisions))
    }

    /// Where a handover that `signer` signs for the desktop `target` continues from: the
    /// selected head when `signer` is its kit key and `target` a live desktop there, or, while
    /// the head's instance is frozen, the best such entry on a branch past the freeze, so a kit
    /// can recover from a stolen anchor that removed its target; else the selected head. `None`
    /// without a charter.
    pub async fn handover_point(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
        signer: &AdminPublicKey,
        target: &str,
    ) -> SyncResult<Option<HandoverPoint>> {
        log::ensure_space(conn, ctx.space).await?;
        handover_point(conn, ctx.space, signer, target).await
    }

    /// The proof that the selected epoch of the member child space `ctx` hands its anchor to
    /// the device it names, which a claim carries to the parent's anchor, see
    /// [`ChildAnchorProof`]. `None` while the founding device anchors the child.
    pub async fn child_anchor_proof(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
    ) -> SyncResult<Option<ChildAnchorProof>> {
        log::ensure_space(conn, ctx.space).await?;
        child_anchor_proof(conn, ctx.space).await
    }

    /// Whether the selected log of the parent space `ctx` lets the device `signer` point the
    /// member child space `child` at the device `target`: a live device of the person it names
    /// as the child's holder, or the target itself once that person left the parent.
    pub async fn may_point_child(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
        child: &SpaceId,
        signer: &str,
        target: &str,
    ) -> SyncResult<bool> {
        log::ensure_space(conn, ctx.space).await?;
        Ok(select(conn, ctx.space)
            .await?
            .is_some_and(|selection| selection.state.may_point_child(child, signer, target)))
    }

    /// The space the space `ctx` follows: the parent its space parent entry names, else the
    /// parent this replica recorded for it; `None` for the personal space.
    pub async fn parent_of(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
    ) -> SyncResult<Option<SpaceId>> {
        log::ensure_space(conn, ctx.space).await?;
        effective_parent(conn, ctx.space).await
    }

    /// The kit point at `entry` for a handover the kit key `signer` signs for the desktop
    /// `target`, when `entry` is one of the kit points, see [`ContestAction::UseKit`]. `None`
    /// without a charter or when `entry` is not a kit point.
    pub async fn kit_handover_point(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
        signer: &AdminPublicKey,
        target: &str,
        entry: &ContestEntry,
    ) -> SyncResult<Option<HandoverPoint>> {
        log::ensure_space(conn, ctx.space).await?;
        Ok(
            kit_point(conn, ctx.space, signer, target, entry.revision, &entry.hash)
                .await?
                .map(|state| HandoverPoint::of(&state, true)),
        )
    }

    /// Seals an admin-signed handover as the first entry of the epoch it opens, in the local
    /// writer's chain. The local device must be the handover's new anchor and the selected head
    /// the revision the handover continues from, or, for the kit key, one of its kit points,
    /// see [`Self::handover_point`]; `old_anchor_vector` is the old anchor's stored vector when
    /// known. A frozen epoch does not stop a handover, but a target refuses a take out of an
    /// instance that another handover already leaves. Returns the revision, or why the handover
    /// was rejected; one already in the selected chain returns its revision without sealing
    /// again.
    pub async fn seal_handover(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
        proposal: &SignedProposal,
        old_anchor_vector: Option<VersionVector>,
        writer: &mut LocalWriter<'_>,
        now_ms: u64,
    ) -> SyncResult<Result<u64, ProposalRejection>> {
        self.sequence(
            conn,
            ctx,
            proposal,
            Ordering::Handover { old_anchor_vector },
            writer,
            now_ms,
        )
        .await
    }

    async fn sequence(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
        proposal: &SignedProposal,
        ordering: Ordering<'_>,
        writer: &mut LocalWriter<'_>,
        now_ms: u64,
    ) -> SyncResult<Result<u64, ProposalRejection>> {
        // A claim is sequenced as the child anchor it carries, once its proof verifies.
        let claim = proposal.proposal.entry.claimed().map(|_| proposal);
        let proposal = proposal.sequenced();
        let mut tx = conn.begin().await?;
        log::ensure_space(&mut tx, ctx.space).await?;
        if let Some(revision) =
            selected_proposal_revision(&mut tx, ctx.space, &proposal.hash()).await?
        {
            return Ok(Ok(revision));
        }
        let anchor_ordering = matches!(ordering, Ordering::Anchor { .. });
        let Some((selection, reversed)) =
            select_for_sequencing(&mut tx, ctx.space, anchor_ordering.then_some(proposal)).await?
        else {
            return Err(SyncError::ResetRequired("the space has no charter"));
        };
        let handed_over = selection.handed_over;
        let key_epochs = selection.key_epochs;
        let mut state = selection.state;
        let holder = writer.keys;
        let local_device = &writer.certificate.certificate.device_id;
        // Replaying one entry of a stored branch that lost must not restore what a later entry
        // of that branch reversed, whether or not the reversal reached this chain.
        if anchor_ordering && *local_device == state.anchor_device_id && !handed_over && reversed {
            return Ok(Err(ProposalRejection::Malformed));
        }
        // Records sealed before the proposal's: the key epoch a handover left pending.
        let mut records = Vec::new();
        // The key of the current key epoch, once opened or sealed here.
        let mut current: Option<SpaceKey> = None;
        if anchor_ordering && *local_device == state.anchor_device_id && !handed_over {
            if matches!(proposal.proposal.entry, Entry::KeyEpoch(_)) {
                return Ok(Err(ProposalRejection::AnchorOnly));
            }
            // The anchor's own device key goes first, and the key epoch follows it.
            if state.pending.is_some() && !state.admits_while_pending(&proposal.proposal.entry) {
                let opened = match open_current(&state, &key_epochs, holder) {
                    Ok(key) => key,
                    Err(rejection) => return Ok(Err(rejection)),
                };
                let (rotation, next) =
                    match rotation_record(&state, opened.as_ref(), holder, now_ms)? {
                        Ok(sealed) => sealed,
                        Err(rejection) => return Ok(Err(rejection)),
                    };
                if let Err(rejection) = state.check(&rotation) {
                    return Ok(Err(rejection));
                }
                state.advance(&rotation, rotation.hash());
                records.push(rotation);
                current = Some(next);
            }
        }
        let record = match (ordering, &proposal.proposal.entry) {
            (Ordering::Anchor { .. }, _) if *local_device != state.anchor_device_id => {
                return Ok(Err(ProposalRejection::NotAnchor));
            }
            // An anchor that stores a handover out of its instance stops sequencing there.
            (Ordering::Anchor { .. }, _) if handed_over => {
                return Ok(Err(ProposalRejection::HandoverConflict));
            }
            (
                Ordering::Anchor {
                    discovery_key,
                    covered,
                    inherited,
                },
                entry,
            ) => {
                let sequencing = match entry {
                    Entry::Enroll(_)
                    | Entry::SetRole(_)
                    | Entry::ResolveLate(_)
                    | Entry::Yield(_) => Sequencing::Empty,
                    Entry::Remove(remove) => {
                        let Some(cutoffs) = removal_cutoffs(
                            &mut tx,
                            ctx.space,
                            &remove.device_id,
                            state.catch_up.as_deref(),
                            covered,
                        )
                        .await?
                        else {
                            return Ok(Err(ProposalRejection::CatchingUp));
                        };
                        Sequencing::Removal {
                            cutoffs,
                            discovery_key,
                        }
                    }
                    Entry::RecoveryKey(_) | Entry::ServerConfig(_) => Sequencing::Empty,
                    Entry::ChildSpace(_) | Entry::MemberChild(_) | Entry::ScopeBind(_) => {
                        let founder = match entry {
                            Entry::MemberChild(_) => match state.bind_founder(&proposal.proposal) {
                                Some(founder) => Some(founder.person),
                                None => return Ok(Err(ProposalRejection::UnknownDevice)),
                            },
                            _ => None,
                        };
                        if let Some(rejection) =
                            crate::bind::refusal(self, &mut tx, ctx.space, entry, founder.as_ref())
                                .await?
                        {
                            return Ok(Err(rejection));
                        }
                        Sequencing::Bind {
                            cutoffs: bind_cutoffs(&mut tx, ctx.space).await?,
                        }
                    }
                    // The anchor seals the current key to a device's new encryption key.
                    Entry::DeviceKey(device_key) => {
                        if current.is_none() {
                            current = match open_current(&state, &key_epochs, holder) {
                                Ok(key) => key,
                                Err(rejection) => return Ok(Err(rejection)),
                            };
                        }
                        let envelope = current
                            .as_ref()
                            .map(|key| {
                                KeyEnvelope::seal(&state.space, key, &device_key.encryption_key)
                            })
                            .transpose()
                            .map_err(SyncError::Crypto)?;
                        Sequencing::DeviceKey { envelope }
                    }
                    Entry::KeyEpoch(_) => return Ok(Err(ProposalRejection::AnchorOnly)),
                    Entry::PersonDevice(device) => {
                        let certificate = &device.certificate.certificate;
                        if let Err(rejection) =
                            parent_vouches(&mut tx, ctx.space, &state, certificate).await?
                        {
                            return Ok(Err(rejection));
                        }
                        Sequencing::Empty
                    }
                    Entry::PersonAdmit(_) | Entry::PersonAccess(_) => {
                        let narrowing = match narrowing_of(
                            &mut tx, ctx.space, &state, entry, inherited, covered,
                        )
                        .await?
                        {
                            Ok(narrowing) => narrowing,
                            Err(rejection) => return Ok(Err(rejection)),
                        };
                        Sequencing::Person {
                            inherited,
                            removal: None,
                            narrowing,
                        }
                    }
                    // Removing a grant ends the membership only when the other one is absent;
                    // then every live device of the person leaves with it.
                    Entry::PersonRemove(remove) => {
                        let remains = state
                            .people()
                            .get(&remove.person_key)
                            .is_some_and(|person| person.grant(!inherited).is_some());
                        // Removing one grant while the other remains narrows to that one.
                        let (removal, narrowing) = if remains {
                            let narrowing = match narrowing_of(
                                &mut tx, ctx.space, &state, entry, inherited, covered,
                            )
                            .await?
                            {
                                Ok(narrowing) => narrowing,
                                Err(rejection) => return Ok(Err(rejection)),
                            };
                            (None, narrowing)
                        } else {
                            let devices = state.live_devices_of(&remove.person_key);
                            let removal = person_removal(
                                &mut tx,
                                ctx.space,
                                &devices,
                                state.catch_up.as_deref(),
                                covered,
                                discovery_key,
                            )
                            .await?;
                            let Some(removal) = removal else {
                                return Ok(Err(ProposalRejection::CatchingUp));
                            };
                            (Some(removal), None)
                        };
                        Sequencing::Person {
                            inherited,
                            removal,
                            narrowing,
                        }
                    }
                    Entry::PersonDeviceRemove(remove) => {
                        let removal = person_removal(
                            &mut tx,
                            ctx.space,
                            std::slice::from_ref(&remove.device_id),
                            state.catch_up.as_deref(),
                            covered,
                            discovery_key,
                        )
                        .await?;
                        let Some(removal) = removal else {
                            return Ok(Err(ProposalRejection::CatchingUp));
                        };
                        Sequencing::Person {
                            inherited,
                            removal: Some(removal),
                            narrowing: None,
                        }
                    }
                    Entry::SpaceClose => Sequencing::Empty,
                    Entry::ChildAnchor(_) => {
                        let Some(claim) = claim else {
                            return Ok(Err(ProposalRejection::NotPermitted));
                        };
                        if let Err(rejection) =
                            crate::authorization::verify_child_anchor_claim(&state, claim)
                        {
                            return Ok(Err(rejection));
                        }
                        Sequencing::Empty
                    }
                    Entry::ChildAnchorClaim(_) => return Ok(Err(ProposalRejection::Malformed)),
                    Entry::SpaceParent(link) => {
                        if let Some(rejection) =
                            parent_refusal(&mut tx, ctx.space, &state, link).await?
                        {
                            return Ok(Err(rejection));
                        }
                        Sequencing::Empty
                    }
                    Entry::SpaceMembership(_) => {
                        if let Some(rejection) =
                            membership_refusal(&mut tx, ctx.space, &state, &proposal.proposal)
                                .await?
                        {
                            return Ok(Err(rejection));
                        }
                        Sequencing::Empty
                    }
                    Entry::Handover(_) => return Ok(Err(ProposalRejection::UnsupportedEntry)),
                    // A kind a newer build added waits for this anchor to update.
                    Entry::Unknown { .. } => return Ok(Err(ProposalRejection::NewerEntry)),
                };
                AuthorizationRecord {
                    epoch: state.epoch,
                    revision: state.revision + 1,
                    previous_entry_hash: state.entry_hash,
                    anchor_device_id: state.anchor_device_id.clone(),
                    proposal: proposal.clone(),
                    sequencing,
                }
            }
            (Ordering::Handover { old_anchor_vector }, Entry::Handover(handover)) => {
                if handover.new_anchor_device_id != *local_device {
                    return Ok(Err(ProposalRejection::NotAnchor));
                }
                if handover.continues_from_revision != state.revision
                    || handover.continues_from_hash != state.entry_hash
                {
                    // The kit key may continue from a branch past a freeze, such as one before
                    // a stolen anchor removed its target.
                    let point = kit_point(
                        &mut tx,
                        ctx.space,
                        &proposal.proposal.author,
                        &handover.new_anchor_device_id,
                        handover.continues_from_revision,
                        &handover.continues_from_hash,
                    )
                    .await?;
                    let Some(point) = point else {
                        return Ok(Err(ProposalRejection::HandoverConflict));
                    };
                    state = point;
                }
                AuthorizationRecord {
                    epoch: handover.epoch,
                    revision: state.revision + 1,
                    previous_entry_hash: state.entry_hash,
                    anchor_device_id: handover.new_anchor_device_id.clone(),
                    proposal: proposal.clone(),
                    sequencing: Sequencing::Handover { old_anchor_vector },
                }
            }
            (Ordering::Handover { .. }, _) => {
                return Ok(Err(ProposalRejection::UnsupportedEntry));
            }
        };
        if record.validate().is_err() {
            return Ok(Err(ProposalRejection::Malformed));
        }
        // A take out of an instance that another handover already leaves would only contest it;
        // the kit alone continues there.
        if handed_over
            && state
                .signer(&record)
                .is_some_and(|signer| signer != Signer::Kit)
        {
            return Ok(Err(ProposalRejection::HandoverConflict));
        }
        if let Err(rejection) = state.check(&record) {
            return Ok(Err(rejection));
        }
        let revision = record.revision;
        records.push(record);
        if anchor_ordering
            && let Err(rejection) =
                follow_with_rotation(&state, &mut records, &key_epochs, current, holder, now_ms)?
        {
            return Ok(Err(rejection));
        }
        self.seal_records(&mut tx, ctx, state.charter, records, writer, now_ms)
            .await?;
        failpoint!("sequence.before_commit");
        sql::set_applying(&mut tx, false).await?;
        tx.commit().await?;
        Ok(Ok(revision))
    }

    /// Seals `records`, consecutive revisions that the rules at each one's parent admit, as the
    /// next operations of the local writer, rederives the selection, and applies what the sealed
    /// operations make ready. The reservation records the first, so a rolled back seal of the
    /// pair stays ahead by one. The caller commits.
    pub(super) async fn seal_records(
        &self,
        tx: &mut SqliteConnection,
        ctx: &SpaceContext,
        charter: Digest32,
        records: Vec<AuthorizationRecord>,
        writer: &mut LocalWriter<'_>,
        now_ms: u64,
    ) -> SyncResult<()> {
        let Some(first) = records.first() else {
            return Ok(());
        };
        let reserved = (first.epoch, first.revision, first.hash());
        sql::begin_engine_write(&mut *tx).await?;
        let mut batch = Batch::load(&mut *tx, ctx.space).await?;
        exclusion::note_local_device(
            self,
            &mut *tx,
            ctx,
            &mut batch,
            &writer.certificate.certificate.device_id,
        )
        .await?;
        let mut slot = SealSlot::new(Some(writer));
        let mut report = SealReport::default();
        let (sealer, writer) = slot
            .open(self, &mut *tx, ctx, &mut batch, now_ms)
            .await?
            .ok_or_else(|| corrupt("sealer slot has no writer"))?;
        writer
            .reservation
            .reserve_entry(charter, reserved.0, reserved.1, reserved.2)
            .map_err(SyncError::Reservation)?;
        for record in records {
            sealer
                .seal_authorization(
                    self,
                    &mut *tx,
                    ctx,
                    &mut batch,
                    writer,
                    record,
                    now_ms,
                    &mut report,
                )
                .await?;
            failpoint!("seal_records.between");
        }
        if let Some(selection) = rederive(&mut *tx, ctx.space).await? {
            exclusion::settle(self, &mut *tx, ctx, &mut batch, &selection).await?;
        }
        apply::finish_sealed(
            self,
            &mut *tx,
            ctx,
            &mut batch,
            &mut slot,
            Constrained::Seal,
            now_ms,
            &mut report,
        )
        .await?;
        Ok(())
    }
}

/// How far past what the anchor stored a removal cutoff may follow the covered vector the
/// coordinator reports: operations other replicas stored that have not reached the anchor yet.
pub(crate) const MAX_COVERED_AHEAD: Seq = 1024;

/// How a proposal is ordered into the log.
enum Ordering<'a> {
    /// By the selected anchor, in its epoch; a removal takes the rotated discovery key, and its
    /// cutoffs cover at least `covered`.
    Anchor {
        discovery_key: [u8; DISCOVERY_KEY_BYTES],
        covered: &'a VersionVector,
        /// The proposal is the anchor's own mirror of the parent space's members, so a person
        /// entry changes the inherited grant.
        inherited: bool,
    },
    /// By the new anchor a handover names, as the first entry of the next epoch.
    Handover {
        old_anchor_vector: Option<VersionVector>,
    },
}

/// Cutoffs of a bind: the applied sequence of every writer of `space` that applied an operation,
/// ascending by writer. Every replica applies the same operations through these before the bind
/// re-homes rows, so each re-homes from the same merge state; the anchor itself applied nothing
/// past them, so it never rolls back what it released.
async fn bind_cutoffs(
    conn: &mut SqliteConnection,
    space: SpaceId,
) -> SyncResult<Vec<(WriterId, Seq)>> {
    let rows: Vec<(Vec<u8>, i64)> = sqlx::query_as(
        "SELECT writer_id, applied_seq FROM sync_writers
         WHERE space_id = ? AND applied_seq > 0 ORDER BY writer_id",
    )
    .bind(space.as_bytes().as_slice())
    .fetch_all(&mut *conn)
    .await?;
    rows.iter()
        .map(|(writer, seq)| {
            Ok((
                log::writer_id(writer)?,
                stored_u64(*seq, "applied sequence")?,
            ))
        })
        .collect()
}

/// Why the anchor of `space` refuses to sequence the space parent entry `link`, if it does: what
/// only the anchor's stored logs show. The space must be a top-level shared space, one its
/// recorded parent is the personal space of, and the parent a shared space this anchor holds,
/// owned by the same person and not closed, so mirroring gives the child only people its own
/// owner already shares with. The parent must not be the space itself or descend from it, and
/// the walk up its parents stops at [`crate::bind::MAX_SPACE_DEPTH`].
async fn parent_refusal(
    conn: &mut SqliteConnection,
    space: SpaceId,
    state: &AuthState,
    link: &SpaceParent,
) -> SyncResult<Option<ProposalRejection>> {
    // The log's own check refuses a personal space and a space naming itself.
    if state.personal || link.parent == space {
        return Ok(None);
    }
    if crate::bind::space_depth(conn, space).await? > 1 {
        return Ok(Some(ProposalRejection::NotPermitted));
    }
    let Some(charter) = load_charter(conn, link.parent).await? else {
        return Ok(Some(ProposalRejection::CatchingUp));
    };
    if !matches!(charter.charter.kind, SpaceKind::Shared { .. }) {
        return Ok(Some(ProposalRejection::NotPermitted));
    }
    let Some(parent) = select(conn, link.parent).await? else {
        return Ok(Some(ProposalRejection::CatchingUp));
    };
    if parent.state.owner() != state.owner() {
        return Ok(Some(ProposalRejection::NotPermitted));
    }
    if parent.state.closed().is_some() {
        return Ok(Some(ProposalRejection::SpaceClosed));
    }
    let mut at = link.parent;
    for _ in 0..=crate::bind::MAX_SPACE_DEPTH {
        if at == space {
            return Ok(Some(ProposalRejection::NotPermitted));
        }
        match effective_parent(conn, at).await? {
            Some(next) => at = next,
            None => return Ok(None),
        }
    }
    Ok(Some(ProposalRejection::NotPermitted))
}

/// Why the anchor of `space` refuses to sequence a space membership entry of `proposal`, if it
/// does: what only the parent's log shows. The space must be bound with a member list of its own
/// in the log of a shared space this anchor holds that is not closed, and the signer must still
/// belong to that space. A channel bound to inherit already follows its parent and may hold
/// people from outside it, so it keeps the membership of its bind.
async fn membership_refusal(
    conn: &mut SqliteConnection,
    space: SpaceId,
    state: &AuthState,
    proposal: &Proposal,
) -> SyncResult<Option<ProposalRejection>> {
    let Some(charter) = load_charter(conn, space).await? else {
        return Err(SyncError::ResetRequired("the space has no charter"));
    };
    let SpaceKind::Shared { parent, .. } = charter.charter.kind else {
        return Ok(Some(ProposalRejection::NotPermitted));
    };
    let Some(parent_charter) = load_charter(conn, parent).await? else {
        return Ok(Some(ProposalRejection::CatchingUp));
    };
    if !matches!(parent_charter.charter.kind, SpaceKind::Shared { .. }) {
        return Ok(Some(ProposalRejection::NotPermitted));
    }
    let Some(parent) = select(conn, parent).await? else {
        return Ok(Some(ProposalRejection::CatchingUp));
    };
    if parent.state.closed().is_some() {
        return Ok(Some(ProposalRejection::SpaceClosed));
    }
    if parent.state.bound_membership(space, &charter.hash()) != Some(SpaceMembership::Explicit) {
        return Ok(Some(ProposalRejection::NotPermitted));
    }
    // The log's own check refuses a signer it does not know.
    let outsider = state
        .signing_device(proposal)
        .is_ok_and(|(_, signer)| !parent.state.person_live(&signer.person));
    Ok(outsider.then_some(ProposalRejection::NotParentMember))
}

/// Whether `space` is a Chat channel space whose owner left its parent, so its admins take the
/// anchor and the owner's devices no longer hold its authority.
pub(crate) async fn orphaned_channel(
    conn: &mut SqliteConnection,
    space: SpaceId,
) -> SyncResult<bool> {
    let Some(selection) = select(conn, space).await? else {
        return Ok(false);
    };
    let parent = match effective_parent(conn, space).await? {
        Some(parent) => select(conn, parent).await?,
        None => None,
    };
    Ok(selection
        .state
        .channel_admins(parent.as_ref().map(|parent| &parent.state))
        .is_some_and(|admins| admins.orphaned))
}

/// The space `space` follows: the parent its space parent entry named, else the parent this
/// replica recorded for it; `None` for the personal space or a space recorded without one.
async fn effective_parent(
    conn: &mut SqliteConnection,
    space: SpaceId,
) -> SyncResult<Option<SpaceId>> {
    if let Some(selection) = select(conn, space).await?
        && let Some(link) = selection.state.parent_link()
    {
        return Ok(Some(link.parent));
    }
    let parent: Option<Option<Vec<u8>>> =
        sqlx::query_scalar("SELECT parent_space_id FROM sync_spaces WHERE space_id = ?")
            .bind(space.as_bytes().as_slice())
            .fetch_optional(&mut *conn)
            .await?;
    parent
        .flatten()
        .map(|bytes| SpaceId::from_slice(&bytes).ok_or_else(|| corrupt("parent space id length")))
        .transpose()
}

/// Whether the parent of the shared space `space` vouches for a person device `certificate`.
/// A device of the owner must be held live with the certified keys by the anchor's replica of
/// the parent, which waits with [`ProposalRejection::CatchingUp`] while that replica is absent;
/// in a space transferred to its owner from the person who founded it, whose parent the anchor
/// need not hold, the owner's personal log on the anchor vouches instead.
/// A device of anyone else that the parent names, as a child enrollment by a parent member
/// does, must be held there just as strictly, so a device the parent removed or names with
/// other keys never enters a child; a device the parent never named answers only to the
/// space's own person checks. A space adopted into a project checks the project the same way
/// while its space parent entry stays effective, since the project's members enroll in it
/// through the project, except for a person holding a direct grant here, who answers to the
/// space's own checks; a device of the owner must pass both the project and the parent.
async fn parent_vouches(
    conn: &mut SqliteConnection,
    space: SpaceId,
    state: &AuthState,
    certificate: &DeviceCertificate,
) -> SyncResult<Result<(), ProposalRejection>> {
    let Some(charter) = load_charter(conn, space).await? else {
        return Err(SyncError::ResetRequired("the space has no charter"));
    };
    let SpaceKind::Shared { parent, .. } = charter.charter.kind else {
        return Ok(Ok(()));
    };
    let owner = certificate.person_key == *state.owner();
    if !state.holds_direct_grant(&certificate.person_key)
        && let Some(link) = state.parent_link()
        && link.parent != parent
        && parent_refusal(conn, space, state, link).await?.is_none()
        && let Some(adopted) = select(conn, link.parent).await?
        && adopted.state.names_device(&certificate.device_id)
    {
        let vouched = adopted.state.vouches_for(certificate);
        // The owner's devices answer to the personal space as well, so a removal spreading
        // there is never bypassed through the project.
        if vouched.is_err() || !owner {
            return Ok(vouched);
        }
    }
    let Some(parent) = select(conn, parent).await? else {
        if !owner {
            return Ok(Ok(()));
        }
        // A space another person founded came to its owner by transfer, and the anchor, a
        // desktop of the owner, holds the owner's personal log rather than the founder's.
        if charter.charter.founder != *state.owner()
            && let Some(personal) = crate::scope::personal_space(conn).await?
            && let Some(personal) = select(conn, personal).await?
            && personal.state.owner() == state.owner()
        {
            return Ok(personal.state.vouches_for(certificate));
        }
        return Ok(Err(ProposalRejection::CatchingUp));
    };
    if owner || parent.state.names_device(&certificate.device_id) {
        return Ok(parent.state.vouches_for(certificate));
    }
    Ok(Ok(()))
}

/// What a person entry that ends the membership of `device_ids` removes: the removal cutoffs of
/// every writer of those devices, ascending by writer, and the rotated `discovery_key`. `None`
/// while the anchor is still catching up, see [`removal_cutoffs`].
async fn person_removal(
    conn: &mut SqliteConnection,
    space: SpaceId,
    device_ids: &[String],
    catch_up: Option<&VersionVector>,
    covered: &VersionVector,
    discovery_key: [u8; DISCOVERY_KEY_BYTES],
) -> SyncResult<Option<PersonRemoval>> {
    let cutoffs = person_cutoffs(conn, space, device_ids, catch_up, covered).await?;
    Ok(cutoffs.map(|cutoffs| PersonRemoval {
        cutoffs,
        discovery_key,
    }))
}

/// The narrowing an anchor sequences for a person `entry`: the cutoffs of every writer of the
/// person's live devices when the entry drops a capability the person holds, `None` when it
/// drops none. Fails with [`ProposalRejection::CatchingUp`] while the anchor is catching up.
async fn narrowing_of(
    conn: &mut SqliteConnection,
    space: SpaceId,
    state: &AuthState,
    entry: &Entry,
    inherited: bool,
    covered: &VersionVector,
) -> SyncResult<Result<Option<Vec<(WriterId, Seq)>>, ProposalRejection>> {
    let Some(person) = entry.person() else {
        return Ok(Ok(None));
    };
    if !state.narrows(person, inherited, entry) {
        return Ok(Ok(None));
    }
    let devices = state.live_devices_of(person);
    match person_cutoffs(conn, space, &devices, state.catch_up.as_deref(), covered).await? {
        Some(cutoffs) => Ok(Ok(Some(cutoffs))),
        None => Ok(Err(ProposalRejection::CatchingUp)),
    }
}

/// The cutoffs of every writer of `device_ids`, see [`removal_cutoffs`], ascending by writer. A
/// narrowing of a person names them all, the ones an earlier narrowing named too, so the list
/// depends only on what the anchor stored. `None` while the anchor is still catching up.
async fn person_cutoffs(
    conn: &mut SqliteConnection,
    space: SpaceId,
    device_ids: &[String],
    catch_up: Option<&VersionVector>,
    covered: &VersionVector,
) -> SyncResult<Option<Vec<(WriterId, Seq)>>> {
    let mut cutoffs = Vec::new();
    for device_id in device_ids {
        let Some(device) = removal_cutoffs(conn, space, device_id, catch_up, covered).await? else {
            return Ok(None);
        };
        cutoffs.extend(device);
    }
    cutoffs.sort_by_key(|(writer, _)| *writer);
    Ok(Some(cutoffs))
}

/// Cutoffs of a removal of `device_id`: the stored sequence of each of its writers. In an epoch
/// a handover opened with the old anchor's stored vector, a writer's cutoff is at least what the
/// old anchor stored, because those operations are final, and it is at least what `covered`
/// holds, which other replicas already store. `None` while a writer of the old anchor vector is
/// unknown here: it may belong to the removed device, whose cutoff could not be set. A writer
/// `covered` names but this replica never stored has no row and gets no cutoff. `covered` comes
/// from the coordinator, so it raises a cutoff at most [`MAX_COVERED_AHEAD`] past what this
/// replica stored or the old anchor finalized: a coordinator cannot keep a removal from
/// excluding anything by reporting an unbounded vector.
pub(super) async fn removal_cutoffs(
    conn: &mut SqliteConnection,
    space: SpaceId,
    device_id: &str,
    catch_up: Option<&VersionVector>,
    covered: &VersionVector,
) -> SyncResult<Option<Vec<(WriterId, Seq)>>> {
    if let Some(old_anchor) = catch_up {
        let rows: Vec<Vec<u8>> =
            sqlx::query_scalar("SELECT writer_id FROM sync_writers WHERE space_id = ?")
                .bind(space.as_bytes().as_slice())
                .fetch_all(&mut *conn)
                .await?;
        let mut writers = std::collections::BTreeSet::new();
        for writer in &rows {
            writers.insert(log::writer_id(writer)?);
        }
        if old_anchor
            .iter()
            .any(|(writer, seq)| seq > 0 && !writers.contains(&writer))
        {
            return Ok(None);
        }
    }
    let rows: Vec<(Vec<u8>, i64)> = sqlx::query_as(
        "SELECT writer_id, stored_seq FROM sync_writers
         WHERE space_id = ? AND device_id = ? ORDER BY writer_id",
    )
    .bind(space.as_bytes().as_slice())
    .bind(device_id)
    .fetch_all(&mut *conn)
    .await?;
    rows.iter()
        .map(|(writer, seq)| {
            let writer = log::writer_id(writer)?;
            let stored = stored_u64(*seq, "stored sequence")?;
            let finalized = catch_up.map_or(0, |old_anchor| old_anchor.get(&writer));
            let known = stored.max(finalized);
            let reported = covered
                .get(&writer)
                .min(known.saturating_add(MAX_COVERED_AHEAD));
            Ok((writer, known.max(reported)))
        })
        .collect::<SyncResult<_>>()
        .map(Some)
}
