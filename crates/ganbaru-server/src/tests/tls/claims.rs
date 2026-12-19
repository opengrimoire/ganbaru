//! Authorized claims over TLS: both signatures, what they are bound to, and when the relay takes
//! them.

use super::{Client, Relay, issue_token, refusal, start_relay};
use crate::server::ConnectionLimits;
use crate::store::RetentionPolicy;
use crate::tests::{access, admin, space_id};
use ganbaru_sync_contracts::{AdminKeyPair, RelayAccessKeyPair, SpaceId};
use ganbaru_sync_network::protocol::relay::{
    RELAY_ADMIN_DOMAIN, RELAY_CLAIM_ADMIN_DOMAIN, RELAY_CLAIM_DOMAIN, RelayAdminCommand,
    RelayAuthorizedClaim, RelayBinding, RelayRefusalCode, RelayRequest, RelayResponse,
    encode_relay_bytes,
};

const VAULT: u8 = 1;
const SHARED: u8 = 2;

/// The keys of an authorized claim of one space by another.
struct Claim {
    claimant: SpaceId,
    claimant_admin: AdminKeyPair,
    owner: AdminKeyPair,
    access: RelayAccessKeyPair,
    claimant_domain: &'static [u8],
    owner_domain: &'static [u8],
}

impl Claim {
    fn request(&self, binding: &RelayBinding) -> RelayRequest {
        let access_key = self.access.public_key();
        let admins = [self.owner.public_key()];
        let payload = binding.authorized_claim_payload(&RelayAuthorizedClaim {
            claimant: &self.claimant,
            epoch: 1,
            access_key: &access_key,
            admins: &admins,
            counter: 1,
        });
        let claimant_signature = self.claimant_admin.sign(self.claimant_domain, &payload);
        let signature = self.owner.sign(self.owner_domain, &payload);
        RelayRequest::ClaimAuthorized {
            claimant: self.claimant.to_hex(),
            claimant_signer: encode_relay_bytes(self.claimant_admin.public_key().as_bytes()),
            claimant_signature: encode_relay_bytes(&claimant_signature),
            epoch: 1,
            access_key: encode_relay_bytes(access_key.as_bytes()),
            admins: vec![encode_relay_bytes(self.owner.public_key().as_bytes())],
            counter: 1,
            signer: encode_relay_bytes(self.owner.public_key().as_bytes()),
            signature: encode_relay_bytes(&signature),
        }
    }
}

/// A relay with one space claimed by setup token, and a claim that space's admin authorizes.
async fn relay_with_vault() -> (Relay, Claim, RelayAccessKeyPair) {
    let relay = start_relay(ConnectionLimits::default()).await;
    let vault = space_id(VAULT);
    let claimant_admin = admin();
    let vault_access = access(&vault, 1);
    let token = issue_token(&relay).await;
    let mut client = Client::connect(&relay).await;
    client.hello(vault).await;
    assert_eq!(
        client
            .claim(vault, &token, &vault_access, &claimant_admin)
            .await,
        RelayResponse::Claimed { epoch: 1 }
    );
    let claim = Claim {
        claimant: vault,
        claimant_admin,
        owner: admin(),
        access: access(&space_id(SHARED), 1),
        claimant_domain: RELAY_CLAIM_DOMAIN,
        owner_domain: RELAY_CLAIM_ADMIN_DOMAIN,
    };
    (relay, claim, vault_access)
}

/// Sends `request` on `client`, whose space is the shared one, and expects a refused signature.
async fn assert_signature_refused(client: &mut Client, request: &RelayRequest) {
    assert_eq!(
        refusal(&client.send(request).await),
        Some(RelayRefusalCode::AdminSignature)
    );
}

#[tokio::test]
async fn an_authorized_claim_creates_a_space_its_members_use() {
    let (relay, claim, _) = relay_with_vault().await;
    let shared = space_id(SHARED);
    let mut client = Client::connect(&relay).await;
    client.hello(shared).await;
    let request = claim.request(&client.binding(shared));
    assert_eq!(
        client.send(&request).await,
        RelayResponse::Claimed { epoch: 1 }
    );
    assert_eq!(
        refusal(&client.send(&request).await),
        Some(RelayRefusalCode::SpaceExists)
    );
    assert_eq!(refusal(&client.auth(shared, 1, &claim.access).await), None);
    // The state reports the limit that applies to the space, not the whole quota.
    assert!(matches!(
        client.send(&RelayRequest::State).await,
        RelayResponse::State { quota_bytes, .. }
            if quota_bytes == RetentionPolicy::default().claimed_bytes()
    ));

    // The claimant's admin key has no authority inside the new space.
    let mut client = Client::connect(&relay).await;
    client.hello(shared).await;
    let added = admin().public_key();
    assert_eq!(
        refusal(
            &client
                .admin(shared, &claim.claimant_admin, 2, &added, true)
                .await
        ),
        Some(RelayRefusalCode::AdminSignature)
    );
    assert_eq!(
        refusal(&client.admin(shared, &claim.owner, 2, &added, true).await),
        None
    );
}

#[tokio::test]
async fn an_authorized_claim_is_bound_to_its_connection_and_space() {
    let (relay, claim, _) = relay_with_vault().await;
    let shared = space_id(SHARED);
    let captured = {
        let mut other = Client::connect(&relay).await;
        other.hello(shared).await;
        claim.request(&other.binding(shared))
    };
    let mut client = Client::connect(&relay).await;
    client.hello(shared).await;
    // Captured on another connection.
    assert_signature_refused(&mut client, &captured).await;
    // Signed for another space.
    let elsewhere = claim.request(&client.binding(space_id(3)));
    assert_signature_refused(&mut client, &elsewhere).await;
    // Signed for another claimant.
    let mut renamed = claim.request(&client.binding(shared));
    if let RelayRequest::ClaimAuthorized { claimant, .. } = &mut renamed {
        *claimant = space_id(4).to_hex();
    }
    assert_signature_refused(&mut client, &renamed).await;
    // The same claim signed for this connection passes.
    let request = claim.request(&client.binding(shared));
    assert_eq!(
        client.send(&request).await,
        RelayResponse::Claimed { epoch: 1 }
    );
}

#[tokio::test]
async fn an_authorized_claim_needs_both_signatures_under_their_own_domains() {
    let (relay, mut claim, _) = relay_with_vault().await;
    let shared = space_id(SHARED);
    let mut client = Client::connect(&relay).await;
    client.hello(shared).await;
    let binding = client.binding(shared);

    for (claimant_domain, owner_domain) in [
        (RELAY_CLAIM_ADMIN_DOMAIN, RELAY_CLAIM_DOMAIN),
        (RELAY_CLAIM_DOMAIN, RELAY_CLAIM_DOMAIN),
        (RELAY_CLAIM_ADMIN_DOMAIN, RELAY_CLAIM_ADMIN_DOMAIN),
        (RELAY_ADMIN_DOMAIN, RELAY_CLAIM_ADMIN_DOMAIN),
        (RELAY_CLAIM_DOMAIN, RELAY_ADMIN_DOMAIN),
    ] {
        claim.claimant_domain = claimant_domain;
        claim.owner_domain = owner_domain;
        assert_signature_refused(&mut client, &claim.request(&binding)).await;
    }
    claim.claimant_domain = RELAY_CLAIM_DOMAIN;
    claim.owner_domain = RELAY_CLAIM_ADMIN_DOMAIN;

    // The admin signature of a setup token claim authorizes nothing.
    let access_key = claim.access.public_key();
    let admins = [claim.owner.public_key()];
    let token_payload = binding.admin_payload(
        1,
        &RelayAdminCommand::Claim {
            epoch: 1,
            access_key: &access_key,
            admins: &admins,
        },
    );
    let token_signature = |key: &AdminKeyPair| {
        Some(encode_relay_bytes(
            &key.sign(RELAY_ADMIN_DOMAIN, &token_payload),
        ))
    };
    for (claimant_override, owner_override) in [
        (token_signature(&claim.claimant_admin), None),
        (None, token_signature(&claim.owner)),
    ] {
        let mut request = claim.request(&binding);
        if let RelayRequest::ClaimAuthorized {
            claimant_signature,
            signature,
            ..
        } = &mut request
        {
            if let Some(text) = claimant_override {
                *claimant_signature = text;
            }
            if let Some(text) = owner_override {
                *signature = text;
            }
        }
        assert_signature_refused(&mut client, &request).await;
    }

    // A signer that claims the claimant admin's key without holding it.
    let mut forged = claim.request(&binding);
    if let RelayRequest::ClaimAuthorized {
        claimant_signer, ..
    } = &mut forged
    {
        *claimant_signer = encode_relay_bytes(admin().public_key().as_bytes());
    }
    assert_signature_refused(&mut client, &forged).await;

    // A claimant signer that signs correctly but is not its admin.
    let honest = std::mem::replace(&mut claim.claimant_admin, admin());
    assert_signature_refused(&mut client, &claim.request(&binding)).await;
    claim.claimant_admin = honest;

    // A signer outside the new admin set, and an added admin nobody signed.
    for replace in [true, false] {
        let mut request = claim.request(&binding);
        if let RelayRequest::ClaimAuthorized { admins, .. } = &mut request {
            if replace {
                admins.clear();
            }
            admins.push(encode_relay_bytes(admin().public_key().as_bytes()));
        }
        assert_signature_refused(&mut client, &request).await;
    }
    assert_eq!(relay.store.spaces().await.unwrap().len(), 1);
}

#[tokio::test]
async fn an_authenticated_session_claims_nothing() {
    let (relay, claim, vault_access) = relay_with_vault().await;
    let vault = space_id(VAULT);
    let mut client = Client::connect(&relay).await;
    client.hello(vault).await;
    assert_eq!(refusal(&client.auth(vault, 1, &vault_access).await), None);
    let request = claim.request(&client.binding(space_id(SHARED)));
    assert_eq!(
        refusal(&client.send(&request).await),
        Some(RelayRefusalCode::BadRequest)
    );
    assert_eq!(relay.store.spaces().await.unwrap().len(), 1);
}

#[tokio::test]
async fn an_authorized_claim_waits_for_a_named_space() {
    let (relay, claim, _) = relay_with_vault().await;
    let mut client = Client::connect(&relay).await;
    let request = claim.request(&client.binding(space_id(SHARED)));
    assert!(refusal(&client.send(&request).await).is_some());
    assert_eq!(relay.store.spaces().await.unwrap().len(), 1);
}
