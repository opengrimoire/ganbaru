//! The proposal lane over TLS.

use super::super::proposal::lane_proposal;
use super::{Client, access, admin, issue_token, refusal, space_id, start_relay};
use crate::server::ConnectionLimits;
use ganbaru_sync_contracts::{AdminKeyPair, SpaceId};
use ganbaru_sync_network::protocol::relay::{
    RELAY_PROPOSAL_DEPOSIT_DOMAIN, RELAY_PROPOSAL_PULL_DOMAIN, RelayAdminProof, RelayRefusalCode,
    RelayRequest, RelayResponse, encode_relay_bytes,
};
use ganbaru_sync_network::protocol::{MAX_CONTROL_BYTES, read_frame, write_frame};
use std::time::Duration;

fn proof(signer: &AdminKeyPair, domain: &[u8], payload: &[u8]) -> RelayAdminProof {
    RelayAdminProof {
        signer: encode_relay_bytes(signer.public_key().as_bytes()),
        signature: encode_relay_bytes(&signer.sign(domain, payload)),
    }
}

fn deposit(proof: Option<RelayAdminProof>, records: &[Vec<u8>]) -> RelayRequest {
    RelayRequest::ProposalDeposit {
        proof,
        records: records
            .iter()
            .map(|bytes| encode_relay_bytes(bytes))
            .collect(),
    }
}

fn signed_deposit(
    client: &Client,
    space: SpaceId,
    signer: &AdminKeyPair,
    records: &[Vec<u8>],
    signed: &[Vec<u8>],
) -> RelayRequest {
    let payload = client.binding(space).proposal_deposit_payload(signed);
    deposit(
        Some(proof(signer, RELAY_PROPOSAL_DEPOSIT_DOMAIN, &payload)),
        records,
    )
}

/// A read whose signature covers dropping `signed` on the client's connection.
fn pull(
    client: &Client,
    space: SpaceId,
    signer: &AdminKeyPair,
    handled: &[u64],
    signed: &[u64],
) -> RelayRequest {
    let payload = client.binding(space).proposal_pull_payload(0, signed);
    RelayRequest::ProposalPull {
        proof: proof(signer, RELAY_PROPOSAL_PULL_DOMAIN, &payload),
        after: 0,
        handled: handled.to_vec(),
    }
}

#[tokio::test]
async fn proposals_wake_the_waiting_anchor_and_admin_proofs_bind_the_request() {
    let relay = start_relay(ConnectionLimits::default()).await;
    let (space, owner) = (space_id(1), admin());
    let key = access(&space, 1);
    let token = issue_token(&relay).await;
    let mut client = Client::connect(&relay).await;
    client.hello(space).await;
    client.claim(space, &token, &key, &owner).await;
    let records = vec![lane_proposal(space, 1, 1, 1), lane_proposal(space, 2, 1, 1)];
    // Both requests need an authenticated session.
    for request in [
        deposit(None, &records),
        signed_deposit(&client, space, &owner, &records, &records),
        pull(&client, space, &owner, &[], &[]),
    ] {
        assert_eq!(
            refusal(&client.send(&request).await),
            Some(RelayRefusalCode::Unauthenticated)
        );
    }
    client.auth(space, 1, &key).await;
    let mut anchor = Client::connect(&relay).await;
    anchor.hello(space).await;
    anchor.auth(space, 1, &key).await;

    let foreign = signed_deposit(&anchor, space, &owner, &records, &records);
    let partial = signed_deposit(&client, space, &owner, &records, &records[..1]);
    let stranger = signed_deposit(&client, space, &admin(), &records, &records);
    for bad in [foreign, partial, stranger] {
        assert_eq!(
            refusal(&client.send(&bad).await),
            Some(RelayRefusalCode::AdminSignature)
        );
    }
    let short = vec![records[0][..60].to_vec()];
    assert_eq!(
        refusal(&client.send(&deposit(None, &short)).await),
        Some(RelayRefusalCode::BadRecord)
    );

    let wait = RelayRequest::Wait {
        have: Vec::new(),
        authorization_after: 0,
        proposals_after: Some(0),
    };
    write_frame(&mut anchor.stream, &wait).await.unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(
        client.send(&deposit(None, &records[..1])).await,
        RelayResponse::ProposalsStored
    );
    let woke: RelayResponse = tokio::time::timeout(
        Duration::from_secs(5),
        read_frame(&mut anchor.stream, MAX_CONTROL_BYTES),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(woke, RelayResponse::Waited { ready: true });
    let request = signed_deposit(&client, space, &owner, &records[1..], &records[1..]);
    assert_eq!(client.send(&request).await, RelayResponse::ProposalsStored);

    let response = anchor.send(&pull(&anchor, space, &owner, &[], &[])).await;
    let RelayResponse::Proposals { page } = response else {
        panic!("unexpected response {response:?}");
    };
    let read: Vec<String> = page
        .proposals
        .iter()
        .map(|entry| entry.record.clone())
        .collect();
    let sent: Vec<String> = records
        .iter()
        .map(|bytes| encode_relay_bytes(bytes))
        .collect();
    assert_eq!(read, sent);
    let handled: Vec<u64> = page.proposals.iter().map(|entry| entry.position).collect();

    // A read of another connection, with other positions, or by another key drops nothing.
    let foreign = pull(&client, space, &owner, &handled, &handled);
    let changed = pull(&anchor, space, &owner, &handled, &handled[..1]);
    let stranger = pull(&anchor, space, &admin(), &handled, &handled);
    for bad in [foreign, changed, stranger] {
        assert_eq!(
            refusal(&anchor.send(&bad).await),
            Some(RelayRefusalCode::AdminSignature)
        );
    }
    let response = anchor
        .send(&pull(&anchor, space, &owner, &handled, &handled))
        .await;
    let RelayResponse::Proposals { page } = response else {
        panic!("unexpected response {response:?}");
    };
    assert_eq!((page.proposals.len(), page.count), (0, 0));
}
