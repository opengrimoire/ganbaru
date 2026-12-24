//! The authorization record lane of a relay pass. The anchor uploads the records of its store
//! sealed under the log's key epoch, and every member reads the lane and admits what it carries
//! as it admits records a direct peer serves. The order of arrival and the relay's ids carry no
//! authority: the chain verification decides what a record counts for.

use super::{
    Connection, RelayError, RelayPass, RelayProblem, RelaySession, RelayTarget, acquire, unexpected,
};
use crate::records::{LaneFrame, Peer, RelayLane, peer_key};
use ganbaru_sync::{AuthorizationView, LaneBounds, LaneItem, LaneTier, RelayKeys};
use ganbaru_sync_contracts::crypto::TAG_BYTES;
use ganbaru_sync_contracts::relay::{
    MAX_RELAY_AUTHORIZATION_BYTES, RELAY_AUTHORIZATION_HEADER_BYTES, RELAY_NONCE_BYTES,
};
use ganbaru_sync_contracts::{
    AdminKeyPair, Digest32, RelayAuthorizationId, RelayAuthorizationRecord, SpaceKey,
};
use ganbaru_sync_network::protocol::relay::{
    MAX_RELAY_AUTHORIZATION_PAGE, RELAY_AUTHORIZATION_PUSH_DOMAIN, RELAY_PAGE_BYTES,
    RelayAuthorizationPage, RelayRefusalCode, RelayRequest, RelayResponse, decode_relay_bytes,
    encode_relay_bytes,
};
use sqlx::Connection as _;
use std::collections::{BTreeMap, BTreeSet};

/// Record bytes read from the store for one push.
const READ_BYTES: u64 = (RELAY_PAGE_BYTES / 2) as u64;

/// Bytes sealing adds to an envelope on the lane.
const SEAL_BYTES: u64 = (RELAY_AUTHORIZATION_HEADER_BYTES + RELAY_NONCE_BYTES + TAG_BYTES) as u64;

/// How one push of sealed records ended.
enum Pushed {
    Stored,
    /// The relay registered a newer epoch during the pass.
    Stale,
    Refused,
}

/// The sealed records of one push.
#[derive(Default)]
pub(crate) struct Batch {
    ids: Vec<RelayAuthorizationId>,
    frames: Vec<Vec<u8>>,
    texts: Vec<String>,
}

impl Batch {
    fn add(&mut self, id: RelayAuthorizationId, frame: Vec<u8>) {
        self.ids.push(id);
        self.texts.push(encode_relay_bytes(&frame));
        self.frames.push(frame);
    }
}

/// What the lane holds of every tier besides the chain, as far as this device knows.
#[derive(Default)]
pub(crate) struct LaneUse {
    tiers: BTreeMap<LaneTier, (u64, u64)>,
}

impl LaneUse {
    /// The use of a lane that holds `frames` while `selected` is what it should hold. A frame
    /// outside the selection counts as rest.
    pub(crate) fn of(
        frames: &BTreeMap<RelayAuthorizationId, LaneFrame>,
        selected: &[(RelayAuthorizationId, LaneItem)],
    ) -> Self {
        let tiers: BTreeMap<_, _> = selected.iter().map(|(id, item)| (*id, item.tier)).collect();
        let mut held = Self::default();
        for (id, frame) in frames {
            held.add(
                tiers.get(id).copied().unwrap_or(LaneTier::Rest),
                frame.bytes,
            );
        }
        held
    }

    pub(crate) fn add(&mut self, tier: LaneTier, bytes: u64) {
        if tier == LaneTier::Chain {
            return;
        }
        let used = self.tiers.entry(tier).or_default();
        used.0 = used.0.saturating_add(bytes);
        used.1 = used.1.saturating_add(1);
    }

    /// Whether the lane takes `bytes` more of `tier`. What a tier and the less needed ones take
    /// together is bounded by what the lane really holds of them, so a store that changes never
    /// takes the room of a more needed tier push by push. Only the relay bounds the chain.
    pub(crate) fn takes(&self, tier: LaneTier, bytes: u64, bounds: &LaneBounds) -> bool {
        if tier == LaneTier::Chain {
            return true;
        }
        let (used, records) = self
            .tiers
            .range(tier..)
            .fold((bytes, 1u64), |sum, (_, used)| {
                (sum.0.saturating_add(used.0), sum.1.saturating_add(used.1))
            });
        let eighths = tier.eighths_with_later();
        used <= bounds.bytes / 8 * eighths && records <= bounds.records / 8 * eighths
    }
}

/// The key a relay lane's frame is sealed under, `None` while nothing is sealed: the log takes
/// no entries, a removal still waits for its key epoch, or the session at `epoch` and the newest
/// key this device holds are not both at the log's key epoch. A removed device may hold any
/// earlier key.
pub(crate) fn seal_key<'k>(
    keys: &'k RelayKeys,
    view: &AuthorizationView,
    epoch: u32,
) -> Option<&'k SpaceKey> {
    (view.pending_removal.is_none()
        && view.closed_revision.is_none()
        && view.frozen_at.is_none()
        && view.key_epoch == epoch
        && keys.newest_epoch() == Some(epoch))
    .then(|| keys.key(epoch))
    .flatten()
}

/// The key an authorization record is sealed under: [`seal_key`] while this device anchors the
/// space.
pub(crate) fn lane_key<'k>(
    keys: &'k RelayKeys,
    view: &AuthorizationView,
    own_device_id: &str,
    epoch: u32,
) -> Option<&'k SpaceKey> {
    (view.anchor_device_id == own_device_id)
        .then(|| seal_key(keys, view, epoch))
        .flatten()
}

impl RelaySession<'_> {
    /// The relay as the peer the record exchange keeps its lane under. Device ids never hold a
    /// colon, so it meets no device.
    pub(super) fn relay_peer(&self, target: &RelayTarget) -> Peer {
        let name = format!(
            "relay:{}",
            encode_relay_bytes(&target.certificate_fingerprint)
        );
        peer_key(self.ctx.space, &name)
    }

    fn lane_bounds(&self) -> LaneBounds {
        let limits = self.records.limits();
        LaneBounds {
            bytes: limits.lane_bytes,
            records: limits.lane_records,
            overhead: SEAL_BYTES,
        }
    }

    async fn lane_page(
        connection: &mut Connection,
        after: u64,
    ) -> Result<RelayAuthorizationPage, RelayError> {
        match connection
            .request(&RelayRequest::AuthorizationPull { after })
            .await?
        {
            RelayResponse::AuthorizationRecords { page } => Ok(page),
            other => Err(unexpected("AuthorizationRecords", &other)),
        }
    }

    /// Reads the lane from where this device left it and admits the records it carries. A frame
    /// that does not open is noted and skipped, so one bad frame holds back no other. Records
    /// the storage backstop drops are read again once it resumes, since that forgets every lane.
    ///
    /// Reading starts over when the lane lost records this device read, as after a wipe or a
    /// restored server, when a key this device lacked may open what it skipped, and when records
    /// the store wants may be on it. Each reread waits longer than the one before, and between
    /// two of them this device reads no more than a lane may hold.
    pub(super) async fn pull_authorization(
        &self,
        connection: &mut Connection,
        keys: &RelayKeys,
        relay: &Peer,
        pass: &mut RelayPass,
    ) -> Result<(), RelayError> {
        let mut conn = acquire(self.pool).await?;
        self.records
            .backstop(self.engine, &mut conn, self.ctx)
            .await
            .map_err(|error| format!("read authorization storage: {error}"))?;
        drop(conn);
        let mut lane = self.records.take_lane(relay);
        lane.complete = false;
        let outcome = self
            .read_lane(connection, keys, relay, &mut lane, pass)
            .await;
        self.records.keep_lane(relay, lane);
        outcome
    }

    async fn read_lane(
        &self,
        connection: &mut Connection,
        keys: &RelayKeys,
        relay: &Peer,
        lane: &mut RelayLane,
        pass: &mut RelayPass,
    ) -> Result<(), RelayError> {
        let newest = keys.newest_epoch().unwrap_or_default();
        let unopened = lane.frames.values().any(|frame| !frame.opened);
        let unlocked = lane.newest_epoch != newest && unopened;
        if unlocked && lane.mismatch.enter(self.records.now()) {
            lane.restart();
        }
        // While the reread waits, the epoch stays, so a later pass still reads again.
        if !unlocked || lane.frames.is_empty() {
            lane.newest_epoch = newest;
        }
        if lane.cursor > 0
            && lane.wanted.open(self.records.now())
            && self.wants_records().await?
            && lane.wanted.enter(self.records.now())
        {
            lane.restart();
        }
        let mut moved = 0usize;
        loop {
            if lane.overrun {
                if lane.mismatch.enter(self.records.now()) {
                    lane.restart();
                    lane.newest_epoch = newest;
                    continue;
                }
                pass.note(
                    RelayProblem::RecordRefused,
                    "the relay sent more authorization records than a lane may hold".to_string(),
                );
                return Ok(());
            }
            if moved >= self.limits.max_bytes || !self.records.takes_relayed(relay) {
                // A pass that moved nothing waits for its window instead of running again.
                pass.more |= moved > 0;
                return Ok(());
            }
            let page = Self::lane_page(connection, lane.cursor).await?;
            let progress = page.cursor > lane.cursor;
            if page.more && !progress {
                pass.note(
                    RelayProblem::NoProgress,
                    "the relay reported more authorization records but sent none".to_string(),
                );
                return Ok(());
            }
            let envelopes = self.open_lane(keys, &page, lane, &mut moved, pass)?;
            {
                let mut conn = acquire(self.pool).await?;
                pass.records += self
                    .records
                    .take_relayed(self.engine, &mut conn, self.ctx, relay, envelopes)
                    .await?;
            }
            lane.cursor = lane.cursor.max(page.cursor);
            if page.more || lane.overrun {
                continue;
            }
            let count = u64::try_from(lane.frames.len()).unwrap_or(u64::MAX);
            if page.head >= lane.cursor && page.count == count {
                lane.complete = true;
                return Ok(());
            }
            if !lane.mismatch.enter(self.records.now()) {
                pass.note(
                    RelayProblem::NoProgress,
                    "the relay's authorization records do not add up".to_string(),
                );
                return Ok(());
            }
            lane.restart();
            lane.newest_epoch = newest;
        }
    }

    /// Whether the store wants a record or a certificate it does not hold.
    async fn wants_records(&self) -> Result<bool, RelayError> {
        let mut conn = acquire(self.pool).await?;
        let wants = self
            .engine
            .record_wants(&mut conn, self.ctx, 1, &BTreeSet::new())
            .await
            .map_err(|error| format!("read wanted authorization records: {error}"))?;
        Ok(!wants.is_empty())
    }

    /// Opens the frames of `page` up to the bounds of a lane, noting them in `lane`.
    fn open_lane(
        &self,
        keys: &RelayKeys,
        page: &RelayAuthorizationPage,
        lane: &mut RelayLane,
        moved: &mut usize,
        pass: &mut RelayPass,
    ) -> Result<Vec<Vec<u8>>, RelayError> {
        let limits = self.records.limits();
        let mut envelopes = Vec::with_capacity(page.records.len());
        for text in &page.records {
            let bytes = decode_relay_bytes(
                "relay authorization record",
                text,
                MAX_RELAY_AUTHORIZATION_BYTES,
            )?;
            *moved += bytes.len();
            let length = bytes.len() as u64;
            let received = (lane.received.0 + length, lane.received.1 + 1);
            if received.0 > limits.lane_bytes || received.1 > limits.lane_records {
                lane.overrun = true;
                break;
            }
            lane.received = received;
            let record = RelayAuthorizationRecord::decode(&bytes)
                .map_err(|error| format!("the relay sent a malformed record: {error}"))?;
            let header = *record.header();
            let opened = if header.space == self.ctx.space {
                self.open_lane_record(keys, &record)
            } else {
                Err("it belongs to another space".to_string())
            };
            lane.frames.insert(
                header.id,
                LaneFrame {
                    opened: opened.is_ok(),
                    bytes: length,
                },
            );
            match opened {
                Ok(envelope) => envelopes.push(envelope),
                Err(error) => pass.note(
                    RelayProblem::RecordRefused,
                    format!("this device refused a relay authorization record: {error}"),
                ),
            }
        }
        Ok(envelopes)
    }

    fn open_lane_record(
        &self,
        keys: &RelayKeys,
        record: &RelayAuthorizationRecord,
    ) -> Result<Vec<u8>, String> {
        let epoch = record.header().epoch;
        let (Some(key), Some(first)) = (keys.key(epoch), keys.key(1)) else {
            return Err(format!("this device holds no key of epoch {epoch}"));
        };
        record.open(key, first).map_err(|error| error.to_string())
    }

    /// Uploads what the lane lacks of the verified records of this device's store, see
    /// [`ganbaru_sync::Engine::lane_selection`], while this device anchors the space with an
    /// admin key, read the whole lane, and may seal records, see [`lane_key`]. The anchor holds
    /// every record its log sequenced, so one device keeps the lane complete.
    pub(super) async fn push_authorization(
        &self,
        connection: &mut Connection,
        keys: &RelayKeys,
        epoch: u32,
        relay: &Peer,
        pass: &mut RelayPass,
    ) -> Result<(), RelayError> {
        let Some(admin) = self.admin else {
            return Ok(());
        };
        let mut lane = self.records.take_lane(relay);
        let outcome = if lane.complete {
            self.upload_lane(connection, keys, (epoch, admin), &mut lane, pass)
                .await
        } else {
            Ok(())
        };
        self.records.keep_lane(relay, lane);
        outcome
    }

    async fn upload_lane(
        &self,
        connection: &mut Connection,
        keys: &RelayKeys,
        (epoch, admin): (u32, &AdminKeyPair),
        lane: &mut RelayLane,
        pass: &mut RelayPass,
    ) -> Result<(), RelayError> {
        let Some((fingerprint, selected)) = self.select_lane(keys, epoch, lane).await? else {
            return Ok(());
        };
        let bounds = self.lane_bounds();
        let mut held = LaneUse::of(&lane.frames, &selected);
        let lacking = selected.into_iter().filter(|(id, item)| {
            !lane.frames.get(id).is_some_and(|frame| frame.opened)
                // A frame that does not open under the id is replaced, and already counted.
                && (lane.frames.contains_key(id) || {
                    let takes = held.takes(item.tier, item.bytes, &bounds);
                    if takes {
                        held.add(item.tier, item.bytes);
                    }
                    takes
                })
        });
        let mut waiting: Vec<(RelayAuthorizationId, LaneItem)> = lacking.collect();
        waiting.reverse();
        let mut moved = 0usize;
        while !waiting.is_empty() {
            if moved >= self.limits.max_bytes {
                pass.more = true;
                return Ok(());
            }
            let step = next_step(&mut waiting);
            let Some(batch) = self.seal_step(keys, epoch, &fingerprint, &step).await? else {
                // The store changed since the selection, so the next pass selects again.
                pass.more = true;
                return Ok(());
            };
            moved += batch.frames.iter().map(Vec::len).sum::<usize>();
            if !self
                .push_batch(connection, admin, batch, lane, pass)
                .await?
            {
                return Ok(());
            }
        }
        lane.pushed = Some((fingerprint, lane.frames.len(), epoch));
        Ok(())
    }

    /// What the lane should hold with the fingerprint of the store it was read from, `None` when
    /// this device may not seal records or the lane holds what the same store selected.
    pub(crate) async fn select_lane(
        &self,
        keys: &RelayKeys,
        epoch: u32,
        lane: &RelayLane,
    ) -> Result<Option<(Digest32, Vec<(RelayAuthorizationId, LaneItem)>)>, RelayError> {
        let mut conn = acquire(self.pool).await?;
        let mut tx = conn
            .begin()
            .await
            .map_err(|error| format!("read authorization records: {error}"))?;
        let (Some(_), Some(first)) = (self.sealing_key(&mut tx, keys, epoch).await?, keys.key(1))
        else {
            return Ok(None);
        };
        let failed = |error| format!("read authorization records: {error}");
        let fingerprint = self
            .engine
            .lane_fingerprint(&mut tx, self.ctx)
            .await
            .map_err(failed)?;
        if lane.pushed == Some((fingerprint, lane.frames.len(), epoch)) {
            return Ok(None);
        }
        let items = self
            .engine
            .lane_selection(&mut tx, self.ctx, &self.lane_bounds())
            .await
            .map_err(failed)?;
        let mut selected = Vec::with_capacity(items.len());
        for item in items {
            let envelope = self
                .engine
                .lane_envelope(&mut tx, self.ctx, &item)
                .await
                .map_err(failed)?;
            let id = RelayAuthorizationId::derive(&self.ctx.space, first, &envelope)
                .map_err(|error| format!("name an authorization record: {error}"))?;
            selected.push((id, item));
        }
        Ok(Some((fingerprint, selected)))
    }

    /// Seals `step`, `None` when the store no longer has the fingerprint the step was selected
    /// under or this device may no longer seal records. One transaction reads all of it, so a
    /// removal that arrives meanwhile is never sealed under the key the removed device holds.
    pub(crate) async fn seal_step(
        &self,
        keys: &RelayKeys,
        epoch: u32,
        fingerprint: &Digest32,
        step: &[(RelayAuthorizationId, LaneItem)],
    ) -> Result<Option<Batch>, RelayError> {
        let mut conn = acquire(self.pool).await?;
        let mut tx = conn
            .begin()
            .await
            .map_err(|error| format!("read authorization records: {error}"))?;
        let failed = |error| format!("read authorization records: {error}");
        let (Some(key), Some(first)) = (self.sealing_key(&mut tx, keys, epoch).await?, keys.key(1))
        else {
            return Ok(None);
        };
        let current = self
            .engine
            .lane_fingerprint(&mut tx, self.ctx)
            .await
            .map_err(failed)?;
        if current != *fingerprint {
            return Ok(None);
        }
        let mut batch = Batch::default();
        for (id, item) in step {
            let envelope = self
                .engine
                .lane_envelope(&mut tx, self.ctx, item)
                .await
                .map_err(failed)?;
            let frame = RelayAuthorizationRecord::seal(key, first, &envelope)
                .map_err(|error| format!("seal an authorization record: {error}"))?
                .encode();
            batch.add(*id, frame);
        }
        Ok(Some(batch))
    }

    /// [`lane_key`] of the authorization state `conn` reads.
    async fn sealing_key<'k>(
        &self,
        conn: &mut sqlx::SqliteConnection,
        keys: &'k RelayKeys,
        epoch: u32,
    ) -> Result<Option<&'k SpaceKey>, RelayError> {
        let view = self
            .engine
            .authorization(conn, self.ctx)
            .await
            .map_err(|error| format!("read authorization state: {error}"))?;
        Ok(view.and_then(|view| lane_key(keys, &view, self.own_device_id, epoch)))
    }

    /// Pushes `batch` and notes its frames. Returns whether the upload continues.
    async fn push_batch(
        &self,
        connection: &mut Connection,
        admin: &AdminKeyPair,
        batch: Batch,
        lane: &mut RelayLane,
        pass: &mut RelayPass,
    ) -> Result<bool, RelayError> {
        let payload = connection
            .binding()
            .authorization_push_payload(&batch.frames);
        let request = RelayRequest::AuthorizationPush {
            signer: encode_relay_bytes(admin.public_key().as_bytes()),
            signature: encode_relay_bytes(&admin.sign(RELAY_AUTHORIZATION_PUSH_DOMAIN, &payload)),
            records: batch.texts,
        };
        let response = connection.request(&request).await?;
        let pushed = match &response {
            RelayResponse::AuthorizationStored => Pushed::Stored,
            RelayResponse::Refused { code, .. } => match code {
                RelayRefusalCode::StaleEpoch => Pushed::Stale,
                // The relay does not know this admin key yet: an admin whose key it knows adds
                // it on its next pass.
                RelayRefusalCode::AdminSignature | RelayRefusalCode::AuthorizationFull => {
                    Pushed::Refused
                }
                _ => return Err(unexpected("AuthorizationStored", &response)),
            },
            _ => return Err(unexpected("AuthorizationStored", &response)),
        };
        match pushed {
            Pushed::Stored => {
                for (id, frame) in batch.ids.into_iter().zip(&batch.frames) {
                    let bytes = frame.len() as u64;
                    let frame = LaneFrame {
                        opened: true,
                        bytes,
                    };
                    lane.frames.insert(id, frame);
                }
                Ok(true)
            }
            Pushed::Stale => {
                pass.more = true;
                Ok(false)
            }
            Pushed::Refused => {
                let refusal = unexpected("AuthorizationStored", &response);
                pass.note(refusal.problem, refusal.detail);
                Ok(false)
            }
        }
    }
}

/// Takes the next push from the end of `waiting`, which lists the most needed item last. A push
/// holds one tier, since the relay refuses one that does not fit as a whole.
fn next_step(
    waiting: &mut Vec<(RelayAuthorizationId, LaneItem)>,
) -> Vec<(RelayAuthorizationId, LaneItem)> {
    let mut step: Vec<(RelayAuthorizationId, LaneItem)> = Vec::new();
    let mut bytes = 0u64;
    while let Some((id, item)) = waiting.pop() {
        let another_tier = step
            .first()
            .is_some_and(|(_, first)| first.tier != item.tier);
        let full = !step.is_empty() && bytes + item.bytes > READ_BYTES;
        if another_tier || full || step.len() >= MAX_RELAY_AUTHORIZATION_PAGE {
            waiting.push((id, item));
            break;
        }
        bytes += item.bytes;
        step.push((id, item));
    }
    step
}
