//! What this device remembers of each relay's proposal lane: how far it read, what it handled,
//! how much it took in the window, and when it may deposit a proposal again. None of it is
//! stored, and a proposal the anchor forgot to drop is only read and handled again.

use super::{Peer, RecordExchange, RereadGate};
use ganbaru_sync_contracts::Digest32;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

/// What this device knows of the proposal lane of one relay.
#[derive(Debug, Default)]
pub(super) struct ProposalLane {
    /// The highest position read.
    read: u64,
    /// Positions taken and not yet handled, at most a window of them. Reading continues before
    /// the first, so a pass that stops between reading and sequencing loses none.
    taken: BTreeSet<u64>,
    /// Positions handled and not yet dropped from the lane. Every read drops them first, so
    /// there is at most a page of them.
    handled: BTreeSet<u64>,
    /// The bytes and proposals taken in the current window.
    window: Option<ProposalWindow>,
    /// When reading may start over from the lane's first position.
    reread: RereadGate,
    /// The epoch each waiting proposal was last deposited at, and when it may be again.
    deposits: BTreeMap<Digest32, (u32, RereadGate)>,
}

impl ProposalLane {
    /// The position reading continues after.
    fn cursor(&self) -> u64 {
        self.taken
            .first()
            .map_or(self.read, |first| self.read.min(first.saturating_sub(1)))
    }
}

#[derive(Clone, Copy, Debug)]
struct ProposalWindow {
    opened: Instant,
    bytes: usize,
    proposals: usize,
    /// Whether a proposal did not fit, after which the window takes none, so a smaller one never
    /// passes one that arrived before it.
    spent: bool,
}

impl RecordExchange {
    fn with_proposals<T>(&self, relay: &Peer, run: impl FnOnce(&mut ProposalLane) -> T) -> T {
        let mut inner = self.lock();
        run(inner.proposals.entry(relay.clone()).or_default())
    }

    /// The proposals of `pending` that may be deposited at `epoch` now, at most `most`, and
    /// forgets the ones that no longer wait.
    pub(crate) fn due_proposals(
        &self,
        relay: &Peer,
        epoch: u32,
        pending: &[Digest32],
        most: usize,
    ) -> BTreeSet<Digest32> {
        let now = self.now();
        self.with_proposals(relay, |lane| {
            lane.deposits.retain(|hash, _| pending.contains(hash));
            pending
                .iter()
                .filter(|hash| {
                    lane.deposits
                        .get(*hash)
                        .is_none_or(|(at, gate)| *at != epoch || gate.open(now))
                })
                .take(most)
                .copied()
                .collect()
        })
    }

    /// Notes that the proposal `hash` was deposited at `epoch`. A new epoch empties the lane, so
    /// waiting starts over with it.
    pub(crate) fn deposited_proposal(&self, relay: &Peer, epoch: u32, hash: Digest32) {
        let now = self.now();
        self.with_proposals(relay, |lane| {
            let deposit = lane.deposits.entry(hash).or_default();
            if deposit.0 != epoch {
                *deposit = (epoch, RereadGate::default());
            }
            deposit.1.enter(now);
        });
    }

    /// Where reading continues, and the handled positions to drop.
    pub(crate) fn proposal_cursor(&self, relay: &Peer) -> (u64, Vec<u64>) {
        self.with_proposals(relay, |lane| {
            (lane.cursor(), lane.handled.iter().copied().collect())
        })
    }

    /// Where a wait for news of the lane continues, `None` while the window takes no more.
    pub(crate) fn proposal_wait(&self, relay: &Peer) -> Option<u64> {
        self.takes_proposals(relay)
            .then(|| self.proposal_cursor(relay).0)
    }

    /// Whether the window of `relay` takes a proposal.
    pub(crate) fn takes_proposals(&self, relay: &Peer) -> bool {
        let (now, limits) = (self.now(), self.limits);
        self.with_proposals(relay, |lane| {
            lane.window.is_none_or(|window| {
                now.duration_since(window.opened) >= limits.window
                    || (!window.spent
                        && window.bytes < limits.proposals.bytes
                        && window.proposals < limits.proposals.envelopes)
            })
        })
    }

    /// Takes the proposal of `bytes` at `position` from the window, whether or not this device
    /// read it before. The first proposal of a window always fits.
    pub(crate) fn take_proposal(&self, relay: &Peer, position: u64, bytes: usize) -> bool {
        let (now, limits) = (self.now(), self.limits);
        self.with_proposals(relay, |lane| {
            let mut window = match lane.window {
                Some(window) if now.duration_since(window.opened) < limits.window => window,
                _ => ProposalWindow {
                    opened: now,
                    bytes: 0,
                    proposals: 0,
                    spent: false,
                },
            };
            let total = window.bytes.saturating_add(bytes);
            let fits = window.proposals == 0
                || (!window.spent
                    && total <= limits.proposals.bytes
                    && window.proposals < limits.proposals.envelopes);
            if fits {
                window.bytes = total;
                window.proposals += 1;
                lane.taken.insert(position);
                lane.read = lane.read.max(position);
            } else {
                window.spent = true;
            }
            lane.window = Some(window);
            fits
        })
    }

    /// Notes that the proposal at `position` was handled, so the next read drops it.
    pub(crate) fn handled_proposal(&self, relay: &Peer, position: u64) {
        self.with_proposals(relay, |lane| {
            if lane.taken.remove(&position) {
                lane.handled.insert(position);
            }
        });
    }

    /// Notes that the relay dropped the proposals at `dropped`.
    pub(crate) fn drop_proposals(&self, relay: &Peer, dropped: &[u64]) {
        self.with_proposals(relay, |lane| {
            for position in dropped {
                lane.handled.remove(position);
            }
        });
    }

    /// Starts a read that dropped the proposals at `dropped`. What a pass took and never handled
    /// is read again.
    pub(crate) fn start_proposal_read(&self, relay: &Peer, dropped: &[u64]) {
        self.drop_proposals(relay, dropped);
        self.with_proposals(relay, |lane| {
            lane.read = lane.cursor();
            lane.taken.clear();
        });
    }

    /// Starts reading over from the first position. Returns whether it may now.
    pub(crate) fn reread_proposals(&self, relay: &Peer) -> bool {
        let now = self.now();
        self.with_proposals(relay, |lane| {
            let reread = lane.cursor() > 0 && lane.reread.enter(now);
            if reread {
                lane.read = 0;
                lane.taken.clear();
            }
            reread
        })
    }
}
