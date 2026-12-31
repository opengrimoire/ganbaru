//! The join service: drives one device's [`Join`] of a shared space another person invited it
//! to, from the acceptance to a confirmed copy of the space.
//!
//! [`Join`] owns every phase; this module only runs the step a phase asks for and reports its
//! result back. The steps go through [`JoinSteps`], which [`AnchorJoinSteps`] implements over the
//! member listener of the anchor:
//!
//! - Waiting for enrollment, the device fetches its checkpoint from the anchor the invitation
//!   names, pinned to that anchor's certificate. The listener admits only devices a selected log
//!   enrolls, so any failure before the fetch succeeds means the enrollment is not sequenced yet,
//!   and the join lapses once the invitation expires. When the anchor is unreachable and the
//!   inviter sent a relay grant, the device reads the checkpoint once through the relay instead;
//!   any relay failure spends the grant and counts as unreachable, never as a refusal.
//! - The import commits the space joining (see [`Engine::joining_head`]) and the anchor comes
//!   from the imported selected log, never from the checkpoint server or the invitation.
//! - Confirming, the device exchanges authorization records with the anchor the log it holds
//!   names, follows a handover those records bring, and asks that anchor for the head of its
//!   log. The join is confirmed only when this device selects that head and it extends the
//!   imported one; the gate is cleared in the transaction that records the join as joined. When
//!   the anchor is unreachable and the log names a relay, the records and a head the anchor
//!   signed for this device come through the relay instead, see [`crate::relay::head`].
//! - A person who was removed and invited again may accept on a device that was offline for the
//!   removal and still holds the copy of the earlier join. The new join then confirms over that
//!   copy. The removal in its log ends the earlier join, never the new one: when the earlier
//!   join sees it, its purge makes way for a fresh import, and when the log already enrolls the
//!   device again, the new join is confirmed in place against a head the anchor itself reported.
//!   Another device of the person whose copy the removal reached drops it and imports again, see
//!   [`HeldAccess::Returning`]. A new join never takes a copy away on the word of its invitation
//!   alone: only a log that no longer names the device live does.
//! - A join that ended after its import began purges the space and drops its keys. A refused or
//!   lapsed join leaves a space alone that this device holds through its parent, see
//!   [`EndedSpaces`].

use crate::client::{PeerIds, SyncTransport};
use crate::keys::SpaceKeys;
use crate::records::{RecordExchange, RecordSession, peer_class};
use crate::relay::head::{Confirming, HeadAsk, ReportedHead, confirm_reported, quarantined};
use crate::service::transport::{MemberTransport, SyncDialer};
use crate::writer::{SpaceFiles, SyncFiles};
use ganbaru_collaboration::JoinStatus;
use ganbaru_collaboration::{
    CollaborationRecords, Join, JoinEnd, JoinPhase, JoinRecord, LogAnchor, RecordKind,
    StoredRecord, join_row,
};
use ganbaru_sync::{
    DomainChanges, Engine, JoinConfirmation, Joiner, PurgeRefusal, SelectedHead, SpaceContext,
};
use ganbaru_sync_contracts::ids::{hex, parse_hex};
use ganbaru_sync_contracts::{Digest32, EncryptionKeyPair, SignedLogHead, SpaceId};
use ganbaru_sync_network::dial::validate_dial_endpoint;
use ganbaru_sync_network::pairing::PairingManager;
use ganbaru_sync_network::protocol::{ControlMessage, PROTOCOL_VERSION};
use sqlx::{FromRow, SqliteConnection, SqlitePool};
use std::collections::{BTreeMap, BTreeSet};
use std::net::SocketAddr;
use std::sync::Arc;

/// Why a fetch of the checkpoint did not return bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchFailure {
    /// The anchor could not be reached, refused the connection, or refused the request: before
    /// the enrollment is seen this is still waiting.
    Unreachable(String),
    /// The checkpoint the anchor served is malformed.
    Invalid(String),
}

/// Why a step that talks to the anchor failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepFailure {
    /// A later attempt may succeed.
    Transient(String),
    /// The step can never succeed: the join ends refused.
    Final(String),
}

/// What the selected log this device holds of a space says about this device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeldAccess {
    /// The log removes nothing here: it names the device live or not at all, or this device
    /// holds no log of the space.
    Live,
    /// The device left with its person, who was admitted again and enrolled another device since.
    /// The device returns once its own enrollment is sequenced again.
    Returning,
    /// The log removes the device, for good or with a person who has not joined again on
    /// another device.
    Removed,
}

/// The steps a join runs. Each one does its work and reports what it found; none changes the
/// phase of the join.
#[allow(async_fn_in_trait)]
pub trait JoinSteps {
    /// The current time in Unix milliseconds.
    fn now_ms(&self) -> i64;

    /// Fetches the checkpoint of `join` from the anchor the invitation names.
    async fn fetch(&self, join: &Join) -> Result<Vec<u8>, FetchFailure>;

    /// Imports `bytes` as the space of `join`, which leaves it joining, and returns the space.
    async fn import(&self, join: &Join, bytes: &[u8]) -> Result<SpaceId, StepFailure>;

    /// The anchor the selected log of `space` this device holds names, `None` while it holds
    /// no log of the space.
    async fn log_anchor(&self, space: SpaceId) -> Result<Option<LogAnchor>, String>;

    /// What the selected log of `space` this device holds says about this device.
    async fn access(&self, space: SpaceId) -> Result<HeldAccess, String>;

    /// Whether the held copy of the space is the unconfirmed import of `join` alone, so a
    /// removal in its log ends `join` and not an earlier join of the same space.
    async fn sole_import(&self, join: &Join) -> Result<bool, String>;

    /// Exchanges authorization records with `anchor`, or with the space's relay when the anchor
    /// is unreachable, and returns the head of the log the anchor reported that way.
    async fn exchange(
        &self,
        space: SpaceId,
        anchor: &LogAnchor,
    ) -> Result<ReportedHead, StepFailure>;

    /// Confirms the join of `space` against `reported` and, when that holds, saves `record` in
    /// the same transaction and ends every other open join of the space with it. The confirmed
    /// copy of an earlier join has no gate left, so it confirms the new join only while the held
    /// log of the invited charter names this device live and holds a head the anchor reported
    /// directly.
    async fn confirm(
        &self,
        space: SpaceId,
        reported: &ReportedHead,
        record: &JoinRecord,
    ) -> Result<JoinConfirmation, String>;

    /// Saves the record of the join, ranked against the stored one.
    async fn save(&self, record: &JoinRecord) -> Result<(), String>;

    /// Whether this device holds `space` through its parent, so that a refused or lapsed join
    /// of it purges nothing. A copy that still waits for its confirmation counts only when the
    /// parent's own log binds the space.
    async fn held_through_parent(&self, space: SpaceId) -> Result<bool, String>;

    /// Removes everything of `space` from this device: rows, log, and writer files. A space
    /// this device no longer holds purges as a no-op, so a purge a crash interrupted runs again.
    async fn purge(&self, space: SpaceId) -> Result<(), String>;
}

/// What one [`advance`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JoinProgress {
    /// The join waits for the anchor to sequence the enrollment.
    Waiting,
    /// The space is imported and waits for a confirming exchange.
    Confirming,
    /// The space is usable.
    Joined,
    /// The join ended; the space, if any, is purged unless this device holds it through its
    /// parent.
    Ended,
}

/// Runs the step the phase of `join` asks for, then the ones that follow while each succeeds,
/// and saves the record whenever the phase changes. A step that fails leaves the join in its
/// phase for the next pass.
pub async fn advance<S: JoinSteps>(join: &mut Join, steps: &S) -> Result<JoinProgress, String> {
    match join.phase() {
        JoinPhase::Joined => match steps.access(join.space()).await? {
            HeldAccess::Live => {}
            HeldAccess::Returning => {
                steps.purge(join.space()).await?;
                join.readmitted()
                    .map_err(|error| format!("join step out of order: {error:?}"))?;
            }
            HeldAccess::Removed => join.removed(),
        },
        JoinPhase::Importing { .. } | JoinPhase::Confirming { .. } => {
            end_if_removed(join, steps).await?;
        }
        JoinPhase::AwaitingEnrollment | JoinPhase::Ended(_) => {}
    }
    if matches!(
        join.phase(),
        JoinPhase::AwaitingEnrollment | JoinPhase::Importing { .. }
    ) {
        import(join, steps).await?;
    }
    if matches!(join.phase(), JoinPhase::Confirming { .. }) {
        confirm(join, steps).await?;
        if matches!(join.phase(), JoinPhase::Confirming { .. })
            && steps.access(join.space()).await? != HeldAccess::Live
        {
            join.lapse_unenrolled(steps.now_ms());
        }
    }
    Ok(match join.phase() {
        JoinPhase::AwaitingEnrollment | JoinPhase::Importing { .. } => JoinProgress::Waiting,
        JoinPhase::Confirming { .. } => JoinProgress::Confirming,
        JoinPhase::Joined => JoinProgress::Joined,
        JoinPhase::Ended(end) => {
            let failed = matches!(end, JoinEnd::Refused | JoinEnd::Lapsed);
            steps.save(&join.record()).await?;
            if join.needs_purge() && !(failed && steps.held_through_parent(join.space()).await?) {
                steps.purge(join.space()).await?;
            }
            JoinProgress::Ended
        }
    })
}

/// Ends a join in flight when the held log removes this device and the copy is its own import.
/// Over the copy of an earlier join the join goes on, since the removal ended that one. Returns
/// what the held log says.
async fn end_if_removed<S: JoinSteps>(join: &mut Join, steps: &S) -> Result<HeldAccess, String> {
    let access = steps.access(join.space()).await?;
    if access != HeldAccess::Live && steps.sole_import(join).await? {
        join.removed();
    }
    Ok(access)
}

/// The person leaves the space: the join ends as left, its record is saved, and the space and
/// its keys leave this device.
pub async fn leave<S: JoinSteps>(join: &mut Join, steps: &S) -> Result<(), String> {
    join.left()
        .map_err(|error| format!("leave the space: {error:?}"))?;
    steps.save(&join.record()).await?;
    if join.needs_purge() {
        steps.purge(join.space()).await?;
    }
    Ok(())
}

async fn import<S: JoinSteps>(join: &mut Join, steps: &S) -> Result<(), String> {
    let order = |error| format!("join step out of order: {error:?}");
    let bytes = match steps.fetch(join).await {
        Ok(bytes) => bytes,
        Err(failure) => {
            match join.phase() {
                JoinPhase::AwaitingEnrollment => {
                    if join.lapse(steps.now_ms()) {
                        steps.save(&join.record()).await?;
                    }
                }
                JoinPhase::Importing { attempt } => {
                    let transient = matches!(failure, FetchFailure::Unreachable(_));
                    join.failed(*attempt, transient).map_err(order)?;
                }
                _ => {}
            }
            return Ok(());
        }
    };
    let attempt = match join.phase() {
        JoinPhase::AwaitingEnrollment => join.enrollment_seen().map_err(order)?,
        JoinPhase::Importing { attempt } => *attempt,
        _ => return Ok(()),
    };
    let imported = match steps.import(join, &bytes).await {
        Ok(imported) => imported,
        Err(StepFailure::Transient(_)) => {
            join.failed(attempt, true).map_err(order)?;
            return Ok(());
        }
        Err(StepFailure::Final(_)) => {
            join.failed(attempt, false).map_err(order)?;
            return Ok(());
        }
    };
    let space = imported;
    let Some(anchor) = steps.log_anchor(space).await? else {
        join.failed(attempt, false).map_err(order)?;
        return Ok(());
    };
    let charter = join.charter();
    if join.imported(attempt, space, charter, anchor).is_err() {
        join.failed(attempt, false).map_err(order)?;
        return Ok(());
    }
    steps.save(&join.record()).await
}

async fn confirm<S: JoinSteps>(join: &mut Join, steps: &S) -> Result<(), String> {
    let order = |error| format!("join step out of order: {error:?}");
    let space = join.space();
    follow_anchor(join, steps).await?;
    let JoinPhase::Confirming { attempt, anchor } = join.phase().clone() else {
        return Ok(());
    };
    let reported = match steps.exchange(space, &anchor).await {
        Ok(reported) => reported,
        Err(StepFailure::Transient(_)) => {
            join.failed(attempt, true).map_err(order)?;
            return Ok(());
        }
        Err(StepFailure::Final(_)) => {
            join.failed(attempt, false).map_err(order)?;
            return Ok(());
        }
    };
    // The records just exchanged may remove the person or hand the log to another anchor;
    // the head the old anchor reported then confirms nothing. A join over the copy of an earlier
    // one waits until the log enrolls this device again.
    if end_if_removed(join, steps).await? != HeldAccess::Live {
        return Ok(());
    }
    if follow_anchor(join, steps).await? {
        return Ok(());
    }
    let mut confirmed = join.clone();
    confirmed.exchanged(attempt, &anchor).map_err(order)?;
    if steps.confirm(space, &reported, &confirmed.record()).await? == JoinConfirmation::Confirmed {
        *join = confirmed;
    }
    Ok(())
}

/// Moves a confirming join to the anchor the log this device holds names now. Returns whether
/// it moved.
async fn follow_anchor<S: JoinSteps>(join: &mut Join, steps: &S) -> Result<bool, String> {
    let JoinPhase::Confirming { anchor, .. } = join.phase() else {
        return Ok(false);
    };
    let Some(current) = steps.log_anchor(join.space()).await? else {
        return Ok(false);
    };
    if &current == anchor {
        return Ok(false);
    }
    join.anchor_moved(current)
        .map_err(|error| format!("join step out of order: {error:?}"))?;
    Ok(true)
}

/// The anchor `view` names, with the certificate pin its enrollment recorded.
pub fn anchor_of(view: &ganbaru_sync::AuthorizationView) -> Option<LogAnchor> {
    view.devices
        .iter()
        .find(|device| {
            device.device_id == view.anchor_device_id && device.removed_revision.is_none()
        })
        .map(|device| LogAnchor {
            device_id: device.device_id.clone(),
            tls_fingerprint: device.tls_fingerprint,
        })
}

/// The dialable endpoints among `endpoints`: those that parse as socket addresses of a shape
/// a LAN dial may target. The dialer authorizes each target again before it connects.
pub fn dialable(endpoints: &[String]) -> Vec<String> {
    endpoints
        .iter()
        .filter(|endpoint| {
            endpoint
                .parse::<SocketAddr>()
                .is_ok_and(|address| validate_dial_endpoint(address).is_ok())
        })
        .cloned()
        .collect()
}

/// Where the join can reach an anchor: the endpoints a device is known at.
pub trait AnchorEndpoints: Send + Sync {
    /// Endpoints of `device_id`, empty when none are known.
    fn endpoints(&self, device_id: &str) -> Vec<String>;
}

/// The join steps of a device over the member listener of the anchor.
pub struct AnchorJoinSteps<'a> {
    pub pool: &'a SqlitePool,
    pub engine: &'a Engine,
    /// The vault this device replicates.
    pub vault_id: &'a str,
    /// This device's id.
    pub device_id: &'a str,
    /// The device key the joining device's certificate names.
    pub device_key: &'a ganbaru_sync_contracts::DevicePublicKey,
    /// The encryption key a checkpoint for this device is sealed to.
    pub recipient: &'a EncryptionKeyPair,
    /// The installation's keys, which open the space's key epochs and sign a head request.
    pub keys: &'a SpaceKeys,
    pub manager: &'a PairingManager,
    pub dialer: Arc<dyn SyncDialer>,
    /// The anchor the invitation names, which serves the checkpoint.
    pub invited_anchor: &'a ganbaru_collaboration::AnchorAddress,
    /// Endpoints of anchors the log names later.
    pub endpoints: &'a dyn AnchorEndpoints,
    pub records: &'a RecordExchange,
    /// The device-local sync files whose writer state of a purged space is removed.
    pub files: &'a SyncFiles,
    /// A checkpoint grant the inviter sent for this join, spent by the first fetch through it.
    pub relay_grant: &'a std::sync::Mutex<Option<RelayGrantSource>>,
    /// Whether loopback relay addresses are dialed; release builds refuse them.
    pub loopback: ganbaru_sync_network::dial::LoopbackPolicy,
    /// What imports and purges changed, which the caller reports to the host.
    pub changes: &'a std::sync::Mutex<DomainChanges>,
}

/// Where a granted checkpoint waits: the relay and the grant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelayGrantSource {
    pub target: crate::relay::RelayTarget,
    pub checkpoint: crate::relay::RelayCheckpoint,
}

impl AnchorJoinSteps<'_> {
    /// Adds `changes` to what the caller reports. The set stays valid after a poisoned lock,
    /// since every writer only adds to it.
    fn record(&self, changes: DomainChanges) {
        self.changes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .merge(changes);
    }

    fn transport(&self, anchor: &LogAnchor) -> MemberTransport {
        let endpoints = if anchor.device_id == self.invited_anchor.device_id
            && anchor.tls_fingerprint == self.invited_anchor.tls_fingerprint
        {
            self.invited_anchor.endpoints.clone()
        } else {
            self.endpoints.endpoints(&anchor.device_id)
        };
        MemberTransport {
            manager: self.manager.clone(),
            device_id: anchor.device_id.clone(),
            endpoints: dialable(&endpoints),
            fingerprint: hex(&anchor.tls_fingerprint),
            dialer: self.dialer.clone(),
        }
    }

    fn ids(&self, space: SpaceId) -> PeerIds {
        PeerIds {
            vault_id: self.vault_id.to_string(),
            space_id: space.to_hex(),
            device_id: self.device_id.to_string(),
        }
    }

    async fn conn(&self) -> Result<sqlx::pool::PoolConnection<sqlx::Sqlite>, String> {
        self.pool
            .acquire()
            .await
            .map_err(|error| format!("acquire sync connection: {error}"))
    }

    async fn context(&self, space: SpaceId) -> Result<Option<SpaceContext>, String> {
        let mut conn = self.conn().await?;
        let contexts = ganbaru_sync::local::space_contexts(&mut conn, self.vault_id)
            .await
            .map_err(|error| format!("read sync spaces: {error}"))?;
        Ok(contexts.into_iter().find(|ctx| ctx.space == space))
    }

    async fn view(
        &self,
        space: SpaceId,
    ) -> Result<Option<ganbaru_sync::AuthorizationView>, String> {
        let Some(ctx) = self.context(space).await? else {
            return Ok(None);
        };
        let mut conn = self.conn().await?;
        self.engine
            .authorization(&mut conn, &ctx)
            .await
            .map_err(|error| format!("read sync authorization: {error}"))
    }

    /// Whether `reported` confirms the join `record` over the copy an earlier join of the space
    /// left here, which has no gate that [`Engine::confirm_join`] could lift. The copy counts
    /// only while it is a log of the invited charter that names this device live, and only
    /// against a head the anchor reported on its own connection: a relay may replay a signed
    /// head, and no nonce guards a space that is not joining.
    async fn confirms_in_place(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
        reported: &ReportedHead,
        record: &JoinRecord,
    ) -> Result<bool, String> {
        let ReportedHead::Direct(head) = reported else {
            return Ok(false);
        };
        let unread = |error| format!("read sync authorization: {error}");
        let invited = self
            .engine
            .charter(conn, ctx)
            .await
            .map_err(unread)?
            .is_some_and(|charter| charter.hash() == record.charter);
        Ok(invited
            && self
                .engine
                .device_person(conn, ctx, self.device_id)
                .await
                .map_err(unread)?
                .is_some()
            && self
                .engine
                .selects_head(conn, ctx.space, head)
                .await
                .map_err(unread)?)
    }

    /// Exchanges records with `anchor` over its listener and asks it for the head of its log.
    async fn direct_head(
        &self,
        ctx: &SpaceContext,
        anchor: &LogAnchor,
    ) -> Result<SelectedHead, String> {
        let transport = self.transport(anchor);
        let ids = self.ids(ctx.space);
        let class = {
            let mut conn = self.conn().await?;
            peer_class(self.engine, &mut conn, ctx, &anchor.device_id)
                .await
                .map_err(|error| error.to_string())?
        };
        RecordSession {
            transport: &transport,
            ids: &ids,
            engine: self.engine,
            pool: self.pool,
            ctx,
            state: self.records,
            peer: &anchor.device_id,
            peer_class: class,
        }
        .exchange()
        .await?;
        let answer = transport
            .request(ControlMessage::SyncLogHead {
                protocol_version: PROTOCOL_VERSION,
                space_id: ids.space_id.clone(),
                device_id: ids.device_id.clone(),
            })
            .await?;
        reported_head(answer)
    }

    fn head_ask<'a>(&'a self, ctx: &'a SpaceContext) -> HeadAsk<'a> {
        HeadAsk {
            engine: self.engine,
            pool: self.pool,
            ctx,
            own_device_id: self.device_id,
            records: self.records,
            keys: self.keys,
            quarantine: self.files.quarantine_path(),
            loopback: self.loopback,
        }
    }
}

impl JoinSteps for AnchorJoinSteps<'_> {
    fn now_ms(&self) -> i64 {
        crate::now_ms()
            .ok()
            .and_then(|now| i64::try_from(now).ok())
            .unwrap_or(i64::MAX)
    }

    async fn fetch(&self, join: &Join) -> Result<Vec<u8>, FetchFailure> {
        let anchor = LogAnchor {
            device_id: self.invited_anchor.device_id.clone(),
            tls_fingerprint: self.invited_anchor.tls_fingerprint,
        };
        let direct =
            crate::checkpoint::fetch_checkpoint(&self.transport(&anchor), &self.ids(join.space()))
                .await
                .map_err(|refusal| match refusal {
                    crate::checkpoint::FetchRefusal::Invalid(message) => {
                        FetchFailure::Invalid(message)
                    }
                    other => FetchFailure::Unreachable(format!("{other:?}")),
                });
        let failure = match direct {
            Ok(bytes) => return Ok(bytes),
            Err(failure) => failure,
        };
        // A grant is single use, so it leaves the join whatever the fetch does. Every relay
        // failure is transient: a relay cannot end a join, and the inviter grants again.
        let grant = self
            .relay_grant
            .lock()
            .map_err(|_| FetchFailure::Unreachable("checkpoint grant lock poisoned".to_string()))?
            .take();
        let Some(grant) = grant else {
            return Err(failure);
        };
        crate::relay::fetch_relay_checkpoint(&grant.target, self.loopback, &grant.checkpoint)
            .await
            .map_err(|error| FetchFailure::Unreachable(format!("relay checkpoint: {error}")))
    }

    async fn import(&self, join: &Join, bytes: &[u8]) -> Result<SpaceId, StepFailure> {
        let now = crate::now_ms().map_err(StepFailure::Transient)?;
        let mut conn = self.conn().await.map_err(StepFailure::Transient)?;
        let imported = self
            .engine
            .import_checkpoint(
                &mut conn,
                bytes,
                self.recipient,
                &join.charter(),
                Joiner {
                    device_id: self.device_id,
                    device_key: self.device_key,
                },
                now,
            )
            .await
            .map_err(|error| match error {
                ganbaru_sync::SyncError::Checkpoint(refusal) => {
                    StepFailure::Final(format!("import checkpoint: {refusal:?}"))
                }
                other => StepFailure::Transient(format!("import checkpoint: {other}")),
            })?;
        self.record(imported.changes);
        Ok(imported.ctx.space)
    }

    async fn log_anchor(&self, space: SpaceId) -> Result<Option<LogAnchor>, String> {
        Ok(self.view(space).await?.as_ref().and_then(anchor_of))
    }

    async fn access(&self, space: SpaceId) -> Result<HeldAccess, String> {
        let Some(ctx) = self.context(space).await? else {
            return Ok(HeldAccess::Live);
        };
        let unread = |error| format!("read sync authorization: {error}");
        let mut conn = self.conn().await?;
        let removed = self
            .engine
            .authorization(&mut conn, &ctx)
            .await
            .map_err(unread)?
            .and_then(|view| {
                view.devices.into_iter().find(|device| {
                    device.device_id == self.device_id && device.removed_revision.is_some()
                })
            });
        let Some(removed) = removed else {
            return Ok(HeldAccess::Live);
        };
        if !removed.may_return {
            return Ok(HeldAccess::Removed);
        }
        // The log no longer says whose a removed device was, and it is this person's here.
        let own = ganbaru_sync::local::space_context(&mut conn, self.vault_id)
            .await
            .map_err(|error| format!("read the personal space: {error}"))?;
        let Some(own) = own else {
            return Ok(HeldAccess::Removed);
        };
        let joined_again = self
            .engine
            .person_access(&mut conn, &ctx, &own.person_key)
            .await
            .map_err(unread)?
            .is_some_and(|access| access.member && !access.devices.is_empty());
        Ok(if joined_again {
            HeldAccess::Returning
        } else {
            HeldAccess::Removed
        })
    }

    async fn sole_import(&self, join: &Join) -> Result<bool, String> {
        let mut conn = self.conn().await?;
        let imported = self
            .engine
            .joining_head(&mut conn, join.space())
            .await
            .map_err(|error| format!("read the join of a space: {error}"))?
            .is_some();
        Ok(imported
            && other_open_joins(&mut conn, &join.record())
                .await?
                .is_empty())
    }

    async fn exchange(
        &self,
        space: SpaceId,
        anchor: &LogAnchor,
    ) -> Result<ReportedHead, StepFailure> {
        let ctx = self
            .context(space)
            .await
            .map_err(StepFailure::Transient)?
            .ok_or_else(|| StepFailure::Transient("the space is not held".to_string()))?;
        let direct = match self.direct_head(&ctx, anchor).await {
            Ok(head) => return Ok(ReportedHead::Direct(head)),
            Err(error) => error,
        };
        relayed_head(direct, self.head_ask(&ctx).ask().await)
    }

    async fn confirm(
        &self,
        space: SpaceId,
        reported: &ReportedHead,
        record: &JoinRecord,
    ) -> Result<JoinConfirmation, String> {
        let ctx = self
            .context(space)
            .await?
            .ok_or_else(|| "the space is not held".to_string())?;
        let quarantined = quarantined(self.files.quarantine_path()).await?;
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|error| format!("start a join confirmation: {error}"))?;
        let by = Confirming {
            engine: self.engine,
            ctx: &ctx,
            own_device_id: self.device_id,
            quarantined: &quarantined,
        };
        let mut confirmation = confirm_reported(by, &mut tx, reported, self.now_ms()).await?;
        if confirmation == JoinConfirmation::NotJoining
            && self
                .confirms_in_place(&mut tx, &ctx, reported, record)
                .await?
        {
            confirmation = JoinConfirmation::Confirmed;
        }
        // A join another device of the person already recorded writes nothing, and that device
        // ended the others.
        if confirmation == JoinConfirmation::Confirmed && upsert(&mut tx, &join_row(record)).await?
        {
            end_other_joins(&mut tx, record).await?;
        }
        tx.commit()
            .await
            .map_err(|error| format!("commit the join confirmation: {error}"))?;
        Ok(confirmation)
    }

    async fn save(&self, record: &JoinRecord) -> Result<(), String> {
        if matches!(
            record.status,
            JoinStatus::Ended(JoinEnd::Lapsed | JoinEnd::Refused)
        ) {
            let stored = load_records(self.pool).await?;
            let stored = stored.joins.get(&record.invitation);
            // A refusal or lapse on a device the joined record does not name concerns that
            // device alone, and so does one on a device that holds no log of the space.
            let sibling = stored.is_some_and(|stored| stored.device != self.device_id);
            if (sibling || self.log_anchor(record.space).await?.is_none())
                && !ends_person_join(stored)
            {
                return Ok(());
            }
        }
        let mut conn = self.conn().await?;
        upsert(&mut conn, &join_row(record)).await.map(|_| ())
    }

    async fn held_through_parent(&self, space: SpaceId) -> Result<bool, String> {
        let stored = load_records(self.pool).await?;
        let lost = lost_spaces(&stored);
        let mut conn = self.conn().await?;
        let held = held_spaces(
            &mut conn,
            self.engine,
            self.vault_id,
            self.device_id,
            &BTreeSet::from([space]),
        )
        .await?;
        Ok(through_parent(space, &held, &lost))
    }

    async fn purge(&self, space: SpaceId) -> Result<(), String> {
        let mut changes = DomainChanges::default();
        let outcome = purge_held_space(
            self.pool,
            self.engine,
            self.files,
            self.device_id,
            space,
            &mut changes,
        )
        .await;
        self.record(changes);
        outcome?.map_err(|refusal| format!("purge the space: {}", purge_refusal_message(refusal)))
    }
}

/// What the ask over the relay gave once the direct exchange failed with `direct`. Every relay
/// failure is transient: a relay cannot end a join.
fn relayed_head<E: std::fmt::Display>(
    direct: String,
    asked: Result<Option<SignedLogHead>, E>,
) -> Result<ReportedHead, StepFailure> {
    match asked {
        Ok(Some(head)) => Ok(ReportedHead::Attested(Box::new(head))),
        Ok(None) => Err(StepFailure::Transient(direct)),
        Err(error) => Err(StepFailure::Transient(format!(
            "{direct}; relay log head: {error}"
        ))),
    }
}

/// Removes everything of `space` from this device: first every space recorded under it, deepest
/// first, then the space itself, each through [`purge_one`]. A child space reaches this device
/// only through its parent's bind, so leaving the parent leaves its children too, enrolled or
/// not. A child that an open join of its own names stays with every space below it, and the
/// engine then refuses the parent with [`PurgeRefusal::HasChildren`]. The children are listed
/// before anything is removed, and a space this device no longer holds purges as a no-op, so a
/// purge a crash interrupted runs again from the parent. Returns why the engine refused, which
/// leaves the refused space's files in place. `changes` gains the tables rows were deleted of,
/// also when a later space is refused or fails.
pub async fn purge_held_space(
    pool: &SqlitePool,
    engine: &Engine,
    files: &SyncFiles,
    device_id: &str,
    space: SpaceId,
    changes: &mut DomainChanges,
) -> Result<Result<(), PurgeRefusal>, String> {
    if space == SpaceId::personal(&files.vault_id) {
        return Ok(Err(PurgeRefusal::Personal));
    }
    let descendants = {
        let mut conn = pool
            .acquire()
            .await
            .map_err(|error| format!("acquire sync connection: {error}"))?;
        ganbaru_sync::local::descendant_spaces(&mut conn, space)
            .await
            .map_err(|error| format!("read the spaces under the space: {error}"))?
    };
    let mut kept: BTreeSet<SpaceId> = if descendants.is_empty() {
        BTreeSet::new()
    } else {
        load_records(pool)
            .await?
            .joins
            .values()
            .filter(|record| !matches!(record.status, JoinStatus::Ended(_)))
            .map(|record| record.space)
            .collect()
    };
    for (child, parent) in &descendants {
        if kept.contains(parent) {
            kept.insert(*child);
        }
    }
    for (child, _) in descendants.iter().rev() {
        if kept.contains(child) {
            continue;
        }
        if let Err(refusal) = purge_one(pool, engine, files, device_id, *child, changes).await? {
            return Ok(Err(refusal));
        }
    }
    purge_one(pool, engine, files, device_id, space, changes).await
}

/// Removes `space` alone from this device: its rows and log through [`Engine::purge_space`],
/// then this installation's writer files of the space and their directory. A child space whose
/// charter never arrived, which only its parent's bind recorded, purges the same way. Writer
/// keys derive from the vault root secret at a fresh index for every writer, so no key is
/// removed and a later join of the space never reuses a writer.
async fn purge_one(
    pool: &SqlitePool,
    engine: &Engine,
    files: &SyncFiles,
    device_id: &str,
    space: SpaceId,
    changes: &mut DomainChanges,
) -> Result<Result<(), PurgeRefusal>, String> {
    {
        let mut conn = pool
            .acquire()
            .await
            .map_err(|error| format!("acquire sync connection: {error}"))?;
        let held: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM sync_spaces WHERE space_id = ?)")
                .bind(space.as_bytes().as_slice())
                .fetch_one(&mut *conn)
                .await
                .map_err(|error| format!("read the space: {error}"))?;
        let personal = ganbaru_sync::local::space_context(&mut conn, &files.vault_id)
            .await
            .map_err(|error| format!("read the personal space: {error}"))?;
        if held && let Some(personal) = personal {
            let purged = engine
                .purge_space(
                    &mut conn,
                    &SpaceContext {
                        space,
                        person_key: personal.person_key,
                    },
                    device_id,
                )
                .await
                .map_err(|error| format!("purge the space: {error}"))?;
            match purged {
                Ok(report) => changes.tables.extend(report.tables),
                Err(refusal) => return Ok(Err(refusal)),
            }
        }
    }
    let files = files.space(&space);
    super::blocking(move || remove_space_files(&files)).await?;
    Ok(Ok(()))
}

/// Removes this installation's writer state of a purged space and the directory that held it.
pub(super) fn remove_space_files(files: &SpaceFiles) -> Result<(), String> {
    crate::reset::remove_installation_state(files)?;
    match std::fs::remove_dir_all(files.space_directory()) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("remove the files of a purged space: {error}")),
    }
}

/// Why a purge was refused, naming the referencing table when a row outside the space keeps
/// one of its rows.
pub fn purge_refusal_message(refusal: PurgeRefusal) -> String {
    match refusal {
        PurgeRefusal::Personal => "the personal space is never purged".to_string(),
        PurgeRefusal::Anchor => "this device anchors the space".to_string(),
        PurgeRefusal::HasChildren => "another space names the space as its parent".to_string(),
        PurgeRefusal::ReferencedFrom(table) => {
            format!("a row of {table} outside the space references a row of it")
        }
    }
}

/// Whether a lapse or refusal seen by a device that does not hold the space may end the
/// person's join stored as `stored`. Another device of the person that recorded the join as
/// joined was the one the inviter enrolled, so the losing device of a double acceptance
/// leaves that join to it.
fn ends_person_join(stored: Option<&JoinRecord>) -> bool {
    !stored.is_some_and(|record| matches!(record.status, JoinStatus::Joined { .. }))
}

/// The spaces whose join ended on this device. Such a space seals, exchanges, and serves
/// nothing on the device, and every pass purges it until the purge succeeds. No space an open
/// join names is among them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EndedSpaces {
    /// Spaces the person was removed from or left, on whichever device.
    pub lost: BTreeSet<SpaceId>,
    /// Spaces a join of this device was refused or lapsed for and that this device does not
    /// hold through their parent. The invitation alone named such a space, so its end says
    /// nothing about access the space's parent gives.
    pub failed: BTreeSet<SpaceId>,
}

impl EndedSpaces {
    /// Whether the join of `space` ended.
    pub fn contains(&self, space: &SpaceId) -> bool {
        self.lost.contains(space) || self.failed.contains(space)
    }

    /// Every space whose join ended, ascending.
    pub fn all(&self) -> BTreeSet<SpaceId> {
        self.lost.union(&self.failed).copied().collect()
    }
}

/// The spaces an open join names.
fn open_spaces(stored: &CollaborationRecords) -> BTreeSet<SpaceId> {
    stored
        .joins
        .values()
        .filter(|record| !matches!(record.status, JoinStatus::Ended(_)))
        .map(|record| record.space)
        .collect()
}

/// The spaces the person was removed from or left and that no open join names again. A join
/// record belongs to the person and names whichever device last drove it, so a sibling's
/// removal or leave counts on every device of the person.
fn lost_spaces(stored: &CollaborationRecords) -> BTreeSet<SpaceId> {
    let open = open_spaces(stored);
    stored
        .joins
        .values()
        .filter(|record| {
            matches!(
                record.status,
                JoinStatus::Ended(JoinEnd::Removed | JoinEnd::Left)
            )
        })
        .map(|record| record.space)
        .filter(|space| !open.contains(space))
        .collect()
}

/// The spaces a join of `device_id` was refused or lapsed for and that no open join names. A
/// sibling's refusal or lapse concerns that sibling alone.
fn failed_spaces(stored: &CollaborationRecords, device_id: &str) -> BTreeSet<SpaceId> {
    let open = open_spaces(stored);
    stored
        .joins
        .values()
        .filter(|record| {
            matches!(
                record.status,
                JoinStatus::Ended(JoinEnd::Refused | JoinEnd::Lapsed)
            ) && record.device == device_id
        })
        .map(|record| record.space)
        .filter(|space| !open.contains(space))
        .collect()
}

/// What this device holds of a space, as far as its access through a parent needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct HeldSpace {
    /// Whether the space's own selected log names this device live.
    live: bool,
    /// Whether the copy is confirmed or the parent's own log binds the space. A copy that still
    /// waits for its confirmation proves nothing by itself.
    vouched: bool,
    /// The space it follows; the personal space for a space this person founded, whatever
    /// project it was adopted into. `None` for the personal space itself.
    parent: Option<SpaceId>,
}

/// The spaces of `spaces` this device holds, with every held space above them.
async fn held_spaces(
    conn: &mut SqliteConnection,
    engine: &Engine,
    vault_id: &str,
    device_id: &str,
    spaces: &BTreeSet<SpaceId>,
) -> Result<BTreeMap<SpaceId, HeldSpace>, String> {
    let contexts = ganbaru_sync::local::space_contexts(conn, vault_id)
        .await
        .map_err(|error| format!("read sync spaces: {error}"))?;
    let mut held = BTreeMap::new();
    let Some(personal) = contexts.first() else {
        return Ok(held);
    };
    let mut pending: Vec<SpaceId> = spaces.iter().copied().collect();
    while let Some(space) = pending.pop() {
        let Some(ctx) = contexts.iter().find(|ctx| ctx.space == space) else {
            continue;
        };
        if held.contains_key(&space) {
            continue;
        }
        let live = engine
            .device_person(conn, ctx, device_id)
            .await
            .map_err(|error| format!("read sync authorization: {error}"))?
            .is_some();
        let parent = if ctx.space == personal.space {
            None
        } else if ctx.person_key == personal.person_key {
            Some(personal.space)
        } else {
            engine
                .parent_of(conn, ctx)
                .await
                .map_err(|error| format!("read the parent of a space: {error}"))?
        };
        let joining = engine
            .joining_head(conn, space)
            .await
            .map_err(|error| format!("read the join of a space: {error}"))?
            .is_some();
        let vouched = match parent {
            Some(parent) if joining => {
                !ganbaru_sync::local::bound_charter_digests(conn, parent, space)
                    .await
                    .map_err(|error| format!("read the bind of a space: {error}"))?
                    .is_empty()
            }
            _ => !joining,
        };
        pending.extend(parent);
        held.insert(
            space,
            HeldSpace {
                live,
                vouched,
                parent,
            },
        );
    }
    Ok(held)
}

/// Whether this device holds `space` through its parent: the space's own log names the device
/// live, the copy is confirmed or bound by the parent, and the device holds the parent, which the
/// person neither left nor was removed from.
fn through_parent(
    space: SpaceId,
    held: &BTreeMap<SpaceId, HeldSpace>,
    lost: &BTreeSet<SpaceId>,
) -> bool {
    held.get(&space).is_some_and(|space| {
        space.live
            && space.vouched
            && space
                .parent
                .is_some_and(|parent| held.contains_key(&parent) && !lost.contains(&parent))
    })
}

/// The spaces of `failed` whose failed join ends them here: each one this device does not hold
/// through its parent, a parent such an end takes away included.
fn ended_by_failure(
    mut failed: BTreeSet<SpaceId>,
    held: &BTreeMap<SpaceId, HeldSpace>,
    lost: &BTreeSet<SpaceId>,
) -> BTreeSet<SpaceId> {
    let mut gone = lost.clone();
    loop {
        let ending: BTreeSet<SpaceId> = failed
            .iter()
            .filter(|space| !through_parent(**space, held, &gone))
            .copied()
            .collect();
        if ending.is_empty() {
            return gone.difference(lost).copied().collect();
        }
        failed.retain(|space| !ending.contains(space));
        gone.extend(ending);
    }
}

/// The spaces whose join ended on `device_id`, read from the stored records and, for refused
/// and lapsed joins, from the logs this device holds.
pub async fn load_ended_spaces(
    pool: &SqlitePool,
    engine: &Engine,
    vault_id: &str,
    device_id: &str,
) -> Result<EndedSpaces, String> {
    let stored = load_records(pool).await?;
    ended_spaces(&stored, pool, engine, vault_id, device_id).await
}

/// The spaces whose join ended on `device_id` by the records `stored`, which the caller read
/// already. Reads the logs this device holds only for refused and lapsed joins.
pub(super) async fn ended_spaces(
    stored: &CollaborationRecords,
    pool: &SqlitePool,
    engine: &Engine,
    vault_id: &str,
    device_id: &str,
) -> Result<EndedSpaces, String> {
    let lost = lost_spaces(stored);
    let failed = failed_spaces(stored, device_id);
    if failed.is_empty() {
        return Ok(EndedSpaces { lost, failed });
    }
    let held = {
        let mut conn = pool
            .acquire()
            .await
            .map_err(|error| format!("acquire sync connection: {error}"))?;
        held_spaces(&mut conn, engine, vault_id, device_id, &failed).await?
    };
    let failed = ended_by_failure(failed, &held, &lost);
    Ok(EndedSpaces { lost, failed })
}

/// The head a [`ControlMessage::SyncLogHeadIs`] answer reports, after its bounds hold.
pub fn reported_head(answer: ControlMessage) -> Result<SelectedHead, String> {
    answer
        .validate()
        .map_err(|error| format!("the anchor answered a malformed log head: {error}"))?;
    match answer {
        ControlMessage::SyncLogHeadIs {
            revision,
            entry_hash,
        } => {
            let entry_hash: Digest32 = parse_hex(&entry_hash)
                .ok_or_else(|| "the anchor answered a malformed log head".to_string())?;
            Ok(SelectedHead {
                revision,
                entry_hash,
            })
        }
        ControlMessage::Error { code, message, .. } => Err(format!(
            "the anchor refused the log head: {code}: {message}"
        )),
        _ => Err("the anchor answered the log head with another message".to_string()),
    }
}

#[derive(FromRow)]
struct Row {
    key: String,
    kind: String,
    record: String,
    state: String,
}

/// Loads and decodes every collaboration record in `collaboration_records`. Rows that do not
/// decode are listed in [`CollaborationRecords::undecodable`] and left untouched.
pub async fn load_records(pool: &SqlitePool) -> Result<CollaborationRecords, String> {
    let mut conn = pool
        .acquire()
        .await
        .map_err(|error| format!("acquire a collaboration connection: {error}"))?;
    read_records(&mut conn).await
}

async fn read_records(conn: &mut SqliteConnection) -> Result<CollaborationRecords, String> {
    let rows: Vec<Row> =
        sqlx::query_as("SELECT key, kind, record, state FROM collaboration_records ORDER BY key")
            .fetch_all(conn)
            .await
            .map_err(|error| format!("failed to read collaboration records: {error}"))?;
    let mut unknown_kinds = Vec::new();
    let stored: Vec<StoredRecord> = rows
        .into_iter()
        .filter_map(|row| match RecordKind::parse(&row.kind) {
            Some(kind) => Some(StoredRecord {
                key: row.key,
                kind,
                record: row.record,
                state: row.state,
            }),
            None => {
                unknown_kinds.push(row.key);
                None
            }
        })
        .collect();
    let mut records = CollaborationRecords::from_rows(stored);
    records.undecodable.extend(unknown_kinds);
    Ok(records)
}

/// The open joins of the space of `record` other than `record` itself.
async fn other_open_joins(
    conn: &mut SqliteConnection,
    record: &JoinRecord,
) -> Result<Vec<JoinRecord>, String> {
    Ok(read_records(conn)
        .await?
        .joins
        .into_values()
        .filter(|other| {
            other.space == record.space
                && other.invitation != record.invitation
                && !matches!(other.status, JoinStatus::Ended(_))
        })
        .collect())
}

/// Ends every other open join of the space the confirmed join `record` names. The anchor
/// invites a person again only once their earlier access ended, so a joined record is one the
/// person was removed from and a waiting one is of an invitation that can enroll no device.
async fn end_other_joins(conn: &mut SqliteConnection, record: &JoinRecord) -> Result<(), String> {
    for mut other in other_open_joins(conn, record).await? {
        other.status = JoinStatus::Ended(match other.status {
            JoinStatus::Joined { .. } => JoinEnd::Removed,
            JoinStatus::Waiting | JoinStatus::Ended(_) => JoinEnd::Lapsed,
        });
        upsert(conn, &join_row(&other)).await?;
    }
    Ok(())
}

/// Writes every record of `records` whose row is new or whose state outranks the stored one,
/// in one transaction, and returns the keys of the rows it wrote. A stored state of the same or
/// a higher rank stays, so a save from a stale copy never moves a record back or swaps one
/// final state for another. The write is a compare and set: a caller sends the proposal, grant,
/// or approval a new state stands for only when its key is returned.
pub async fn save_records(
    pool: &SqlitePool,
    records: &CollaborationRecords,
) -> Result<Vec<String>, String> {
    let mut transaction = pool
        .begin()
        .await
        .map_err(|error| format!("failed to start a collaboration save: {error}"))?;
    let mut written = Vec::new();
    for row in records.rows() {
        if upsert(&mut transaction, &row).await? {
            written.push(row.key);
        }
    }
    transaction
        .commit()
        .await
        .map_err(|error| format!("failed to commit collaboration records: {error}"))?;
    Ok(written)
}

async fn upsert(connection: &mut SqliteConnection, row: &StoredRecord) -> Result<bool, String> {
    let written = sqlx::query(
        "INSERT INTO collaboration_records (key, kind, record, state) VALUES (?, ?, ?, ?)
         ON CONFLICT (key) DO UPDATE SET state = excluded.state
         WHERE substr(collaboration_records.state, 1, 2) < substr(excluded.state, 1, 2)",
    )
    .bind(&row.key)
    .bind(row.kind.as_str())
    .bind(&row.record)
    .bind(&row.state)
    .execute(connection)
    .await
    .map_err(|error| format!("failed to write collaboration record {}: {error}", row.key))?;
    Ok(written.rows_affected() > 0)
}

#[cfg(test)]
mod tests;
