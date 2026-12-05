//! A shared space follows a planned handover of its parent personal space: the desktop that now
//! anchors the personal space nominates itself as an admin of each shared space its old anchor
//! still anchors, the old anchor promotes it, and it then takes the space with a handover it
//! signs with its own admin key of the space. Each step is computed from the selected logs, one
//! step per space and pass, so a pass that stops resumes where the logs stand, and a space whose
//! handover has not completed keeps its old anchor sequencing it.

use super::{SpacePass, SpaceState, Spaces, read_head, shared_session};
use crate::authority::{self, ForcedHandover};
use crate::now_ms;
use crate::outbox::{self, Outbox};
use crate::records::RecordExchange;
use crate::service::anchor::KitRecovery;
use crate::service::host::SyncHost;
use crate::service::{ProposalOrigin, ProposalRequest, Session, acquire, blocking};
use ganbaru_sync::AuthorizationView;
use ganbaru_sync_contracts::{
    AdminPublicKey, DeviceKind, DeviceRole, Digest32, Entry, ProposalRejection, SetRole,
    SignedProposal,
};
use ganbaru_sync_network::pairing::PairingManager;
use std::collections::BTreeMap;

/// Whether `device_id` is the same live desktop in the personal log `personal` and in the
/// shared log `view`, with the same device key and certificate, so the space's device is one of
/// the owner's.
fn same_owner_desktop(
    personal: &AuthorizationView,
    view: &AuthorizationView,
    device_id: &str,
) -> bool {
    let live = |log: &AuthorizationView| {
        log.devices
            .iter()
            .find(|device| {
                device.device_id == device_id
                    && device.removed_revision.is_none()
                    && !device.held
                    && device.kind == DeviceKind::Desktop
            })
            .map(|device| (device.device_key, device.tls_fingerprint))
    };
    matches!((live(personal), live(view)), (Some(owner), Some(space)) if owner == space)
}

/// Whether the shared space `view` should move to the desktop that anchors the personal log
/// `personal`: neither log is frozen, the space is open, the personal anchor is a live owner
/// desktop of the space that does not anchor it yet, the space's anchor is another live
/// desktop, which a planned handover reaches, and the space's owner is the personal log's
/// person, so after a transfer the former owner's anchor no longer nominates itself. A space a
/// server anchors stays with it, and a space whose anchor is gone moves only through the
/// recovery kit.
pub(super) fn follows_personal_anchor(
    personal: &AuthorizationView,
    view: &AuthorizationView,
) -> bool {
    let anchor = personal.anchor_device_id.as_str();
    personal.frozen_at.is_none()
        && view.frozen_at.is_none()
        && view.closed_revision.is_none()
        && view.anchor_device_id != anchor
        && same_owner_desktop(personal, view, anchor)
        && view.owner == personal.owner
        && view.devices.iter().any(|device| {
            device.device_id == view.anchor_device_id
                && device.removed_revision.is_none()
                && device.kind == DeviceKind::Desktop
        })
}

/// The device and admin key a self-nomination names: a `set role` that makes a device an admin,
/// signed by the admin key it names. The signature proves only that the signer holds that key,
/// not that it is the named device, so only the link that carried it may say so.
fn self_nomination(proposal: &SignedProposal) -> Option<(String, AdminPublicKey)> {
    match &proposal.proposal.entry {
        Entry::SetRole(SetRole::Device {
            device_id,
            role: DeviceRole::Admin(key),
        }) if proposal.proposal.author == *key => Some((device_id.clone(), *key)),
        _ => None,
    }
}

/// The [`self_nomination`] of a device for the space of `charter`.
fn nomination(proposal: &SignedProposal, charter: &Digest32) -> Option<(String, AdminPublicKey)> {
    self_nomination(proposal).filter(|_| proposal.proposal.charter == *charter)
}

/// Refuses every self-nomination among `requests` that no authenticated link carried, so none
/// reaches a rule that could accept it, and returns the others.
pub(super) fn refuse_carried_nominations(requests: Vec<ProposalRequest>) -> Vec<ProposalRequest> {
    let (carried, rest): (Vec<_>, Vec<_>) = requests.into_iter().partition(|request| {
        !matches!(request.origin, ProposalOrigin::Direct { .. })
            && self_nomination(&request.proposal).is_some()
    });
    for request in carried {
        let _ = request.reply.send(Ok(Err(ProposalRejection::NotAdmin)));
    }
    rest
}

impl<H: SyncHost> SpacePass<'_, '_, H> {
    /// The selected logs of the personal space and of this space, when both exist.
    async fn logs(&self) -> Result<Option<(&AuthorizationView, AuthorizationView)>, String> {
        let Some(personal) = self.personal_view else {
            return Ok(None);
        };
        Ok(read_head(self.session)
            .await?
            .view
            .map(|view| (personal, view)))
    }

    /// On the desktop that anchors the personal space, keeps a self-nomination as an admin of
    /// this space in its outbox while the space should follow it and it is not an admin yet,
    /// and withdraws it once it is, or once the space no longer follows it. The exchange
    /// carries it to the old anchor, which alone may answer it, see
    /// [`Self::answer_nominations`].
    pub(super) async fn nominate_for_space(&self) -> Result<(), String> {
        let Some((personal, view)) = self.logs().await? else {
            return Ok(());
        };
        if personal.anchor_device_id != self.own_device_id {
            return Ok(());
        }
        let session = self.session;
        let admin = session.admin_key().await?;
        let key = admin.public_key();
        let wanted = !authority::is_admin(&view, self.own_device_id, &key)
            && follows_personal_anchor(personal, &view);
        let entry = authority::promote_entry(self.own_device_id, key);
        let proposal = wanted
            .then(|| {
                authority::propose(
                    session.ctx.space,
                    view.charter,
                    &admin,
                    entry.clone(),
                    now_ms()?,
                )
            })
            .transpose()?;
        let path = session.space_files.outbox_path();
        blocking(move || {
            let mut outbox = Outbox::load(&path)?;
            let existing = outbox
                .find(|queued| *queued == entry)
                .map(|queued| (queued.proposal.hash(), !queued.ended()));
            match (existing, proposal) {
                (Some((_, true)), Some(_)) | (None, None) => Ok(()),
                // A nomination that was refused or lapsed is signed again, so the old anchor sees
                // it once more after the logs moved.
                (Some((hash, false)), Some(proposal)) => {
                    outbox.withdraw(&hash)?;
                    outbox.add(proposal).map(drop)
                }
                (Some((hash, _)), None) => outbox.withdraw(&hash),
                (None, Some(proposal)) => outbox.add(proposal).map(drop),
            }
        })
        .await
    }

    /// On the anchor of this space, answers the self-nominations among `requests` that the
    /// desktop anchoring the personal space sent, by promoting it with this anchor's own admin
    /// key of the space, and returns the other requests. Only the personal anchor's nomination
    /// is answered, only over a link that desktop authenticated, and only while the space should
    /// follow it; any other self-nomination goes on to the anchor's rules, which refuse it as not
    /// signed by an admin.
    pub(super) async fn answer_nominations(
        &self,
        state: &mut SpaceState,
        requests: Vec<ProposalRequest>,
    ) -> Result<Vec<ProposalRequest>, String> {
        let Some((personal, view)) = self.logs().await? else {
            return Ok(requests);
        };
        if !requests
            .iter()
            .any(|request| nomination(&request.proposal, &view.charter).is_some())
            || !follows_personal_anchor(personal, &view)
        {
            return Ok(requests);
        }
        let session = self.session;
        let admin = session.admin_key().await?;
        if !authority::is_admin(&view, self.own_device_id, &admin.public_key()) {
            return Ok(requests);
        }
        let Some(active) = state.writer.as_mut() else {
            return Ok(requests);
        };
        let mut rest = Vec::with_capacity(requests.len());
        let mut answered: BTreeMap<AdminPublicKey, Result<u64, ProposalRejection>> =
            BTreeMap::new();
        for request in requests {
            let nominee = nomination(&request.proposal, &view.charter).filter(|(device_id, _)| {
                let carrier = ProposalOrigin::Direct {
                    device_id: device_id.clone(),
                };
                *device_id == personal.anchor_device_id
                    && request.origin == carrier
                    && SignedProposal::decode(&request.proposal.encode()).is_ok()
            });
            let Some((device_id, key)) = nominee else {
                rest.push(request);
                continue;
            };
            let outcome = match answered.get(&key) {
                Some(outcome) => *outcome,
                None if authority::is_admin(&view, &device_id, &key) => Ok(view.revision),
                None => {
                    let now = now_ms()?;
                    let promotion = authority::propose(
                        session.ctx.space,
                        view.charter,
                        &admin,
                        authority::promote_entry(&device_id, key),
                        now,
                    )?;
                    let mut conn = acquire(&session.pool).await?;
                    authority::sequence(
                        &session.engine,
                        &mut conn,
                        &session.ctx,
                        &mut active.local(),
                        &promotion,
                        now,
                    )
                    .await?
                }
            };
            answered.insert(key, outcome);
            let _ = request.reply.send(Ok(outcome));
        }
        if !answered.is_empty() {
            session.record_commit(active).await?;
        }
        Ok(rest)
    }

    /// On the desktop that anchors the personal space and is now an admin of this space, seals
    /// the handover that makes it the space's anchor, once this pass left it current with the
    /// old anchor. The old anchor vector covers what this device stores and what the old anchor
    /// reported storing, so the new anchor refuses removals until it knows every writer either
    /// stored. Returns whether the handover was sealed.
    pub(super) async fn take_from_old_anchor(
        &self,
        state: &mut SpaceState,
    ) -> Result<bool, String> {
        if !self.may_sequence {
            return Ok(false);
        }
        let Some((personal, view)) = self.logs().await? else {
            return Ok(false);
        };
        if personal.anchor_device_id != self.own_device_id
            || !follows_personal_anchor(personal, &view)
        {
            return Ok(false);
        }
        let Some(reported) = state
            .peers
            .get(&view.anchor_device_id)
            .and_then(|peer| peer.anchor_stored.clone())
        else {
            return Ok(false);
        };
        let session = self.session;
        let admin = session.admin_key().await?;
        if !authority::is_admin(&view, self.own_device_id, &admin.public_key()) {
            return Ok(false);
        }
        let Some(active) = state.writer.as_mut() else {
            return Ok(false);
        };
        let sealed = {
            let mut conn = acquire(&session.pool).await?;
            let mut stored = session
                .engine
                .stored_vector(&mut conn, &session.ctx)
                .await
                .map_err(|error| format!("read sync stored vector: {error}"))?;
            stored.merge(&reported);
            authority::seal_handover_here(
                &session.engine,
                &mut conn,
                &session.ctx,
                &admin,
                &mut active.local(),
                Some(stored),
                now_ms()?,
            )
            .await
        };
        // The seal may have committed before a later step failed, so the writer record follows
        // what was sealed either way.
        session.record_commit(active).await?;
        match sealed? {
            Ok(revision) => {
                eprintln!(
                    "sync: space {} followed the personal anchor here at authorization revision {revision}",
                    session.ctx.space.to_hex()
                );
                Ok(true)
            }
            Err(rejection) if !outbox::is_final(rejection) => Ok(false),
            Err(rejection) => Err(format!("take the space from its old anchor: {rejection}")),
        }
    }
}

impl Spaces {
    /// Forces, with the kit of `recovery`, each shared space the lost personal anchor anchored
    /// to this desktop, right after the kit recovered the personal space here. Only a space
    /// whose charter names the kit's recovery admin key follows, so a space of another person
    /// never does. A space that cannot follow yet reports why and keeps its old anchor; using
    /// the kit again forces it.
    pub(in crate::service) async fn follow_kit_recovery<H: SyncHost>(
        &mut self,
        personal: &Session<'_, H>,
        manager: &PairingManager,
        records: &RecordExchange,
        recovery: &KitRecovery,
    ) {
        let contexts = match self
            .contexts(&personal.pool, &personal.files.vault_id, records)
            .await
        {
            Ok(contexts) => contexts,
            Err(error) => {
                eprintln!("sync: recover the shared spaces with the kit: {error}");
                return;
            }
        };
        let own_device_id = match manager.device_id() {
            Ok(device_id) => device_id,
            Err(error) => {
                eprintln!("sync: recover the shared spaces with the kit: {error}");
                return;
            }
        };
        for ctx in contexts {
            let Some(state) = self.states.get_mut(&ctx.space) else {
                continue;
            };
            let space = ctx.space;
            let forced = match shared_session(personal, ctx) {
                Ok(session) => force_with_kit(&session, &own_device_id, state, recovery).await,
                Err(error) => Err(error),
            };
            match forced {
                Ok(Some(revision)) => eprintln!(
                    "sync: space {} followed the kit recovery here at authorization revision {revision}",
                    space.to_hex()
                ),
                Ok(None) => {}
                Err(error) => {
                    eprintln!(
                        "sync: space {}: recover with the kit: {error}",
                        space.to_hex()
                    );
                    state
                        .status
                        .report(format!("recover the space with the kit: {error}"));
                }
            }
        }
    }
}

/// Forces the shared space of `session` to this desktop with the kit of `recovery` when the
/// lost personal anchor anchors it and its charter names the kit's recovery admin key. The kit
/// signs the handover, the removal of the old anchor and of the reviewed devices the space
/// holds, and this desktop's promotion when it is not an admin of the space. Returns the
/// revision sealed, or `None` when the space does not follow.
async fn force_with_kit<H: SyncHost>(
    session: &Session<'_, H>,
    own_device_id: &str,
    state: &mut SpaceState,
    recovery: &KitRecovery,
) -> Result<Option<u64>, String> {
    let Some(view) = read_head(session).await?.view else {
        return Ok(None);
    };
    let signer = authority::kit_admin(&recovery.kit)?;
    let enrolled = view
        .devices
        .iter()
        .any(|device| device.device_id == own_device_id && device.kind == DeviceKind::Desktop);
    if view.anchor_device_id != recovery.old_anchor
        || view.anchor_device_id == own_device_id
        || view.closed_revision.is_some()
        || view.recovery_admin_key != signer.public_key()
        || !enrolled
    {
        return Ok(None);
    }
    let admin = session.admin_key().await?;
    let promote = (!authority::is_admin(&view, own_device_id, &admin.public_key()))
        .then(|| admin.public_key());
    let kit_keys = authority::kit_encryption(&recovery.kit)?;
    let opens = view.recovery_encryption_key == Some(kit_keys.public_key());
    let removals = recovery
        .removals
        .iter()
        .filter(|removal| {
            view.devices
                .iter()
                .any(|device| device.device_id == **removal && device.removed_revision.is_none())
        })
        .cloned()
        .collect();
    let Some(active) = state.writer.as_mut() else {
        return Err("the space's sync writer is not ready".to_string());
    };
    let forced = ForcedHandover {
        signer: &signer,
        promote,
        point: None,
        removals,
        recovery: opens.then_some(&kit_keys),
    };
    let path = session.space_files.outbox_path();
    let mut outbox = blocking(move || Outbox::load(&path)).await?;
    let quarantined = session.quarantined().await?;
    let sealed = {
        let mut conn = acquire(&session.pool).await?;
        authority::force_handover_here(
            &session.engine,
            &mut conn,
            &session.ctx,
            &forced,
            &mut active.local(),
            &mut outbox,
            &quarantined,
            now_ms()?,
        )
        .await
    };
    // The seal may have committed before a later step failed, so the writer record follows
    // what was sealed either way.
    session.record_commit(active).await?;
    sealed?
        .map(|forced| Some(forced.revision))
        .map_err(|rejection| format!("take the space: {rejection}"))
}
