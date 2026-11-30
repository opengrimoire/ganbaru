//! The authorization record lane of a relay pass. The anchor uploads the records of its store
//! sealed under the log's key epoch, and every member reads the lane and admits what it carries
//! as it admits records a direct peer serves. The order of arrival and the relay's ids carry no
//! authority: the chain verification decides what a record counts for.

use super::{
    Connection, MAX_PUSH_TEXT_BYTES, RelayError, RelayPass, RelayProblem, RelaySession,
    RelayTarget, acquire, unexpected,
};
use crate::records::{Peer, RelayLane, peer_key};
use ganbaru_handoff::protocol::relay::{
    MAX_RELAY_AUTHORIZATION_PAGE, MAX_RELAY_AUTHORIZATION_RECORDS, RELAY_AUTHORIZATION_PUSH_DOMAIN,
    RELAY_PAGE_BYTES, RelayAuthorizationPage, RelayRefusalCode, RelayRequest, RelayResponse,
    decode_relay_bytes, encode_relay_bytes,
};
use ganbaru_sync::{AuthorizationView, RecordCursor, RelayKeys};
use ganbaru_sync_contracts::relay::MAX_RELAY_AUTHORIZATION_BYTES;
use ganbaru_sync_contracts::{
    AdminKeyPair, RelayAuthorizationId, RelayAuthorizationRecord, SpaceKey,
};

/// Record bytes read from the store for one step of an upload.
const READ_BYTES: usize = RELAY_PAGE_BYTES / 2;

/// How one push of sealed records ended.
enum Pushed {
    Stored,
    /// The relay registered a newer epoch during the pass.
    Stale,
    Full,
}

/// The sealed records of one push, in store order.
#[derive(Default)]
struct Batch {
    ids: Vec<RelayAuthorizationId>,
    frames: Vec<Vec<u8>>,
    texts: Vec<String>,
    text_bytes: usize,
}

impl Batch {
    fn takes(&self, text: &str) -> bool {
        self.texts.len() < MAX_RELAY_AUTHORIZATION_PAGE
            && self.text_bytes + text.len() <= MAX_PUSH_TEXT_BYTES
    }

    fn add(&mut self, id: RelayAuthorizationId, frame: Vec<u8>, text: String) {
        self.text_bytes += text.len();
        self.ids.push(id);
        self.frames.push(frame);
        self.texts.push(text);
    }
}

/// The key a lane record is sealed under, `None` while this device seals none: it does not
/// anchor the space, the log takes no entries, a removal still waits for its key epoch, or the
/// session at `epoch` and the newest key this device holds are not both at the log's key epoch.
/// A removed device may hold any earlier key.
pub(crate) fn lane_key<'k>(
    keys: &'k RelayKeys,
    view: &AuthorizationView,
    own_device_id: &str,
    epoch: u32,
) -> Option<&'k SpaceKey> {
    (view.anchor_device_id == own_device_id
        && view.pending_removal.is_none()
        && view.closed_revision.is_none()
        && view.frozen_at.is_none()
        && view.key_epoch == epoch
        && keys.newest_epoch() == Some(epoch))
    .then(|| keys.key(epoch))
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

    /// Reads the lane from where this device left it and admits the records it carries. A lane
    /// that lost records this device read, as after a wipe or a restored server, is read again
    /// from its start, once per pass. A frame that does not open is noted and skipped, so one
    /// bad frame holds back no other. Records the storage backstop drops are read again once it
    /// resumes, since that forgets every lane.
    ///
    /// Returns whether this device read the whole lane, so its ids tell what the lane lacks.
    pub(super) async fn pull_authorization(
        &self,
        connection: &mut Connection,
        keys: &RelayKeys,
        relay: &Peer,
        pass: &mut RelayPass,
    ) -> Result<bool, RelayError> {
        {
            let mut conn = acquire(self.pool).await?;
            self.records
                .backstop(self.engine, &mut conn, self.ctx)
                .await
                .map_err(|error| format!("read authorization storage: {error}"))?;
        }
        let mut drained = false;
        let mut lane = self.records.take_lane(relay);
        let newest = keys.newest_epoch().unwrap_or_default();
        // A key this device lacked may open the frames it skipped.
        if lane.newest_epoch != newest && lane.ids.values().any(|opened| !opened) {
            lane = RelayLane::default();
        }
        lane.newest_epoch = newest;
        let mut reread = false;
        let mut moved = 0usize;
        loop {
            if moved >= self.limits.max_bytes || !self.records.takes_relayed(relay) {
                // A pass that moved nothing waits for its window instead of running again.
                pass.more |= moved > 0;
                break;
            }
            let page = Self::lane_page(connection, lane.cursor).await?;
            let progress = page.cursor > lane.cursor;
            if page.more && !progress {
                pass.note(
                    RelayProblem::NoProgress,
                    "the relay reported more authorization records but sent none".to_string(),
                );
                break;
            }
            let envelopes = self.open_lane(keys, &page, &mut lane, &mut moved, pass)?;
            {
                let mut conn = acquire(self.pool).await?;
                pass.records += self
                    .records
                    .take_relayed(self.engine, &mut conn, self.ctx, relay, envelopes)
                    .await?;
            }
            lane.cursor = lane.cursor.max(page.cursor);
            if page.more {
                continue;
            }
            let count = u64::try_from(lane.ids.len()).unwrap_or(u64::MAX);
            if page.head >= lane.cursor && page.count == count {
                drained = true;
                break;
            }
            let newest_epoch = lane.newest_epoch;
            lane = RelayLane {
                newest_epoch,
                ..RelayLane::default()
            };
            if reread {
                pass.note(
                    RelayProblem::NoProgress,
                    "the relay's authorization records do not add up".to_string(),
                );
                break;
            }
            reread = true;
        }
        self.records.keep_lane(relay, lane);
        Ok(drained)
    }

    /// Opens the frames of `page`, noting their ids in `lane`.
    fn open_lane(
        &self,
        keys: &RelayKeys,
        page: &RelayAuthorizationPage,
        lane: &mut RelayLane,
        moved: &mut usize,
        pass: &mut RelayPass,
    ) -> Result<Vec<Vec<u8>>, RelayError> {
        let mut envelopes = Vec::with_capacity(page.records.len());
        for text in &page.records {
            let bytes = decode_relay_bytes(
                "relay authorization record",
                text,
                MAX_RELAY_AUTHORIZATION_BYTES,
            )?;
            *moved += bytes.len();
            let record = RelayAuthorizationRecord::decode(&bytes)
                .map_err(|error| format!("the relay sent a malformed record: {error}"))?;
            let header = *record.header();
            let opened = if header.space == self.ctx.space {
                self.open_lane_record(keys, &record)
            } else {
                Err("it belongs to another space".to_string())
            };
            lane.ids.insert(header.id, opened.is_ok());
            if lane.ids.len() as u64 > MAX_RELAY_AUTHORIZATION_RECORDS {
                return Err(RelayError::new(
                    RelayProblem::RecordRefused,
                    "the relay holds more authorization records than a lane may",
                ));
            }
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

    /// Uploads the records of this device's store that the lane lacks, while this device anchors
    /// the space with an admin key and may seal them, see [`lane_key`]. The anchor holds every
    /// record its log sequenced, so one device keeps the lane complete.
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
        let outcome = self
            .upload_lane(connection, keys, (epoch, admin), &mut lane, pass)
            .await;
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
        let totals = {
            let mut conn = acquire(self.pool).await?;
            self.engine
                .authorization_totals(&mut conn, self.ctx)
                .await
                .map_err(|error| format!("read authorization storage: {error}"))?
        };
        let unchanged = |held: usize| (totals.bytes, totals.envelopes, held, epoch);
        if lane.pushed == Some(unchanged(lane.ids.len())) {
            return Ok(());
        }
        let mut cursor = RecordCursor::default();
        let mut moved = 0usize;
        loop {
            // Read before each step, so a removal that arrived meanwhile stops the upload.
            let view = self.view().await?;
            let (Some(key), Some(first)) = (
                lane_key(keys, &view, self.own_device_id, epoch),
                keys.key(1),
            ) else {
                return Ok(());
            };
            let page = {
                let mut conn = acquire(self.pool).await?;
                self.engine
                    .record_page(
                        &mut conn,
                        self.ctx,
                        &cursor,
                        READ_BYTES,
                        MAX_RELAY_AUTHORIZATION_PAGE,
                    )
                    .await
                    .map_err(|error| format!("read authorization records: {error}"))?
            };
            let mut batch = Batch::default();
            for envelope in &page.envelopes {
                let record_id =
                    RelayAuthorizationId::derive(&self.ctx.space, first, &envelope.bytes)
                        .map_err(|error| format!("name an authorization record: {error}"))?;
                if lane.ids.get(&record_id) == Some(&true) {
                    continue;
                }
                let frame = RelayAuthorizationRecord::seal(key, first, &envelope.bytes)
                    .map_err(|error| format!("seal an authorization record: {error}"))?
                    .encode();
                let text = encode_relay_bytes(&frame);
                if !batch.takes(&text) {
                    let full = std::mem::take(&mut batch);
                    if !self.push_batch(connection, admin, full, lane, pass).await? {
                        return Ok(());
                    }
                }
                moved += frame.len();
                batch.add(record_id, frame, text);
            }
            if !batch.texts.is_empty()
                && !self
                    .push_batch(connection, admin, batch, lane, pass)
                    .await?
            {
                return Ok(());
            }
            if !page.more {
                break;
            }
            if moved >= self.limits.max_bytes {
                pass.more = true;
                return Ok(());
            }
            cursor = page.cursor;
        }
        lane.pushed = Some(unchanged(lane.ids.len()));
        Ok(())
    }

    /// Pushes `batch` and notes its ids. Returns whether the upload continues.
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
                    Pushed::Full
                }
                _ => return Err(unexpected("AuthorizationStored", &response)),
            },
            _ => return Err(unexpected("AuthorizationStored", &response)),
        };
        match pushed {
            Pushed::Stored => {
                lane.ids.extend(batch.ids.into_iter().map(|id| (id, true)));
                Ok(true)
            }
            Pushed::Stale => {
                pass.more = true;
                Ok(false)
            }
            Pushed::Full => {
                let refusal = unexpected("AuthorizationStored", &response);
                pass.note(refusal.problem, refusal.detail);
                Ok(false)
            }
        }
    }
}
