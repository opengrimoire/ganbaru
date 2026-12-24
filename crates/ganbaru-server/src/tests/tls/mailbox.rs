//! Mailbox sessions over TLS: creation with a setup token or by a vault admin, deposit, owner
//! authentication bound to the connection, polling, acknowledgement, removal, request separation
//! from space sessions, the rate limit that closes a hostile source's connection, and a relay
//! with mailboxes turned off.

use super::{Client, Relay, issue_token, refusal, start_relay, start_relay_on};
use crate::server::{ConnectionLimits, unix_time_ms};
use crate::store::{MailboxPolicy, RetentionPolicy};
use crate::tests::{TempDir, access, admin, open_store, space_id};
use ganbaru_contacts::PersonKeyPair;
use ganbaru_sync_contracts::EncryptionKeyPair;
use ganbaru_sync_contracts::mailbox::{
    MAX_MAILBOX_MESSAGE_BYTES, MailboxId, MailboxMessage, MailboxMessageKind,
};
use ganbaru_sync_contracts::{AdminKeyPair, MailboxOwnerKeyPair, SpaceId};
use ganbaru_sync_network::protocol::relay::RelaySetupToken;
use ganbaru_sync_network::protocol::relay::{
    MailboxBinding, RELAY_CLAIM_DOMAIN, RELAY_MAILBOX_AUTH_DOMAIN, RELAY_MAILBOX_CLAIM_DOMAIN,
    RELAY_MAILBOX_CREATE_DOMAIN, RELAY_PROTOCOL_VERSION, RelayDepositOutcome, RelayMailboxEntry,
    RelayRefusalCode, RelayRequest, RelayResponse, decode_relay_bytes, encode_relay_bytes,
};
use ganbaru_sync_network::protocol::{MAX_CONTROL_BYTES, read_frame};
use std::time::Duration;
use tokio::io::AsyncReadExt;

const BODY: &[u8] = b"a contact request body the relay must never see";

impl Client {
    fn mailbox_binding(&self, mailbox: MailboxId) -> MailboxBinding {
        MailboxBinding {
            exporter: self.exporter,
            mailbox,
        }
    }

    async fn mailbox_hello(&mut self, mailbox: MailboxId) {
        let response = self
            .send(&RelayRequest::MailboxHello {
                protocol_version: RELAY_PROTOCOL_VERSION,
                mailbox: mailbox.to_hex(),
            })
            .await;
        assert_eq!(
            response,
            RelayResponse::Welcome {
                protocol_version: RELAY_PROTOCOL_VERSION
            }
        );
    }

    async fn create_mailbox(
        &mut self,
        relay: &Relay,
        mailbox: MailboxId,
        owner: &MailboxOwnerKeyPair,
    ) -> RelayResponse {
        let token = issue_token(relay).await;
        let payload = self.mailbox_binding(mailbox).payload();
        self.send(&RelayRequest::MailboxCreate {
            token,
            owner_key: encode_relay_bytes(owner.public_key().as_bytes()),
            signature: encode_relay_bytes(&owner.sign(RELAY_MAILBOX_CREATE_DOMAIN, &payload)),
        })
        .await
    }

    async fn deposit(&mut self, message: &[u8]) -> RelayResponse {
        self.send(&RelayRequest::MailboxDeposit {
            message: encode_relay_bytes(message),
        })
        .await
    }

    async fn mailbox_auth(
        &mut self,
        mailbox: MailboxId,
        owner: &MailboxOwnerKeyPair,
    ) -> RelayResponse {
        let payload = self.mailbox_binding(mailbox).payload();
        self.send(&RelayRequest::MailboxAuth {
            signature: encode_relay_bytes(&owner.sign(RELAY_MAILBOX_AUTH_DOMAIN, &payload)),
        })
        .await
    }

    /// Whether the relay closed the connection.
    async fn closed(&mut self) -> bool {
        let mut rest = Vec::new();
        let read = tokio::time::timeout(Duration::from_secs(5), self.stream.read_to_end(&mut rest))
            .await
            .unwrap();
        read.is_err() || rest.is_empty()
    }
}

fn owner_key() -> MailboxOwnerKeyPair {
    MailboxOwnerKeyPair::generate().unwrap().1
}

fn sealed(mailbox: &MailboxId, recipient: &EncryptionKeyPair) -> Vec<u8> {
    let sender = PersonKeyPair::generate().unwrap().1;
    MailboxMessage::new(
        MailboxMessageKind::ContactRequest,
        sender.public_key(),
        crate::server::unix_time_ms(),
        BODY.to_vec(),
    )
    .unwrap()
    .seal(&sender, mailbox, &recipient.public_key())
    .unwrap()
    .encode()
}

#[tokio::test]
async fn an_owner_creates_receives_acknowledges_and_removes_a_mailbox_over_tls() {
    let relay = start_relay(ConnectionLimits::default()).await;
    let mailbox = MailboxId::generate().unwrap();
    let owner = owner_key();
    let recipient = EncryptionKeyPair::generate().unwrap();

    let mut creator = Client::connect(&relay).await;
    creator.mailbox_hello(mailbox).await;
    assert_eq!(
        creator.create_mailbox(&relay, mailbox, &owner).await,
        RelayResponse::MailboxCreated
    );
    assert_eq!(
        refusal(&creator.create_mailbox(&relay, mailbox, &owner).await),
        Some(RelayRefusalCode::MailboxExists)
    );

    let message = sealed(&mailbox, &recipient);
    let mut sender = Client::connect(&relay).await;
    sender.mailbox_hello(mailbox).await;
    assert_eq!(
        sender.deposit(&message).await,
        RelayResponse::MailboxDeposited {
            outcome: RelayDepositOutcome::Stored
        }
    );
    assert_eq!(
        sender.deposit(&message).await,
        RelayResponse::MailboxDeposited {
            outcome: RelayDepositOutcome::Duplicate
        }
    );
    // A depositor cannot read what the mailbox holds.
    assert_eq!(
        refusal(&sender.send(&RelayRequest::MailboxPoll { after: 0 }).await),
        Some(RelayRefusalCode::Unauthenticated)
    );

    let mut reader = Client::connect(&relay).await;
    reader.mailbox_hello(mailbox).await;
    assert_eq!(
        reader.mailbox_auth(mailbox, &owner).await,
        RelayResponse::MailboxAuthenticated
    );
    let RelayResponse::MailboxMessages { messages, more } =
        reader.send(&RelayRequest::MailboxPoll { after: 0 }).await
    else {
        panic!("expected mailbox messages");
    };
    assert!(!more);
    let [
        RelayMailboxEntry {
            seq, message: text, ..
        },
    ] = messages.as_slice()
    else {
        panic!("expected one message");
    };
    let served = decode_relay_bytes("message", text, MAX_MAILBOX_MESSAGE_BYTES).unwrap();
    assert_eq!(served, message);
    // The relay holds only the sealed bytes; the body appears nowhere in them.
    assert!(!served.windows(BODY.len()).any(|window| window == BODY));

    assert_eq!(
        reader
            .send(&RelayRequest::MailboxAck { through: *seq })
            .await,
        RelayResponse::MailboxAcknowledged { through: *seq }
    );
    assert_eq!(
        reader.send(&RelayRequest::MailboxPoll { after: 0 }).await,
        RelayResponse::MailboxMessages {
            messages: Vec::new(),
            more: false
        }
    );
    // Space requests do not run on a mailbox connection.
    assert_eq!(
        refusal(&reader.send(&RelayRequest::State).await),
        Some(RelayRefusalCode::BadRequest)
    );
    assert_eq!(
        reader.send(&RelayRequest::MailboxRemove).await,
        RelayResponse::MailboxRemoved
    );
    assert!(reader.closed().await);
    assert_eq!(relay.store.mailbox_count().await.unwrap(), 0);
    assert_eq!(
        refusal(&sender.deposit(&sealed(&mailbox, &recipient)).await),
        Some(RelayRefusalCode::UnknownMailbox)
    );
}

#[tokio::test]
async fn owner_signatures_bind_the_connection_and_the_key() {
    let relay = start_relay(ConnectionLimits::default()).await;
    let mailbox = MailboxId::generate().unwrap();
    let owner = owner_key();
    let mut creator = Client::connect(&relay).await;
    creator.mailbox_hello(mailbox).await;
    assert_eq!(
        creator.create_mailbox(&relay, mailbox, &owner).await,
        RelayResponse::MailboxCreated
    );

    // Another key is refused and the connection closes.
    let mut stranger = Client::connect(&relay).await;
    stranger.mailbox_hello(mailbox).await;
    assert_eq!(
        refusal(&stranger.mailbox_auth(mailbox, &owner_key()).await),
        Some(RelayRefusalCode::Authentication)
    );
    assert!(stranger.closed().await);

    // A signature made for another connection does not carry over.
    let mut replayer = Client::connect(&relay).await;
    replayer.mailbox_hello(mailbox).await;
    let payload = creator.mailbox_binding(mailbox).payload();
    let response = replayer
        .send(&RelayRequest::MailboxAuth {
            signature: encode_relay_bytes(&owner.sign(RELAY_MAILBOX_AUTH_DOMAIN, &payload)),
        })
        .await;
    assert_eq!(refusal(&response), Some(RelayRefusalCode::Authentication));

    // A creation signature is not an authentication.
    let mut confused = Client::connect(&relay).await;
    confused.mailbox_hello(mailbox).await;
    let payload = confused.mailbox_binding(mailbox).payload();
    let response = confused
        .send(&RelayRequest::MailboxAuth {
            signature: encode_relay_bytes(&owner.sign(RELAY_MAILBOX_CREATE_DOMAIN, &payload)),
        })
        .await;
    assert_eq!(refusal(&response), Some(RelayRefusalCode::Authentication));

    // A mailbox that does not exist cannot be authenticated to.
    let mut absent = Client::connect(&relay).await;
    let other = MailboxId::generate().unwrap();
    absent.mailbox_hello(other).await;
    assert_eq!(
        refusal(&absent.mailbox_auth(other, &owner).await),
        Some(RelayRefusalCode::UnknownMailbox)
    );
}

#[tokio::test]
async fn malformed_deposits_and_mismatched_requests_are_refused() {
    let relay = start_relay(ConnectionLimits::default()).await;
    let mailbox = MailboxId::generate().unwrap();
    let mut client = Client::connect(&relay).await;
    client.mailbox_hello(mailbox).await;
    assert_eq!(
        client.create_mailbox(&relay, mailbox, &owner_key()).await,
        RelayResponse::MailboxCreated
    );
    let mut garbage = sealed(&mailbox, &EncryptionKeyPair::generate().unwrap());
    garbage[0] ^= 0xff;
    assert_eq!(
        refusal(&client.deposit(&garbage).await),
        Some(RelayRefusalCode::BadRequest)
    );
    assert_eq!(
        refusal(&client.deposit(b"short").await),
        Some(RelayRefusalCode::BadRequest)
    );
    // Space requests do not run on a mailbox connection before authentication either.
    assert_eq!(
        refusal(&client.send(&RelayRequest::State).await),
        Some(RelayRefusalCode::BadRequest)
    );

    // A creation with a bad owner signature is refused before the token is spent.
    let mut forger = Client::connect(&relay).await;
    let target = MailboxId::generate().unwrap();
    forger.mailbox_hello(target).await;
    let token = issue_token(&relay).await;
    let owner = owner_key();
    let response = forger
        .send(&RelayRequest::MailboxCreate {
            token: token.clone(),
            owner_key: encode_relay_bytes(owner.public_key().as_bytes()),
            signature: encode_relay_bytes(&owner_key().sign(RELAY_MAILBOX_CREATE_DOMAIN, b"x")),
        })
        .await;
    assert_eq!(refusal(&response), Some(RelayRefusalCode::Authentication));
    let mut honest = Client::connect(&relay).await;
    honest.mailbox_hello(target).await;
    let payload = honest.mailbox_binding(target).payload();
    let response = honest
        .send(&RelayRequest::MailboxCreate {
            token,
            owner_key: encode_relay_bytes(owner.public_key().as_bytes()),
            signature: encode_relay_bytes(&owner.sign(RELAY_MAILBOX_CREATE_DOMAIN, &payload)),
        })
        .await;
    assert_eq!(response, RelayResponse::MailboxCreated);

    // A mailbox hello on a space connection, or a second hello, is refused.
    let mut space_first = Client::connect(&relay).await;
    space_first.hello(super::space_id(1)).await;
    let response = space_first
        .send(&RelayRequest::MailboxHello {
            protocol_version: RELAY_PROTOCOL_VERSION,
            mailbox: mailbox.to_hex(),
        })
        .await;
    assert!(refusal(&response).is_some());
}

#[tokio::test]
async fn a_source_past_its_mailbox_rate_is_closed_and_stays_limited() {
    let relay = start_relay(ConnectionLimits {
        mailbox_rate_burst: 3,
        mailbox_rate_refill: Duration::from_secs(3600),
        ..ConnectionLimits::default()
    })
    .await;
    let mailbox = MailboxId::generate().unwrap();
    let recipient = EncryptionKeyPair::generate().unwrap();
    let mut client = Client::connect(&relay).await;
    client.mailbox_hello(mailbox).await;
    assert_eq!(
        client.create_mailbox(&relay, mailbox, &owner_key()).await,
        RelayResponse::MailboxCreated
    );
    for _ in 0..2 {
        assert_eq!(
            client.deposit(&sealed(&mailbox, &recipient)).await,
            RelayResponse::MailboxDeposited {
                outcome: RelayDepositOutcome::Stored
            }
        );
    }
    write_and_expect_rate_limit(&mut client, &sealed(&mailbox, &recipient)).await;
    assert!(client.closed().await);

    // A fresh connection from the same source is still limited, failed requests included.
    let mut again = Client::connect(&relay).await;
    again.mailbox_hello(mailbox).await;
    write_and_expect_rate_limit(&mut again, b"not even a message").await;
}

#[tokio::test]
async fn an_owner_polling_past_its_rate_is_closed() {
    let relay = start_relay(ConnectionLimits {
        mailbox_rate_burst: 3,
        mailbox_rate_refill: Duration::from_secs(3600),
        ..ConnectionLimits::default()
    })
    .await;
    let mailbox = MailboxId::generate().unwrap();
    let owner = owner_key();
    let mut client = Client::connect(&relay).await;
    client.mailbox_hello(mailbox).await;
    assert_eq!(
        client.create_mailbox(&relay, mailbox, &owner).await,
        RelayResponse::MailboxCreated
    );
    assert_eq!(
        client.mailbox_auth(mailbox, &owner).await,
        RelayResponse::MailboxAuthenticated
    );
    let poll = RelayRequest::MailboxPoll { after: 0 };
    assert_eq!(
        client.send(&poll).await,
        RelayResponse::MailboxMessages {
            messages: Vec::new(),
            more: false
        }
    );
    assert_eq!(
        refusal(&client.send(&poll).await),
        Some(RelayRefusalCode::RateLimited)
    );
    assert!(client.closed().await);
}

#[tokio::test]
async fn a_relay_with_mailboxes_turned_off_refuses_existing_mailboxes_at_hello() {
    let dir = TempDir::new();
    let store = open_store(&dir, RetentionPolicy::default()).await;
    let mailbox = MailboxId::generate().unwrap();
    let token = RelaySetupToken::generate().unwrap();
    let now = unix_time_ms();
    store.add_setup_token(&token, now + 60_000).await.unwrap();
    store
        .create_mailbox(&mailbox, &owner_key().public_key(), &token, now)
        .await
        .unwrap();
    let off = store.with_mailbox_policy(MailboxPolicy {
        max_mailboxes: 0,
        ..MailboxPolicy::default()
    });
    let relay = start_relay_on(dir, off, ConnectionLimits::default()).await;

    let mut client = Client::connect(&relay).await;
    let response = client
        .send(&RelayRequest::MailboxHello {
            protocol_version: RELAY_PROTOCOL_VERSION,
            mailbox: mailbox.to_hex(),
        })
        .await;
    assert_eq!(refusal(&response), Some(RelayRefusalCode::UnknownMailbox));
    assert!(client.closed().await);
}

async fn write_and_expect_rate_limit(client: &mut Client, message: &[u8]) {
    ganbaru_sync_network::protocol::write_frame(
        &mut client.stream,
        &RelayRequest::MailboxDeposit {
            message: encode_relay_bytes(message),
        },
    )
    .await
    .unwrap();
    let response: RelayResponse = read_frame(&mut client.stream, MAX_CONTROL_BYTES)
        .await
        .unwrap();
    assert_eq!(refusal(&response), Some(RelayRefusalCode::RateLimited));
}

/// The request that creates `mailbox` for `owner` on the authority of `signer`, an admin of
/// `claimant`, with the signatures bound to `binding`.
fn authorized_creation(
    binding: &MailboxBinding,
    claimant: SpaceId,
    signer: &AdminKeyPair,
    owner: &MailboxOwnerKeyPair,
) -> RelayRequest {
    let claim = binding.claim_payload(&claimant, &owner.public_key());
    RelayRequest::MailboxCreateAuthorized {
        claimant: claimant.to_hex(),
        claimant_signer: encode_relay_bytes(signer.public_key().as_bytes()),
        claimant_signature: encode_relay_bytes(&signer.sign(RELAY_MAILBOX_CLAIM_DOMAIN, &claim)),
        owner_key: encode_relay_bytes(owner.public_key().as_bytes()),
        signature: encode_relay_bytes(&owner.sign(RELAY_MAILBOX_CREATE_DOMAIN, &binding.payload())),
    }
}

/// A relay with space 1 claimed by setup token for the returned admin.
async fn relay_with_vault() -> (Relay, AdminKeyPair) {
    let relay = start_relay(ConnectionLimits::default()).await;
    let vault = space_id(1);
    let vault_admin = admin();
    let token = issue_token(&relay).await;
    let mut client = Client::connect(&relay).await;
    client.hello(vault).await;
    assert_eq!(
        client
            .claim(vault, &token, &access(&vault, 1), &vault_admin)
            .await,
        RelayResponse::Claimed { epoch: 1 }
    );
    (relay, vault_admin)
}

#[tokio::test]
async fn a_vault_admin_creates_a_mailbox_its_owner_uses_without_a_token() {
    let (relay, vault_admin) = relay_with_vault().await;
    let mailbox = MailboxId::generate().unwrap();
    let owner = owner_key();
    let mut creator = Client::connect(&relay).await;
    creator.mailbox_hello(mailbox).await;
    let request = authorized_creation(
        &creator.mailbox_binding(mailbox),
        space_id(1),
        &vault_admin,
        &owner,
    );
    assert_eq!(creator.send(&request).await, RelayResponse::MailboxCreated);
    assert_eq!(
        refusal(&creator.send(&request).await),
        Some(RelayRefusalCode::MailboxExists)
    );
    let mut reader = Client::connect(&relay).await;
    reader.mailbox_hello(mailbox).await;
    assert_eq!(
        reader.mailbox_auth(mailbox, &owner).await,
        RelayResponse::MailboxAuthenticated
    );
}

/// `request` with the claimant signature of `source`.
fn with_claimant_signature_of(request: RelayRequest, source: &RelayRequest) -> RelayRequest {
    match (request, source) {
        (
            RelayRequest::MailboxCreateAuthorized {
                claimant,
                claimant_signer,
                owner_key,
                signature,
                ..
            },
            RelayRequest::MailboxCreateAuthorized {
                claimant_signature, ..
            },
        ) => RelayRequest::MailboxCreateAuthorized {
            claimant,
            claimant_signer,
            claimant_signature: claimant_signature.clone(),
            owner_key,
            signature,
        },
        _ => panic!("expected authorized mailbox creations"),
    }
}

#[tokio::test]
async fn authorized_mailbox_creations_check_both_signatures_and_their_connection() {
    let (relay, vault_admin) = relay_with_vault().await;
    let mailbox = MailboxId::generate().unwrap();
    let owner = owner_key();
    let mut client = Client::connect(&relay).await;
    client.mailbox_hello(mailbox).await;
    let binding = client.mailbox_binding(mailbox);

    // A signer outside the vault's admin set, an unknown claimant, and a vault admin naming an
    // unknown claimant.
    for (claimant, signer) in [
        (space_id(1), &admin()),
        (space_id(9), &admin()),
        (space_id(9), &vault_admin),
    ] {
        let request = authorized_creation(&binding, claimant, signer, &owner);
        assert_eq!(
            refusal(&client.send(&request).await),
            Some(RelayRefusalCode::AdminSignature)
        );
    }
    // The claimant's signature names the owner key.
    let valid = authorized_creation(&binding, space_id(1), &vault_admin, &owner);
    let other_owner = authorized_creation(&binding, space_id(1), &vault_admin, &owner_key());
    assert_eq!(
        refusal(
            &client
                .send(&with_claimant_signature_of(other_owner, &valid))
                .await
        ),
        Some(RelayRefusalCode::AdminSignature)
    );

    // Neither signature carries over to another connection. A bad owner signature closes it.
    let mut replayer = Client::connect(&relay).await;
    replayer.mailbox_hello(mailbox).await;
    assert_eq!(
        refusal(&replayer.send(&valid).await),
        Some(RelayRefusalCode::Authentication)
    );
    assert!(replayer.closed().await);
    let mut other = Client::connect(&relay).await;
    other.mailbox_hello(mailbox).await;
    let fresh = other.mailbox_binding(mailbox);
    let current = authorized_creation(&fresh, space_id(1), &vault_admin, &owner);
    assert_eq!(
        refusal(
            &other
                .send(&with_claimant_signature_of(current.clone(), &valid))
                .await
        ),
        Some(RelayRefusalCode::AdminSignature)
    );
    // A space claim signature does not create a mailbox.
    let claim = fresh.claim_payload(&space_id(1), &owner.public_key());
    let mut wrong_domain = current.clone();
    if let RelayRequest::MailboxCreateAuthorized {
        claimant_signature, ..
    } = &mut wrong_domain
    {
        *claimant_signature = encode_relay_bytes(&vault_admin.sign(RELAY_CLAIM_DOMAIN, &claim));
    }
    assert_eq!(
        refusal(&other.send(&wrong_domain).await),
        Some(RelayRefusalCode::AdminSignature)
    );
    assert_eq!(other.send(&current).await, RelayResponse::MailboxCreated);
}
