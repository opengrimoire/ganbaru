//! The authorization record lane over TLS.

use super::super::authorization::lane_record;
use super::{Client, access, admin, issue_token, refusal, space_id, start_relay, wait_for_records};
use crate::server::ConnectionLimits;
use ganbaru_sync_contracts::{AdminKeyPair, SpaceId};
use ganbaru_sync_network::protocol::relay::{
    RELAY_AUTHORIZATION_PUSH_DOMAIN, RelayRefusalCode, RelayRequest, RelayResponse,
    encode_relay_bytes,
};
use ganbaru_sync_network::protocol::{MAX_CONTROL_BYTES, read_frame, write_frame};
use std::time::Duration;

/// A push of `records` whose signature covers `signed` on the client's connection.
fn push_request(
    client: &Client,
    space: SpaceId,
    signer: &AdminKeyPair,
    records: &[Vec<u8>],
    signed: &[Vec<u8>],
) -> RelayRequest {
    let payload = client.binding(space).authorization_push_payload(signed);
    RelayRequest::AuthorizationPush {
        signer: encode_relay_bytes(signer.public_key().as_bytes()),
        signature: encode_relay_bytes(&signer.sign(RELAY_AUTHORIZATION_PUSH_DOMAIN, &payload)),
        records: records
            .iter()
            .map(|bytes| encode_relay_bytes(bytes))
            .collect(),
    }
}

#[tokio::test]
async fn the_lane_takes_admin_pushes_bound_to_the_connection_and_wakes_waiters() {
    let relay = start_relay(ConnectionLimits::default()).await;
    let (space, owner) = (space_id(1), admin());
    let key = access(&space, 1);
    let token = issue_token(&relay).await;
    let mut client = Client::connect(&relay).await;
    client.hello(space).await;
    client.claim(space, &token, &key, &owner).await;
    let records = vec![lane_record(space, 1, 1, 1), lane_record(space, 2, 1, 1)];
    let request = push_request(&client, space, &owner, &records, &records);

    // Both requests need an authenticated session.
    for request in [&request, &RelayRequest::AuthorizationPull { after: 0 }] {
        assert_eq!(
            refusal(&client.send(request).await),
            Some(RelayRefusalCode::Unauthenticated)
        );
    }
    client.auth(space, 1, &key).await;

    let mut waiter = Client::connect(&relay).await;
    waiter.hello(space).await;
    waiter.auth(space, 1, &key).await;
    // A signature of another connection, over other records, or by another key is refused.
    let foreign = push_request(&waiter, space, &owner, &records, &records);
    let partial = push_request(&client, space, &owner, &records, &records[..1]);
    let stranger = push_request(&client, space, &admin(), &records, &records);
    for bad in [foreign, partial, stranger] {
        assert_eq!(
            refusal(&client.send(&bad).await),
            Some(RelayRefusalCode::AdminSignature)
        );
    }
    let short = vec![records[0][..60].to_vec()];
    let malformed = push_request(&client, space, &owner, &short, &short);
    assert_eq!(
        refusal(&client.send(&malformed).await),
        Some(RelayRefusalCode::BadRecord)
    );

    write_frame(&mut waiter.stream, &wait_for_records())
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(
        client.send(&request).await,
        RelayResponse::AuthorizationStored
    );
    let woke: RelayResponse = tokio::time::timeout(
        Duration::from_secs(5),
        read_frame(&mut waiter.stream, MAX_CONTROL_BYTES),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(woke, RelayResponse::Waited { ready: true });

    let response = waiter
        .send(&RelayRequest::AuthorizationPull { after: 0 })
        .await;
    let RelayResponse::AuthorizationRecords { page } = response else {
        panic!("unexpected response {response:?}");
    };
    let sent: Vec<String> = records
        .iter()
        .map(|bytes| encode_relay_bytes(bytes))
        .collect();
    assert_eq!(page.records, sent);
    assert_eq!((page.count, page.more), (2, false));
}
