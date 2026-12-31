//! Founds a shared space on the coordinator: the bind of a scope root in the log the root lives
//! in, the personal log or the log of a shared space this device anchors, the charter of the new
//! space, and the enrollment of every enrolled device. The bind of a space under the personal
//! space travels through the outbox while another device anchors the personal log. The
//! collaboration share command asks for it after checking that the build opens the scope kind.

use super::{SpaceState, Spaces, shared_session};
use crate::authority::{self, Enrollment, ensure_admin_key, read_admin_key};
use crate::now_ms;
use crate::records::RecordExchange;
use crate::service::host::SyncHost;
use crate::service::{Session, acquire, blocking, tls_fingerprint};
use crate::writer::{ActiveWriter, KeptFounding, ensure_device_key};
use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync::{AuthorizationView, SpaceContext};
use ganbaru_sync_contracts::{
    AdminKeyPair, AdminPublicKey, Charter, ChildSpace, Digest32, Entry, ScopeRoot, SetRole,
    SignedCharter, SignedProposal, SpaceId, SpaceKind, SpaceMembership, sign_charter,
};
use ganbaru_sync_network::pairing::PairingManager;
use std::collections::BTreeSet;
use tokio::sync::oneshot;

/// A request to found a shared space rooted at one scope root, waiting for the anchor pass.
pub(in crate::service) struct SharedSpaceRequest {
    /// The row the space is rooted at.
    pub(in crate::service) root: ScopeRoot,
    /// The shared space the root lives in, for a child space; `None` founds a space under the
    /// personal space.
    pub(in crate::service) child_of: Option<ChildOf>,
    pub(in crate::service) reply: oneshot::Sender<Result<SignedCharter, String>>,
}

/// The shared space a child space hangs from, and how the child takes its people.
#[derive(Debug, Clone, Copy)]
pub(in crate::service) struct ChildOf {
    pub(in crate::service) parent: SpaceId,
    pub(in crate::service) membership: SpaceMembership,
}

/// The log that sequences the bind of a new space: the personal log with its writer, or the
/// log of a shared space this device anchors, whose writer the pass over shared spaces holds.
pub(super) enum BindIn<'w> {
    Personal(&'w mut ActiveWriter),
    Shared(ChildOf),
}

/// The log a bind is sequenced in, as [`Spaces::found`] reads it before anything is proposed.
pub(super) struct BindLog {
    space: SpaceId,
    charter: Digest32,
    admin: AdminKeyPair,
    membership: SpaceMembership,
}

impl Spaces {
    /// Resumes the foundings a failure or crash cut short, see [`Self::resume_foundings`], then
    /// founds the requested shared spaces under the personal space and answers each request
    /// with the charter of its space. Returns whether a request founded one.
    ///
    /// The personal captures still pending are sealed first, so the check of what a share
    /// moves reads every local change written before the request, such as the rows a share
    /// command takes off a scope just before asking; the pass's own seal may have run before
    /// that command committed.
    pub(in crate::service) async fn found_requested<H: SyncHost>(
        &mut self,
        personal: &Session<'_, H>,
        manager: &PairingManager,
        writer: &mut Option<ActiveWriter>,
        records: &RecordExchange,
        requests: Vec<SharedSpaceRequest>,
    ) -> bool {
        if !requests.is_empty()
            && let Err(error) = personal.seal_pending(writer, &mut None).await
        {
            eprintln!("sync: seal before founding: {error}");
        }
        self.resume_foundings(personal, manager, records).await;
        let mut founded = false;
        for request in requests {
            let outcome = match writer.as_mut() {
                Some(active) => {
                    self.found(
                        personal,
                        manager,
                        BindIn::Personal(active),
                        records,
                        &request.root,
                    )
                    .await
                }
                None => Err("founding a shared space waits for the sync writer".to_string()),
            };
            founded |= outcome.is_ok();
            let _ = request.reply.send(outcome);
        }
        founded
    }

    /// Founds the requested child spaces: one whose parent is among `ready`, the shared spaces
    /// this pass may sequence in, is bound here, and one under a parent another device anchors
    /// is founded as a member child space whose bind that anchor sequences, see
    /// [`Self::found_member`]. Returns whether a request founded or placed one.
    pub(in crate::service) async fn found_children<H: SyncHost>(
        &mut self,
        personal: &Session<'_, H>,
        manager: &PairingManager,
        records: &RecordExchange,
        ready: &BTreeSet<SpaceId>,
        requests: Vec<SharedSpaceRequest>,
    ) -> bool {
        let mut founded = false;
        for request in requests {
            let outcome = match request.child_of {
                Some(child_of) => match anchors_parent(personal, manager, child_of.parent).await {
                    Ok(true) if ready.contains(&child_of.parent) => {
                        self.found(
                            personal,
                            manager,
                            BindIn::Shared(child_of),
                            records,
                            &request.root,
                        )
                        .await
                    }
                    Ok(true) => Err(
                        "this device may not sequence in the shared space the scope lives in"
                            .to_string(),
                    ),
                    Ok(false) => {
                        self.found_member(personal, manager, child_of, &request.root)
                            .await
                    }
                    Err(error) => Err(error),
                },
                None => Err(
                    "a space under the personal space is founded by the personal pass".to_string(),
                ),
            };
            founded |= outcome.is_ok();
            let _ = request.reply.send(outcome);
        }
        founded
    }

    /// The log `bind_in` names as it stands now: its space, charter, the admin key that signs
    /// the bind, and the membership the bind gives. A shared log must name this device its
    /// anchor and `person` its owner, and must not be closed, which is checked before any key
    /// of the new space exists.
    pub(super) async fn bind_log<H: SyncHost>(
        personal: &Session<'_, H>,
        personal_view: &AuthorizationView,
        own_device_id: &str,
        person: &PersonPublicKey,
        bind_in: &BindIn<'_>,
    ) -> Result<BindLog, String> {
        let child_of = match bind_in {
            BindIn::Personal(_) => {
                return Ok(BindLog {
                    space: personal.ctx.space,
                    charter: personal_view.charter,
                    admin: personal.admin_key().await?,
                    membership: SpaceMembership::Explicit,
                });
            }
            BindIn::Shared(child_of) => *child_of,
        };
        let session = shared_session(
            personal,
            SpaceContext {
                space: child_of.parent,
                person_key: personal.ctx.person_key,
            },
        )?;
        let view = {
            let mut conn = acquire(&session.pool).await?;
            session
                .engine
                .authorization(&mut conn, &session.ctx)
                .await
                .map_err(|error| format!("read the parent's authorization: {error}"))?
                .ok_or_else(|| "the parent space has no selected log".to_string())?
        };
        if view.anchor_device_id != own_device_id {
            return Err("this device does not anchor the parent space".to_string());
        }
        if view.closed_revision.is_some() {
            return Err("the parent space is closed".to_string());
        }
        if view.owner != *person {
            return Err("only the owner of the parent space founds a space inside it".to_string());
        }
        let keys = session.keys.clone();
        let vault_id = session.files.vault_id.clone();
        let parent = child_of.parent;
        let admin = blocking(move || read_admin_key(keys.as_ref(), &vault_id, &parent))
            .await?
            .ok_or_else(|| "the admin key of the parent space is missing".to_string())?;
        Ok(BindLog {
            space: child_of.parent,
            charter: view.charter,
            admin,
            membership: child_of.membership,
        })
    }

    /// Sequences `bind` in the log `bind_in` names and records the commit of its writer.
    async fn sequence_bind<H: SyncHost>(
        &mut self,
        personal: &Session<'_, H>,
        bind_in: BindIn<'_>,
        bind: &SignedProposal,
        now: u64,
    ) -> Result<(), String> {
        let (session, active) = match bind_in {
            BindIn::Personal(active) => (None, active),
            BindIn::Shared(child_of) => {
                let session = shared_session(
                    personal,
                    SpaceContext {
                        space: child_of.parent,
                        person_key: personal.ctx.person_key,
                    },
                )?;
                let active = self
                    .states
                    .get_mut(&child_of.parent)
                    .and_then(|state| state.writer.as_mut())
                    .ok_or_else(|| "the parent space has no writer".to_string())?;
                (Some(session), active)
            }
        };
        let session = session.as_ref().unwrap_or(personal);
        {
            let mut conn = acquire(&session.pool).await?;
            authority::sequence(
                &session.engine,
                &mut conn,
                &session.ctx,
                &mut active.local(),
                bind,
                now,
            )
            .await?
            .map_err(|rejection| format!("bind the shared space: {rejection}"))?;
        }
        session.record_commit(active).await?;
        Ok(())
    }

    /// Founds a shared space rooted at `root`, anchored by this device: sequences the bind in
    /// the log `bind_in` names, installs the charter, and enrolls every device the personal log
    /// holds. The admin key of the binding log signs the bind; the charter names an admin key
    /// derived from the new space's id, which leaves the admin key out, so a relay cannot link
    /// one person's spaces through a common key.
    ///
    /// While another device anchors the personal log, the bind of a space under it travels to that
    /// device instead, see [`Self::place_personal_bind`], and the founding finishes once it lands.
    async fn found<H: SyncHost>(
        &mut self,
        personal: &Session<'_, H>,
        manager: &PairingManager,
        bind_in: BindIn<'_>,
        records: &RecordExchange,
        root: &ScopeRoot,
    ) -> Result<SignedCharter, String> {
        let Some(person) = personal.host.person_key(&personal.ctx.person_key).await? else {
            return Err("the person key that founds a shared space is missing".to_string());
        };
        let own_device_id = manager.device_id()?;
        // The personal log as it stands now, not its charter, names the recovery kit: a
        // rotation since founding replaced the charter's recovery admin key.
        let view = {
            let mut conn = acquire(&personal.pool).await?;
            personal
                .engine
                .authorization(&mut conn, &personal.ctx)
                .await
                .map_err(|error| format!("read sync authorization: {error}"))?
                .ok_or_else(|| "the personal space has no selected log".to_string())?
        };
        let log = Self::bind_log(
            personal,
            &view,
            &own_device_id,
            &person.public_key(),
            &bind_in,
        )
        .await?;
        let now = now_ms()?;
        let root = root.clone();
        let sequenced_here =
            matches!(bind_in, BindIn::Shared(_)) || view.anchor_device_id == own_device_id;
        if !sequenced_here {
            if !authority::is_admin(&view, &own_device_id, &log.admin.public_key()) {
                return Err("only an admin device founds a shared space".to_string());
            }
            let files = personal.files.clone();
            let wanted = root.clone();
            if let Some(kept) = blocking(move || files.kept_founding_for(&wanted)).await? {
                return Ok(kept);
            }
        }
        let keeps_rows = {
            let mut conn = acquire(&personal.pool).await?;
            personal
                .engine
                .share_keeps_rows(&mut conn, log.space, &root, log.membership)
                .await
                .map_err(|error| format!("read the space the scope lives in: {error}"))?
        };
        if !keeps_rows {
            check_restatable(personal, &person, log.space, &root).await?;
        }
        let charter =
            kept_charter(personal, manager, &person, log.space, &root, &view, now).await?;
        #[cfg(test)]
        let cut_key = root.key.as_str().to_string();
        let bind = authority::propose(
            log.space,
            log.charter,
            &log.admin,
            Entry::ChildSpace(ChildSpace {
                charter_digest: charter.hash(),
                space: charter.charter.space,
                root,
                membership: log.membership,
            }),
            now,
        )?;
        #[cfg(test)]
        cut::at(&cut::BEFORE_BIND, &cut_key)?;
        if !sequenced_here {
            Self::place_personal_bind(personal, &view, &charter, bind).await?;
            return Ok(charter);
        }
        self.sequence_bind(personal, bind_in, &bind, now).await?;
        #[cfg(test)]
        cut::at(&cut::AFTER_BIND, &cut_key)?;
        self.finish_founding(personal, records, &own_device_id, &charter, now)
            .await?;
        Ok(charter)
    }

    /// Places the signed `bind` of the space `charter` founds in the personal outbox, which carries
    /// it to the device `view` names the anchor of the personal log, such as a server that keeps
    /// a full copy. This device still anchors the new space. The kept charter stays until the bind
    /// lands or is finally refused, see [`Self::resume_foundings`]; a bind that cannot be placed
    /// drops it.
    async fn place_personal_bind<H: SyncHost>(
        personal: &Session<'_, H>,
        view: &AuthorizationView,
        charter: &SignedCharter,
        bind: SignedProposal,
    ) -> Result<(), String> {
        let placed = super::enrollment::place_requested(
            personal,
            view,
            vec![crate::service::SpaceProposal::Signed(bind)],
        )
        .await
        .and_then(|mut outcomes| {
            outcomes
                .pop()
                .unwrap_or_else(|| Err("the bind was not placed".to_string()))
        });
        if let Err(error) = placed {
            drop_founding(personal.files.space(&charter.charter.space)).await?;
            return Err(error);
        }
        Ok(())
    }

    /// Founds a restricted child space rooted at `root` under `child_of.parent`, a shared space
    /// another device anchors, as a member child space: this device anchors the child, and the
    /// bind is a [`Entry::MemberChild`] its device key signs into the parent's outbox, which
    /// travels to the parent's anchor like any other proposal of a member, directly or sealed
    /// through the relay. The charter is kept until that bind lands, when
    /// [`Self::resume_foundings`] finishes the founding, or is finally refused, when it is
    /// dropped and the root stays held for a new attempt. A founding of the same root already
    /// waiting answers with its charter. Returns the charter before the bind is sequenced.
    async fn found_member<H: SyncHost>(
        &mut self,
        personal: &Session<'_, H>,
        manager: &PairingManager,
        child_of: ChildOf,
        root: &ScopeRoot,
    ) -> Result<SignedCharter, String> {
        if child_of.membership != SpaceMembership::Explicit {
            return Err(
                "a space that follows the parent's people is founded by the parent's anchor"
                    .to_string(),
            );
        }
        let Some(person) = personal.host.person_key(&personal.ctx.person_key).await? else {
            return Err("the person key that founds a shared space is missing".to_string());
        };
        let files = personal.files.clone();
        let wanted = root.clone();
        if let Some(kept) = blocking(move || files.kept_founding_for(&wanted)).await? {
            return Ok(kept);
        }
        let own_device_id = manager.device_id()?;
        let session = shared_session(
            personal,
            SpaceContext {
                space: child_of.parent,
                person_key: personal.ctx.person_key,
            },
        )?;
        let (parent_view, personal_view) = {
            let mut conn = acquire(&personal.pool).await?;
            let read = |error: ganbaru_sync::SyncError| format!("read sync authorization: {error}");
            let parent_view = session
                .engine
                .authorization(&mut conn, &session.ctx)
                .await
                .map_err(read)?
                .ok_or_else(|| "the parent space has no selected log".to_string())?;
            let personal_view = personal
                .engine
                .authorization(&mut conn, &personal.ctx)
                .await
                .map_err(read)?
                .ok_or_else(|| "the personal space has no selected log".to_string())?;
            (parent_view, personal_view)
        };
        if parent_view.anchor_device_id == own_device_id {
            return Err(
                "this device may not sequence in the shared space the scope lives in".to_string(),
            );
        }
        if parent_view.closed_revision.is_some() {
            return Err("the parent space is closed".to_string());
        }
        let now = now_ms()?;
        check_restatable(personal, &person, child_of.parent, root).await?;
        let charter = kept_charter(
            personal,
            manager,
            &person,
            child_of.parent,
            root,
            &personal_view,
            now,
        )
        .await?;
        let bind = crate::service::SpaceProposal::Sign(Entry::MemberChild(ChildSpace {
            charter_digest: charter.hash(),
            space: charter.charter.space,
            root: root.clone(),
            membership: SpaceMembership::Explicit,
        }));
        let placed = super::enrollment::place_requested(&session, &parent_view, vec![bind])
            .await
            .and_then(|mut outcomes| {
                outcomes
                    .pop()
                    .unwrap_or_else(|| Err("the bind was not placed".to_string()))
            });
        if let Err(error) = placed {
            drop_founding(personal.files.space(&charter.charter.space)).await?;
            return Err(error);
        }
        Ok(charter)
    }

    /// Resumes every founding this device kept a charter for, see
    /// [`SpaceFiles::write_founding`]. A kept charter whose bind the parent's selected log
    /// holds finishes as [`Self::finish_founding`] does. A founding whose bind still waits in the
    /// parent's outbox for the parent's anchor is kept; any other whose bind never committed, or
    /// was finally refused, is dropped, and the scope stays unshared for a new share.
    /// A kept file that does not decode, or does not verify as this person's founding on this
    /// device, cannot finish either, so it is dropped and reported once.
    ///
    /// [`SpaceFiles::write_founding`]: crate::writer::SpaceFiles::write_founding
    pub(in crate::service) async fn resume_foundings<H: SyncHost>(
        &mut self,
        personal: &Session<'_, H>,
        manager: &PairingManager,
        records: &RecordExchange,
    ) {
        let files = personal.files.clone();
        let stored = blocking(move || {
            let mut stored = Vec::new();
            for space in files.stored_spaces()? {
                let space_files = files.space(&space);
                if space_files.founding_path().exists() {
                    stored.push(space_files);
                }
            }
            Ok(stored)
        })
        .await;
        let stored = match stored {
            Ok(stored) => stored,
            Err(error) => {
                eprintln!("sync: list the foundings to resume: {error}");
                return;
            }
        };
        if stored.is_empty() {
            return;
        }
        let own_device_id = match manager.device_id() {
            Ok(id) => id,
            Err(error) => {
                eprintln!("sync: resume the foundings: {error}");
                return;
            }
        };
        for files in stored {
            let space = *files.space_id();
            if let Err(error) = self
                .resume_founding(personal, records, &own_device_id, files)
                .await
            {
                eprintln!("sync: resume the founding of {}: {error}", space.to_hex());
            }
        }
    }

    /// Resumes the founding whose charter `files` keeps, see [`Self::resume_foundings`].
    async fn resume_founding<H: SyncHost>(
        &mut self,
        personal: &Session<'_, H>,
        records: &RecordExchange,
        own_device_id: &str,
        files: crate::writer::SpaceFiles,
    ) -> Result<(), String> {
        let read = files.clone();
        let charter = match blocking(move || read.read_founding()).await? {
            KeptFounding::None => return Ok(()),
            KeptFounding::Charter(charter) => *charter,
            KeptFounding::Unusable(problem) => {
                drop_founding(files).await?;
                return Err(problem);
            }
        };
        let space = *files.space_id();
        let parent = match &charter.charter.kind {
            SpaceKind::Shared { parent, .. }
                if charter.charter.space == space
                    && charter.charter.anchor_device_id == own_device_id
                    && charter.verify(&personal.ctx.person_key).is_ok() =>
            {
                *parent
            }
            _ => {
                drop_founding(files).await?;
                return Err("the kept charter is not a founding of this device".to_string());
            }
        };
        let bound = {
            let mut conn = acquire(&personal.pool).await?;
            ganbaru_sync::local::bound_charter_digests(&mut conn, parent, space)
                .await
                .map_err(|error| format!("read the binds of the parent: {error}"))?
                .contains(&charter.hash())
        };
        if bound {
            let now = now_ms()?;
            return self
                .finish_founding(personal, records, own_device_id, &charter, now)
                .await;
        }
        let outbox = personal.files.space(&parent).outbox_path();
        let digest = charter.hash();
        let waits = blocking(move || {
            Ok(crate::outbox::Outbox::load(&outbox)?
                .entries()
                .iter()
                .any(|entry| {
                    !entry.ended()
                        && matches!(
                            &entry.proposal.proposal.entry,
                            Entry::ChildSpace(child) | Entry::MemberChild(child)
                                if child.charter_digest == digest
                        )
                }))
        })
        .await?;
        if waits {
            return Ok(());
        }
        drop_founding(files).await
    }

    /// Finishes founding the space of `charter`, which the parent's selected log binds: installs
    /// the charter, enrolls every device the personal log holds that the space does not name
    /// yet, opens the key epochs, names the recovery kit, and drops the kept charter. Each step
    /// leaves what an earlier run did in place, so a founding cut short runs this again.
    async fn finish_founding<H: SyncHost>(
        &mut self,
        personal: &Session<'_, H>,
        records: &RecordExchange,
        own_device_id: &str,
        charter: &SignedCharter,
        now: u64,
    ) -> Result<(), String> {
        let view = {
            let mut conn = acquire(&personal.pool).await?;
            personal
                .engine
                .authorization(&mut conn, &personal.ctx)
                .await
                .map_err(|error| format!("read sync authorization: {error}"))?
                .ok_or_else(|| "the personal space has no selected log".to_string())?
        };
        let ctx = SpaceContext {
            space: charter.charter.space,
            person_key: personal.ctx.person_key,
        };
        let keys = personal.keys.clone();
        let vault_id = personal.files.vault_id.clone();
        let space = ctx.space;
        let admin = blocking(move || ensure_admin_key(keys.as_ref(), &vault_id, &space)).await?;
        {
            let mut conn = acquire(&personal.pool).await?;
            personal
                .engine
                .install_charter(&mut conn, &ctx, charter)
                .await
                .map_err(|error| format!("install shared charter: {error}"))?;
        }
        let session = shared_session(personal, ctx.clone())?;
        let state = self
            .states
            .entry(ctx.space)
            .or_insert_with(|| SpaceState::new(ctx.space, records));
        if !session.ensure_writer(&mut state.writer).await? {
            return Err("the shared space has no writer".to_string());
        }
        let Some(shared) = state.writer.as_mut() else {
            return Err("the shared space has no writer".to_string());
        };
        {
            let mut conn = acquire(&session.pool).await?;
            let named: BTreeSet<String> = session
                .engine
                .authorization(&mut conn, &ctx)
                .await
                .map_err(|error| format!("read shared authorization: {error}"))?
                .map(|founded| {
                    founded
                        .devices
                        .into_iter()
                        .map(|device| device.device_id)
                        .collect()
                })
                .unwrap_or_default();
            for enrolled in &view.devices {
                if enrolled.device_id == own_device_id
                    || enrolled.removed_revision.is_some()
                    || named.contains(&enrolled.device_id)
                {
                    continue;
                }
                authority::enroll(
                    &session.engine,
                    &mut conn,
                    &ctx,
                    &admin,
                    &mut shared.local(),
                    Enrollment {
                        device_id: enrolled.device_id.clone(),
                        device_key: enrolled.device_key,
                        tls_fingerprint: enrolled.tls_fingerprint,
                        label: enrolled.label.clone().unwrap_or_default(),
                        device_kind: enrolled.kind,
                    },
                    now,
                )
                .await?;
            }
        }
        session.record_commit(shared).await?;
        // The anchor publishes its device key first, which sealing the first key epoch needs;
        // a kit this device keeps for the charter's kit key may start the epochs here already.
        session.maintain_space_keys(&mut state.writer, true).await?;
        let Some(shared) = state.writer.as_mut() else {
            return Err("the shared space has no writer".to_string());
        };
        let mut conn = acquire(&session.pool).await?;
        let founded = session
            .engine
            .authorization(&mut conn, &ctx)
            .await
            .map_err(|error| format!("read shared authorization: {error}"))?
            .ok_or_else(|| "the shared space has no selected log".to_string())?;
        let entries = recovery_entries(&view, &founded);
        let committed = !entries.is_empty();
        for entry in entries {
            let proposal = authority::propose(ctx.space, charter.hash(), &admin, entry, now)?;
            authority::sequence(
                &session.engine,
                &mut conn,
                &ctx,
                &mut shared.local(),
                &proposal,
                now,
            )
            .await?
            .map_err(|rejection| format!("name the recovery kit: {rejection}"))?;
        }
        drop(conn);
        if committed {
            session.record_commit(shared).await?;
        }
        if let Err(error) = personal.host.space_founded(&personal.pool, charter).await {
            eprintln!("sync: prepare the founded shared space: {error}");
        }
        let files = personal.files.space(&ctx.space);
        blocking(move || files.remove_founding()).await
    }
}

/// Whether the selected log of the shared space `parent` names this device its anchor.
async fn anchors_parent<H: SyncHost>(
    personal: &Session<'_, H>,
    manager: &PairingManager,
    parent: SpaceId,
) -> Result<bool, String> {
    let session = shared_session(
        personal,
        SpaceContext {
            space: parent,
            person_key: personal.ctx.person_key,
        },
    )?;
    let mut conn = acquire(&session.pool).await?;
    let view = session
        .engine
        .authorization(&mut conn, &session.ctx)
        .await
        .map_err(|error| format!("read the parent's authorization: {error}"))?
        .ok_or_else(|| "the parent space has no selected log".to_string())?;
    Ok(view.anchor_device_id == manager.device_id()?)
}

/// Refuses a share of `root` out of `parent` whose baseline could not restate every row it moves,
/// naming those rows.
async fn check_restatable<H: SyncHost>(
    personal: &Session<'_, H>,
    person: &ganbaru_contacts::PersonKeyPair,
    parent: SpaceId,
    root: &ScopeRoot,
) -> Result<(), String> {
    let mut conn = acquire(&personal.pool).await?;
    personal
        .engine
        .check_shareable(&mut conn, parent, root, &person.public_key())
        .await
        .map_err(|error| format!("share the scope: {error}"))
}

/// Signs the charter of a new shared space under `parent`, rooted at `root` and anchored by
/// this device, and keeps it before any bind names its digest, so a founding cut short after
/// the bind resumes with this charter, see [`Spaces::resume_foundings`]. The charter names an
/// admin key derived from the new space's id, and the recovery admin key `personal_view`, the
/// personal log as it stands now, names: a rotation since founding replaced the personal
/// charter's.
async fn kept_charter<H: SyncHost>(
    personal: &Session<'_, H>,
    manager: &PairingManager,
    person: &ganbaru_contacts::PersonKeyPair,
    parent: SpaceId,
    root: &ScopeRoot,
    personal_view: &AuthorizationView,
    now: u64,
) -> Result<SignedCharter, String> {
    let keys = personal.keys.clone();
    let vault_id = personal.files.vault_id.clone();
    let device = blocking(move || ensure_device_key(keys.as_ref(), &vault_id)).await?;
    let mut charter = Charter {
        space: parent,
        founder: person.public_key(),
        kind: SpaceKind::Shared {
            parent,
            root: root.clone(),
        },
        anchor_device_id: manager.device_id()?,
        anchor_device_key: device.public_key(),
        anchor_tls_fingerprint: tls_fingerprint(manager.certificate()?.as_ref()),
        // Replaced below by the key of the new space, which the id does not depend on.
        anchor_admin_key: AdminPublicKey::from_bytes(*device.public_key().as_bytes()),
        recovery_admin_key: personal_view.kit_admin_key,
        discovery_key: *ganbaru_sync_network::discovery::DiscoveryKey::generate()?.as_bytes(),
        created_at_ms: i64::try_from(now).map_err(|_| "the clock is out of range".to_string())?,
    };
    let space = charter
        .shared_space_id()
        .ok_or_else(|| "a shared charter has a shared space id".to_string())?;
    let keys = personal.keys.clone();
    let vault_id = personal.files.vault_id.clone();
    let admin = blocking(move || ensure_admin_key(keys.as_ref(), &vault_id, &space)).await?;
    charter.space = space;
    charter.anchor_admin_key = admin.public_key();
    let charter =
        sign_charter(&charter, person).map_err(|error| format!("sign charter: {error}"))?;
    let files = personal.files.space(&charter.charter.space);
    let kept = charter.clone();
    blocking(move || files.write_founding(&kept)).await?;
    Ok(charter)
}

/// Removes the kept charter of a founding that cannot finish, and the space's directory when
/// nothing else is left in it.
async fn drop_founding(files: crate::writer::SpaceFiles) -> Result<(), String> {
    blocking(move || {
        files.remove_founding()?;
        match std::fs::remove_dir(files.space_directory()) {
            Ok(()) => Ok(()),
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::DirectoryNotEmpty
                ) =>
            {
                Ok(())
            }
            Err(error) => Err(format!("remove an unfinished founding: {error}")),
        }
    })
    .await
}

/// The entries that give the space `founded` shows the recovery state of the personal log
/// `personal`: the recovery encryption key the personal log names, which opens a key epoch,
/// then the recovery admin key a regeneration installed. The charter already names the kit
/// admin key. Before the personal log names an encryption key, the anchor starts the key
/// epochs from the kit this device keeps.
fn recovery_entries(personal: &AuthorizationView, founded: &AuthorizationView) -> Vec<Entry> {
    let mut entries = Vec::new();
    if let Some(encryption_key) = personal.recovery_encryption_key
        && founded.recovery_encryption_key != Some(encryption_key)
    {
        entries.push(authority::recovery_key_entry(encryption_key));
    }
    if personal.recovery_admin_key != founded.recovery_admin_key {
        entries.push(Entry::SetRole(SetRole::Recovery {
            recovery_admin_key: personal.recovery_admin_key,
        }));
    }
    entries
}

/// Points where a test cuts a founding short, as a failure or crash there would, named by the
/// key of the root whose founding stops.
#[cfg(test)]
pub(in crate::service) mod cut {
    use std::collections::BTreeSet;
    use std::sync::Mutex;

    /// Roots whose founding stops after the charter is kept and before the bind is proposed.
    pub(in crate::service) static BEFORE_BIND: Mutex<BTreeSet<String>> =
        Mutex::new(BTreeSet::new());
    /// Roots whose founding stops after the bind is sequenced and before the charter installs.
    pub(in crate::service) static AFTER_BIND: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

    /// Fails when `point` names `root_key`.
    pub(super) fn at(point: &Mutex<BTreeSet<String>>, root_key: &str) -> Result<(), String> {
        let cut = point
            .lock()
            .map_err(|_| "founding cut lock poisoned".to_string())?
            .contains(root_key);
        if cut {
            return Err("the founding was cut short".to_string());
        }
        Ok(())
    }
}
