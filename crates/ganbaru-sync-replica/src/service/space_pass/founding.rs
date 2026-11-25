//! Founds a shared space on the coordinator for tests: the bind of a project in the personal
//! log, the charter of the new space, and the enrollment of every linked device. Founding and
//! membership that people reach are not built here, so nothing outside tests calls this.

use super::{SpaceState, Spaces, shared_session};
use crate::authority::{self, Enrollment, ensure_admin_key};
use crate::now_ms;
use crate::records::RecordExchange;
use crate::service::host::SyncHost;
use crate::service::{Session, acquire, blocking, tls_fingerprint};
use crate::writer::{ActiveWriter, ensure_device_key};
use ganbaru_handoff::pairing::PairingManager;
use ganbaru_sync::{AuthorizationView, SpaceContext, SyncError, local};
use ganbaru_sync_contracts::{
    Charter, ChildSpace, Entry, RowKey, ScopeKind, ScopeRoot, SetRole, SignedCharter, SpaceKind,
    SpaceMembership, sign_charter,
};
use tokio::sync::oneshot;

/// A request to found a shared space rooted at one project, waiting for the anchor pass.
pub(in crate::service) struct SharedSpaceRequest {
    /// The key of the project row the space is rooted at.
    pub(in crate::service) root: String,
    pub(in crate::service) reply: oneshot::Sender<Result<SignedCharter, String>>,
}

impl Spaces {
    /// Founds the shared spaces tests asked for and answers each request with the charter of
    /// its space.
    pub(in crate::service) async fn found_requested<H: SyncHost>(
        &mut self,
        personal: &Session<'_, H>,
        manager: &PairingManager,
        writer: &mut Option<ActiveWriter>,
        records: &RecordExchange,
        requests: Vec<SharedSpaceRequest>,
    ) {
        for request in requests {
            let outcome = self
                .found(personal, manager, writer, records, &request.root)
                .await;
            let _ = request.reply.send(outcome);
        }
    }

    /// Founds a shared space rooted at the project `root`, anchored by this device: sequences
    /// the bind in the personal log, installs the charter, and enrolls every device the
    /// personal log holds. The personal admin key signs the bind; the charter names an admin key
    /// derived from the new space's id, which leaves the admin key out, so a relay cannot link
    /// one person's spaces through a common key.
    async fn found<H: SyncHost>(
        &mut self,
        personal: &Session<'_, H>,
        manager: &PairingManager,
        writer: &mut Option<ActiveWriter>,
        records: &RecordExchange,
        root: &str,
    ) -> Result<SignedCharter, String> {
        let Some(active) = writer.as_mut() else {
            return Err("founding a shared space waits for the sync writer".to_string());
        };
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
        let personal_admin = personal.admin_key().await?;
        let keys = personal.keys.clone();
        let vault_id = personal.files.vault_id.clone();
        let device = blocking(move || ensure_device_key(keys.as_ref(), &vault_id)).await?;
        let now = now_ms()?;
        let root = ScopeRoot {
            kind: ScopeKind::Project,
            key: RowKey::new(root).map_err(|error| format!("shared space root: {error}"))?,
        };
        // A share whose baseline could not restate every row it moves is refused before
        // anything is proposed, naming those rows.
        {
            let mut conn = acquire(&personal.pool).await?;
            personal
                .engine
                .check_shareable(&mut conn, personal.ctx.space, &root, &person.public_key())
                .await
                .map_err(|error| format!("share the project: {error}"))?;
        }
        let mut charter = Charter {
            space: personal.ctx.space,
            founder: person.public_key(),
            kind: SpaceKind::Shared {
                parent: personal.ctx.space,
                root: root.clone(),
            },
            anchor_device_id: own_device_id.clone(),
            anchor_device_key: device.public_key(),
            anchor_tls_fingerprint: tls_fingerprint(manager.certificate()?.as_ref()),
            // Replaced below by the key of the new space, which the id does not depend on.
            anchor_admin_key: personal_admin.public_key(),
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
        let ctx = SpaceContext {
            space: charter.charter.space,
            person_key: personal.ctx.person_key,
        };
        {
            let mut conn = acquire(&personal.pool).await?;
            let bind = authority::propose(
                personal.ctx.space,
                view.charter,
                &personal_admin,
                Entry::ChildSpace(ChildSpace {
                    charter_digest: charter.hash(),
                    space: ctx.space,
                    root,
                    membership: SpaceMembership::Explicit,
                }),
                now,
            )?;
            authority::sequence(
                &personal.engine,
                &mut conn,
                &personal.ctx,
                &mut active.local(),
                &bind,
                now,
            )
            .await?
            .map_err(|rejection| format!("bind the shared space: {rejection}"))?;
        }
        personal.record_commit(active).await?;
        {
            let mut conn = acquire(&personal.pool).await?;
            personal
                .engine
                .install_charter(&mut conn, &ctx, &charter)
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
            for enrolled in &view.devices {
                if enrolled.device_id == own_device_id || enrolled.removed_revision.is_some() {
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
        if entries.is_empty() {
            return Ok(charter);
        }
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
        session.record_commit(shared).await?;
        Ok(charter)
    }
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

/// Installs the charter of a shared space the personal log of this device binds. Returns
/// whether the space is known here yet; the bind arrives through the personal log.
pub async fn install_shared_charter<H: SyncHost>(
    host: &H,
    charter: &SignedCharter,
) -> Result<bool, String> {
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
