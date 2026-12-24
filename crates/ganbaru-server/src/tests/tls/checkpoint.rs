//! Checkpoint grants over TLS: an authenticated space session offers and puts a checkpoint, a
//! fresh connection opens it with its fetch secret before any space authentication and reads
//! it once, a wrong secret closes the connection, and reader connections serve nothing else.

use super::{Client, issue_token, refusal, start_relay};
use crate::server::ConnectionLimits;
use crate::tests::{access, admin, space_id};
use ganbaru_sync_network::protocol::relay::{
    RELAY_CHECKPOINT_CHUNK_BYTES, RELAY_PROTOCOL_VERSION, RelayCheckpointLocator,
    RelayCheckpointSecret, RelayRefusalCode, RelayRequest, RelayResponse, decode_relay_bytes,
    encode_relay_bytes,
};
use sha2::{Digest, Sha256};
use std::time::Duration;
use tokio::io::AsyncReadExt;

fn hello(locator: &RelayCheckpointLocator, secret: &RelayCheckpointSecret) -> RelayRequest {
    RelayRequest::CheckpointHello {
        protocol_version: RELAY_PROTOCOL_VERSION,
        locator: locator.to_text(),
        secret: secret.to_text(),
    }
}

async fn closed(client: &mut Client) -> bool {
    let mut rest = Vec::new();
    let read = tokio::time::timeout(Duration::from_secs(5), client.stream.read_to_end(&mut rest))
        .await
        .unwrap();
    read.is_err() || rest.is_empty()
}

#[tokio::test]
async fn a_joiner_reads_a_checkpoint_once_with_its_fetch_secret_over_tls() {
    let relay = start_relay(ConnectionLimits::default()).await;
    let space = space_id(1);
    let key = access(&space, 1);
    let token = issue_token(&relay).await;
    let mut admin_client = Client::connect(&relay).await;
    admin_client.hello(space).await;
    admin_client.claim(space, &token, &key, &admin()).await;
    let locator = RelayCheckpointLocator::generate().unwrap();
    let secret = RelayCheckpointSecret::generate().unwrap();
    let bytes: Vec<u8> = (0..RELAY_CHECKPOINT_CHUNK_BYTES + 11)
        .map(|index| u8::try_from(index % 241).unwrap())
        .collect();
    let digest: [u8; 32] = Sha256::digest(&bytes).into();
    let offer = RelayRequest::CheckpointOffer {
        locator: locator.to_text(),
        secret_digest: encode_relay_bytes(&secret.digest()),
        size: u64::try_from(bytes.len()).unwrap(),
        digest: encode_relay_bytes(&digest),
    };
    // An offer needs an authenticated session.
    assert_eq!(
        refusal(&admin_client.send(&offer).await),
        Some(RelayRefusalCode::Unauthenticated)
    );
    admin_client.auth(space, 1, &key).await;
    assert_eq!(
        admin_client.send(&offer).await,
        RelayResponse::CheckpointOffered
    );
    let mut offset = 0usize;
    for piece in bytes.chunks(RELAY_CHECKPOINT_CHUNK_BYTES) {
        let response = admin_client
            .send(&RelayRequest::CheckpointPut {
                locator: locator.to_text(),
                offset: u64::try_from(offset).unwrap(),
                data: encode_relay_bytes(piece),
            })
            .await;
        offset += piece.len();
        assert_eq!(
            response,
            RelayResponse::CheckpointStored {
                complete: offset == bytes.len()
            }
        );
    }
    // A space session cannot read checkpoints.
    assert_eq!(
        refusal(
            &admin_client
                .send(&RelayRequest::CheckpointGet { offset: 0 })
                .await
        ),
        Some(RelayRefusalCode::BadRequest)
    );

    // A wrong secret is refused and closes the connection, leaving the grant usable.
    let mut guesser = Client::connect(&relay).await;
    let wrong = RelayCheckpointSecret::generate().unwrap();
    assert_eq!(
        refusal(&guesser.send(&hello(&locator, &wrong)).await),
        Some(RelayRefusalCode::UnknownCheckpoint)
    );
    assert!(closed(&mut guesser).await);
    // A read before opening is refused.
    let mut early = Client::connect(&relay).await;
    assert_eq!(
        refusal(&early.send(&RelayRequest::CheckpointGet { offset: 0 }).await),
        Some(RelayRefusalCode::BadRequest)
    );

    let mut joiner = Client::connect(&relay).await;
    assert_eq!(
        joiner.send(&hello(&locator, &secret)).await,
        RelayResponse::CheckpointOpened {
            size: u64::try_from(bytes.len()).unwrap(),
            digest: encode_relay_bytes(&digest),
        }
    );
    // A second opening of the same grant is refused.
    let mut second = Client::connect(&relay).await;
    assert_eq!(
        refusal(&second.send(&hello(&locator, &secret)).await),
        Some(RelayRefusalCode::UnknownCheckpoint)
    );
    // The reader connection serves nothing but its checkpoint.
    assert_eq!(
        refusal(&joiner.send(&RelayRequest::State).await),
        Some(RelayRefusalCode::BadRequest)
    );
    let mut read = Vec::new();
    while read.len() < bytes.len() {
        let response = joiner
            .send(&RelayRequest::CheckpointGet {
                offset: u64::try_from(read.len()).unwrap(),
            })
            .await;
        let RelayResponse::CheckpointChunk { data } = response else {
            panic!("expected a checkpoint chunk, got {response:?}");
        };
        read.extend(decode_relay_bytes("chunk", &data, RELAY_CHECKPOINT_CHUNK_BYTES).unwrap());
    }
    assert_eq!(read, bytes);
    assert_eq!(
        refusal(
            &joiner
                .send(&RelayRequest::CheckpointGet { offset: 0 })
                .await
        ),
        Some(RelayRefusalCode::UnknownCheckpoint)
    );
    assert_eq!(relay.store.checkpoint_rows().await.unwrap(), (0, 0));
}

#[tokio::test]
async fn checkpoint_openings_are_charged_to_the_source_rate() {
    let relay = start_relay(ConnectionLimits {
        mailbox_rate_burst: 2,
        mailbox_rate_refill: Duration::from_secs(3600),
        ..ConnectionLimits::default()
    })
    .await;
    let locator = RelayCheckpointLocator::generate().unwrap();
    for _ in 0..2 {
        let mut client = Client::connect(&relay).await;
        let secret = RelayCheckpointSecret::generate().unwrap();
        assert_eq!(
            refusal(&client.send(&hello(&locator, &secret)).await),
            Some(RelayRefusalCode::UnknownCheckpoint)
        );
    }
    let mut client = Client::connect(&relay).await;
    let secret = RelayCheckpointSecret::generate().unwrap();
    assert_eq!(
        refusal(&client.send(&hello(&locator, &secret)).await),
        Some(RelayRefusalCode::RateLimited)
    );
    assert!(closed(&mut client).await);
}

#[tokio::test]
async fn a_busy_relay_refuses_an_opening_without_spending_the_grant() {
    let relay = start_relay(ConnectionLimits {
        authenticated: 1,
        ..ConnectionLimits::default()
    })
    .await;
    let space = space_id(1);
    let key = access(&space, 1);
    let token = issue_token(&relay).await;
    let mut holder = Client::connect(&relay).await;
    holder.hello(space).await;
    holder.claim(space, &token, &key, &admin()).await;
    holder.auth(space, 1, &key).await;
    let locator = RelayCheckpointLocator::generate().unwrap();
    let secret = RelayCheckpointSecret::generate().unwrap();
    let bytes = vec![5u8; 64];
    let digest: [u8; 32] = Sha256::digest(&bytes).into();
    assert_eq!(
        holder
            .send(&RelayRequest::CheckpointOffer {
                locator: locator.to_text(),
                secret_digest: encode_relay_bytes(&secret.digest()),
                size: 64,
                digest: encode_relay_bytes(&digest),
            })
            .await,
        RelayResponse::CheckpointOffered
    );
    assert_eq!(
        holder
            .send(&RelayRequest::CheckpointPut {
                locator: locator.to_text(),
                offset: 0,
                data: encode_relay_bytes(&bytes),
            })
            .await,
        RelayResponse::CheckpointStored { complete: true }
    );
    // The holder takes the only authenticated slot, so the opening is refused as busy.
    let mut joiner = Client::connect(&relay).await;
    assert_eq!(
        refusal(&joiner.send(&hello(&locator, &secret)).await),
        Some(RelayRefusalCode::Busy)
    );
    drop(holder);
    // Once the slot is free the same grant still opens.
    let mut opened = None;
    for _ in 0..50 {
        tokio::time::sleep(Duration::from_millis(20)).await;
        let mut retry = Client::connect(&relay).await;
        let response = retry.send(&hello(&locator, &secret)).await;
        if refusal(&response) != Some(RelayRefusalCode::Busy) {
            opened = Some(response);
            break;
        }
    }
    assert_eq!(
        opened,
        Some(RelayResponse::CheckpointOpened {
            size: 64,
            digest: encode_relay_bytes(&digest),
        })
    );
}
