//! The join pass: once per sync pass, purges the spaces whose join ended, drives every join
//! this device accepted through [`advance`] over [`AnchorJoinSteps`], and ends the joins the person
//! asked to leave.
//!
//! A join resumes from its stored record and the invitation in the inbox, which names the
//! anchor that serves the checkpoint and the relay a grant points at. Checkpoint grants arrive
//! as opened mailbox messages the service was handed, and live here in memory, one per join,
//! never persisted: a restart loses them and the locators a join spent, and the inviter grants
//! again when the acceptance is resent. A join whose invitation left the inbox waits, and
//! lapses once its record expires. A failing join is reported and never fails the pass.
//!
//! A space whose join ended stays held until its purge succeeds: a purge the engine refuses,
//! or one a crash interrupted after the ended record was saved, runs again every pass.

use super::host::SyncHost;
use super::join::{
    AnchorEndpoints, AnchorJoinSteps, JoinProgress, RelayGrantSource, advance, leave,
    purge_held_space,
};
use super::{RELAY_LOOPBACK, Session, blocking};
use crate::keys::SpaceKeys;
use crate::peers::book::{PeerBook, PeerEndpoints};
use crate::records::RecordExchange;
use crate::relay::{RelayCheckpoint, RelayTarget};
use ganbaru_collaboration::{
    AnchorAddress, CHECKPOINT_GRANT_FIELD_BYTES, CollaborationRecords, InvitationId, Join,
    JoinRecord, JoinStatus, read_checkpoint_grant,
};
use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync::{DomainChanges, PurgeRefusal, SpaceKeyHolder};
use ganbaru_sync_contracts::mailbox::MailboxMessage;
use ganbaru_sync_contracts::{DevicePublicKey, SpaceId};
use ganbaru_sync_network::pairing::PairingManager;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, Mutex};

impl AnchorEndpoints for PeerEndpoints {
    fn endpoints(&self, device_id: &str) -> Vec<String> {
        PeerEndpoints::endpoints(self, device_id)
    }
}

/// Locators of spent or replaced grants one join remembers, so none is accepted again.
const MAX_SEEN_LOCATORS: usize = 16;

/// The in-memory state of this device's joins.
#[derive(Default)]
pub(super) struct Joins {
    /// The checkpoint grant each join holds, spent by its first relay fetch.
    grants: BTreeMap<InvitationId, Mutex<Option<RelayGrantSource>>>,
    /// The grants each join accepted, so a grant is never accepted twice and only a newer one
    /// replaces the held one.
    seen: BTreeMap<InvitationId, SeenGrants>,
}

/// The grants one join accepted: their locators, bounded, and the newest creation time.
#[derive(Default)]
struct SeenGrants {
    locators: VecDeque<[u8; CHECKPOINT_GRANT_FIELD_BYTES]>,
    newest_ms: Option<i64>,
}

impl SeenGrants {
    /// Accepts a grant created at `created_at_ms` with `locator` when it is newer than every
    /// grant accepted before and its locator was never accepted.
    fn accept(&mut self, locator: [u8; CHECKPOINT_GRANT_FIELD_BYTES], created_at_ms: i64) -> bool {
        if self.locators.contains(&locator)
            || self.newest_ms.is_some_and(|newest| created_at_ms <= newest)
        {
            return false;
        }
        if self.locators.len() >= MAX_SEEN_LOCATORS {
            self.locators.pop_front();
        }
        self.locators.push_back(locator);
        self.newest_ms = Some(created_at_ms);
        true
    }
}

/// What one join pass reached.
#[derive(Default)]
pub(super) struct JoinPassReport {
    /// What each open join reached.
    pub progress: Vec<(InvitationId, Result<JoinProgress, String>)>,
    /// The inviters of the open joins, whose checkpoint grants the service keeps.
    pub inviters: BTreeSet<PersonPublicKey>,
    /// The purge of each held space whose join ended: why the engine refused it, `None` once
    /// it went through, or why it failed.
    pub purges: Vec<(SpaceId, Result<Option<PurgeRefusal>, String>)>,
    /// Whether the pass changed a join record or purged the space of an ended join, which the
    /// invitation list shows.
    pub changed: bool,
}

impl Joins {
    /// Purges every held space whose join ended, then advances every open join this device
    /// drives, after ending the ones in `leaving`, and returns what each reached.
    pub(super) async fn drive<H: SyncHost>(
        &mut self,
        session: &Session<'_, H>,
        manager: &PairingManager,
        records: &RecordExchange,
        leaving: &BTreeSet<InvitationId>,
        delivered: Vec<MailboxMessage>,
    ) -> Result<JoinPassReport, String> {
        let device_id = manager.device_id()?;
        let stored = super::join::load_records(&session.pool).await?;
        let mut report = JoinPassReport {
            purges: purge_ended(session, &stored, &device_id).await?,
            ..JoinPassReport::default()
        };
        report.changed = report
            .purges
            .iter()
            .any(|(_, outcome)| matches!(outcome, Ok(None)));
        let kept = super::resends::kept_invitations(&session.pool).await?;
        // A space a request of the person's enrollment rows certifies this device in counts as
        // held: the device fetches the checkpoint of the person's joined space once the anchor
        // sequences its enrollment.
        let held: BTreeSet<SpaceId> = {
            let mut conn = session
                .pool
                .acquire()
                .await
                .map_err(|error| format!("acquire sync connection: {error}"))?;
            let mut held: BTreeSet<SpaceId> =
                ganbaru_sync::local::space_contexts(&mut conn, &session.files.vault_id)
                    .await
                    .map_err(|error| format!("read sync spaces: {error}"))?
                    .into_iter()
                    .map(|ctx| ctx.space)
                    .collect();
            drop(conn);
            held.extend(super::space_pass::certified_spaces(&session.pool, &device_id).await?);
            held
        };
        let open: Vec<_> = stored
            .joins
            .values()
            .filter_map(|record| driven(record, &device_id, &kept, &held))
            .filter_map(|record| {
                let received = stored.inbox.get(&record.invitation)?;
                Some((record, received.invitation.invitation.anchor.clone()))
            })
            .collect();
        report.inviters = open
            .iter()
            .filter_map(|(record, _)| stored.inbox.get(&record.invitation))
            .map(|received| received.invitation.invitation.inviter())
            .collect();
        let is_open = |invitation: &InvitationId| {
            open.iter()
                .any(|(record, _)| record.invitation == *invitation)
        };
        self.grants.retain(|invitation, _| is_open(invitation));
        self.seen.retain(|invitation, _| is_open(invitation));
        if open.is_empty() {
            return Ok(report);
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
        for (record, invited_anchor) in open {
            let changes = Mutex::new(DomainChanges::default());
            let outcome = {
                let grant = self.grants.entry(record.invitation).or_default();
                let steps = AnchorJoinSteps {
                    pool: &session.pool,
                    engine: &session.engine,
                    vault_id: &session.files.vault_id,
                    device_id: &device_id,
                    device_key: &device_key,
                    recipient: space_keys.encryption(),
                    keys: &space_keys,
                    manager,
                    dialer: dialer.clone(),
                    invited_anchor: &invited_anchor,
                    endpoints: &endpoints,
                    records,
                    files: &session.files,
                    relay_grant: grant,
                    loopback: RELAY_LOOPBACK,
                    changes: &changes,
                };
                drive_one(&steps, &record, &device_id, leaving).await
            };
            // Reported also when the join failed later in the pass: what it committed stays.
            let changes = changes
                .into_inner()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            session.report_changes(changes).await;
            if !matches!(outcome, Ok(JoinProgress::Waiting)) {
                self.grants.remove(&record.invitation);
            }
            report.progress.push((record.invitation, outcome));
        }
        // A failed read reports a change, which only costs a list refresh.
        report.changed |= super::join::load_records(&session.pool)
            .await
            .map_or(true, |records| records.joins != stored.joins);
        Ok(report)
    }
}

/// Purges each space whose join on `device_id` ended, see [`super::join::EndedSpaces`], that this device
/// still holds as a sync space or as installation files, so a purge an earlier pass could not
/// finish, or a crash interrupted after the record was saved, runs again.
async fn purge_ended<H: SyncHost>(
    session: &Session<'_, H>,
    stored: &CollaborationRecords,
    device_id: &str,
) -> Result<Vec<(SpaceId, Result<Option<PurgeRefusal>, String>)>, String> {
    let ended = super::join::ended_spaces(
        stored,
        &session.pool,
        &session.engine,
        &session.files.vault_id,
        device_id,
    )
    .await?
    .all();
    if ended.is_empty() {
        return Ok(Vec::new());
    }
    let held: BTreeSet<SpaceId> = {
        let mut conn = super::acquire(&session.pool).await?;
        ganbaru_sync::local::space_contexts(&mut conn, &session.files.vault_id)
            .await
            .map_err(|error| format!("read sync spaces: {error}"))?
            .into_iter()
            .map(|ctx| ctx.space)
            .collect()
    };
    let files = session.files.clone();
    let stored_files: BTreeSet<SpaceId> = blocking(move || files.stored_spaces())
        .await?
        .into_iter()
        .collect();
    let mut purges = Vec::new();
    let mut changes = DomainChanges::default();
    for space in ended {
        if !held.contains(&space) && !stored_files.contains(&space) {
            continue;
        }
        let outcome = purge_held_space(
            &session.pool,
            &session.engine,
            &session.files,
            device_id,
            space,
            &mut changes,
        )
        .await
        .map(Result::err);
        purges.push((space, outcome));
    }
    session.report_changes(changes).await;
    sweep_orphaned_files(session, stored).await?;
    Ok(purges)
}

/// Removes the installation files of every space this device keeps files for but no longer
/// records, which a purge a crash interrupted between a child space's engine purge and the
/// removal of its files leaves behind, since the rerun walks only the spaces still recorded.
/// A directory that keeps a founding charter or a carried bundle, or whose space an open join
/// names, is still in use and stays.
async fn sweep_orphaned_files<H: SyncHost>(
    session: &Session<'_, H>,
    stored: &CollaborationRecords,
) -> Result<(), String> {
    let recorded: BTreeSet<SpaceId> = {
        let mut conn = super::acquire(&session.pool).await?;
        let rows: Vec<Vec<u8>> = sqlx::query_scalar("SELECT space_id FROM sync_spaces")
            .fetch_all(&mut *conn)
            .await
            .map_err(|error| format!("read sync spaces: {error}"))?;
        rows.iter()
            .map(|row| {
                SpaceId::from_slice(row).ok_or_else(|| "a sync space id is malformed".to_string())
            })
            .collect::<Result<_, _>>()?
    };
    let joining: BTreeSet<SpaceId> = stored
        .joins
        .values()
        .filter(|record| !matches!(record.status, JoinStatus::Ended(_)))
        .map(|record| record.space)
        .collect();
    let files = session.files.clone();
    let personal = SpaceId::personal(&files.vault_id);
    blocking(move || {
        for space in files.stored_spaces()? {
            if space == personal || recorded.contains(&space) || joining.contains(&space) {
                continue;
            }
            let space_files = files.space(&space);
            if space_files.founding_path().exists() || space_files.carry_path().exists() {
                continue;
            }
            super::join::remove_space_files(&space_files)?;
        }
        Ok(())
    })
    .await
}

impl Joins {
    /// Holds the checkpoint grant `message` carries for one of the `open` joins, when the
    /// invitation's inviter sent it for this device and the invitation names a relay, and the
    /// grant is newer than every grant the join accepted before and its locator is unspent.
    /// Any other message is dropped: a grant never names its own relay, so a sender cannot
    /// point the joiner at a server the signed invitation does not name.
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
            let seen = self.seen.entry(record.invitation).or_default();
            if !seen.accept(grant.locator, message.created_at_ms) {
                return;
            }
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

/// The open join `record` as this device drives it, or `None` when another device of the
/// person drives it. Two devices of the person may accept one invitation before their records
/// sync, and the merged record then names only one of them while the inviter enrolled the
/// first acceptance it received. So a device drives a join the record names, one it keeps its
/// own acceptance of, and one of a space it holds or a request of the person's enrollment rows
/// certifies it in; only an enrolled device can ever fetch the checkpoint, and the other one
/// waits until it lapses.
fn driven(
    record: &JoinRecord,
    device_id: &str,
    kept: &BTreeSet<InvitationId>,
    held: &BTreeSet<SpaceId>,
) -> Option<JoinRecord> {
    if matches!(record.status, JoinStatus::Ended(_)) {
        return None;
    }
    (record.device == device_id
        || kept.contains(&record.invitation)
        || held.contains(&record.space))
    .then(|| JoinRecord {
        device: device_id.to_owned(),
        ..record.clone()
    })
}

async fn drive_one(
    steps: &AnchorJoinSteps<'_>,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_join_accepts_only_a_newer_grant_whose_locator_it_never_spent() {
        let mut seen = SeenGrants::default();
        assert!(seen.accept([1; CHECKPOINT_GRANT_FIELD_BYTES], 10));
        assert!(!seen.accept([1; CHECKPOINT_GRANT_FIELD_BYTES], 20));
        assert!(!seen.accept([2; CHECKPOINT_GRANT_FIELD_BYTES], 10));
        assert!(!seen.accept([2; CHECKPOINT_GRANT_FIELD_BYTES], 5));
        assert!(seen.accept([2; CHECKPOINT_GRANT_FIELD_BYTES], 11));
        // The oldest spent locators give way once the bound is reached.
        for (index, created_at_ms) in (3..).zip(12..12 + i64::try_from(MAX_SEEN_LOCATORS).unwrap())
        {
            assert!(seen.accept([index; CHECKPOINT_GRANT_FIELD_BYTES], created_at_ms));
        }
        assert_eq!(seen.locators.len(), MAX_SEEN_LOCATORS);
        assert!(!seen.locators.contains(&[1; CHECKPOINT_GRANT_FIELD_BYTES]));
    }

    #[test]
    fn a_device_drives_a_join_it_accepted_or_holds_even_when_a_sibling_is_named() {
        let space = SpaceId::personal("shared-stand-in");
        let record = JoinRecord {
            invitation: InvitationId::generate().unwrap(),
            device: "guest-laptop".to_string(),
            space,
            charter: [0x42; 32],
            scope: None,
            enroll_by_ms: 10_000,
            status: JoinStatus::Waiting,
        };
        let no_kept = BTreeSet::new();
        let no_held = BTreeSet::new();
        let kept = BTreeSet::from([record.invitation]);
        let held = BTreeSet::from([space]);
        // The named device drives it as stored.
        assert_eq!(
            driven(&record, "guest-laptop", &no_kept, &no_held),
            Some(record.clone())
        );
        // A sibling drives it only with its own acceptance or the held space, as itself.
        assert_eq!(driven(&record, "guest-desktop", &no_kept, &no_held), None);
        for (kept, held) in [(&kept, &no_held), (&no_kept, &held)] {
            let own = driven(&record, "guest-desktop", kept, held).unwrap();
            assert_eq!(own.device, "guest-desktop");
            assert_eq!(own.invitation, record.invitation);
        }
        // An ended join is driven by nobody.
        let ended = JoinRecord {
            status: JoinStatus::Ended(ganbaru_collaboration::JoinEnd::Lapsed),
            ..record
        };
        assert_eq!(driven(&ended, "guest-laptop", &kept, &held), None);
    }
}
