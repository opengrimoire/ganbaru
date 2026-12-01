//! Founds a shared space on the coordinator: the bind of a scope root in the log the root lives
//! in, the personal log or the log of a shared space this device anchors, the charter of the new
//! space, and the enrollment of every linked device. The collaboration share command asks for it
//! after checking that the build opens the scope kind.

use super::{SpaceState, Spaces, shared_session};
use crate::authority::{self, Enrollment, ensure_admin_key, read_admin_key};
use crate::now_ms;
use crate::records::RecordExchange;
use crate::service::host::SyncHost;
use crate::service::{Session, acquire, blocking, tls_fingerprint};
use crate::writer::{ActiveWriter, KeptFounding, ensure_device_key};
use ganbaru_contacts::PersonPublicKey;
use ganbaru_handoff::pairing::PairingManager;
use ganbaru_sync::{AuthorizationView, SpaceContext};
use ganbaru_sync_contracts::{
    AdminKeyPair, Charter, ChildSpace, Digest32, Entry, ScopeRoot, SetRole, SignedCharter,
    SignedProposal, SpaceId, SpaceKind, SpaceMembership, sign_charter,
};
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
    pub(in crate::service) async fn found_requested<H: SyncHost>(
        &mut self,
        personal: &Session<'_, H>,
        manager: &PairingManager,
        writer: &mut Option<ActiveWriter>,
        records: &RecordExchange,
        requests: Vec<SharedSpaceRequest>,
    ) -> bool {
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

    /// Founds the requested child spaces whose parent is among `ready`, the shared spaces this
    /// pass may sequence in, and refuses the others. Returns whether a request founded one.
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
                Some(child_of) if ready.contains(&child_of.parent) => {
                    self.found(
                        personal,
                        manager,
                        BindIn::Shared(child_of),
                        records,
                        &request.root,
                    )
                    .await
                }
                Some(_) => Err(
                    "this device may not sequence in the shared space the scope lives in"
                        .to_string(),
                ),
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
        let keys = personal.keys.clone();
        let vault_id = personal.files.vault_id.clone();
        let device = blocking(move || ensure_device_key(keys.as_ref(), &vault_id)).await?;
        let now = now_ms()?;
        let root = root.clone();
        // A share whose baseline could not restate every row it moves is refused before
        // anything is proposed, naming those rows.
        {
            let mut conn = acquire(&personal.pool).await?;
            personal
                .engine
                .check_shareable(&mut conn, log.space, &root, &person.public_key())
                .await
                .map_err(|error| format!("share the scope: {error}"))?;
        }
        let mut charter = Charter {
            space: log.space,
            founder: person.public_key(),
            kind: SpaceKind::Shared {
                parent: log.space,
                root: root.clone(),
            },
            anchor_device_id: own_device_id.clone(),
            anchor_device_key: device.public_key(),
            anchor_tls_fingerprint: tls_fingerprint(manager.certificate()?.as_ref()),
            // Replaced below by the key of the new space, which the id does not depend on.
            anchor_admin_key: log.admin.public_key(),
            recovery_admin_key: view.kit_admin_key,
            discovery_key: *ganbaru_handoff::discovery::DiscoveryKey::generate()?.as_bytes(),
            created_at_ms: i64::try_from(now)
                .map_err(|_| "the clock is out of range".to_string())?,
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
            sign_charter(&charter, &person).map_err(|error| format!("sign charter: {error}"))?;
        // The charter is kept before the bind names its digest, so a founding cut short after
        // the bind resumes with this charter, see [`Self::resume_foundings`].
        let files = personal.files.space(&charter.charter.space);
        let kept = charter.clone();
        blocking(move || files.write_founding(&kept)).await?;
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
        self.sequence_bind(personal, bind_in, &bind, now).await?;
        #[cfg(test)]
        cut::at(&cut::AFTER_BIND, &cut_key)?;
        self.finish_founding(personal, records, &own_device_id, &charter, now)
            .await?;
        Ok(charter)
    }

    /// Resumes every founding this device kept a charter for, see
    /// [`SpaceFiles::write_founding`]. A kept charter whose bind the parent's selected log
    /// holds finishes as [`Self::finish_founding`] does; one whose bind never committed, which
    /// the founder sequences itself, is dropped, and the scope stays unshared for a new share.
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
        let files = personal.files.space(&ctx.space);
        blocking(move || files.remove_founding()).await
    }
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

/// Installs the charter of a shared space the personal log of this device binds, for tests:
/// the founder's other linked devices learn the charter through no production path yet.
/// Returns whether the space is known here yet; the bind arrives through the personal log.
#[cfg(any(test, feature = "test-support"))]
pub async fn install_shared_charter<H: SyncHost>(
    host: &H,
    charter: &SignedCharter,
) -> Result<bool, String> {
    use ganbaru_sync::{SyncError, local};

    let pool = host.connect_for_sync().await?;
    let vault_id = host.active_vault_id()?;
    let mut conn = acquire(&pool).await?;
    let Some(personal) = local::space_contexts(&mut conn, &vault_id)
        .await
        .map_err(|error| format!("read sync spaces: {error}"))?
        .into_iter()
        .next()
    else {
        return Ok(false);
    };
    let ctx = SpaceContext {
        space: charter.charter.space,
        person_key: personal.person_key,
    };
    match host
        .engine()?
        .install_charter(&mut conn, &ctx, charter)
        .await
    {
        Ok(_) => Ok(true),
        Err(SyncError::UnknownSpace) => Ok(false),
        Err(error) => Err(format!("install shared charter: {error}")),
    }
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
