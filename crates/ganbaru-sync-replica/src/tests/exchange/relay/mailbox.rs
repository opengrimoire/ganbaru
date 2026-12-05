//! Relay mailboxes end to end against an in-process relay: a person creates a mailbox with a
//! setup token and the owner key derived from its person secret, another person deposits a
//! sealed contact request, the owner polls, admits, acknowledges, and removes it, and relay
//! refusals reach the client as relay problems. An admin of a space the relay holds creates a
//! mailbox without a token.

use super::{TestRelay, start_relay};
use crate::relay::mailbox::{
    MailboxConnection, MailboxContent, MailboxInbox, create_mailbox, create_mailbox_authorized,
    deposit_message,
};
use crate::relay::{Claimant, RelayProblem, claim_space};
use crate::tests::block_on;
use ganbaru_contacts::PersonKeyPair;
use ganbaru_server::server::unix_time_ms;
use ganbaru_sync_contracts::mailbox::{ContactRequestBody, MailboxId, mailbox_owner_key};
use ganbaru_sync_contracts::{AdminKeyPair, EncryptionKeyPair, SpaceId, SpaceKey};
use ganbaru_sync_network::dial::LoopbackPolicy;
use ganbaru_sync_network::protocol::relay::{
    RELAY_SETUP_TOKEN_LIFETIME, RelayDepositOutcome, RelaySetupToken,
};

async fn issue_token(relay: &TestRelay) -> RelaySetupToken {
    let token = RelaySetupToken::generate().expect("setup token");
    let lifetime = i64::try_from(RELAY_SETUP_TOKEN_LIFETIME.as_millis()).expect("lifetime");
    relay
        .store
        .add_setup_token(&token, unix_time_ms() + lifetime)
        .await
        .expect("issue setup token");
    token
}

fn contact_request() -> MailboxContent {
    MailboxContent::ContactRequest(ContactRequestBody {
        recipient_card_nonce: [7; 16],
        request_id: "request-relay-1".to_string(),
        requester_card: vec![9; 300],
        signature: [3; 64],
    })
}

#[test]
fn a_contact_request_travels_through_a_relay_mailbox() {
    block_on(async {
        let relay = start_relay("mailbox-round-trip").await;
        let person_secret = [11u8; 32];
        let recipient_keys = EncryptionKeyPair::generate().expect("encryption key");
        let mailbox = MailboxId::generate().expect("mailbox id");
        let owner = mailbox_owner_key(&person_secret, &mailbox).expect("owner key");
        let token = issue_token(&relay).await;
        create_mailbox(
            &relay.target,
            mailbox,
            LoopbackPolicy::Allow,
            &token,
            &owner,
        )
        .await
        .expect("create mailbox");
        // The token is spent, so a second creation names the setup code.
        let error = create_mailbox(
            &relay.target,
            mailbox,
            LoopbackPolicy::Allow,
            &token,
            &owner,
        )
        .await
        .unwrap_err();
        assert_eq!(error.problem, RelayProblem::SetupCodeRefused);

        let sender = PersonKeyPair::from_seed(&[12; 32]).expect("sender key");
        let content = contact_request();
        let sealed = content
            .message(&sender, unix_time_ms())
            .expect("message")
            .seal(&sender, &mailbox, &recipient_keys.public_key())
            .expect("seal");
        assert_eq!(
            deposit_message(&relay.target, mailbox, LoopbackPolicy::Allow, &sealed)
                .await
                .expect("deposit"),
            RelayDepositOutcome::Stored
        );
        assert_eq!(
            deposit_message(&relay.target, mailbox, LoopbackPolicy::Allow, &sealed)
                .await
                .expect("deposit again"),
            RelayDepositOutcome::Duplicate
        );

        // Another device of the same person derives the same owner key from the person secret.
        let again = mailbox_owner_key(&person_secret, &mailbox).expect("owner key");
        let mut connection = MailboxConnection::open(&relay.target, mailbox, LoopbackPolicy::Allow)
            .await
            .expect("open mailbox");
        connection.authenticate(&again).await.expect("authenticate");
        let page = connection.poll(0).await.expect("poll");
        assert!(!page.more);
        let [polled] = page.entries.as_slice() else {
            panic!("expected one message");
        };
        let mut inbox = MailboxInbox::new(mailbox);
        let message = inbox
            .admit(
                polled.sealed.as_ref().expect("framing"),
                &recipient_keys,
                unix_time_ms(),
                |_| false,
            )
            .expect("admit");
        assert_eq!(message.sender, sender.public_key());
        assert_eq!(MailboxContent::of(&message).expect("content"), content);

        connection
            .acknowledge(page.last_seq().expect("sequence"))
            .await
            .expect("acknowledge");
        let page = connection.poll(0).await.expect("poll again");
        assert!(page.entries.is_empty());
        connection.remove().await.expect("remove");

        let error = deposit_message(&relay.target, mailbox, LoopbackPolicy::Allow, &sealed)
            .await
            .unwrap_err();
        assert_eq!(error.problem, RelayProblem::NotClaimed);
    });
}

#[test]
fn a_wrong_person_secret_cannot_read_the_mailbox() {
    block_on(async {
        let relay = start_relay("mailbox-wrong-owner").await;
        let mailbox = MailboxId::generate().expect("mailbox id");
        let owner = mailbox_owner_key(&[11; 32], &mailbox).expect("owner key");
        let token = issue_token(&relay).await;
        create_mailbox(
            &relay.target,
            mailbox,
            LoopbackPolicy::Allow,
            &token,
            &owner,
        )
        .await
        .expect("create mailbox");
        let stranger = mailbox_owner_key(&[13; 32], &mailbox).expect("other key");
        let mut connection = MailboxConnection::open(&relay.target, mailbox, LoopbackPolicy::Allow)
            .await
            .expect("open mailbox");
        let error = connection.authenticate(&stranger).await.unwrap_err();
        assert_eq!(error.problem, RelayProblem::AccessRefused);

        // A loopback relay is refused unless the policy allows it.
        let error = MailboxConnection::open(&relay.target, mailbox, LoopbackPolicy::Reject)
            .await
            .unwrap_err();
        assert_eq!(error.problem, RelayProblem::Unreachable);
    });
}

#[test]
fn a_vault_admin_creates_a_mailbox_on_its_relay_without_a_setup_token() {
    block_on(async {
        let relay = start_relay("mailbox-authorized").await;
        let vault = SpaceId::from_bytes([21; 16]);
        let admin = AdminKeyPair::from_seed(&[22; 32]).expect("admin key");
        let first = SpaceKey::generate(1).expect("space key");
        let token = issue_token(&relay).await;
        claim_space(
            &relay.target,
            vault,
            LoopbackPolicy::Allow,
            &token,
            &first,
            &admin,
            &[admin.public_key()],
        )
        .await
        .expect("claim the vault's space");

        let person_secret = [23u8; 32];
        let mailbox = MailboxId::generate().expect("mailbox id");
        let owner = mailbox_owner_key(&person_secret, &mailbox).expect("owner key");
        let claimant = Claimant {
            space: vault,
            admin: &admin,
        };
        create_mailbox_authorized(
            &relay.target,
            mailbox,
            LoopbackPolicy::Allow,
            &claimant,
            &owner,
        )
        .await
        .expect("create the mailbox");
        let mut connection = MailboxConnection::open(&relay.target, mailbox, LoopbackPolicy::Allow)
            .await
            .expect("open mailbox");
        connection.authenticate(&owner).await.expect("authenticate");
        assert!(connection.poll(0).await.expect("poll").entries.is_empty());

        // The mailbox exists, so creating it again is refused as already claimed.
        let error = create_mailbox_authorized(
            &relay.target,
            mailbox,
            LoopbackPolicy::Allow,
            &claimant,
            &owner,
        )
        .await
        .unwrap_err();
        assert_eq!(error.problem, RelayProblem::AlreadyClaimed);

        // A key outside the space's admin set and a space the relay does not hold get the same
        // admin refusal.
        let other = MailboxId::generate().expect("mailbox id");
        let other_owner = mailbox_owner_key(&person_secret, &other).expect("owner key");
        let stranger = AdminKeyPair::from_seed(&[24; 32]).expect("stranger key");
        for claimant in [
            Claimant {
                space: vault,
                admin: &stranger,
            },
            Claimant {
                space: SpaceId::from_bytes([25; 16]),
                admin: &admin,
            },
        ] {
            let error = create_mailbox_authorized(
                &relay.target,
                other,
                LoopbackPolicy::Allow,
                &claimant,
                &other_owner,
            )
            .await
            .unwrap_err();
            assert_eq!(error.problem, RelayProblem::AdminRefused);
        }
    });
}
