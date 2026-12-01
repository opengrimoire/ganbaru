//! Credentials below the current epoch over TLS: the one request they may send, sessions and
//! waits a rotation finds open, and an admin's revocation.

use super::super::authorization::lane_record;
use super::super::head::{head_id, lane_head};
use super::super::proposal::lane_proposal;
use super::{
    Client, Relay, access, admin, chunk, issue_token, record, refusal, space_id, start_relay,
    start_relay_on, unix_time_ms, wait_for_records, writer_id,
};
use crate::server::ConnectionLimits;
use crate::store::{EpochPolicy, RetentionPolicy};
use crate::tests::{TempDir, open_store};
use ganbaru_handoff::protocol::relay::{
    RELAY_AUTHORIZATION_PUSH_DOMAIN, RELAY_HEAD_PUT_DOMAIN, RELAY_PROPOSAL_PULL_DOMAIN,
    RelayAdminProof, RelayRefusalCode, RelayRequest, RelayResponse, encode_relay_asset,
    encode_relay_bytes,
};
use ganbaru_handoff::protocol::{MAX_CONTROL_BYTES, read_frame, write_frame};
use ganbaru_sync_contracts::{AdminKeyPair, RelayAccessKeyPair, SpaceId};
use std::time::Duration;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// A relay with a claimed space whose admin is `owner`, holding one record of epoch 1.
struct Setup {
    relay: Relay,
    space: SpaceId,
    owner: AdminKeyPair,
    first: RelayAccessKeyPair,
    second: RelayAccessKeyPair,
}

impl Setup {
    async fn new() -> Self {
        Self::on(start_relay(ConnectionLimits::default()).await).await
    }

    async fn on(relay: Relay) -> Self {
        let (space, owner) = (space_id(1), admin());
        let setup = Self {
            first: access(&space, 1),
            second: access(&space, 2),
            relay,
            space,
            owner,
        };
        let token = issue_token(&setup.relay).await;
        let mut client = Client::connect(&setup.relay).await;
        client.hello(space).await;
        client
            .claim(space, &token, &setup.first, &setup.owner)
            .await;
        setup
    }

    async fn session(&self, epoch: u32) -> Client {
        let mut client = Client::connect(&self.relay).await;
        client.hello(self.space).await;
        let key = if epoch == 1 {
            &self.first
        } else {
            &self.second
        };
        assert!(matches!(
            client.auth(self.space, epoch, key).await,
            RelayResponse::Authenticated { .. }
        ));
        client
    }

    async fn refused_auth(&self, epoch: u32, key: &RelayAccessKeyPair) -> Option<RelayRefusalCode> {
        let mut client = Client::connect(&self.relay).await;
        client.hello(self.space).await;
        refusal(&client.auth(self.space, epoch, key).await)
    }

    async fn rotate(&self) {
        let mut client = self.session(1).await;
        assert_eq!(
            client.register(self.space, 2, &self.second).await,
            RelayResponse::EpochRegistered { epoch: 2 }
        );
    }

    /// Stores one thing in every lane of the space at epoch 2.
    async fn fill_lanes(&self) {
        let space = self.space;
        let mut client = self.session(2).await;
        client.push(&record(space, writer_id(1), 1, 2, 1, 40)).await;
        let asset = chunk(space, [5; 32], 2, 0, 1, 3);
        client
            .send(&RelayRequest::AssetPut {
                chunk: encode_relay_bytes(&asset),
            })
            .await;
        for request in self.writes(&client) {
            let answer = client.send(&request).await;
            assert_eq!(refusal(&answer), None, "{request:?}");
        }
    }

    fn proof(&self, domain: &[u8], payload: &[u8]) -> RelayAdminProof {
        RelayAdminProof {
            signer: encode_relay_bytes(self.owner.public_key().as_bytes()),
            signature: encode_relay_bytes(&self.owner.sign(domain, payload)),
        }
    }

    /// Writes of every lane and every checkpoint step, sealed under epoch 2 and signed by an
    /// admin key, as a removed admin whose key is still registered sends them.
    fn writes(&self, client: &Client) -> Vec<RelayRequest> {
        let space = self.space;
        let entry = vec![lane_record(space, 1, 2, 1)];
        let pushed = self.proof(
            RELAY_AUTHORIZATION_PUSH_DOMAIN,
            &client.binding(space).authorization_push_payload(&entry),
        );
        let head = lane_head(space, 1, 2, 1);
        vec![
            RelayRequest::Push {
                records: vec![encode_relay_bytes(&record(
                    space,
                    writer_id(2),
                    1,
                    2,
                    1,
                    40,
                ))],
            },
            RelayRequest::AuthorizationPush {
                signer: pushed.signer,
                signature: pushed.signature,
                records: vec![encode_relay_bytes(&entry[0])],
            },
            RelayRequest::ProposalDeposit {
                proof: None,
                records: vec![encode_relay_bytes(&lane_proposal(space, 1, 2, 1))],
            },
            RelayRequest::HeadPut {
                proof: self.proof(
                    RELAY_HEAD_PUT_DOMAIN,
                    &client.binding(space).head_put_payload(&head),
                ),
                record: encode_relay_bytes(&head),
            },
            RelayRequest::CheckpointOffer {
                locator: encode_relay_bytes(&[1; 32]),
                secret_digest: encode_relay_bytes(&[2; 32]),
                size: 3,
                digest: encode_relay_bytes(&[3; 32]),
            },
        ]
    }

    /// Every other request of an authenticated session that reads, lists, probes, or deletes.
    fn reads(&self, client: &Client) -> Vec<RelayRequest> {
        let asset = encode_relay_asset(&[5; 32]);
        let pulled = client.binding(self.space).proposal_pull_payload(0, &[1]);
        vec![
            RelayRequest::State,
            RelayRequest::Pull { have: Vec::new() },
            wait_for_records(),
            RelayRequest::AuthorizationPull { after: 0 },
            RelayRequest::ProposalPull {
                proof: self.proof(RELAY_PROPOSAL_PULL_DOMAIN, &pulled),
                after: 0,
                handled: vec![1],
            },
            RelayRequest::HeadGet {
                id: encode_relay_bytes(head_id(1).as_bytes()),
            },
            RelayRequest::AssetQuery {
                assets: vec![asset.clone()],
            },
            RelayRequest::AssetGet { asset, index: 0 },
            RelayRequest::AssetPut {
                chunk: encode_relay_bytes(&chunk(self.space, [6; 32], 2, 0, 1, 3)),
            },
            RelayRequest::CheckpointPut {
                locator: encode_relay_bytes(&[1; 32]),
                offset: 0,
                data: "AAEC".to_string(),
            },
        ]
    }

    /// Asserts that `client`, whose epoch is over, is refused everything but the next entry.
    async fn assert_cut(&self, client: &mut Client) {
        for request in self.reads(client).into_iter().chain(self.writes(client)) {
            assert_eq!(
                refusal(&client.send(&request).await),
                Some(RelayRefusalCode::StaleEpoch),
                "{request:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_session_a_rotation_finds_open_reads_and_writes_no_lane_after_it() {
    let setup = Setup::new().await;
    let mut open = setup.session(1).await;
    setup.rotate().await;
    setup.fill_lanes().await;
    setup.assert_cut(&mut open).await;
    let mut fresh = setup.session(1).await;
    setup.assert_cut(&mut fresh).await;
    // Nothing the refused requests named was stored or dropped.
    let mut current = setup.session(2).await;
    for request in setup.reads(&current).into_iter().take(3) {
        assert_eq!(refusal(&current.send(&request).await), None);
    }
    let RelayResponse::State { writers, .. } = current.send(&RelayRequest::State).await else {
        panic!("expected state");
    };
    assert_eq!(writers.len(), 2);
}

#[tokio::test]
async fn records_pushed_before_the_rotation_are_cut_with_it() {
    let setup = Setup::new().await;
    let mut member = setup.session(1).await;
    member
        .push(&record(setup.space, writer_id(1), 1, 1, 1, 40))
        .await;
    setup.rotate().await;
    let mut removed = setup.session(1).await;
    assert_eq!(
        refusal(&removed.send(&RelayRequest::Pull { have: Vec::new() }).await),
        Some(RelayRefusalCode::StaleEpoch)
    );
}

#[tokio::test]
async fn an_open_wait_of_an_ended_epoch_says_only_that_something_changed() {
    let setup = Setup::new().await;
    let mut waiting = setup.session(1).await;
    write_frame(&mut waiting.stream, &wait_for_records())
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    setup.rotate().await;
    let answer: RelayResponse = read_frame(&mut waiting.stream, MAX_CONTROL_BYTES)
        .await
        .unwrap();
    assert_eq!(answer, RelayResponse::Waited { ready: true });
    setup.assert_cut(&mut waiting).await;
}

#[tokio::test]
async fn a_wait_that_is_woken_reads_nothing_once_its_window_closed_or_its_keys_were_replaced() {
    let setup = Setup::new().await;
    setup.rotate().await;
    let mut waiting = setup.session(2).await;
    write_frame(&mut waiting.stream, &wait_for_records())
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    let mut anchor = Client::connect(&setup.relay).await;
    anchor.hello(setup.space).await;
    let applied = anchor
        .revoke(setup.space, &setup.owner, 2, 2, &setup.second, 1)
        .await;
    assert_eq!(applied, RelayResponse::AdminApplied { counter: 2 });
    let answer: RelayResponse = tokio::time::timeout(
        Duration::from_secs(5),
        read_frame(&mut waiting.stream, MAX_CONTROL_BYTES),
    )
    .await
    .expect("the repair ends the wait")
    .unwrap();
    assert_eq!(answer, RelayResponse::Waited { ready: true });
    assert_eq!(
        refusal(&waiting.send(&RelayRequest::State).await),
        Some(RelayRefusalCode::Authentication)
    );
}

#[tokio::test]
async fn a_credential_catching_up_reads_the_next_entry_alone_and_repeats_only_its_own_registration()
{
    let setup = Setup::new().await;
    setup.rotate().await;
    let third = access(&setup.space, 3);
    let mut current = setup.session(2).await;
    assert_eq!(
        current.register(setup.space, 3, &third).await,
        RelayResponse::EpochRegistered { epoch: 3 }
    );
    let mut removed = Client::connect(&setup.relay).await;
    removed.hello(setup.space).await;
    // It is told of its next epoch, never of how many followed.
    assert_eq!(
        removed.auth(setup.space, 1, &setup.first).await,
        RelayResponse::Authenticated {
            epoch: 1,
            current_epoch: 2,
            stale: true
        }
    );
    let RelayResponse::Epochs {
        current_epoch,
        entries,
        more,
    } = removed.send(&RelayRequest::Epochs { after: 0 }).await
    else {
        panic!("expected epochs");
    };
    assert_eq!((current_epoch, entries.len(), more), (2, 1, false));
    assert_eq!(entries[0].entry, encode_relay_bytes(b"entry 2"));
    assert_eq!(
        refusal(&removed.register(setup.space, 2, &third).await),
        Some(RelayRefusalCode::StaleEpoch)
    );
}

#[tokio::test]
async fn an_admins_revocation_ends_open_sessions_and_refuses_the_old_credential() {
    let setup = Setup::new().await;
    setup.rotate().await;
    let mut removed = setup.session(1).await;
    let mut anchor = Client::connect(&setup.relay).await;
    anchor.hello(setup.space).await;
    // A revocation by a key that is not an admin's, or signed for another revocation, changes
    // nothing.
    let stranger = admin();
    assert_eq!(
        refusal(
            &anchor
                .revoke(setup.space, &stranger, 2, 2, &setup.second, 1)
                .await
        ),
        Some(RelayRefusalCode::AdminSignature)
    );
    setup.session(1).await;
    let mut anchor = Client::connect(&setup.relay).await;
    anchor.hello(setup.space).await;
    assert_eq!(
        anchor
            .revoke(setup.space, &setup.owner, 2, 2, &setup.second, 1)
            .await,
        RelayResponse::AdminApplied { counter: 2 }
    );
    assert_eq!(
        refusal(&removed.send(&RelayRequest::Epochs { after: 0 }).await),
        Some(RelayRefusalCode::Authentication)
    );
    assert_eq!(
        setup.refused_auth(1, &setup.first).await,
        Some(RelayRefusalCode::StaleEpoch)
    );
    assert!(setup.refused_auth(2, &setup.second).await.is_none());
}

#[tokio::test]
async fn a_revocation_signature_covers_the_revoked_epoch_and_the_connection() {
    let setup = Setup::new().await;
    setup.rotate().await;
    let mut anchor = Client::connect(&setup.relay).await;
    anchor.hello(setup.space).await;
    let mut other = Client::connect(&setup.relay).await;
    other.hello(setup.space).await;
    let altered = |request: RelayRequest, planted: bool, through: u32| match request {
        RelayRequest::Admin {
            action:
                super::RelayAdminAction::RelayEpochRepair {
                    epoch,
                    access_key,
                    entry,
                    ..
                },
            counter,
            signer,
            signature,
        } => RelayRequest::Admin {
            action: super::RelayAdminAction::RelayEpochRepair {
                epoch,
                access_key,
                entry: if planted {
                    Some(encode_relay_bytes(b"planted"))
                } else {
                    entry
                },
                revoked_through: through,
            },
            counter,
            signer,
            signature,
        },
        request => request,
    };
    let signed = anchor.revocation(setup.space, &setup.owner, 2, 2, &setup.second, 1);
    assert_eq!(
        refusal(&other.send(&signed).await),
        Some(RelayRefusalCode::AdminSignature)
    );
    for (planted, through) in [(true, 1), (false, 0)] {
        let mut anchor = Client::connect(&setup.relay).await;
        anchor.hello(setup.space).await;
        let signed = anchor.revocation(setup.space, &setup.owner, 2, 2, &setup.second, 1);
        assert_eq!(
            refusal(&anchor.send(&altered(signed, planted, through)).await),
            Some(RelayRefusalCode::AdminSignature),
            "{planted} {through}"
        );
    }
    setup.session(1).await;
}

#[tokio::test]
async fn an_ended_window_refuses_the_credential_and_the_session_it_finds_open() {
    let dir = TempDir::new();
    let store = open_store(&dir, RetentionPolicy::default())
        .await
        .with_epoch_policy(EpochPolicy {
            catch_up_window: DAY,
        });
    let setup = Setup::on(start_relay_on(dir, store, ConnectionLimits::default()).await).await;
    setup.rotate().await;
    let mut removed = setup.session(1).await;
    let later = unix_time_ms() + i64::try_from((2 * DAY).as_millis()).unwrap();
    setup.relay.store.sweep(later).await.unwrap();
    assert_eq!(
        refusal(&removed.send(&RelayRequest::Epochs { after: 0 }).await),
        Some(RelayRefusalCode::StaleEpoch)
    );
    assert_eq!(
        setup.refused_auth(1, &setup.first).await,
        Some(RelayRefusalCode::StaleEpoch)
    );
}
