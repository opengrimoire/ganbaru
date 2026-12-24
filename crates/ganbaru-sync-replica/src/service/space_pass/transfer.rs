//! Ownership transfer of a shared space between two people.
//!
//! The owner's anchor sequences the offer once its person accepted: the `set role` that makes
//! the candidate's taking desktop an admin with the key the accepted answer named. The taking
//! desktop then seals the handover with that key, which moves both the anchor and ownership
//! to its person. The offer is bounded by the accepted offer's expiry: the candidate takes
//! only before it, and once it passed by [`TAKE_GRACE_MS`], or once the candidate stops being
//! one, the anchor demotes the device back to a member. Narrowing or removing the candidate
//! also revokes its admin keys in the engine, so a take that races it is objected to.
//!
//! The owner's device keeps a transfer hint per space, the taking desktop's device id,
//! certificate fingerprint, and endpoints, so it dials that desktop while it holds the offer
//! and after it took the space; the peer book keeps only the person's own devices.

#[cfg(desktop)]
use super::{SpacePass, SpaceState, read_head};
#[cfg(desktop)]
use crate::service::host::SyncHost;
#[cfg(desktop)]
use crate::service::{acquire, blocking};
#[cfg(desktop)]
use crate::{authority, now_ms, outbox};
#[cfg(desktop)]
use ganbaru_sync_contracts::{Capabilities, Entry, ProposalRejection, SetRole};

use crate::peers::admission::fingerprint_hex;
use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync::{AuthorizationView, EnrolledDevice};
use ganbaru_sync_contracts::{AdminPublicKey, DeviceKind, DeviceRole};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// How long after an offer's expiry the anchor waits before it demotes the taking desktop, so
/// a take sealed just before the expiry reaches the anchor before the demotion would object
/// to it.
pub const TAKE_GRACE_MS: i64 = 10 * 60 * 1000;

/// Most endpoints a transfer hint keeps for the taking desktop.
pub const MAX_TRANSFER_ENDPOINTS: usize = 4;

const HINT_SCHEMA_VERSION: u32 = 1;
const MAX_HINT_BYTES: u64 = 16 * 1024;

/// What the collaboration pass asks the pass of one shared space to do for an accepted
/// ownership transfer. The request stays until the caller ends it with
/// [`crate::service::SyncRuntime::end_transfer`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransferRequest {
    /// On the owner's anchor: offer the space to `candidate`, whose desktop `device_id` takes
    /// it with `admin_key`, until `expires_at_ms`.
    Offer {
        candidate: PersonPublicKey,
        device_id: String,
        admin_key: AdminPublicKey,
        /// Where the owner's device dials the taking desktop, at most
        /// [`MAX_TRANSFER_ENDPOINTS`].
        endpoints: Vec<String>,
        expires_at_ms: i64,
    },
    /// On the candidate's taking desktop: take the space once the owner's anchor offered it,
    /// before `expires_at_ms`.
    Take { expires_at_ms: i64 },
}

/// Where a transfer request stands after the last pass of its space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferProgress {
    /// The pass could not act yet, for example because this device does not anchor the space
    /// or was not in step with the anchor.
    Waiting,
    /// The log makes the taking desktop an admin with the offered key.
    Offered,
    /// The log names the candidate as the space's owner.
    Completed,
    /// The offer expired, the candidate stopped being one, or the log refused the offer or
    /// the take for good; nothing more happens for it.
    Lapsed,
}

impl TransferRequest {
    /// Refuses an offer with an empty device id or too many endpoints.
    pub fn check(&self) -> Result<(), String> {
        if let Self::Offer {
            device_id,
            endpoints,
            ..
        } = self
            && (device_id.is_empty() || endpoints.len() > MAX_TRANSFER_ENDPOINTS)
        {
            return Err("the transfer request is malformed".to_string());
        }
        Ok(())
    }
}

/// The taking desktop the owner's device dials for one space.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::service) struct TransferHint {
    schema_version: u32,
    pub(in crate::service) device_id: String,
    /// Hex SHA-256 fingerprint of the certificate the space enrolled for the device.
    pub(in crate::service) fingerprint: String,
    pub(in crate::service) endpoints: Vec<String>,
}

/// Reads the transfer hint at `path`, `None` when there is none. Refuses a symbolic link, a
/// file that is too large, has another schema version, or names malformed endpoints.
pub(in crate::service) fn read_hint(path: &Path) -> Result<Option<TransferHint>, String> {
    let bytes = match ganbaru_atomic_files::read_regular_file_capped(
        path,
        MAX_HINT_BYTES,
        ganbaru_atomic_files::FinalSymlink::Refuse,
    ) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("read sync transfer hint: {error}")),
    };
    let hint: TransferHint = serde_json::from_slice(&bytes)
        .map_err(|error| format!("parse sync transfer hint: {error}"))?;
    if hint.schema_version != HINT_SCHEMA_VERSION {
        return Err("sync transfer hint has an unsupported schema version".to_string());
    }
    if hint.device_id.is_empty()
        || hint.endpoints.len() > MAX_TRANSFER_ENDPOINTS
        || super::super::join::dialable(&hint.endpoints).len() != hint.endpoints.len()
    {
        return Err("sync transfer hint is malformed".to_string());
    }
    Ok(Some(hint))
}

#[cfg(desktop)]
fn write_hint(path: &Path, hint: &TransferHint) -> Result<(), String> {
    if read_hint(path).ok().flatten().as_ref() == Some(hint) {
        return Ok(());
    }
    let bytes = serde_json::to_vec_pretty(hint)
        .map_err(|error| format!("encode sync transfer hint: {error}"))?;
    if let Some(parent) = path.parent() {
        ganbaru_atomic_files::create_private_directories(parent)
            .map_err(|error| format!("create the space sync directory: {error}"))?;
    }
    ganbaru_sync_network::pairing::write_private_file_atomically(path, &bytes)
}

#[cfg(desktop)]
fn remove_hint(path: &Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("remove sync transfer hint: {error}")),
    }
}

/// The live, unheld desktop `device_id` of `view`.
fn live_desktop<'a>(view: &'a AuthorizationView, device_id: &str) -> Option<&'a EnrolledDevice> {
    view.devices.iter().find(|device| {
        device.device_id == device_id
            && device.removed_revision.is_none()
            && !device.held
            && device.kind == DeviceKind::Desktop
    })
}

/// The hinted device the owner's device dials in `view`: the space's anchor once the
/// transfer completed, or, while this device anchors the space, a desktop that holds an
/// admin role it can only hold through the offer. The device must be the live desktop with
/// the hinted certificate.
pub(in crate::service) fn hinted_target(
    view: &AuthorizationView,
    own_device_id: &str,
    hint: &TransferHint,
) -> bool {
    if hint.device_id == own_device_id {
        return false;
    }
    let Some(device) = live_desktop(view, &hint.device_id) else {
        return false;
    };
    if fingerprint_hex(&device.tls_fingerprint) != hint.fingerprint {
        return false;
    }
    view.anchor_device_id == hint.device_id
        || (view.anchor_device_id == own_device_id && matches!(device.role, DeviceRole::Admin(_)))
}

/// The entry that returns `device_id` to a member, which also revokes its admin key.
#[cfg(desktop)]
fn demote_entry(device_id: &str) -> Entry {
    Entry::SetRole(SetRole::Device {
        device_id: device_id.to_string(),
        role: DeviceRole::Member,
    })
}

#[cfg(desktop)]
impl<H: SyncHost> SpacePass<'_, '_, H> {
    /// Acts on the transfer request of this space, if any, and records its progress.
    /// Returns whether an entry was sealed.
    pub(super) async fn run_transfer(&self, state: &mut SpaceState) -> Result<bool, String> {
        let space = self.session.ctx.space;
        let Some(request) = self.runtime.transfer_request(space) else {
            return Ok(false);
        };
        let (progress, sealed) = match request {
            TransferRequest::Offer {
                candidate,
                device_id,
                admin_key,
                endpoints,
                expires_at_ms,
            } => {
                self.offer_transfer(
                    state,
                    &candidate,
                    &device_id,
                    admin_key,
                    endpoints,
                    expires_at_ms,
                )
                .await?
            }
            TransferRequest::Take { expires_at_ms } => {
                self.take_offered(state, expires_at_ms).await?
            }
        };
        self.runtime.record_transfer_progress(space, progress);
        Ok(sealed)
    }

    /// On the owner's anchor, sequences the offer to `device_id` while `candidate` still holds
    /// full access with no end date and `device_id` is one of its live desktops, and demotes
    /// the device once the offer lapsed.
    async fn offer_transfer(
        &self,
        state: &mut SpaceState,
        candidate: &PersonPublicKey,
        device_id: &str,
        admin_key: AdminPublicKey,
        endpoints: Vec<String>,
        expires_at_ms: i64,
    ) -> Result<(TransferProgress, bool), String> {
        let session = self.session;
        let hint_path = session.space_files.transfer_hint_path();
        let Some(view) = read_head(session).await?.view else {
            return Ok((TransferProgress::Waiting, false));
        };
        if view.owner == *candidate {
            // The hint stays: the owner's device keeps dialing the new anchor there.
            return Ok((TransferProgress::Completed, false));
        }
        let now = i64::try_from(now_ms()?).unwrap_or(i64::MAX);
        let access = {
            let mut conn = acquire(&session.pool).await?;
            session
                .engine
                .person_access(&mut conn, &session.ctx, candidate)
                .await
                .map_err(|error| format!("read the transfer candidate's access: {error}"))?
        };
        let candidate_holds = access.is_some_and(|access| {
            access.member
                && access.capabilities == Capabilities::ALL
                && access.expires_at_ms.is_none()
                && access.devices.iter().any(|device| device == device_id)
        });
        let device = live_desktop(&view, device_id);
        let offered = authority::is_admin(&view, device_id, &admin_key);
        let lapsed = !candidate_holds || device.is_none() || now >= expires_at_ms;
        if lapsed && offered && now < expires_at_ms.saturating_add(TAKE_GRACE_MS) && candidate_holds
        {
            // A take sealed before the expiry may still be on its way.
            return Ok((TransferProgress::Offered, false));
        }
        if !self.moves_operations(state)
            || !self.may_sequence
            || view.frozen_at.is_some()
            || view.closed_revision.is_some()
            || !session.anchors_here(self.manager).await?
        {
            return Ok((TransferProgress::Waiting, false));
        }
        let admin = session.admin_key().await?;
        if !authority::is_admin(&view, self.own_device_id, &admin.public_key()) {
            return Ok((TransferProgress::Waiting, false));
        }
        let holds_admin_role = view.devices.iter().any(|enrolled| {
            enrolled.device_id == device_id
                && enrolled.removed_revision.is_none()
                && matches!(enrolled.role, DeviceRole::Admin(_))
        });
        if lapsed {
            if !holds_admin_role {
                blocking(move || remove_hint(&hint_path)).await?;
                return Ok((TransferProgress::Lapsed, false));
            }
            return match self
                .sequence_entry(state, &admin, &view, demote_entry(device_id))
                .await?
            {
                Ok(_) => Ok((TransferProgress::Waiting, true)),
                Err(rejection) if !outbox::is_final(rejection) => {
                    Ok((TransferProgress::Waiting, false))
                }
                Err(_) => {
                    blocking(move || remove_hint(&hint_path)).await?;
                    Ok((TransferProgress::Lapsed, false))
                }
            };
        }
        let Some(device) = device else {
            return Ok((TransferProgress::Waiting, false));
        };
        let hint = TransferHint {
            schema_version: HINT_SCHEMA_VERSION,
            device_id: device_id.to_string(),
            fingerprint: fingerprint_hex(&device.tls_fingerprint),
            endpoints: super::super::join::dialable(&endpoints),
        };
        blocking(move || write_hint(&hint_path, &hint)).await?;
        if offered {
            return Ok((TransferProgress::Offered, false));
        }
        match self
            .sequence_entry(
                state,
                &admin,
                &view,
                authority::promote_entry(device_id, admin_key),
            )
            .await?
        {
            Ok(_) => Ok((TransferProgress::Offered, true)),
            Err(rejection) if !outbox::is_final(rejection) => {
                Ok((TransferProgress::Waiting, false))
            }
            Err(rejection) => {
                eprintln!(
                    "sync: space {} refused the ownership transfer offer: {rejection}",
                    session.ctx.space.to_hex()
                );
                Ok((TransferProgress::Lapsed, false))
            }
        }
    }

    /// Signs `entry` with this anchor's admin key and sequences it through the space's writer.
    pub(super) async fn sequence_entry(
        &self,
        state: &mut SpaceState,
        admin: &ganbaru_sync_contracts::AdminKeyPair,
        view: &AuthorizationView,
        entry: Entry,
    ) -> Result<Result<u64, ProposalRejection>, String> {
        let session = self.session;
        let Some(active) = state.writer.as_mut() else {
            return Ok(Err(ProposalRejection::NotAnchor));
        };
        let now = now_ms()?;
        let proposal = authority::propose(session.ctx.space, view.charter, admin, entry, now)?;
        let outcome = {
            let mut conn = acquire(&session.pool).await?;
            authority::sequence(
                &session.engine,
                &mut conn,
                &session.ctx,
                &mut active.local(),
                &proposal,
                now,
            )
            .await?
        };
        session.record_commit(active).await?;
        Ok(outcome)
    }

    /// On the candidate's taking desktop, seals the handover that takes the space, once the
    /// log offers it to this device with this device's admin key of the space, the space is
    /// owned by another person, the offer has not expired, and this pass left the device
    /// current with the owner's anchor. The take moves ownership to this device's person.
    async fn take_offered(
        &self,
        state: &mut SpaceState,
        expires_at_ms: i64,
    ) -> Result<(TransferProgress, bool), String> {
        let session = self.session;
        let Some(view) = read_head(session).await?.view else {
            return Ok((TransferProgress::Waiting, false));
        };
        if self
            .personal_view
            .is_some_and(|personal| personal.owner == view.owner)
        {
            return Ok((TransferProgress::Completed, false));
        }
        let now = i64::try_from(now_ms()?).unwrap_or(i64::MAX);
        if now >= expires_at_ms {
            return Ok((TransferProgress::Lapsed, false));
        }
        if !self.moves_operations(state)
            || !self.may_sequence
            || self.personal_view.is_none()
            || view.frozen_at.is_some()
            || view.closed_revision.is_some()
            || view.anchor_device_id == self.own_device_id
        {
            return Ok((TransferProgress::Waiting, false));
        }
        let Some(reported) = state
            .peers
            .get(&view.anchor_device_id)
            .and_then(|peer| peer.anchor_stored.clone())
        else {
            return Ok((TransferProgress::Waiting, false));
        };
        let admin = session.admin_key().await?;
        if !authority::is_admin(&view, self.own_device_id, &admin.public_key()) {
            return Ok((TransferProgress::Waiting, false));
        }
        let Some(active) = state.writer.as_mut() else {
            return Ok((TransferProgress::Waiting, false));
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
                    "sync: took ownership of space {} at authorization revision {revision}",
                    session.ctx.space.to_hex()
                );
                Ok((TransferProgress::Completed, true))
            }
            Err(rejection) if !outbox::is_final(rejection) => {
                Ok((TransferProgress::Waiting, false))
            }
            Err(rejection) => {
                eprintln!(
                    "sync: space {} refused the ownership take: {rejection}",
                    session.ctx.space.to_hex()
                );
                Ok((TransferProgress::Lapsed, false))
            }
        }
    }
}
