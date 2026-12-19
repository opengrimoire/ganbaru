//! Checkpoints through relay grants against an in-process relay: an admin device uploads a
//! checkpoint under a fresh grant, the joiner reads it once by the grant alone, and a spent,
//! expired, or tampered grant, or one whose digest or size the relay does not match, yields an
//! error and never bytes.

use super::{Keyed, TestRelay, keyed_space, relay_database, start_relay};
use crate::client::MAX_EXCHANGE_BYTES;
use crate::relay::{
    ProposalRole, RelayCheckpoint, RelayError, RelayLimits, RelayProblem, RelaySession,
    UNMETERED_MAX_ASSET_BYTES, fetch_relay_checkpoint,
};
use crate::service::join::{
    AnchorEndpoints, AnchorJoinSteps, FetchFailure, JoinSteps, RelayGrantSource,
};
use crate::tests::block_on;
use ganbaru_collaboration::InvitationId;
use ganbaru_collaboration::{AnchorAddress, Join, JoinRecord, JoinStatus};
use ganbaru_sync_contracts::DeviceKeyPair;
use ganbaru_sync_network::dial::LoopbackPolicy;
use ganbaru_sync_network::protocol::relay::RELAY_CHECKPOINT_CHUNK_BYTES;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

/// Bytes that span several relay chunks and end in a short one.
fn checkpoint_bytes() -> Vec<u8> {
    (0..2 * RELAY_CHECKPOINT_CHUNK_BYTES + 17)
        .map(|index| (index % 251) as u8)
        .collect()
}

async fn upload(
    hub: &Keyed,
    relay: &TestRelay,
    bytes: &[u8],
) -> Result<RelayCheckpoint, RelayError> {
    let own_writers = hub.replica.writer.own_writers();
    let quarantined = BTreeSet::new();
    RelaySession {
        engine: &hub.replica.engine,
        pool: &hub.replica.pool,
        ctx: &hub.replica.ctx,
        own_device_id: &hub.replica.device_id,
        records: &hub.records,
        holder: hub.keys.as_ref(),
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
    .upload_checkpoint(&relay.target, bytes)
    .await
}

async fn fetch(relay: &TestRelay, grant: &RelayCheckpoint) -> Result<Vec<u8>, RelayError> {
    fetch_relay_checkpoint(&relay.target, LoopbackPolicy::Allow, grant).await
}

async fn checkpoint_rows(relay: &TestRelay) -> i64 {
    let pool = relay_database(relay).await;
    let rows = sqlx::query_scalar("SELECT COUNT(*) FROM relay_checkpoints")
        .fetch_one(&pool)
        .await
        .expect("count checkpoints");
    pool.close().await;
    rows
}

#[test]
fn a_granted_checkpoint_is_read_once_and_then_gone() {
    block_on(async {
        let relay = start_relay("checkpoint-grant-once").await;
        let (hub, _members) = keyed_space("checkpoint-grant-once", &[]).await;
        hub.claim(&relay).await;
        let bytes = checkpoint_bytes();
        let grant = upload(&hub, &relay, &bytes).await.expect("upload");
        assert_eq!(grant.size, bytes.len() as u64);
        // The grant survives its trip through the sealed message body.
        let device = DeviceKeyPair::generate()
            .expect("device key")
            .1
            .public_key();
        let carried = RelayCheckpoint::of_grant(&grant.grant(
            InvitationId::from_bytes([4; 16]),
            hub.replica.ctx.space,
            device,
        ));
        assert_eq!(carried, grant);
        assert!(!format!("{grant:?}").contains(&grant.secret.to_text()));
        assert_eq!(fetch(&relay, &carried).await.expect("fetch"), bytes);
        assert_eq!(checkpoint_rows(&relay).await, 0);
        // The grant is spent: a replay reads nothing.
        let replay = fetch(&relay, &carried).await.expect_err("replay");
        assert_eq!(replay.problem, RelayProblem::Refused);
        hub.close().await;
    });
}

#[test]
fn an_expired_grant_reads_nothing() {
    block_on(async {
        let relay = start_relay("checkpoint-grant-expired").await;
        let (hub, _members) = keyed_space("checkpoint-grant-expired", &[]).await;
        hub.claim(&relay).await;
        let grant = upload(&hub, &relay, &checkpoint_bytes())
            .await
            .expect("upload");
        let pool = relay_database(&relay).await;
        sqlx::query("UPDATE relay_checkpoints SET expires_at_ms = 1")
            .execute(&pool)
            .await
            .expect("expire the grant");
        pool.close().await;
        let error = fetch(&relay, &grant).await.expect_err("expired");
        assert_eq!(error.problem, RelayProblem::Refused);
        hub.close().await;
    });
}

#[test]
fn a_wrong_secret_digest_or_size_yields_no_bytes() {
    block_on(async {
        let relay = start_relay("checkpoint-grant-mismatch").await;
        let (hub, _members) = keyed_space("checkpoint-grant-mismatch", &[]).await;
        hub.claim(&relay).await;
        let bytes = checkpoint_bytes();

        // A guessed secret opens nothing and leaves the grant usable.
        let grant = upload(&hub, &relay, &bytes).await.expect("upload");
        let mut guessed = grant.clone();
        guessed.secret = ganbaru_sync_network::protocol::relay::RelayCheckpointSecret::generate()
            .expect("secret");
        assert!(fetch(&relay, &guessed).await.is_err());
        // A sealed message naming another digest refuses the bytes the relay serves.
        let mut other_digest = grant.clone();
        other_digest.digest[0] ^= 1;
        let error = fetch(&relay, &other_digest).await.expect_err("digest");
        assert_eq!(error.problem, RelayProblem::Refused);
        // That read spent the grant.
        assert!(fetch(&relay, &grant).await.is_err());

        // A sealed message naming another size is refused before any chunk is read.
        let grant = upload(&hub, &relay, &bytes).await.expect("upload");
        let mut other_size = grant.clone();
        other_size.size -= 1;
        assert!(fetch(&relay, &other_size).await.is_err());
        let mut oversized = grant.clone();
        oversized.size = u64::MAX;
        assert!(fetch(&relay, &oversized).await.is_err());

        // Chunks the relay altered after the upload do not match the sealed digest.
        let grant = upload(&hub, &relay, &bytes).await.expect("upload");
        let pool = relay_database(&relay).await;
        let altered = vec![0xa5; RELAY_CHECKPOINT_CHUNK_BYTES];
        sqlx::query(
            "UPDATE relay_checkpoint_chunks SET data = ? WHERE locator = ? AND chunk_index = 1",
        )
        .bind(altered.as_slice())
        .bind(grant.locator.as_bytes().as_slice())
        .execute(&pool)
        .await
        .expect("tamper a chunk");
        pool.close().await;
        let error = fetch(&relay, &grant).await.expect_err("tampered");
        assert_eq!(error.problem, RelayProblem::Refused);

        // An empty checkpoint is never offered.
        assert!(upload(&hub, &relay, &[]).await.is_err());
        hub.close().await;
    });
}

/// A dialer that reaches no anchor, so every direct checkpoint fetch fails.
struct NoAnchor;

impl crate::service::transport::SyncDialer for NoAnchor {
    fn coordinator<'a>(
        &'a self,
        _manager: &'a ganbaru_sync_network::pairing::PairingManager,
        _message: ganbaru_sync_network::protocol::ControlMessage,
    ) -> crate::service::transport::DialFuture<'a> {
        Box::pin(async { Err("no coordinator".to_string()) })
    }

    fn member<'a>(
        &'a self,
        _manager: &'a ganbaru_sync_network::pairing::PairingManager,
        _endpoints: &'a [String],
        _fingerprint: &'a str,
        _message: ganbaru_sync_network::protocol::ControlMessage,
    ) -> crate::service::transport::DialFuture<'a> {
        Box::pin(async { Err("the anchor is offline".to_string()) })
    }
}

struct NoEndpoints;

impl AnchorEndpoints for NoEndpoints {
    fn endpoints(&self, _device_id: &str) -> Vec<String> {
        Vec::new()
    }
}

#[test]
fn a_join_whose_anchor_is_offline_reads_its_grant_once_through_the_relay() {
    block_on(async {
        let relay = start_relay("checkpoint-grant-join").await;
        let (hub, _members) = keyed_space("checkpoint-grant-join", &[]).await;
        hub.claim(&relay).await;
        let bytes = checkpoint_bytes();
        let granted = upload(&hub, &relay, &bytes).await.expect("upload");
        let recipient =
            ganbaru_sync_contracts::EncryptionKeyPair::generate().expect("encryption key");
        let device_key = super::device_key(super::PHONE_DEVICE).public_key();
        let keys = crate::keys::SpaceKeys::new(
            super::device_key(super::PHONE_DEVICE),
            ganbaru_sync_contracts::EncryptionKeyPair::generate().expect("encryption key"),
        );
        let invited_anchor = AnchorAddress {
            device_id: super::HUB_DEVICE.to_string(),
            device_key: super::device_key(super::HUB_DEVICE).public_key(),
            tls_fingerprint: [23; 32],
            endpoints: vec!["192.168.1.20:4000".to_string()],
        };
        let manager = ganbaru_sync_network::pairing::PairingManager::default();
        let records = crate::records::RecordExchange::default();
        let directory = crate::tests::TestDirectory::new("checkpoint-grant-join-files");
        let files = directory.vault_files();
        let grant = Mutex::new(None);
        let changes = Mutex::default();
        let steps = AnchorJoinSteps {
            pool: &hub.replica.pool,
            engine: &hub.replica.engine,
            vault_id: crate::tests::VAULT_ID,
            device_id: super::PHONE_DEVICE,
            device_key: &device_key,
            recipient: &recipient,
            keys: &keys,
            manager: &manager,
            dialer: Arc::new(NoAnchor),
            invited_anchor: &invited_anchor,
            endpoints: &NoEndpoints,
            records: &records,
            files: &files,
            relay_grant: &grant,
            loopback: LoopbackPolicy::Allow,
            changes: &changes,
        };
        let record = JoinRecord {
            invitation: InvitationId::from_bytes([5; 16]),
            device: super::PHONE_DEVICE.to_string(),
            space: hub.replica.ctx.space,
            charter: [0x42; 32],
            scope: None,
            enroll_by_ms: i64::MAX,
            status: JoinStatus::Waiting,
        };
        let join = Join::resume(&record, super::PHONE_DEVICE, None).expect("join");

        // Without a grant the direct failure stands.
        assert!(matches!(
            steps.fetch(&join).await,
            Err(FetchFailure::Unreachable(_))
        ));
        // A grant whose digest the relay does not match spends it and stays transient.
        let mut wrong = granted.clone();
        wrong.digest[0] ^= 1;
        *grant.lock().expect("grant") = Some(RelayGrantSource {
            target: relay.target.clone(),
            checkpoint: wrong,
        });
        assert!(matches!(
            steps.fetch(&join).await,
            Err(FetchFailure::Unreachable(_))
        ));
        assert!(grant.lock().expect("grant").is_none());
        // A fresh grant reads the bytes once.
        let granted = upload(&hub, &relay, &bytes).await.expect("upload");
        *grant.lock().expect("grant") = Some(RelayGrantSource {
            target: relay.target.clone(),
            checkpoint: granted,
        });
        assert_eq!(steps.fetch(&join).await.expect("relay fetch"), bytes);
        assert!(grant.lock().expect("grant").is_none());
        assert!(steps.fetch(&join).await.is_err());
        hub.close().await;
    });
}
