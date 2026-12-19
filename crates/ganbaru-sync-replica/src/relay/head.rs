//! Log heads a relay carries between a joining device and the anchor of the space. The joining
//! device deposits a request it signed over a nonce it drew, and the anchor answers with its
//! selected head, signed with its device key over that nonce. Neither is believed for having
//! arrived here: the relay authenticates no device, so [`confirm_reported`] checks who signed a
//! head and everything it is bound to in the transaction that confirms the join. A relay or
//! member that withholds, replays, or replaces one delays a join and confirms none.

use super::authorization::{lane_key, seal_key};
use super::epoch::{CatchUpRead, CaughtUp};
use super::proposal::{deposit, proof};
use super::{
    Authenticated, Connection, MAX_EPOCH_STEPS, ProposalRole, RelayError, RelayLimits, RelayPass,
    RelayProblem, RelaySession, RelayTarget, acquire, unexpected,
};
use crate::keys::SpaceKeys;
use crate::now_ms;
use crate::quarantine::Quarantine;
use crate::records::{Peer, RecordExchange};
use ganbaru_sync::{
    AuthorizationView, Engine, JoinConfirmation, RelayKeys, SelectedHead, SpaceContext,
};
use ganbaru_sync_contracts::relay::MAX_RELAY_HEAD_BYTES;
use ganbaru_sync_contracts::{
    AdminKeyPair, HeadNonce, HeadRequest, LogHead, RelayHeadId, RelayHeadRecord, RelayProposalBody,
    RelayProposalRecord, SignedHeadRequest, SignedLogHead, SpaceId,
};
use ganbaru_sync_network::dial::LoopbackPolicy;
use ganbaru_sync_network::protocol::relay::{
    RELAY_HEAD_PUT_DOMAIN, RelayRefusalCode, RelayRequest, RelayResponse, decode_relay_bytes,
    encode_relay_bytes,
};
use sqlx::{Connection as _, SqliteConnection, SqlitePool};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

/// A head of the anchor's log, as it reached a joining device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReportedHead {
    /// The anchor answered on a connection pinned to its certificate.
    Direct(SelectedHead),
    /// The anchor signed it, and a relay carried it.
    Attested(Box<SignedLogHead>),
}

/// Who confirms a join, and the devices it quarantined.
#[derive(Clone, Copy)]
pub struct Confirming<'a> {
    pub engine: &'a Engine,
    pub ctx: &'a SpaceContext,
    pub own_device_id: &'a str,
    pub quarantined: &'a BTreeSet<String>,
}

/// Confirms the join of the space from `reported`, in the caller's transaction. A signed head
/// confirms only while it answers the nonce this device drew and still waits for, names the
/// space, charter, epoch, and key epoch of the log this device selects, and carries the signature
/// of the device that log names as its anchor. [`Engine::confirm_join`] then places it on the
/// chain, as it does a head from a direct connection.
pub async fn confirm_reported(
    by: Confirming<'_>,
    conn: &mut SqliteConnection,
    reported: &ReportedHead,
    now_ms: i64,
) -> Result<JoinConfirmation, String> {
    let head = match reported {
        ReportedHead::Direct(head) => *head,
        ReportedHead::Attested(signed) => {
            let space = by.ctx.space;
            let view = by
                .engine
                .authorization(conn, by.ctx)
                .await
                .map_err(|error| format!("read sync authorization: {error}"))?;
            let nonce = by
                .engine
                .join_nonce(conn, space, now_ms)
                .await
                .map_err(|error| format!("read the join nonce: {error}"))?;
            let (Some(view), Some(nonce)) = (view, nonce) else {
                return Ok(JoinConfirmation::NotExtended);
            };
            if !attests(by, &view, &nonce, signed) {
                return Ok(JoinConfirmation::NotExtended);
            }
            SelectedHead {
                revision: signed.head.revision,
                entry_hash: signed.head.entry_hash,
            }
        }
    };
    by.engine
        .confirm_join(conn, by.ctx.space, &head)
        .await
        .map_err(|error| format!("confirm the join: {error}"))
}

/// Whether `signed` is what the anchor `view` names now says to this device about `nonce`.
pub(crate) fn attests(
    by: Confirming<'_>,
    view: &AuthorizationView,
    nonce: &HeadNonce,
    signed: &SignedLogHead,
) -> bool {
    let head = &signed.head;
    let open = view.closed_revision.is_none()
        && view.frozen_at.is_none()
        && view.pending_removal.is_none();
    let live = |id: &str| {
        view.devices
            .iter()
            .find(|device| device.device_id == id && device.removed_revision.is_none())
    };
    let Some(anchor) = live(&view.anchor_device_id) else {
        return false;
    };
    open && live(by.own_device_id).is_some()
        && !by.quarantined.contains(&anchor.device_id)
        && head.space == by.ctx.space
        && head.charter == view.charter
        && head.epoch == view.epoch
        && head.key_epoch == view.key_epoch
        && head.anchor == view.anchor_device_id
        && head.device_id == by.own_device_id
        && head.nonce == *nonce
        && signed.is_signed_by(&anchor.device_key)
}

/// Whether the anchor of `space`, whose log is `view`, answers `signed`: a request for this space
/// signed by a device the log enrolls and neither it nor the anchor holds back.
pub(crate) fn answers(
    space: SpaceId,
    view: &AuthorizationView,
    quarantined: &BTreeSet<String>,
    signed: &SignedHeadRequest,
) -> bool {
    let asked = &signed.request;
    asked.space == space
        && asked.charter == view.charter
        && !quarantined.contains(&asked.device_id)
        && view.devices.iter().any(|device| {
            device.device_id == asked.device_id
                && device.removed_revision.is_none()
                && !device.held
                && signed.is_signed_by(&device.device_key)
        })
}

/// A joining device that asks for a head through the relay its log names. It reads the space's
/// authorization lane first, so the head it is given can be one it holds, and moves nothing else.
pub struct HeadAsk<'a> {
    pub engine: &'a Engine,
    pub pool: &'a SqlitePool,
    pub ctx: &'a SpaceContext,
    pub own_device_id: &'a str,
    pub records: &'a RecordExchange,
    pub keys: &'a SpaceKeys,
    pub quarantine: PathBuf,
    pub loopback: LoopbackPolicy,
}

impl HeadAsk<'_> {
    /// The anchor's answer once it confirms the join, `None` while the space names no relay or
    /// the answer is still to come. Nothing here changes the join.
    pub async fn ask(&self) -> Result<Option<SignedLogHead>, RelayError> {
        let target = {
            let mut conn = acquire(self.pool).await?;
            self.engine
                .authorization(&mut conn, self.ctx)
                .await
                .map_err(|error| format!("read sync authorization: {error}"))?
                .as_ref()
                .and_then(RelayTarget::of)
        };
        let Some(target) = target else {
            return Ok(None);
        };
        let quarantined = quarantined(self.quarantine.clone()).await?;
        let own_writers = BTreeSet::new();
        RelaySession {
            engine: self.engine,
            pool: self.pool,
            ctx: self.ctx,
            own_device_id: self.own_device_id,
            records: self.records,
            holder: self.keys,
            admin: None,
            own_writers: &own_writers,
            quarantined: &quarantined,
            assets: None,
            proposals: ProposalRole::Idle,
            limits: RelayLimits {
                max_bytes: crate::client::MAX_EXCHANGE_BYTES,
                max_asset_bytes: 0,
                loopback: self.loopback,
            },
        }
        .ask_head(&target)
        .await
    }
}

/// The devices the quarantine file at `path` names.
pub async fn quarantined(path: PathBuf) -> Result<BTreeSet<String>, String> {
    tokio::task::spawn_blocking(move || Quarantine::load(&path))
        .await
        .map_err(|error| format!("read the quarantine: {error}"))?
        .map(|quarantine| quarantine.devices().clone())
}

impl RelaySession<'_> {
    /// Answers the head `requests` a page of the proposal lane carried, on a connection
    /// authenticated at `epoch`.
    pub(super) async fn answer_heads(
        &self,
        connection: &mut Connection,
        (keys, epoch): (&RelayKeys, u32),
        admin: &AdminKeyPair,
        requests: &[SignedHeadRequest],
        pass: &mut RelayPass,
    ) -> Result<(), RelayError> {
        for frame in self.attest(keys, epoch, requests).await? {
            let payload = connection.binding().head_put_payload(&frame);
            let request = RelayRequest::HeadPut {
                proof: proof(admin, RELAY_HEAD_PUT_DOMAIN, &payload),
                record: encode_relay_bytes(&frame),
            };
            match connection.request(&request).await? {
                RelayResponse::HeadStored => pass.heads += 1,
                RelayResponse::Refused {
                    code: RelayRefusalCode::StaleEpoch,
                    ..
                } => {
                    pass.more = true;
                    return Ok(());
                }
                RelayResponse::Refused { code, .. } if code != RelayRefusalCode::Version => {
                    pass.note(
                        RelayProblem::of_refusal(code),
                        "the relay refused a log head".to_string(),
                    );
                    return Ok(());
                }
                other => return Err(unexpected("HeadStored", &other)),
            }
        }
        Ok(())
    }

    /// The sealed answers to `requests`, empty unless this device anchors the space and seals for
    /// it. A device gets one, for its last request that it signed and that names this space, and
    /// none while the log removed it or this device holds or quarantined it. One transaction
    /// reads who asks and the head.
    pub(crate) async fn attest(
        &self,
        keys: &RelayKeys,
        epoch: u32,
        requests: &[SignedHeadRequest],
    ) -> Result<Vec<Vec<u8>>, RelayError> {
        if requests.is_empty() {
            return Ok(Vec::new());
        }
        let mut conn = acquire(self.pool).await?;
        let mut tx = conn
            .begin()
            .await
            .map_err(|error| format!("read authorization state: {error}"))?;
        let view = self
            .engine
            .authorization(&mut tx, self.ctx)
            .await
            .map_err(|error| format!("read authorization state: {error}"))?;
        let selected = self
            .engine
            .selected_head(&mut tx, self.ctx.space)
            .await
            .map_err(|error| format!("read authorization state: {error}"))?;
        let (Some(view), Some(selected)) = (view, selected) else {
            return Ok(Vec::new());
        };
        let (Some(key), Some(first)) = (
            lane_key(keys, &view, self.own_device_id, epoch),
            keys.key(1),
        ) else {
            return Ok(Vec::new());
        };
        let own = self.holder.device_key();
        let mut answered = BTreeMap::new();
        for signed in requests {
            if answers(self.ctx.space, &view, self.quarantined, signed) {
                answered.insert(signed.request.device_id.as_str(), signed.request.nonce);
            }
        }
        answered
            .into_iter()
            .map(|(device_id, nonce)| {
                let head = LogHead {
                    space: self.ctx.space,
                    charter: view.charter,
                    epoch: view.epoch,
                    key_epoch: view.key_epoch,
                    anchor: self.own_device_id.to_string(),
                    device_id: device_id.to_string(),
                    nonce,
                    revision: selected.revision,
                    entry_hash: selected.entry_hash,
                }
                .sign(own);
                head.and_then(|head| RelayHeadRecord::seal(key, first, &head))
                    .map(|record| record.encode())
                    .map_err(|error| RelayError::from(format!("seal a log head: {error}")))
            })
            .collect()
    }

    /// Reads the authorization lane, then the answer to this device's nonce. Without one that
    /// confirms the join it deposits the request again, each time after a longer wait, since
    /// the answer may have gone or the log may have moved past it.
    pub(crate) async fn ask_head(
        &self,
        target: &RelayTarget,
    ) -> Result<Option<SignedLogHead>, RelayError> {
        let mut pass = RelayPass::default();
        let relay = self.relay_peer(target);
        let (mut connection, keys, epoch) = self.reach_lane(target, &relay, &mut pass).await?;
        let now = i64::try_from(now_ms()?).map_err(|_| "the clock is out of range".to_string())?;
        let Some((nonce, frame)) = self.seal_head_request(&keys, epoch, now).await? else {
            return Ok(None);
        };
        let (Some(key), Some(first)) = (keys.key(epoch), keys.key(1)) else {
            return Ok(None);
        };
        let id = RelayHeadId::derive(&self.ctx.space, first, self.own_device_id, &nonce)
            .map_err(|error| format!("name a log head: {error}"))?;
        let request = RelayRequest::HeadGet {
            id: encode_relay_bytes(id.as_bytes()),
        };
        match connection.request(&request).await? {
            RelayResponse::Head { record } => {
                let opened = decode_relay_bytes("relay log head", &record, MAX_RELAY_HEAD_BYTES)
                    .and_then(|bytes| {
                        RelayHeadRecord::decode(&bytes)
                            .and_then(|record| record.open(key, first))
                            .map_err(|error| error.to_string())
                    });
                match opened {
                    Ok(signed) => {
                        let reported = ReportedHead::Attested(Box::new(signed.clone()));
                        if self.would_confirm(&reported, now).await? {
                            return Ok(Some(signed));
                        }
                    }
                    Err(error) => eprintln!("sync relay: refused a log head: {error}"),
                }
            }
            RelayResponse::Refused {
                code: RelayRefusalCode::NotFound,
                ..
            } => {}
            other => return Err(unexpected("Head", &other)),
        }
        // A window of its own, since a pass forgets the deposits its outbox does not hold.
        let window: Peer = (relay.0, format!("{}:head", relay.1));
        let asked = *nonce.as_bytes();
        let due = self.records.due_proposals(&window, epoch, &[asked], 1);
        if due.contains(&asked) {
            self.records.deposited_proposal(&window, epoch, asked);
            if let Some(code) = deposit(&mut connection, None, &frame).await? {
                return Err(RelayError::new(
                    RelayProblem::of_refusal(code),
                    "the relay refused a log head request",
                ));
            }
        }
        Ok(None)
    }

    /// A connection at the newest key epoch this device holds, with the lane read on it. A
    /// relay ahead of this device serves its way to the current epoch and the lane there first.
    async fn reach_lane(
        &self,
        target: &RelayTarget,
        relay: &Peer,
        pass: &mut RelayPass,
    ) -> Result<(Box<Connection>, RelayKeys, u32), RelayError> {
        for _ in 0..MAX_EPOCH_STEPS {
            let keys = self.open_keys().await?;
            let epoch = keys.newest_epoch().ok_or_else(|| {
                RelayError::new(
                    RelayProblem::NoKeys,
                    "this device holds no key epoch of the space yet",
                )
            })?;
            let (mut connection, current) = match self.authenticate(target, &keys, epoch).await? {
                Authenticated::Session {
                    connection,
                    current,
                } => (connection, current),
                Authenticated::UnknownEpoch => {
                    return Err(RelayError::new(
                        RelayProblem::RelayBehind,
                        "the relay is behind this device's key epoch",
                    ));
                }
                Authenticated::Closed => {
                    return Err(RelayError::new(
                        RelayProblem::EpochAhead,
                        "the relay closed this device's key epoch",
                    ));
                }
                Authenticated::KeyMismatch => {
                    return Err(RelayError::new(
                        RelayProblem::AccessRefused,
                        "the relay holds another access key for the key epoch",
                    ));
                }
            };
            if current == epoch {
                self.pull_authorization(&mut connection, &keys, relay, pass)
                    .await?;
                return Ok((connection, keys, epoch));
            }
            let at = (connection, epoch);
            let caught_up = self
                .catch_up(target, relay, at, CatchUpRead::Authorization, pass)
                .await?;
            match caught_up {
                CaughtUp::Advanced => {}
                CaughtUp::Stopped => {
                    return Err(RelayError::new(
                        RelayProblem::EpochAhead,
                        "the relay is at a key epoch this device cannot open yet",
                    ));
                }
                CaughtUp::Disputed => {
                    return Err(RelayError::new(
                        RelayProblem::EpochDisputed,
                        "the relay holds no real record of the next key epoch",
                    ));
                }
            }
        }
        Err(RelayError::new(
            RelayProblem::EpochUnsettled,
            "the relay's epoch did not settle within one ask",
        ))
    }

    /// This device's nonce and its sealed request, `None` while it may ask for nothing: the space
    /// is not joining, the log removed this device or names it the anchor, or [`seal_key`] gives
    /// no key.
    async fn seal_head_request(
        &self,
        keys: &RelayKeys,
        epoch: u32,
        now: i64,
    ) -> Result<Option<(HeadNonce, Vec<u8>)>, RelayError> {
        let view = self.view().await?;
        let live = view.devices.iter().any(|device| {
            device.device_id == self.own_device_id && device.removed_revision.is_none()
        });
        let (Some(key), Some(first)) = (seal_key(keys, &view, epoch), keys.key(1)) else {
            return Ok(None);
        };
        if !live || view.anchor_device_id == self.own_device_id {
            return Ok(None);
        }
        let nonce = {
            let mut conn = acquire(self.pool).await?;
            self.engine
                .draw_join_nonce(&mut conn, self.ctx.space, now)
                .await
                .map_err(|error| format!("draw the join nonce: {error}"))?
        };
        let Some(nonce) = nonce else {
            return Ok(None);
        };
        let request = HeadRequest {
            space: self.ctx.space,
            charter: view.charter,
            device_id: self.own_device_id.to_string(),
            nonce,
        }
        .sign(self.holder.device_key());
        let record = request
            .and_then(|request| {
                RelayProposalRecord::seal(key, first, &RelayProposalBody::HeadRequest(request))
            })
            .map_err(|error| format!("seal a log head request: {error}"))?;
        Ok(Some((nonce, record.encode())))
    }

    /// Whether `reported` would confirm the join, in a transaction that is rolled back.
    async fn would_confirm(&self, reported: &ReportedHead, now: i64) -> Result<bool, RelayError> {
        let mut conn = acquire(self.pool).await?;
        let mut tx = conn
            .begin()
            .await
            .map_err(|error| format!("check a log head: {error}"))?;
        let by = Confirming {
            engine: self.engine,
            ctx: self.ctx,
            own_device_id: self.own_device_id,
            quarantined: self.quarantined,
        };
        let confirmation = confirm_reported(by, &mut tx, reported, now).await?;
        tx.rollback()
            .await
            .map_err(|error| format!("check a log head: {error}"))?;
        Ok(confirmation == JoinConfirmation::Confirmed)
    }
}
