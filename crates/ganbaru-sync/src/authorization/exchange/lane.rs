//! What the anchor puts on a relay's authorization lane, in priority order. The lane is never
//! trimmed, so this reads which verified envelopes deserve its space and how much of it the
//! others may take. Like the pages of the exchange it is transport policy that no authority rule
//! reads back.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use ganbaru_sync_contracts::op::operation_hash;
use ganbaru_sync_contracts::{DevicePublicKey, Digest32, Seq, WriterId};
use sqlx::{Row as _, SqliteConnection};

use super::super::selection::{Resolution, Stored};
use super::super::{AuthState, Vetoes};
use super::{RecordRole, classes, envelope_bytes};
use crate::error::SyncResult;
use crate::log::{self, stored_u64};
use crate::records::{Carrier, Node};
use crate::{Engine, SpaceContext};

/// Certificates of one carrier a contest entry travels with at most.
const CONTEST_CERTIFICATES: usize = 4;

/// Why an envelope travels over the lane, in priority order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LaneTier {
    /// The selected chain: one bound carrier per entry and its certificate.
    Chain,
    /// Kit records, handovers, objections, and yields, with their ancestors and certificates.
    Contest,
    /// What proves the fork of a writer.
    Evidence,
    /// Every other verified envelope.
    Rest,
}

impl LaneTier {
    /// Eighths of a lane the envelopes of this tier may take.
    const fn eighths(self) -> u64 {
        match self {
            Self::Chain => 8,
            Self::Contest | Self::Rest => 1,
            Self::Evidence => 2,
        }
    }

    /// Eighths of a lane that this tier and every less needed one may take together, so what
    /// the lane already holds of them leaves the more needed ones their room.
    pub const fn eighths_with_later(self) -> u64 {
        match self {
            Self::Chain => 8,
            Self::Contest => {
                Self::Contest.eighths() + Self::Evidence.eighths() + Self::Rest.eighths()
            }
            Self::Evidence => Self::Evidence.eighths() + Self::Rest.eighths(),
            Self::Rest => Self::Rest.eighths(),
        }
    }
}

/// The room a lane offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LaneBounds {
    /// Bytes the lane holds.
    pub bytes: u64,
    /// Records the lane holds.
    pub records: u64,
    /// Bytes sealing adds to each envelope.
    pub overhead: u64,
}

/// One envelope the lane should hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LaneItem {
    /// Why it travels.
    pub tier: LaneTier,
    /// Its role in the store.
    pub role: RecordRole,
    /// Its envelope hash.
    pub hash: Digest32,
    /// Bytes of its sealed form.
    pub bytes: u64,
}

/// A verified stored envelope without its bytes.
struct Row {
    role: RecordRole,
    hash: Digest32,
    writer: WriterId,
    seq: Seq,
    previous: Digest32,
    stamp: u64,
    bytes: u64,
    /// The device a certificate names, with its key.
    names: Option<(String, DevicePublicKey)>,
}

/// Bytes and records spent.
#[derive(Clone, Copy, Default)]
struct Spent {
    bytes: u64,
    records: u64,
}

impl Spent {
    fn plus(self, more: Self) -> Self {
        Self {
            bytes: self.bytes.saturating_add(more.bytes),
            records: self.records.saturating_add(more.records),
        }
    }

    fn fits(self, bound: Self) -> bool {
        self.bytes <= bound.bytes && self.records <= bound.records
    }
}

/// The part of the lane one tier may take, and the part of it one device may.
struct Share {
    tier: LaneTier,
    total: Spent,
    each: Spent,
    /// Whether the first unit of a device may exceed `each`.
    first_free: bool,
    used: Spent,
    by_device: BTreeMap<Option<String>, Spent>,
}

impl Share {
    fn new(tier: LaneTier, bounds: &LaneBounds, device_part: u64, first_free: bool) -> Self {
        let total = Spent {
            bytes: bounds.bytes / 8 * tier.eighths(),
            records: bounds.records / 8 * tier.eighths(),
        };
        Self {
            tier,
            total,
            each: Spent {
                bytes: total.bytes / device_part,
                records: total.records / device_part,
            },
            first_free,
            used: Spent::default(),
            by_device: BTreeMap::new(),
        }
    }
}

/// The envelopes chosen so far among the verified ones of a store.
struct Picker {
    rows: Vec<Row>,
    by_hash: BTreeMap<Digest32, usize>,
    certificates: BTreeMap<WriterId, Vec<usize>>,
    /// The enrolled device a certificate of each writer names, see [`Picker::owner`].
    owners: BTreeMap<WriterId, String>,
    overhead: u64,
    chosen: BTreeSet<usize>,
    items: Vec<LaneItem>,
}

impl Picker {
    fn new(rows: Vec<Row>, devices: &BTreeSet<(String, Digest32)>, overhead: u64) -> Self {
        let mut by_hash = BTreeMap::new();
        let mut certificates: BTreeMap<WriterId, Vec<usize>> = BTreeMap::new();
        let mut owners = BTreeMap::new();
        for (index, row) in rows.iter().enumerate() {
            by_hash.entry(row.hash).or_insert(index);
            if let Some((device, key)) = &row.names {
                certificates.entry(row.writer).or_default().push(index);
                if devices.contains(&(device.clone(), *key.as_bytes())) {
                    owners.entry(row.writer).or_insert_with(|| device.clone());
                }
            }
        }
        Self {
            rows,
            by_hash,
            certificates,
            owners,
            overhead,
            chosen: BTreeSet::new(),
            items: Vec::new(),
        }
    }

    /// The device that answers for the space `writer` takes. Writers no enrolled device
    /// certified answer together.
    fn owner(&self, writer: &WriterId) -> Option<String> {
        self.owners.get(writer).cloned()
    }

    fn add(&mut self, tier: LaneTier, index: usize) {
        if self.chosen.insert(index) {
            let row = &self.rows[index];
            self.items.push(LaneItem {
                tier,
                role: row.role,
                hash: row.hash,
                bytes: row.bytes + self.overhead,
            });
        }
    }

    /// Adds `unit` whole if it fits in `share`, and in its device's part of it unless `owner` is
    /// `None`.
    fn admit(&mut self, share: &mut Share, unit: &[usize], owner: Option<&WriterId>) -> bool {
        let new: BTreeSet<usize> = unit
            .iter()
            .copied()
            .filter(|index| !self.chosen.contains(index))
            .collect();
        let cost = new.iter().fold(Spent::default(), |sum, index| {
            sum.plus(Spent {
                bytes: self.rows[*index].bytes + self.overhead,
                records: 1,
            })
        });
        if !share.used.plus(cost).fits(share.total) {
            return false;
        }
        if let Some(writer) = owner
            && !new.is_empty()
        {
            let device = share.by_device.entry(self.owner(writer)).or_default();
            let after = device.plus(cost);
            if !after.fits(share.each) && !(share.first_free && device.records == 0) {
                return false;
            }
            *device = after;
        }
        share.used = share.used.plus(cost);
        for index in new {
            self.add(share.tier, index);
        }
        true
    }

    /// The stored rows of `carriers`, first stored first.
    fn carriers<'c>(&self, carriers: impl Iterator<Item = &'c Carrier>) -> Vec<usize> {
        let mut found: Vec<usize> = carriers
            .filter_map(|carrier| self.by_hash.get(&carrier.envelope_hash).copied())
            .collect();
        found.sort_unstable();
        found
    }

    /// The first stored certificates of `writer`, those that name `device` before any other.
    fn certificates(&self, writer: &WriterId, device: &str) -> Vec<usize> {
        let mut found = self.certificates.get(writer).cloned().unwrap_or_default();
        found.sort_by_key(|index| {
            let names = &self.rows[*index].names;
            names.as_ref().is_none_or(|(named, _)| named != device)
        });
        found.truncate(CONTEST_CERTIFICATES);
        found
    }
}

/// The fork evidence of one writer.
struct Fork {
    writer: WriterId,
    /// The lowest forked sequence.
    horizon: Seq,
    /// What shows the fork at the lowest provable sequence, and at the horizon.
    groups: Vec<Vec<usize>>,
}

/// The forks of the writers of `rows`, in the order their first envelope was stored.
fn forks(picker: &Picker) -> Vec<Fork> {
    let mut slots: BTreeMap<WriterId, BTreeMap<Seq, Vec<usize>>> = BTreeMap::new();
    for (index, row) in picker.rows.iter().enumerate() {
        slots
            .entry(row.writer)
            .or_default()
            .entry(row.seq)
            .or_default()
            .push(index);
    }
    let mut found: Vec<Fork> = Vec::new();
    for (writer, by_seq) in slots {
        let certificate = picker
            .certificates
            .get(&writer)
            .and_then(|certificates| certificates.first());
        let Some((horizon, rows)) = by_seq.iter().find(|(_, rows)| rows.len() > 1) else {
            continue;
        };
        let lowest = rows.iter().copied().take(2).collect();
        let groups = by_seq
            .values()
            .find_map(|rows| provable(picker, rows))
            .into_iter()
            .chain([lowest])
            .map(|mut group: Vec<usize>| {
                group.extend(certificate);
                group
            })
            .collect();
        found.push(Fork {
            writer,
            horizon: *horizon,
            groups,
        });
    }
    found.sort_by_key(|fork| fork.groups.iter().flatten().min().copied());
    found
}

/// Two of `rows`, which share a writer and a sequence, that prove a fork, with the envelope they
/// continue from.
fn provable(picker: &Picker, rows: &[usize]) -> Option<Vec<usize>> {
    let mut halves: BTreeMap<Digest32, usize> = BTreeMap::new();
    for index in rows {
        let row = &picker.rows[*index];
        let Some(prefix) = picker.by_hash.get(&row.previous) else {
            continue;
        };
        if row.stamp < picker.rows[*prefix].stamp {
            continue;
        }
        if let Some(first) = halves.insert(row.previous, *index) {
            return Some(vec![*prefix, first, *index]);
        }
    }
    None
}

impl Engine {
    /// The verified envelopes a lane of `bounds` should hold, most needed first. The selected
    /// chain is listed whole. The other tiers share at most half of the lane, and one device
    /// takes at most a part of a tier, so nothing a device stores at the anchor takes the space
    /// the chain needs. Read it in one transaction with [`Self::lane_fingerprint`].
    pub async fn lane_selection(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
        bounds: &LaneBounds,
    ) -> SyncResult<Vec<LaneItem>> {
        log::ensure_space(conn, ctx.space).await?;
        let Some(stored) = Stored::load(conn, ctx.space).await? else {
            return Ok(Vec::new());
        };
        let classes = classes(conn, ctx, &BTreeSet::new(), true).await?;
        let resolution = Resolution::new(&stored);
        let walk = &resolution.walk;
        let rows = rows(conn, ctx).await?;
        let devices = devices(conn, ctx).await?;
        let mut picker = Picker::new(rows, &devices, bounds.overhead);
        let forks = forks(&picker);
        let horizons: BTreeMap<WriterId, Seq> = forks
            .iter()
            .map(|fork| (fork.writer, fork.horizon))
            .collect();

        // The chain, from its first entry on.
        let mut path = Vec::new();
        let mut at = resolution.best;
        while let Some(parent) = walk.visits[at].parent {
            path.push(at);
            at = parent;
        }
        path.reverse();
        let mut state = AuthState::from_charter(&stored.charter, Arc::<Vetoes>::default());
        let mut chain_writers = BTreeSet::new();
        let mut chain = BTreeSet::new();
        for visit in path {
            let visit = &walk.visits[visit];
            let Some(node) = visit.node.map(|index| &stored.nodes[index]) else {
                continue;
            };
            let bound: BTreeSet<(WriterId, Seq)> = visit.bound.iter().copied().collect();
            let carriers = node
                .carriers
                .iter()
                .filter(|carrier| bound.contains(&(carrier.writer, carrier.seq)));
            let carrier = picker.carriers(carriers).into_iter().min_by_key(|index| {
                let row = &picker.rows[*index];
                let past = horizons
                    .get(&row.writer)
                    .is_some_and(|horizon| row.seq >= *horizon);
                (past, *index)
            });
            let anchor = &node.record.anchor_device_id;
            if let Some(carrier) = carrier {
                let writer = picker.rows[carrier].writer;
                let key = state.devices.get(anchor).map(|device| device.device_key);
                let certificate = picker.certificates.get(&writer).and_then(|certificates| {
                    certificates.iter().copied().find(|index| {
                        picker.rows[*index]
                            .names
                            .as_ref()
                            .is_some_and(|(device, named)| device == anchor && Some(*named) == key)
                    })
                });
                if let Some(certificate) = certificate {
                    picker.add(LaneTier::Chain, certificate);
                }
                picker.add(LaneTier::Chain, carrier);
            }
            chain_writers.extend(visit.bound.iter().map(|(writer, _)| *writer));
            chain.insert(node.hash);
            state.advance(&node.record, node.hash);
        }

        // Contests.
        let nodes: BTreeMap<Digest32, &Node> = stored
            .nodes
            .iter()
            .chain(&stored.others)
            .map(|node| (node.hash, node))
            .collect();
        let bound: BTreeMap<Digest32, BTreeSet<WriterId>> = walk
            .visits
            .iter()
            .map(|visit| {
                let writers = visit.bound.iter().map(|(writer, _)| *writer).collect();
                (visit.hash, writers)
            })
            .collect();
        let mut kit: Vec<Digest32> = classes.kit.keys().copied().collect();
        kit.sort_by_key(|hash| {
            nodes
                .get(hash)
                .map(|node| (node.record.revision, node.hash))
        });
        let mut wanted: Vec<(Digest32, bool)> = kit.into_iter().map(|hash| (hash, false)).collect();
        let handovers = resolution.candidates.values().flatten();
        wanted.extend(handovers.map(|visit| (walk.visits[*visit].hash, true)));
        wanted.extend(classes.contest.keys().map(|hash| (*hash, true)));
        wanted.extend(classes.priority.iter().map(|(_, hash)| (*hash, true)));
        let mut share = Share::new(LaneTier::Contest, bounds, 4, true);
        let mut done = chain.clone();
        for (hash, capped) in wanted {
            let mut ancestors = Vec::new();
            let mut at = hash;
            while !done.contains(&at) && ancestors.len() <= nodes.len() {
                let Some(node) = nodes.get(&at) else {
                    break;
                };
                ancestors.push(*node);
                at = node.record.previous_entry_hash;
            }
            for node in ancestors.into_iter().rev() {
                let writers = classes
                    .kit
                    .get(&node.hash)
                    .or_else(|| classes.contest.get(&node.hash))
                    .or_else(|| bound.get(&node.hash));
                let carriers = node.carriers.iter().filter(|carrier| {
                    writers.is_none_or(|writers| writers.contains(&carrier.writer))
                });
                let admitted = picker.carriers(carriers).into_iter().any(|carrier| {
                    let writer = picker.rows[carrier].writer;
                    let mut unit = picker.certificates(&writer, &node.record.anchor_device_id);
                    unit.push(carrier);
                    picker.admit(&mut share, &unit, capped.then_some(&writer))
                });
                if !admitted {
                    break;
                }
                done.insert(node.hash);
            }
        }

        // Fork evidence, of the writers bound on the chain first.
        let mut share = Share::new(LaneTier::Evidence, bounds, 8, true);
        let (first, rest): (Vec<&Fork>, Vec<&Fork>) = forks
            .iter()
            .partition(|fork| chain_writers.contains(&fork.writer));
        for fork in first.into_iter().chain(rest) {
            for group in &fork.groups {
                picker.admit(&mut share, group, Some(&fork.writer));
            }
        }

        let mut share = Share::new(LaneTier::Rest, bounds, 8, false);
        for index in 0..picker.rows.len() {
            let writer = picker.rows[index].writer;
            picker.admit(&mut share, &[index], Some(&writer));
        }
        Ok(picker.items)
    }

    /// The bytes of `item`.
    pub async fn lane_envelope(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
        item: &LaneItem,
    ) -> SyncResult<Vec<u8>> {
        let role = match item.role {
            RecordRole::Record => "record",
            RecordRole::Certificate => "certificate",
            RecordRole::Evidence => "evidence",
        };
        envelope_bytes(conn, ctx, &item.hash, role).await
    }

    /// A digest of everything [`Self::lane_selection`] reads besides its bounds, so it changes
    /// whenever the selection may.
    pub async fn lane_fingerprint(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
    ) -> SyncResult<Digest32> {
        let stored: Vec<(String, Vec<u8>)> = sqlx::query_as(
            "SELECT role, envelope_hash FROM sync_auth_envelopes
             WHERE space_id = ? AND verified = 1 ORDER BY stored_order",
        )
        .bind(ctx.space.as_bytes().as_slice())
        .fetch_all(&mut *conn)
        .await?;
        let mut state = Vec::new();
        for (role, hash) in stored {
            state.extend_from_slice(role.as_bytes());
            state.push(0);
            state.extend_from_slice(&hash);
        }
        for (device, key) in devices(conn, ctx).await? {
            state.extend_from_slice(device.as_bytes());
            state.push(0);
            state.extend_from_slice(&key);
        }
        Ok(operation_hash(&state))
    }
}

/// The devices the log ever enrolled, with their keys.
async fn devices(
    conn: &mut SqliteConnection,
    ctx: &SpaceContext,
) -> SyncResult<BTreeSet<(String, Digest32)>> {
    let devices: Vec<(String, Vec<u8>)> =
        sqlx::query_as("SELECT device_id, device_key FROM sync_devices WHERE space_id = ?")
            .bind(ctx.space.as_bytes().as_slice())
            .fetch_all(&mut *conn)
            .await?;
    devices
        .into_iter()
        .map(|(device, key)| Ok((device, log::digest(&key)?)))
        .collect()
}

/// The verified envelopes of the space, in stored order.
async fn rows(conn: &mut SqliteConnection, ctx: &SpaceContext) -> SyncResult<Vec<Row>> {
    let rows = sqlx::query(
        "SELECT role, envelope_hash, writer_id, seq, previous_hash, stamp, device_id, device_key,
            length(envelope)
         FROM sync_auth_envelopes WHERE space_id = ? AND verified = 1 ORDER BY stored_order",
    )
    .bind(ctx.space.as_bytes().as_slice())
    .fetch_all(&mut *conn)
    .await?;
    rows.iter()
        .map(|row| {
            let names = match (
                row.try_get::<Option<String>, _>(6)?,
                row.try_get::<Option<Vec<u8>>, _>(7)?,
            ) {
                (Some(device), Some(key)) => {
                    Some((device, DevicePublicKey::from_bytes(log::digest(&key)?)))
                }
                _ => None,
            };
            Ok(Row {
                role: RecordRole::parse(row.try_get(0)?)?,
                hash: log::digest(row.try_get(1)?)?,
                writer: log::writer_id(row.try_get(2)?)?,
                seq: stored_u64(row.try_get(3)?, "sequence")?,
                previous: log::digest(row.try_get(4)?)?,
                stamp: stored_u64(row.try_get(5)?, "stamp")?,
                bytes: stored_u64(row.try_get(8)?, "authorization envelope length")?,
                names,
            })
        })
        .collect()
}
