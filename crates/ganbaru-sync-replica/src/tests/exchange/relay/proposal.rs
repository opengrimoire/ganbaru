//! Proposals over a relay's lane: a member's proposal reaches the anchor, is sequenced, and
//! settles once the record lane returns the entry; what does not open holds back nothing; a flood
//! crowds out neither another depositor nor the authorization lane; and the anchor's window and
//! the depositor's waits are bounded (security invariants 5, 7, 8, and 11).

use super::*;
use crate::records::{MAX_REREAD_WAIT, MIN_REREAD_WAIT, RECORD_WINDOW, RecordBudget, RecordLimits};
use crate::relay::{MAX_RELAYED_PROPOSAL_AGE_MS, relay_timely};
use crate::tests::exchange::flood::ManualClock;
use crate::tests::exchange::handover::{enroll_mobile, enroll_mobile_at};
use crate::tests::exchange::seeded_device;
use ganbaru_server::limits::SourceKey;
use ganbaru_server::store::ProposalDepositor;
use ganbaru_sync_contracts::mailbox::MAILBOX_CLOCK_TOLERANCE_MS;
use ganbaru_sync_contracts::relay::MAX_RELAY_PROPOSAL_BYTES;
use ganbaru_sync_contracts::{RelayProposalBody, RelayProposalRecord, SpaceId};
use ganbaru_sync_network::protocol::relay::{MAX_RELAY_PROPOSAL_PAGE, MAX_RELAY_PROPOSAL_POSITION};
use std::net::{IpAddr, Ipv4Addr};

const NO_LIMITS: (usize, u32) = (MAX_EXCHANGE_BYTES, UNMETERED_MAX_ASSET_BYTES);

/// Where a frame's record id starts: after the magic, the version, and the space id.
const ID_OFFSET: usize = ganbaru_sync_contracts::relay::RELAY_PROPOSAL_MAGIC.len() + 1 + 16;

impl Keyed {
    fn outbox(&self) -> Outbox {
        Outbox::load(&self.replica.directory.files().outbox_path()).expect("outbox")
    }

    fn queue(&self, proposal: &SignedProposal) {
        assert!(self.outbox().add(proposal.clone()).expect("queue"));
    }

    /// Runs a pass that deposits this device's waiting proposals, signed by an admin key when
    /// `admin`.
    async fn deposit(&self, relay: &TestRelay, admin: bool) -> RelayPass {
        let outbox = self.replica.directory.files().outbox_path();
        self.pass_with(relay, admin, NO_LIMITS, ProposalRole::Deposit(outbox))
            .await
            .expect("deposit pass")
    }

    /// Runs a pass that reads the lane as the anchor.
    async fn sequence_pass(&self, relay: &TestRelay) -> RelayPass {
        self.pass_with(relay, true, NO_LIMITS, ProposalRole::Sequence)
            .await
            .expect("sequence pass")
    }

    fn handle(&self, pass: &RelayPass) {
        for proposal in &pass.proposals {
            self.records
                .handled_proposal(&proposal.relay, proposal.position);
        }
    }

    /// The enrollment of [`seeded_device`] `seed`, signed now with the space's admin key, since
    /// a proposal travels for a bounded time by the system clock.
    async fn enrollment(&self, seed: u8) -> SignedProposal {
        let now = crate::now_ms().expect("clock");
        self.enrollment_at(seed, now).await
    }

    async fn enrollment_at(&self, seed: u8, created_at_ms: u64) -> SignedProposal {
        let space = self.replica.ctx.space;
        enroll_mobile_at(space, self.replica.charter().await, seed, created_at_ms)
    }

    async fn sealed(&self, proposal: &SignedProposal) -> Vec<u8> {
        let keys = self.relay_keys().await;
        let first = keys.key(1).expect("epoch 1 key");
        let body = RelayProposalBody::Proposal(Box::new(proposal.clone()));
        RelayProposalRecord::seal(first, first, &body)
            .expect("seal")
            .encode()
    }

    /// What [`RelaySession::seal_proposal`] gives on a session at `epoch`.
    async fn seals(&self, epoch: u32, proposal: &SignedProposal) -> bool {
        let own_writers = self.replica.writer.own_writers();
        let quarantined = BTreeSet::new();
        RelaySession {
            engine: &self.replica.engine,
            pool: &self.replica.pool,
            ctx: &self.replica.ctx,
            own_device_id: &self.replica.device_id,
            records: &self.records,
            holder: self.keys.as_ref(),
            admin: None,
            own_writers: &own_writers,
            quarantined: &quarantined,
            assets: None,
            proposals: ProposalRole::Idle,
            limits: RelayLimits {
                max_bytes: MAX_EXCHANGE_BYTES,
                max_asset_bytes: UNMETERED_MAX_ASSET_BYTES,
                loopback: LoopbackPolicy::Allow,
            },
        }
        .seal_proposal(&self.relay_keys().await, epoch, proposal)
        .await
        .expect("seal")
        .is_some()
    }
}

fn source(last: u8) -> ProposalDepositor {
    ProposalDepositor::Source(SourceKey::of(IpAddr::V4(Ipv4Addr::new(192, 0, 2, last))))
}

async fn put(
    relay: &TestRelay,
    space: SpaceId,
    depositor: ProposalDepositor,
    frames: &[Vec<u8>],
) -> bool {
    let records: Vec<_> = frames
        .iter()
        .map(|frame| {
            let record = RelayProposalRecord::decode(frame).expect("decode");
            (*record.header(), frame.clone())
        })
        .collect();
    relay
        .store
        .deposit_proposals(&space, 1, &depositor, &records)
        .await
        .is_ok()
}

/// Well-formed frames of distinct ids that do not open.
fn garbage(frame: &[u8], count: u16) -> Vec<Vec<u8>> {
    (0..count)
        .map(|index| {
            let mut copy = frame.to_vec();
            copy[ID_OFFSET..ID_OFFSET + 2].copy_from_slice(&index.to_be_bytes());
            copy
        })
        .collect()
}

async fn held(relay: &TestRelay) -> i64 {
    let pool = relay_database(relay).await;
    let count = sqlx::query_scalar("SELECT COUNT(*) FROM relay_proposals")
        .fetch_one(&pool)
        .await
        .expect("count proposals");
    pool.close().await;
    count
}

pub(super) async fn keyed_phone(relay: &TestRelay, label: &str) -> (Keyed, Keyed) {
    let (hub_device, members) = keyed_space(label, &[PHONE_DEVICE]).await;
    hub_device.claim(relay).await;
    let phone = members.into_iter().next().expect("phone");
    (hub_device, phone)
}

/// [`RecordExchange`] on a manual clock, with the proposal window `budget`.
fn clocked(budget: RecordBudget) -> (RecordExchange, ManualClock) {
    let clock = ManualClock::new();
    let limits = RecordLimits {
        proposals: budget,
        ..RecordLimits::default()
    };
    let records = RecordExchange::default()
        .with_limits(limits)
        .with_clock(clock.clock());
    (records, clock)
}

const WIDE: RecordBudget = RecordBudget {
    bytes: usize::MAX,
    envelopes: usize::MAX,
};

#[test]
fn a_members_proposal_is_sequenced_and_the_record_lane_settles_it() {
    block_on(async {
        let relay = start_relay("relay-proposal").await;
        let (mut hub_device, mut phone) = keyed_phone(&relay, "proposal").await;
        let proposal = hub_device.enrollment(64).await;
        phone.queue(&proposal);

        let sent = phone.deposit(&relay, false).await;
        assert_eq!((sent.problem, sent.deposited), (None, 1), "{sent:?}");
        assert_eq!(phone.outbox().pending(), vec![proposal.clone()]);
        // A second pass waits before it deposits the same proposal again.
        assert_eq!(phone.deposit(&relay, false).await.deposited, 0);

        let read = hub_device.sequence_pass(&relay).await;
        assert_eq!(read.problem, None, "{read:?}");
        let served: Vec<_> = read.proposals.iter().map(|one| &one.proposal).collect();
        assert_eq!(served, vec![&proposal]);
        sequence_here(&mut hub_device.replica, &read.proposals[0].proposal).await;
        hub_device.handle(&read);

        // Read and dropped once; the next pass carries the entry on the record lane.
        let next = hub_device.sequence_pass(&relay).await;
        assert!(next.proposals.is_empty());
        assert_eq!(held(&relay).await, 0);
        assert!(phone.deposit(&relay, false).await.records > 0);
        phone.replica.apply().await;
        assert_eq!(phone.view().await, hub_device.view().await);
        let mut outbox = phone.outbox();
        let mut conn = acquire(&phone.replica.pool).await;
        outbox
            .prune(&phone.replica.engine, &mut conn, &phone.replica.ctx)
            .await
            .expect("prune");
        drop(conn);
        assert!(phone.outbox().pending().is_empty());
        hub_device.close().await;
        phone.close().await;
    });
}

#[test]
fn a_pass_that_fails_after_the_lane_still_returns_what_it_read() {
    block_on(async {
        let relay = start_relay("relay-proposal-late-failure").await;
        let (hub_device, phone) = keyed_phone(&relay, "proposal-late-failure").await;
        let proposal = hub_device.enrollment(64).await;
        phone.queue(&proposal);
        assert_eq!(phone.deposit(&relay, false).await.deposited, 1);
        let pool = relay_database(&relay).await;
        sqlx::query(
            "CREATE TRIGGER refuse_records BEFORE INSERT ON relay_authorization \
             BEGIN SELECT RAISE(ABORT, 'refused'); END",
        )
        .execute(&pool)
        .await
        .expect("refuse authorization records");
        pool.close().await;

        let mut read = RelayPass::default();
        hub_device
            .pass_into(&relay, true, NO_LIMITS, ProposalRole::Sequence, &mut read)
            .await
            .expect_err("the step after the proposal lane fails");
        let served: Vec<_> = read.proposals.iter().map(|one| &one.proposal).collect();
        assert_eq!(served, vec![&proposal]);
        hub_device.close().await;
        phone.close().await;
    });
}

#[test]
fn a_proposal_too_old_for_the_relay_is_not_deposited() {
    block_on(async {
        let relay = start_relay("relay-proposal-old").await;
        let (hub_device, phone) = keyed_phone(&relay, "proposal-old").await;
        let age = u64::try_from(MAX_RELAYED_PROPOSAL_AGE_MS + 60_000).expect("an age");
        let signed = crate::now_ms().expect("clock") - age;
        let old = hub_device.enrollment_at(64, signed).await;
        phone.queue(&old);
        assert_eq!(phone.deposit(&relay, false).await.deposited, 0);
        hub_device.close().await;
        phone.close().await;
    });
}

#[test]
fn a_proposal_travels_for_the_bounded_age_and_from_a_bounded_lead() {
    let now = 100 * MAX_RELAYED_PROPOSAL_AGE_MS;
    let lead = MAILBOX_CLOCK_TOLERANCE_MS;
    assert!(relay_timely(now - MAX_RELAYED_PROPOSAL_AGE_MS, now));
    assert!(!relay_timely(now - MAX_RELAYED_PROPOSAL_AGE_MS - 1, now));
    assert!(relay_timely(now + lead, now));
    assert!(!relay_timely(now + lead + 1, now));
    assert!(!relay_timely(i64::MIN, now) && !relay_timely(i64::MAX, now));
}

#[test]
fn a_proposal_taken_but_not_handled_is_read_again() {
    block_on(async {
        let relay = start_relay("relay-proposal-again").await;
        let (hub_device, phone) = keyed_phone(&relay, "proposal-again").await;
        phone.queue(&hub_device.enrollment(64).await);
        phone.queue(&hub_device.enrollment(65).await);
        assert_eq!(phone.deposit(&relay, false).await.deposited, 2);

        let read = hub_device.sequence_pass(&relay).await;
        assert_eq!(read.proposals.len(), 2);
        // Only the second is handled, and the first is served again.
        hub_device
            .records
            .handled_proposal(&read.proposals[1].relay, read.proposals[1].position);
        let again = hub_device.sequence_pass(&relay).await;
        assert_eq!(again.proposals, read.proposals[..1]);
        hub_device.handle(&again);
        assert!(hub_device.sequence_pass(&relay).await.proposals.is_empty());
        assert_eq!(held(&relay).await, 0);
        hub_device.close().await;
        phone.close().await;
    });
}

#[test]
fn invariant_7_a_device_that_is_not_the_anchor_reads_nothing() {
    block_on(async {
        let relay = start_relay("relay-proposal-member").await;
        let (hub_device, phone) = keyed_phone(&relay, "proposal-member").await;
        phone.queue(&hub_device.enrollment(64).await);
        assert_eq!(phone.deposit(&relay, false).await.deposited, 1);
        // Even with an admin key the relay knows, and without one.
        for admin in [true, false] {
            let pass = phone
                .pass_with(&relay, admin, NO_LIMITS, ProposalRole::Sequence)
                .await
                .expect("pass");
            assert!(pass.proposals.is_empty());
        }
        assert_eq!(held(&relay).await, 1);
        // The anchor without its admin key neither.
        let pass = hub_device
            .pass_with(&relay, false, NO_LIMITS, ProposalRole::Sequence)
            .await
            .expect("pass");
        assert!(pass.proposals.is_empty());
        hub_device.close().await;
        phone.close().await;
    });
}

#[test]
fn invariant_11_malformed_proposals_are_dropped_and_hold_back_no_other() {
    block_on(async {
        let relay = start_relay("relay-proposal-malformed").await;
        let (hub_device, phone) = keyed_phone(&relay, "proposal-malformed").await;
        let space = hub_device.replica.ctx.space;
        let honest = hub_device.enrollment(64).await;
        let frame = hub_device.sealed(&honest).await;

        // A flipped tag, another id, a truncated ciphertext, and a proposal for another space
        // under this space's header.
        let mut tag = frame.clone();
        *tag.last_mut().expect("a tag") ^= 1;
        let renamed = garbage(&frame, 1);
        let mut short = frame.clone();
        short.truncate(frame.len() - 1);
        short[ID_OFFSET] ^= 1;
        let mut foreign = hub_device
            .sealed(&enroll_mobile(
                SpaceId::from_bytes([9; 16]),
                hub_device.replica.charter().await,
                65,
            ))
            .await;
        foreign[ID_OFFSET - 16..ID_OFFSET].copy_from_slice(space.as_bytes());
        for (last, bad) in [tag, renamed[0].clone(), short, foreign].iter().enumerate() {
            let last = u8::try_from(last).expect("few");
            assert!(put(&relay, space, source(last), std::slice::from_ref(bad)).await);
        }
        // Bytes the relay itself made up, in place of the first.
        let pool = relay_database(&relay).await;
        sqlx::query("UPDATE relay_proposals SET record = x'00' WHERE position = 1")
            .execute(&pool)
            .await
            .expect("alter a record");
        pool.close().await;
        phone.queue(&honest);
        assert_eq!(phone.deposit(&relay, false).await.deposited, 1);

        let read = hub_device.sequence_pass(&relay).await;
        assert_eq!(read.problem, Some(RelayProblem::RecordRefused));
        assert!(
            !read.more,
            "what does not open starts no pass, and leaves on the next one"
        );
        assert_eq!(read.proposals.len(), 1, "{read:?}");
        assert_eq!(read.proposals[0].proposal, honest);
        hub_device.handle(&read);
        let next = hub_device.sequence_pass(&relay).await;
        assert_eq!((next.problem, next.proposals.len()), (None, 0));
        assert_eq!(held(&relay).await, 0);
        hub_device.close().await;
        phone.close().await;
    });
}

#[test]
fn invariant_11_a_flood_crowds_out_neither_an_admin_nor_the_record_lane() {
    block_on(async {
        let relay = start_relay("relay-proposal-flood").await;
        let (mut hub_device, mut phone) = keyed_phone(&relay, "proposal-flood").await;
        let space = hub_device.replica.ctx.space;
        let honest = hub_device.enrollment(64).await;
        let frames = garbage(&hub_device.sealed(&honest).await, 64);
        let mut stored = 0;
        for last in 0..16 {
            stored += i64::from(put(&relay, space, source(last), &frames).await) * 64;
        }
        assert_eq!((stored, held(&relay).await), (256, 256));

        // Unattributed, the proposal waits at its depositor and is reported; with an admin key
        // it has a share of its own.
        phone.queue(&honest);
        let refused = phone.deposit(&relay, false).await;
        assert_eq!(refused.deposited, 0);
        assert_eq!(refused.problem, Some(RelayProblem::Refused));
        assert_eq!(phone.outbox().pending(), vec![honest.clone()]);
        phone.records = RecordExchange::default();
        assert_eq!(phone.deposit(&relay, true).await.deposited, 1);

        let (records, clock) = clocked(RecordLimits::default().proposals);
        hub_device.records = records;
        // The first window takes the flood, whose drop makes room again, and the attacker refills
        // it behind the admin's proposal, which the second window reads first.
        let flood = hub_device.sequence_pass(&relay).await;
        assert!(flood.proposals.is_empty());
        hub_device.sequence_pass(&relay).await;
        assert_eq!(held(&relay).await, 1);
        for last in 0..4 {
            assert!(put(&relay, space, source(last), &frames).await);
        }
        clock.advance(RECORD_WINDOW);
        let read = hub_device.sequence_pass(&relay).await;
        assert_eq!(read.proposals.len(), 1);
        assert_eq!(read.proposals[0].proposal, honest);
        sequence_here(&mut hub_device.replica, &honest).await;
        hub_device.handle(&read);

        // With the lane still full, the entry reaches the member.
        for last in 4..8 {
            put(&relay, space, source(last), &frames).await;
        }
        hub_device.sequence_pass(&relay).await;
        assert!(phone.pass(&relay).await.records > 0);
        phone.replica.apply().await;
        let invitee = seeded_device(64);
        let view = phone.view().await;
        assert!(view.devices.iter().any(|one| one.device_id == invitee));
        assert_eq!(view, hub_device.view().await);
        hub_device.close().await;
        phone.close().await;
    });
}

#[test]
fn invariant_11_the_window_bounds_proposals_and_counts_rereads() {
    block_on(async {
        let relay = start_relay("relay-proposal-window").await;
        let (mut hub_device, phone) = keyed_phone(&relay, "proposal-window").await;
        for seed in 64..69 {
            phone.queue(&hub_device.enrollment(seed).await);
        }
        assert_eq!(phone.deposit(&relay, false).await.deposited, 5);
        let (records, clock) = clocked(RecordBudget {
            bytes: usize::MAX,
            envelopes: 3,
        });
        hub_device.records = records;

        let first = hub_device.sequence_pass(&relay).await;
        assert_eq!(first.proposals.len(), 3);
        // Nothing was handled, so the next pass would read the same three again.
        assert!(hub_device.sequence_pass(&relay).await.proposals.is_empty());
        let (after, handled) = hub_device
            .records
            .proposal_cursor(&first.proposals[0].relay);
        assert!(after < first.proposals[0].position && handled.is_empty());
        assert_eq!(
            hub_device.records.proposal_wait(&first.proposals[0].relay),
            None,
            "a spent window does not wait for news"
        );
        clock.advance(RECORD_WINDOW);
        let again = hub_device.sequence_pass(&relay).await;
        assert_eq!(again.proposals, first.proposals);
        // A spent window still drops what was handled.
        hub_device.handle(&again);
        assert!(hub_device.sequence_pass(&relay).await.proposals.is_empty());
        assert_eq!(held(&relay).await, 2);
        clock.advance(RECORD_WINDOW);
        let rest = hub_device.sequence_pass(&relay).await;
        assert_eq!(rest.proposals.len(), 2);
        hub_device.close().await;
        phone.close().await;
    });
}

#[test]
fn invariant_11_the_window_bounds_bytes_and_passes_no_smaller_proposal_ahead() {
    let relay = (SpaceId::from_bytes([1; 16]), "relay".to_string());
    let (records, clock) = clocked(RecordBudget {
        bytes: 100,
        envelopes: 10,
    });
    assert!(records.take_proposal(&relay, 1, 60));
    assert!(!records.take_proposal(&relay, 2, 60));
    assert!(!records.take_proposal(&relay, 3, 1));
    assert!(!records.takes_proposals(&relay));
    assert_eq!(records.proposal_cursor(&relay), (0, Vec::new()));
    clock.advance(RECORD_WINDOW);
    assert!(records.takes_proposals(&relay));
    // The first proposal of a window always fits, or it would hold back the lane forever.
    assert!(records.take_proposal(&relay, 2, 1000));
    assert!(!records.take_proposal(&relay, 3, 1));
    // Another relay has its own window.
    let other = (relay.0, "other".to_string());
    assert!(records.take_proposal(&other, 1, 60));
}

#[test]
fn the_default_window_takes_a_full_page_and_the_largest_proposal() {
    let budget = RecordLimits::default().proposals;
    assert_eq!(budget.envelopes, MAX_RELAY_PROPOSAL_PAGE);
    assert!(budget.bytes >= 2 * MAX_RELAY_PROPOSAL_BYTES);
}

#[test]
fn a_relay_that_restarts_its_positions_is_read_over_once_per_wait() {
    block_on(async {
        let relay = start_relay("relay-proposal-restart").await;
        let (mut hub_device, phone) = keyed_phone(&relay, "proposal-restart").await;
        let (records, clock) = clocked(WIDE);
        hub_device.records = records;
        phone.queue(&hub_device.enrollment(64).await);
        assert_eq!(phone.deposit(&relay, false).await.deposited, 1);
        let read = hub_device.sequence_pass(&relay).await;
        let peer = read.proposals[0].relay.clone();
        hub_device.handle(&read);
        // This device read further than the lane reaches, as after the relay restored a copy.
        assert!(hub_device.records.take_proposal(&peer, 100, 1));
        hub_device.records.handled_proposal(&peer, 100);
        hub_device.sequence_pass(&relay).await;
        let space = hub_device.replica.ctx.space;
        let frame = hub_device.sealed(&hub_device.enrollment(65).await).await;
        assert!(put(&relay, space, source(1), std::slice::from_ref(&frame)).await);

        let reset = hub_device.sequence_pass(&relay).await;
        assert!(reset.proposals.is_empty() && reset.more);
        let found = hub_device.sequence_pass(&relay).await;
        assert_eq!(found.proposals.len(), 1);

        // A relay that only claims to hold more does not make this device read it over and over.
        assert!(hub_device.records.take_proposal(&peer, 200, 1));
        hub_device.records.handled_proposal(&peer, 200);
        hub_device
            .records
            .handled_proposal(&peer, found.proposals[0].position);
        hub_device.sequence_pass(&relay).await;
        assert!(put(&relay, space, source(1), &[frame]).await);
        let waits = hub_device.sequence_pass(&relay).await;
        assert!(waits.proposals.is_empty() && !waits.more);
        clock.advance(MIN_REREAD_WAIT);
        assert!(hub_device.sequence_pass(&relay).await.more);
        assert_eq!(hub_device.sequence_pass(&relay).await.proposals.len(), 1);
        hub_device.close().await;
        phone.close().await;
    });
}

#[test]
fn a_waiting_proposal_is_deposited_again_after_longer_waits_and_at_once_at_a_new_epoch() {
    let relay = (SpaceId::from_bytes([1; 16]), "relay".to_string());
    let (records, clock) = clocked(WIDE);
    let pending: Vec<[u8; 32]> = (0..3).map(|index| [index; 32]).collect();
    let due = |epoch| records.due_proposals(&relay, epoch, &pending, 2);
    assert_eq!(due(1), BTreeSet::from([pending[0], pending[1]]));
    records.deposited_proposal(&relay, 1, pending[0]);
    records.deposited_proposal(&relay, 1, pending[1]);
    assert_eq!(due(1), BTreeSet::from([pending[2]]));
    records.deposited_proposal(&relay, 1, pending[2]);
    assert!(due(1).is_empty());
    assert_eq!(due(2).len(), 2, "a new epoch empties the lane");
    clock.advance(MIN_REREAD_WAIT);
    records.deposited_proposal(&relay, 1, pending[0]);
    clock.advance(MIN_REREAD_WAIT);
    assert!(!due(1).contains(&pending[0]));
    clock.advance(MIN_REREAD_WAIT);
    assert!(due(1).contains(&pending[0]));
    // A settled proposal is forgotten.
    assert!(records.due_proposals(&relay, 1, &[], 2).is_empty());
    assert_eq!(due(1).len(), 2);
    clock.advance(MAX_REREAD_WAIT);
    assert_eq!(due(1).len(), 2);
}

#[test]
fn a_pass_deposits_a_bounded_number_and_later_passes_the_rest() {
    block_on(async {
        let relay = start_relay("relay-proposal-many").await;
        let (hub_device, phone) = keyed_phone(&relay, "proposal-many").await;
        for seed in 64..104 {
            phone.queue(&hub_device.enrollment(seed).await);
        }
        assert_eq!(phone.deposit(&relay, true).await.deposited, 32);
        assert_eq!(phone.deposit(&relay, true).await.deposited, 8);
        assert_eq!(phone.deposit(&relay, true).await.deposited, 0);
        hub_device.close().await;
        phone.close().await;
    });
}

#[test]
fn an_admin_key_the_relay_does_not_know_deposits_unattributed() {
    block_on(async {
        let relay = start_relay("relay-proposal-unknown-admin").await;
        let (hub_device, phone) = keyed_phone(&relay, "proposal-unknown-admin").await;
        phone.queue(&hub_device.enrollment(64).await);
        let pool = relay_database(&relay).await;
        let other = AdminKeyPair::generate().expect("admin key").1.public_key();
        sqlx::query("UPDATE relay_spaces SET admin_keys = ?")
            .bind(other.as_bytes().as_slice())
            .execute(&pool)
            .await
            .expect("forget the admin keys");
        pool.close().await;
        // Keeping the relay's admin set fails without a key it holds, after the deposit.
        let outbox = phone.replica.directory.files().outbox_path();
        let error = phone
            .pass_with(&relay, true, NO_LIMITS, ProposalRole::Deposit(outbox))
            .await
            .expect_err("the relay refuses the admin set");
        assert_eq!(error.problem, RelayProblem::AdminRefused);
        assert_eq!(held(&relay).await, 1);
        hub_device.close().await;
        phone.close().await;
    });
}

#[test]
fn invariant_8_a_proposal_is_sealed_only_by_a_live_device_at_the_logs_epoch() {
    block_on(async {
        let (mut hub_device, members) =
            keyed_space("proposal-seal", &[PHONE_DEVICE, TABLET_DEVICE]).await;
        let mut members = members.into_iter();
        let mut phone = members.next().expect("phone");
        let mut tablet = members.next().expect("tablet");
        let proposal = hub_device.enrollment(64).await;
        assert!(phone.seals(1, &proposal).await);
        assert!(!phone.seals(2, &proposal).await);
        assert!(
            !hub_device.seals(1, &proposal).await,
            "the anchor sequences"
        );

        // A removal no key epoch followed yet: neither the removed device nor another seals.
        let removal = super::authorization::unsealed_removal(&hub_device, TABLET_DEVICE).await;
        hub_device.replica.hold_records(&removal).await;
        hub_device.replica.apply().await;
        phone.replica.hold_records(&removal).await;
        phone.replica.apply().await;
        assert!(phone.view().await.pending_removal.is_some());
        assert!(!phone.seals(1, &proposal).await);

        // At the new epoch the phone seals again, and a session at the old epoch does not.
        let mut conn = acquire(&hub_device.replica.pool).await;
        authority::complete_rotation(
            &hub_device.replica.engine,
            &mut conn,
            &hub_device.replica.ctx,
            &mut hub_device.replica.writer.local(),
            NOW_MS,
        )
        .await
        .expect("seal the key epoch")
        .expect("the anchor seals it");
        drop(conn);
        commit_sequenced(&mut hub_device.replica).await;
        let (transport, _changes) = hub(&hub_device.replica);
        done(
            phone
                .replica
                .exchange(&transport, &ids(PHONE_DEVICE))
                .await
                .expect("link"),
        );
        drop(transport);
        phone.replica.apply().await;
        assert!(phone.seals(2, &proposal).await);
        assert!(!phone.seals(1, &proposal).await);

        // The tablet learns of its removal from the records alone and seals nothing.
        let envelopes = hub_device
            .replica
            .own_records(hub_device.replica.writer.id())
            .await
            .1;
        tablet.replica.hold_records(&removal).await;
        tablet.replica.hold_records(&envelopes).await;
        tablet.replica.apply().await;
        assert!(!tablet.seals(1, &proposal).await);
        hub_device.close().await;
        phone.close().await;
        tablet.close().await;
    });
}

#[test]
fn a_removed_device_seals_no_proposal_at_an_epoch_its_key_still_opens() {
    block_on(async {
        let (mut hub_device, members) = keyed_space("proposal-removed", &[PHONE_DEVICE]).await;
        let proposal = hub_device.enrollment(64).await;
        // The anchor removed a device whose id this session carries, and rotated: the key of the
        // new epoch is at hand, and only the log refuses.
        remove_and_rotate(&mut hub_device, PHONE_DEVICE).await;
        hub_device.replica.device_id = PHONE_DEVICE.to_string();
        assert!(!hub_device.seals(2, &proposal).await);
        hub_device.close().await;
        for member in members {
            member.close().await;
        }
    });
}

#[test]
fn a_position_from_before_the_cursor_is_not_taken_twice() {
    let relay = (SpaceId::from_bytes([1; 16]), "relay".to_string());
    let (records, _clock) = clocked(WIDE);
    assert!(records.take_proposal(&relay, 5, 1));
    records.handled_proposal(&relay, 5);
    records.handled_proposal(&relay, MAX_RELAY_PROPOSAL_POSITION);
    assert_eq!(records.proposal_cursor(&relay), (5, vec![5]));
    records.start_proposal_read(&relay, &[5]);
    assert_eq!(records.proposal_cursor(&relay), (5, Vec::new()));
}
