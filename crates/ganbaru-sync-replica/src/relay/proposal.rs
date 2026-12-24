//! The proposal lane of a relay pass. A device that does not anchor the space deposits the
//! proposals its outbox holds, and the anchor reads them, sequences them with the checks a direct
//! proposal gets, and drops them from the lane. A proposal gains no authority by arriving here,
//! and only the selected chain settles an outbox entry.
//!
//! The anchor drops a proposal whatever its answer was, so none stays to fill the lane: a
//! depositor whose proposal still waits deposits it again, each time after a longer wait, until
//! [`MAX_RELAYED_PROPOSAL_AGE_MS`]. A copy already deposited may still be sequenced until then,
//! whatever its depositor's outbox did with it since. The lane also carries the requests of a
//! joining device for a signed head, which the anchor answers as [`super::head`] describes and
//! drops alike.

use super::authorization::seal_key;
use super::{Connection, RelayError, RelayPass, RelayProblem, RelaySession, acquire, unexpected};
use crate::now_ms;
use crate::outbox::Outbox;
use crate::records::Peer;
use ganbaru_sync::RelayKeys;
use ganbaru_sync_contracts::mailbox::{
    MAILBOX_CLOCK_TOLERANCE_MS, MAX_MAILBOX_MESSAGE_LIFETIME_MS,
};
use ganbaru_sync_contracts::relay::MAX_RELAY_PROPOSAL_BYTES;
use ganbaru_sync_contracts::{
    AdminKeyPair, Digest32, RelayProposalBody, RelayProposalRecord, SignedHeadRequest,
    SignedProposal, SpaceId, SpaceKey,
};
use ganbaru_sync_network::protocol::relay::{
    MAX_RELAY_PROPOSAL_POSITION, RELAY_PROPOSAL_DEPOSIT_DOMAIN, RELAY_PROPOSAL_PULL_DOMAIN,
    RelayAdminProof, RelayProposalPage, RelayRefusalCode, RelayRequest, RelayResponse,
    decode_relay_bytes, encode_relay_bytes,
};
use sqlx::Connection as _;
use std::path::{Path, PathBuf};

/// Proposals one pass deposits. The rest wait for a later pass.
const MAX_DEPOSITS: usize = 32;

/// How long after its signed time a proposal may still travel over the relay. An anchor that
/// refused it, or never read it, answers nothing, so age alone ends the wait. The bound is the
/// one an acceptance in a relay mailbox has, since both carry a person's signed decision to a
/// desktop that may be off for a week.
pub const MAX_RELAYED_PROPOSAL_AGE_MS: i64 = MAX_MAILBOX_MESSAGE_LIFETIME_MS;

/// How far ahead of the anchor's clock a relayed proposal's signed time may be.
const RELAYED_PROPOSAL_LEAD_MS: i64 = MAILBOX_CLOCK_TOLERANCE_MS;

/// Whether a proposal signed at `created_at_ms` may travel over the relay at `now_ms`.
pub fn relay_timely(created_at_ms: i64, now_ms: i64) -> bool {
    created_at_ms <= now_ms.saturating_add(RELAYED_PROPOSAL_LEAD_MS)
        && now_ms.saturating_sub(created_at_ms) <= MAX_RELAYED_PROPOSAL_AGE_MS
}

/// What a pass does with the proposal lane.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ProposalRole {
    /// Nothing.
    #[default]
    Idle,
    /// Deposits the waiting proposals of the outbox at the path, unless this device anchors the
    /// space.
    Deposit(PathBuf),
    /// Reads the lane to sequence it, if this device anchors the space.
    Sequence,
}

/// A proposal the relay served, not yet checked against the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelayedProposal {
    /// The space and the relay, as the record exchange names them.
    pub relay: (SpaceId, String),
    /// Where the proposal arrived in the lane.
    pub position: u64,
    pub proposal: SignedProposal,
}

impl RelaySession<'_> {
    /// Runs the proposal lane's part of a pass, on a connection authenticated at `epoch`.
    pub(super) async fn move_proposals(
        &self,
        connection: &mut Connection,
        keys: &RelayKeys,
        epoch: u32,
        relay: &Peer,
        pass: &mut RelayPass,
    ) -> Result<(), RelayError> {
        match &self.proposals {
            ProposalRole::Idle => Ok(()),
            ProposalRole::Deposit(outbox) => {
                self.deposit_proposals(connection, (keys, epoch), relay, outbox, pass)
                    .await
            }
            ProposalRole::Sequence => {
                self.pull_proposals(connection, (keys, epoch), relay, pass)
                    .await
            }
        }
    }

    async fn deposit_proposals(
        &self,
        connection: &mut Connection,
        (keys, epoch): (&RelayKeys, u32),
        relay: &Peer,
        outbox: &Path,
        pass: &mut RelayPass,
    ) -> Result<(), RelayError> {
        let path = outbox.to_path_buf();
        let now = i64::try_from(now_ms()?).map_err(|_| "the clock is out of range".to_string())?;
        let mut pending = tokio::task::spawn_blocking(move || Outbox::load(&path))
            .await
            .map_err(|error| format!("read the proposal outbox: {error}"))??
            .pending();
        pending.retain(|proposal| relay_timely(proposal.proposal.created_at_ms, now));
        let hashes: Vec<Digest32> = pending.iter().map(SignedProposal::hash).collect();
        let due = self
            .records
            .due_proposals(relay, epoch, &hashes, MAX_DEPOSITS);
        let mut admin = self.admin;
        for proposal in pending {
            let hash = proposal.hash();
            if !due.contains(&hash) {
                continue;
            }
            let Some(sealed) = self.seal_proposal(keys, epoch, &proposal).await? else {
                return Ok(());
            };
            // The next deposit of the proposal waits whatever the relay answers.
            self.records.deposited_proposal(relay, epoch, hash);
            let frame = match sealed {
                Ok(frame) => frame,
                Err(error) => {
                    pass.note(
                        RelayProblem::Refused,
                        format!("a proposal waits for a direct connection: {error}"),
                    );
                    continue;
                }
            };
            let mut answer = deposit(connection, admin, &frame).await?;
            if admin.is_some() && answer == Some(RelayRefusalCode::AdminSignature) {
                // The relay does not know this admin key yet, so the deposit goes unattributed.
                admin = None;
                answer = deposit(connection, None, &frame).await?;
            }
            match answer {
                None => pass.deposited += 1,
                Some(RelayRefusalCode::StaleEpoch) => {
                    pass.more = true;
                    return Ok(());
                }
                Some(RelayRefusalCode::ProposalsFull) => {
                    pass.note(
                        RelayProblem::Refused,
                        "the relay's proposal lane is full".to_string(),
                    );
                    return Ok(());
                }
                Some(code) => {
                    pass.note(
                        RelayProblem::of_refusal(code),
                        "the relay refused a proposal".to_string(),
                    );
                    return Ok(());
                }
            }
        }
        Ok(())
    }

    /// Seals `proposal`, `None` while this device seals nothing for the space: it anchors it, the
    /// log removed it, or [`seal_key`] gives no key. One transaction reads all of it. The inner
    /// error is a proposal too large for the lane.
    pub(crate) async fn seal_proposal(
        &self,
        keys: &RelayKeys,
        epoch: u32,
        proposal: &SignedProposal,
    ) -> Result<Option<Result<Vec<u8>, String>>, RelayError> {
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
        let Some(view) = view else {
            return Ok(None);
        };
        let live = view.devices.iter().any(|device| {
            device.device_id == self.own_device_id && device.removed_revision.is_none()
        });
        if !live || view.anchor_device_id == self.own_device_id {
            return Ok(None);
        }
        let (Some(key), Some(first)) = (seal_key(keys, &view, epoch), keys.key(1)) else {
            return Ok(None);
        };
        let body = RelayProposalBody::Proposal(Box::new(proposal.clone()));
        Ok(Some(
            RelayProposalRecord::seal(key, first, &body)
                .map(|record| record.encode())
                .map_err(|error| error.to_string()),
        ))
    }

    /// Drops what this device handled from the lane and reads what follows, within the window
    /// this device grants the relay. The window counts proposals the relay sends again, and
    /// while it is spent only the handled positions are sent.
    async fn pull_proposals(
        &self,
        connection: &mut Connection,
        (keys, epoch): (&RelayKeys, u32),
        relay: &Peer,
        pass: &mut RelayPass,
    ) -> Result<(), RelayError> {
        let Some(admin) = self.admin else {
            return Ok(());
        };
        let view = self.view().await?;
        let (Some(key), Some(first)) = (seal_key(keys, &view, epoch), keys.key(1)) else {
            return Ok(());
        };
        if view.anchor_device_id != self.own_device_id {
            return Ok(());
        }
        let open = self.records.takes_proposals(relay);
        let (cursor, handled) = self.records.proposal_cursor(relay);
        if !open && handled.is_empty() {
            return Ok(());
        }
        let after = if open {
            cursor
        } else {
            MAX_RELAY_PROPOSAL_POSITION
        };
        let payload = connection.binding().proposal_pull_payload(after, &handled);
        let request = RelayRequest::ProposalPull {
            proof: proof(admin, RELAY_PROPOSAL_PULL_DOMAIN, &payload),
            after,
            handled: handled.clone(),
        };
        let page = match connection.request(&request).await? {
            RelayResponse::Proposals { page } => page,
            RelayResponse::Refused {
                code: RelayRefusalCode::StaleEpoch,
                ..
            } => {
                pass.more = true;
                return Ok(());
            }
            // An admin whose key the relay knows adds this one on its next pass.
            RelayResponse::Refused {
                code: RelayRefusalCode::AdminSignature,
                ..
            } => return Ok(()),
            other => return Err(unexpected("Proposals", &other)),
        };
        if !open {
            self.records.drop_proposals(relay, &handled);
            return Ok(());
        }
        self.records.start_proposal_read(relay, &handled);
        let held = u64::try_from(page.proposals.len()).unwrap_or(u64::MAX);
        if !page.more && page.count > held && self.records.reread_proposals(relay) {
            // A relay that restarts its positions, as a restored server may, holds proposals
            // before the cursor.
            pass.more = true;
            return Ok(());
        }
        let mut requests = Vec::new();
        let all = self.open_proposals(&page, (key, first), relay, &mut requests, pass);
        pass.more |= page.more && all;
        self.answer_heads(connection, (keys, epoch), admin, &requests, pass)
            .await
    }

    /// Opens the proposals of `page` the window takes, adding them to `pass` and the head
    /// requests among them to `requests`. A head request, and a frame that does not open, counts
    /// as handled, so it holds back no other, and asks for no further pass: anyone with the
    /// lane's credential can deposit it, and a later pass drops it. Returns whether it took the
    /// whole page, which holds at least one.
    fn open_proposals(
        &self,
        page: &RelayProposalPage,
        (key, first): (&SpaceKey, &SpaceKey),
        relay: &Peer,
        requests: &mut Vec<SignedHeadRequest>,
        pass: &mut RelayPass,
    ) -> bool {
        let (cursor, _) = self.records.proposal_cursor(relay);
        for entry in &page.proposals {
            if entry.position <= cursor {
                pass.note(
                    RelayProblem::NoProgress,
                    "the relay sent a proposal from before the asked position".to_string(),
                );
                return false;
            }
            // The encoded length bounds what the record decodes to.
            if !self
                .records
                .take_proposal(relay, entry.position, entry.record.len())
            {
                return false;
            }
            let opened =
                decode_relay_bytes("relay proposal", &entry.record, MAX_RELAY_PROPOSAL_BYTES)
                    .and_then(|bytes| {
                        RelayProposalRecord::decode(&bytes).map_err(|error| error.to_string())
                    })
                    .and_then(|record| {
                        if record.header().space == self.ctx.space {
                            record.open(key, first).map_err(|error| error.to_string())
                        } else {
                            Err("it belongs to another space".to_string())
                        }
                    });
            match opened {
                Ok(RelayProposalBody::Proposal(proposal)) => {
                    pass.proposals.push(RelayedProposal {
                        relay: relay.clone(),
                        position: entry.position,
                        proposal: *proposal,
                    });
                }
                Ok(RelayProposalBody::HeadRequest(request)) => {
                    self.records.handled_proposal(relay, entry.position);
                    requests.push(request);
                }
                Err(error) => {
                    self.records.handled_proposal(relay, entry.position);
                    pass.note(
                        RelayProblem::RecordRefused,
                        format!("this device refused a relay proposal: {error}"),
                    );
                }
            }
        }
        !page.proposals.is_empty()
    }
}

pub(super) fn proof(admin: &AdminKeyPair, domain: &[u8], payload: &[u8]) -> RelayAdminProof {
    RelayAdminProof {
        signer: encode_relay_bytes(admin.public_key().as_bytes()),
        signature: encode_relay_bytes(&admin.sign(domain, payload)),
    }
}

/// Deposits one proposal, signed when `admin` is given. Returns the relay's refusal, if any.
pub(super) async fn deposit(
    connection: &mut Connection,
    admin: Option<&AdminKeyPair>,
    frame: &[u8],
) -> Result<Option<RelayRefusalCode>, RelayError> {
    let payload = connection.binding().proposal_deposit_payload(&[frame]);
    let request = RelayRequest::ProposalDeposit {
        proof: admin.map(|admin| proof(admin, RELAY_PROPOSAL_DEPOSIT_DOMAIN, &payload)),
        records: vec![encode_relay_bytes(frame)],
    };
    match connection.request(&request).await? {
        RelayResponse::ProposalsStored => Ok(None),
        RelayResponse::Refused { code, .. } if code != RelayRefusalCode::Version => Ok(Some(code)),
        other => Err(unexpected("ProposalsStored", &other)),
    }
}
