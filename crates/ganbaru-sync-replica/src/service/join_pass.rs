//! The join pass: once per sync pass, drives every join this device accepted through
//! [`advance`] over [`LinkSteps`], and ends the joins the person asked to leave.
//!
//! A join resumes from its stored record and the invitation in the inbox, which names the
//! anchor that serves the checkpoint and the relay a grant points at. Checkpoint grants arrive
//! as opened mailbox messages the service was handed, and live here in memory, one per join,
//! never persisted: a restart loses them, and the inviter grants again when the acceptance is
//! resent. A join whose invitation left the inbox waits,
//! and lapses once its record expires. A failing join is reported and never fails the pass.

use super::host::SyncHost;
use super::join::{AnchorEndpoints, JoinProgress, LinkSteps, RelayGrantSource, advance, leave};
use super::{RELAY_LOOPBACK, Session, blocking};
use crate::keys::SpaceKeys;
use crate::peers::book::{PeerBook, PeerEndpoints};
use crate::records::RecordExchange;
use crate::relay::{RelayCheckpoint, RelayTarget};
use ganbaru_collaboration::{
    AnchorAddress, CollaborationRecords, InvitationId, Join, JoinRecord, JoinStatus,
    read_checkpoint_grant,
};
use ganbaru_handoff::pairing::PairingManager;
use ganbaru_sync::SpaceKeyHolder;
use ganbaru_sync_contracts::DevicePublicKey;
use ganbaru_sync_contracts::mailbox::MailboxMessage;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

impl AnchorEndpoints for PeerEndpoints {
    fn endpoints(&self, device_id: &str) -> Vec<String> {
        PeerEndpoints::endpoints(self, device_id)
    }
}

/// The in-memory state of this device's joins.
#[derive(Default)]
pub(super) struct Joins {
    /// The checkpoint grant each join holds, spent by its first relay fetch.
    grants: BTreeMap<InvitationId, Mutex<Option<RelayGrantSource>>>,
}

impl Joins {
    /// Advances every open join this device drives, after ending the ones in `leaving`, and
    /// returns what each join reached.
    pub(super) async fn drive<H: SyncHost>(
        &mut self,
        session: &Session<'_, H>,
        manager: &PairingManager,
        records: &RecordExchange,
        leaving: &BTreeSet<InvitationId>,
        delivered: Vec<MailboxMessage>,
    ) -> Result<Vec<(InvitationId, Result<JoinProgress, String>)>, String> {
        let device_id = manager.device_id()?;
        let stored = super::join::load_records(&session.pool).await?;
        let open: Vec<_> = stored
            .joins
            .values()
            .filter(|record| {
                record.device == device_id && !matches!(record.status, JoinStatus::Ended(_))
            })
            .filter_map(|record| {
                let received = stored.inbox.get(&record.invitation)?;
                Some((
                    record.clone(),
                    received.invitation.invitation.anchor.clone(),
                ))
            })
            .collect();
        self.grants.retain(|invitation, _| {
            open.iter()
                .any(|(record, _)| record.invitation == *invitation)
        });
        if open.is_empty() {
            return Ok(Vec::new());
        }
        let keys = session.keys.clone();
        let vault_id = session.files.vault_id.clone();
        let space_keys =
            Arc::new(blocking(move || SpaceKeys::load(keys.as_ref(), &vault_id)).await?);
        let path = session.files.peers_path();
        let endpoints = blocking(move || {
            Ok(PeerBook::load(&path)
                .map(|book| book.endpoints().clone())
                .unwrap_or_default())
        })
        .await?;
        let device_key = space_keys.device_key().public_key();
        let now_ms = crate::now_ms()
            .ok()
            .and_then(|now| i64::try_from(now).ok())
            .unwrap_or(i64::MAX);
        for message in &delivered {
            self.receive_grant(message, &stored, &open, &device_key, now_ms);
        }
        let dialer = session.host.dialer();
        let mut progress = Vec::with_capacity(open.len());
        for (record, invited_anchor) in open {
            let outcome = {
                let grant = self.grants.entry(record.invitation).or_default();
                let steps = LinkSteps {
                    pool: &session.pool,
                    engine: &session.engine,
                    vault_id: &session.files.vault_id,
                    device_id: &device_id,
                    device_key: &device_key,
                    recipient: space_keys.encryption(),
                    manager,
                    dialer: dialer.clone(),
                    invited_anchor: &invited_anchor,
                    endpoints: &endpoints,
                    records,
                    relay_grant: grant,
                    loopback: RELAY_LOOPBACK,
                };
                drive_one(&steps, &record, &device_id, leaving).await
            };
            if !matches!(outcome, Ok(JoinProgress::Waiting)) {
                self.grants.remove(&record.invitation);
            }
            progress.push((record.invitation, outcome));
        }
        Ok(progress)
    }
}

impl Joins {
    /// Holds the checkpoint grant `message` carries for one of the `open` joins, when the
    /// invitation's inviter sent it for this device and the invitation names a relay. Any
    /// other message is dropped: a grant never names its own relay, so a sender cannot point
    /// the joiner at a server the signed invitation does not name.
    fn receive_grant(
        &mut self,
        message: &MailboxMessage,
        stored: &CollaborationRecords,
        open: &[(JoinRecord, AnchorAddress)],
        device_key: &DevicePublicKey,
        now_ms: i64,
    ) {
        for (record, _) in open {
            let Some(received) = stored.inbox.get(&record.invitation) else {
                continue;
            };
            let invitation = &received.invitation.invitation;
            let Ok(grant) = read_checkpoint_grant(message, invitation, device_key, now_ms) else {
                continue;
            };
            let Some(target) = invitation.relay.as_ref().and_then(RelayTarget::of_server) else {
                return;
            };
            self.grants.insert(
                record.invitation,
                Mutex::new(Some(RelayGrantSource {
                    target,
                    checkpoint: RelayCheckpoint::of_grant(&grant),
                })),
            );
            return;
        }
    }
}

async fn drive_one(
    steps: &LinkSteps<'_>,
    record: &JoinRecord,
    device_id: &str,
    leaving: &BTreeSet<InvitationId>,
) -> Result<JoinProgress, String> {
    use super::join::JoinSteps;
    let held = steps.log_anchor(record.space).await?;
    let Some(mut join) = Join::resume(record, device_id, held.as_ref()) else {
        return Err("the join belongs to another device".to_string());
    };
    if leaving.contains(&record.invitation) {
        leave(&mut join, steps).await?;
        return Ok(JoinProgress::Ended);
    }
    advance(&mut join, steps).await
}
