//! Log heads over TLS.

use super::super::head::{head_id, lane_head};
use super::{Client, access, admin, issue_token, refusal, space_id, start_relay};
use crate::server::ConnectionLimits;
use ganbaru_sync_contracts::{AdminKeyPair, SpaceId};
use ganbaru_sync_network::protocol::relay::{
    RELAY_HEAD_PUT_DOMAIN, RELAY_PROPOSAL_DEPOSIT_DOMAIN, RelayAdminProof, RelayRefusalCode,
    RelayRequest, RelayResponse, encode_relay_bytes,
};

/// A request to store `record` whose signature under `domain` covers `signed` on the client's
/// connection.
fn put(
    client: &Client,
    space: SpaceId,
    signer: &AdminKeyPair,
    domain: &[u8],
    record: &[u8],
    signed: &[u8],
) -> RelayRequest {
    let payload = client.binding(space).head_put_payload(signed);
    RelayRequest::HeadPut {
        proof: RelayAdminProof {
            signer: encode_relay_bytes(signer.public_key().as_bytes()),
            signature: encode_relay_bytes(&signer.sign(domain, &payload)),
        },
        record: encode_relay_bytes(record),
    }
}

fn get(id: u32) -> RelayRequest {
    RelayRequest::HeadGet {
        id: encode_relay_bytes(head_id(id).as_bytes()),
    }
}

#[tokio::test]
async fn a_head_needs_a_session_and_a_proof_bound_to_the_connection_and_the_record() {
    let relay = start_relay(ConnectionLimits::default()).await;
    let (space, owner) = (space_id(1), admin());
    let key = access(&space, 1);
    let token = issue_token(&relay).await;
    let mut client = Client::connect(&relay).await;
    client.hello(space).await;
    client.claim(space, &token, &key, &owner).await;
    let (record, other) = (lane_head(space, 1, 1, 1), lane_head(space, 1, 1, 2));
    let domain = RELAY_HEAD_PUT_DOMAIN;
    for request in [
        put(&client, space, &owner, domain, &record, &record),
        get(1),
    ] {
        assert_eq!(
            refusal(&client.send(&request).await),
            Some(RelayRefusalCode::Unauthenticated)
        );
    }
    client.auth(space, 1, &key).await;
    let mut member = Client::connect(&relay).await;
    member.hello(space).await;
    member.auth(space, 1, &key).await;

    let deposit = RELAY_PROPOSAL_DEPOSIT_DOMAIN;
    for bad in [
        put(&member, space, &owner, domain, &record, &record),
        put(&client, space, &owner, domain, &record, &other),
        put(&client, space, &owner, deposit, &record, &record),
        put(&client, space, &admin(), domain, &record, &record),
    ] {
        assert_eq!(
            refusal(&client.send(&bad).await),
            Some(RelayRefusalCode::AdminSignature)
        );
    }
    let short = &record[..60];
    assert_eq!(
        refusal(
            &client
                .send(&put(&client, space, &owner, domain, short, short))
                .await
        ),
        Some(RelayRefusalCode::BadRecord)
    );
    assert_eq!(
        refusal(&member.send(&get(1)).await),
        Some(RelayRefusalCode::NotFound)
    );
    let request = put(&client, space, &owner, domain, &record, &record);
    assert_eq!(client.send(&request).await, RelayResponse::HeadStored);
    assert_eq!(
        member.send(&get(1)).await,
        RelayResponse::Head {
            record: encode_relay_bytes(&record)
        }
    );
}
