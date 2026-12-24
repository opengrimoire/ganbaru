//! Contact requests and their answers between two people's mailboxes.

use super::*;
use crate::collaboration::known_senders;
use crate::contacts::mailbox::{
    DepositError, MailboxResponseOutcome, due_answers, receive_mailbox_response, send_answers,
};
use crate::contacts::requests::OutgoingRequest;
use chrono::{DateTime, Duration, Utc};
use ganbaru_collaboration::ContactAddress;
use ganbaru_contacts::{CardMailbox, MAILBOX_ID_BYTES, RelayAddress};
use ganbaru_sync_contracts::mailbox::{
    ContactResponseBody, ContactResponseOutcome, MailboxId, SealedMailboxMessage,
};
use ganbaru_sync_replica::relay::mailbox::{
    InboxRefusal, MailboxInbox, person_inbox_key, seal_for_contact,
};
use ganbaru_sync_replica::relay::{RelayError, RelayProblem};
use std::sync::Mutex;

/// What a relay holds: each deposit with the mailbox it names.
#[derive(Default)]
struct Relay {
    deposits: Mutex<Vec<(MailboxId, SealedMailboxMessage)>>,
}

impl Relay {
    fn deposit(
        &self,
        sender: &PersonKeyPair,
        address: &ContactAddress,
        message: &MailboxMessage,
    ) -> Result<(), DepositError> {
        let mailbox = MailboxId::from_bytes(address.mailbox.mailbox_id);
        let sealed = seal_for_contact(message, sender, &mailbox, &address.encryption_key).unwrap();
        self.deposits.lock().unwrap().push((mailbox, sealed));
        Ok(())
    }

    /// Opens every deposit left for `person` as its owner would.
    fn collect(&self, person: &Person, inbox: &mut MailboxInbox) -> Vec<MailboxMessage> {
        let pair = person_inbox_key(&person.key).unwrap();
        let now = store::now().timestamp_millis();
        self.deposits
            .lock()
            .unwrap()
            .iter()
            .filter(|(mailbox, _)| *mailbox == mailbox_of(person))
            .filter_map(|(_, sealed)| inbox.admit(sealed, &pair, now, |_| false).ok())
            .collect()
    }

    fn count(&self) -> usize {
        self.deposits.lock().unwrap().len()
    }
}

fn mailbox_bytes(person: &Person) -> [u8; MAILBOX_ID_BYTES] {
    let mut id = [0u8; MAILBOX_ID_BYTES];
    id.copy_from_slice(&person.nonce()[..MAILBOX_ID_BYTES]);
    id
}

fn mailbox_of(person: &Person) -> MailboxId {
    MailboxId::from_bytes(mailbox_bytes(person))
}

/// The card `person` hands out when a relay holds their mailbox and no LAN address is known.
fn mailbox_card(person: &Person) -> SignedCard {
    let mut card = person.card().card;
    card.endpoint_hint = String::new();
    card.coordinator_fingerprint = None;
    card.mailbox = Some(CardMailbox {
        relay_address: RelayAddress::parse("relay.example.org:443").unwrap(),
        relay_pin: [5; 32],
        mailbox_id: mailbox_bytes(person),
    });
    sign_card(&card, &person.key).unwrap()
}

fn failure(problem: RelayProblem, sent: bool) -> DepositError {
    DepositError {
        error: RelayError::new(problem, "refused"),
        sent,
    }
}

/// Sends a request from `requester`, whose card is `own_card`, to `recipient` as the command
/// does. `delivered` is whether `relay` takes the message, and `problem` what the sender sees.
async fn send_by_mailbox(
    pool: &SqlitePool,
    relay: &Relay,
    (requester, own_card): (&Person, &SignedCard),
    recipient: &Person,
    delivered: bool,
    problem: Option<DepositError>,
    now: DateTime<Utc>,
) -> Result<String, ContactsError> {
    let card = mailbox_card(recipient);
    let text = card.text();
    let trust = (TrustKind::UntilRevoked, TrustKind::NotAllowed);
    let request = OutgoingRequest::prepare(pool, &card, &text, trust.0, trust.1, now).await?;
    let signature = requester
        .key
        .sign(&request_signature_payload(&recipient.nonce(), &request.id));
    let id = request.id.clone();
    mailbox::deliver_request(
        pool,
        &requester.key,
        own_card,
        &request,
        signature,
        async |address, message| {
            assert!(
                store::request_by_id(pool, &id).await.unwrap().is_some(),
                "the row is stored before the message leaves"
            );
            if delivered {
                relay.deposit(&requester.key, &address, &message)?;
            }
            problem.map_or(Ok(()), Err)
        },
    )
    .await?;
    Ok(id)
}

async fn sent_ids(pool: &SqlitePool) -> Vec<String> {
    let rows = store::pending_requests(pool, RequestDirection::Sent, store::now())
        .await
        .unwrap();
    rows.into_iter().map(|row| row.id).collect()
}

/// Sends a request from `requester` to `recipient` through `relay` under a known id.
async fn request_by_relay(
    pool: &SqlitePool,
    relay: &Relay,
    requester: &Person,
    recipient: &Person,
    id: &str,
) {
    let card = mailbox_card(recipient);
    let signature = requester
        .key
        .sign(&request_signature_payload(&recipient.nonce(), id));
    let text = card.text();
    let trust = (TrustKind::UntilRevoked, TrustKind::NotAllowed);
    let mut request = OutgoingRequest::prepare(pool, &card, &text, trust.0, trust.1, store::now())
        .await
        .unwrap();
    request.id = id.to_string();
    request.stored_before = false;
    mailbox::deliver_request(
        pool,
        &requester.key,
        &mailbox_card(requester),
        &request,
        signature,
        async |address, message| relay.deposit(&requester.key, &address, &message),
    )
    .await
    .unwrap();
}

async fn store_sent(pool: &SqlitePool, card: &SignedCard, id: &str, now: DateTime<Utc>) {
    requests::insert_sent_request(
        pool,
        card,
        &card.text(),
        id,
        TrustKind::UntilRevoked,
        TrustKind::NotAllowed,
        now,
    )
    .await
    .unwrap();
}

/// Stores a request from `requester` that arrived through the mailbox of `recipient`, and
/// returns its row.
async fn admit_by_mailbox(
    pool: &SqlitePool,
    requester: &Person,
    card: SignedCard,
    recipient: &Person,
    id: &str,
) -> store::RequestRow {
    let body = ContactRequestBody {
        recipient_card_nonce: recipient.nonce(),
        request_id: id.to_string(),
        requester_card: card.bytes,
        signature: requester
            .key
            .sign(&request_signature_payload(&recipient.nonce(), id)),
    };
    let message = MailboxMessage::new(
        MailboxMessageKind::ContactRequest,
        requester.key.public_key(),
        store::now().timestamp_millis(),
        body.encode().unwrap(),
    )
    .unwrap();
    assert_eq!(
        receive_by_mailbox(pool, recipient, &message).await,
        MailboxRequestOutcome::Admitted
    );
    received_row(pool, requester, id).await
}

async fn received_row(pool: &SqlitePool, requester: &Person, id: &str) -> store::RequestRow {
    let key = requester.key.public_key().to_text();
    let row = store::received_request_by_peer(pool, &key, id)
        .await
        .unwrap()
        .unwrap();
    store::request_by_id(pool, &row.id).await.unwrap().unwrap()
}

async fn accept(pool: &SqlitePool, row: &store::RequestRow) {
    requests::accept_request(
        pool,
        &row.id,
        row.revision,
        TrustKind::NotAllowed,
        TrustKind::NotAllowed,
        store::now(),
    )
    .await
    .unwrap();
}

async fn decline(pool: &SqlitePool, row: &store::RequestRow) {
    requests::close_request(
        pool,
        &row.id,
        row.revision,
        requests::RequestClosure::Decline,
    )
    .await
    .unwrap();
}

/// Sends the due answers of `person` into `relay`, or fails each with `problem`.
async fn answer(
    pool: &SqlitePool,
    relay: &Relay,
    person: &Person,
    now: DateTime<Utc>,
    problem: Option<RelayProblem>,
) -> usize {
    let due = due_answers(pool, now).await.unwrap();
    let count = due.len();
    let card = mailbox_card(person);
    send_answers(
        pool,
        &person.key,
        Ok(&card),
        due,
        now,
        async |address, message| match problem {
            Some(problem) => Err(failure(problem, false)),
            None => relay.deposit(&person.key, &address, &message),
        },
    )
    .await
    .unwrap();
    count
}

fn response(sender: &Person, id: &str, outcome: ContactResponseOutcome) -> MailboxMessage {
    response_of(
        sender,
        ContactResponseBody {
            request_id: id.to_string(),
            outcome,
        }
        .encode()
        .unwrap(),
    )
}

fn response_of(sender: &Person, body: Vec<u8>) -> MailboxMessage {
    MailboxMessage::new(
        MailboxMessageKind::ContactResponse,
        sender.key.public_key(),
        store::now().timestamp_millis(),
        body,
    )
    .unwrap()
}

fn accepting(sender: &Person, card: &Person, id: &str) -> MailboxMessage {
    response(
        sender,
        id,
        ContactResponseOutcome::Accepted {
            recipient_card: mailbox_card(card).bytes,
        },
    )
}

async fn receive(
    pool: &SqlitePool,
    message: &MailboxMessage,
    now: DateTime<Utc>,
) -> MailboxResponseOutcome {
    receive_mailbox_response(pool, message, now).await.unwrap()
}

async fn state_of(pool: &SqlitePool, id: &str) -> String {
    store::request_by_id(pool, id).await.unwrap().unwrap().state
}

async fn assert_refused(pool: &SqlitePool, message: &MailboxMessage, now: DateTime<Utc>) {
    let outcome = receive(pool, message, now).await;
    assert!(
        matches!(outcome, MailboxResponseOutcome::Refused(_)),
        "{outcome:?}"
    );
    let added = store::list_contacts(pool).await.unwrap();
    assert!(added.is_empty(), "a refused response adds nobody");
}

/// Two people with a mailbox each, and a vault each.
struct Pair {
    ada: Person,
    ben: Person,
    ada_pool: SqlitePool,
    ben_pool: SqlitePool,
    relay: Relay,
    ada_inbox: MailboxInbox,
    ben_inbox: MailboxInbox,
}

impl Pair {
    async fn new() -> Self {
        let (ada, ben) = (Person::new("Ada"), Person::new("Ben"));
        Self {
            ada_inbox: MailboxInbox::new(mailbox_of(&ada)),
            ben_inbox: MailboxInbox::new(mailbox_of(&ben)),
            ada_pool: migrated_memory_pool().await,
            ben_pool: migrated_memory_pool().await,
            relay: Relay::default(),
            ada,
            ben,
        }
    }

    /// Ada asks Ben, and Ben's pass reads the request.
    async fn request(&mut self, id: &str) -> store::RequestRow {
        request_by_relay(&self.ada_pool, &self.relay, &self.ada, &self.ben, id).await;
        for message in self.relay.collect(&self.ben, &mut self.ben_inbox) {
            receive_by_mailbox(&self.ben_pool, &self.ben, &message).await;
        }
        received_row(&self.ben_pool, &self.ada, id).await
    }

    /// Ben's pass sends what he owes, and Ada's pass reads it.
    async fn reply(&mut self) -> Vec<MailboxResponseOutcome> {
        answer(&self.ben_pool, &self.relay, &self.ben, store::now(), None).await;
        let mut outcomes = Vec::new();
        for message in self.relay.collect(&self.ada, &mut self.ada_inbox) {
            outcomes.push(receive(&self.ada_pool, &message, store::now()).await);
        }
        outcomes
    }
}

#[tokio::test]
async fn a_request_and_its_acceptance_cross_two_mailboxes() {
    let mut pair = Pair::new().await;
    let row = pair.request("contact-one").await;
    assert_eq!(row.state, "pending");
    assert!(
        pair.reply().await.is_empty(),
        "an unanswered request sends nothing"
    );

    accept(&pair.ben_pool, &row).await;
    assert_eq!(pair.reply().await, vec![MailboxResponseOutcome::Applied]);

    assert_eq!(state_of(&pair.ada_pool, "contact-one").await, "accepted");
    let contacts = store::list_contacts(&pair.ada_pool).await.unwrap();
    assert_eq!(contacts.len(), 1);
    assert_eq!(contacts[0].public_key, pair.ben.key.public_key().to_text());
    assert_eq!(contacts[0].invite_trust, "until_revoked");
    assert_eq!(
        contacts[0].message_trust, "not_allowed",
        "trust is what the sender of the request chose"
    );
    let sent = pair.relay.count();
    assert!(pair.reply().await.is_empty());
    assert_eq!(pair.relay.count(), sent, "an answer is sent once");
}

#[tokio::test]
async fn a_declined_answer_closes_the_request_and_adds_nobody() {
    let mut pair = Pair::new().await;
    let row = pair.request("contact-one").await;
    decline(&pair.ben_pool, &row).await;

    assert_eq!(pair.reply().await, vec![MailboxResponseOutcome::Applied]);
    assert_eq!(state_of(&pair.ada_pool, "contact-one").await, "declined");
    assert!(
        store::list_contacts(&pair.ada_pool)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn a_blocked_requester_is_never_answered() {
    let mut pair = Pair::new().await;
    pair.request("contact-one").await;
    let ada = pair.ada.key.public_key().to_text();
    requests::block_person(&pair.ben_pool, &ada, store::now())
        .await
        .unwrap();
    assert!(pair.reply().await.is_empty());

    request_by_relay(
        &pair.ada_pool,
        &pair.relay,
        &pair.ada,
        &pair.ben,
        "contact-two",
    )
    .await;
    for message in pair.relay.collect(&pair.ben, &mut pair.ben_inbox) {
        receive_by_mailbox(&pair.ben_pool, &pair.ben, &message).await;
    }
    assert!(pair.reply().await.is_empty());
}

#[tokio::test]
async fn a_replayed_deposit_is_admitted_once() {
    let mut pair = Pair::new().await;
    pair.request("contact-one").await;
    let (_, sealed) = pair.relay.deposits.lock().unwrap()[0].clone();
    let key = person_inbox_key(&pair.ben.key).unwrap();
    let again = pair
        .ben_inbox
        .admit(&sealed, &key, store::now().timestamp_millis(), |_| false);
    assert!(matches!(again, Err(InboxRefusal::Replayed)));
}

#[tokio::test]
async fn a_request_delivered_on_both_paths_is_one_request() {
    let pool = migrated_memory_pool().await;
    let (recipient, requester) = (Person::new("Recipient"), Person::new("Requester"));
    deliver(&pool, &recipient, &requester, "contact-one").await;
    let message = mailbox_request(&requester, &requester, &recipient.nonce(), "contact-one");
    receive_by_mailbox(&pool, &recipient, &message).await;
    assert_eq!(peer_ids(&pool).await, vec!["contact-one".to_string()]);
}

#[tokio::test]
async fn a_relay_refusal_surfaces_instead_of_a_sent_request() {
    let (requester, recipient) = (Person::new("Requester"), Person::new("Recipient"));
    for (problem, code) in [
        (failure(RelayProblem::MailboxFull, true), "mailbox_full"),
        (failure(RelayProblem::Busy, true), "recipient_unreachable"),
        (
            failure(RelayProblem::Unreachable, false),
            "recipient_unreachable",
        ),
        (failure(RelayProblem::Failed, false), "failed"),
    ] {
        let pool = migrated_memory_pool().await;
        let relay = Relay::default();
        let own_card = mailbox_card(&requester);
        let sender = (&requester, &own_card);
        let now = store::now();
        let error =
            send_by_mailbox(&pool, &relay, sender, &recipient, false, Some(problem), now).await;
        assert_eq!(
            serde_json::to_value(error.unwrap_err()).unwrap()["code"],
            code
        );
        assert!(sent_ids(&pool).await.is_empty());

        // A request an earlier attempt may have delivered outlives a later refusal.
        let lost = failure(RelayProblem::Unreachable, true);
        send_by_mailbox(&pool, &relay, sender, &recipient, true, Some(lost), now)
            .await
            .unwrap_err();
        let kept = sent_ids(&pool).await;
        assert_eq!(kept.len(), 1);
        let full = failure(RelayProblem::MailboxFull, true);
        send_by_mailbox(&pool, &relay, sender, &recipient, false, Some(full), now)
            .await
            .unwrap_err();
        assert_eq!(sent_ids(&pool).await, kept);
    }
}

#[tokio::test]
async fn a_refusal_of_a_new_card_keeps_the_request_to_the_older_one() {
    let pool = migrated_memory_pool().await;
    let relay = Relay::default();
    let (requester, recipient) = (Person::new("Requester"), Person::new("Recipient"));
    let mut older = mailbox_card(&recipient).card;
    older.display_name = "Earlier name".to_string();
    let older = sign_card(&older, &recipient.key).unwrap();
    let now = store::now();
    store_sent(&pool, &older, "contact-older", now).await;

    let own_card = mailbox_card(&requester);
    let sender = (&requester, &own_card);
    let full = failure(RelayProblem::MailboxFull, true);
    send_by_mailbox(&pool, &relay, sender, &recipient, false, Some(full), now)
        .await
        .unwrap_err();
    assert_eq!(sent_ids(&pool).await, vec!["contact-older".to_string()]);

    let id = send_by_mailbox(&pool, &relay, sender, &recipient, true, None, now)
        .await
        .unwrap();
    assert_eq!(
        sent_ids(&pool).await,
        vec![id],
        "a delivered one replaces it"
    );
}

#[tokio::test]
async fn a_lost_reply_keeps_the_request_and_its_retry_is_the_same_one() {
    let mut pair = Pair::new().await;
    let own_card = mailbox_card(&pair.ada);
    let now = store::now();
    for problem in [RelayProblem::Unreachable, RelayProblem::Refused] {
        send_by_mailbox(
            &pair.ada_pool,
            &pair.relay,
            (&pair.ada, &own_card),
            &pair.ben,
            true,
            Some(failure(problem, true)),
            now,
        )
        .await
        .unwrap_err();
    }
    let sent = sent_ids(&pair.ada_pool).await;
    assert_eq!(sent.len(), 1);
    let id = send_by_mailbox(
        &pair.ada_pool,
        &pair.relay,
        (&pair.ada, &own_card),
        &pair.ben,
        true,
        None,
        now + Duration::hours(1),
    )
    .await
    .unwrap();
    assert_eq!(sent, vec![id.clone()]);

    for message in pair.relay.collect(&pair.ben, &mut pair.ben_inbox) {
        receive_by_mailbox(&pair.ben_pool, &pair.ben, &message).await;
    }
    assert_eq!(peer_ids(&pair.ben_pool).await, vec![id.clone()]);
    let row = received_row(&pair.ben_pool, &pair.ada, &id).await;
    let asked = store::request_by_id(&pair.ada_pool, &id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        row.expires_at, asked.expires_at,
        "both sides lapse together"
    );
    accept(&pair.ben_pool, &row).await;
    assert_eq!(pair.reply().await, vec![MailboxResponseOutcome::Applied]);
    assert_eq!(state_of(&pair.ada_pool, &id).await, "accepted");
}

#[tokio::test]
async fn a_retry_carries_the_trust_chosen_last_once_it_may_have_arrived() {
    let pool = migrated_memory_pool().await;
    let relay = Relay::default();
    let (requester, recipient) = (Person::new("Requester"), Person::new("Recipient"));
    let card = mailbox_card(&recipient);
    let text = card.text();
    let now = store::now();
    let id = "contact-one";
    requests::insert_sent_request(
        &pool,
        &card,
        &text,
        id,
        TrustKind::NotAllowed,
        TrustKind::NotAllowed,
        now,
    )
    .await
    .unwrap();
    let own_card = mailbox_card(&requester);
    let sender = (&requester, &own_card);
    for (problem, trust) in [
        (failure(RelayProblem::Busy, true), "not_allowed"),
        (failure(RelayProblem::Unreachable, true), "until_revoked"),
    ] {
        send_by_mailbox(&pool, &relay, sender, &recipient, false, Some(problem), now)
            .await
            .unwrap_err();
        let row = store::request_by_id(&pool, id).await.unwrap().unwrap();
        assert_eq!(row.invite_trust, trust);
    }
}

#[tokio::test]
async fn a_person_without_a_mailbox_sends_no_request_by_mailbox() {
    let pool = migrated_memory_pool().await;
    let relay = Relay::default();
    let (requester, recipient) = (Person::new("Requester"), Person::new("Recipient"));
    let own_card = requester.card();
    let sender = (&requester, &own_card);
    let error = send_by_mailbox(&pool, &relay, sender, &recipient, true, None, store::now())
        .await
        .unwrap_err();
    assert_eq!(
        serde_json::to_value(error).unwrap()["code"],
        "own_mailbox_missing"
    );
    assert_eq!(relay.count(), 0);
    assert!(sent_ids(&pool).await.is_empty());
}

#[tokio::test]
async fn a_request_read_late_lapses_when_its_sender_stops_waiting() {
    let pool = migrated_memory_pool().await;
    let (recipient, requester) = (Person::new("Recipient"), Person::new("Requester"));
    let sent = store::now();
    let message = mailbox_request(&requester, &requester, &recipient.nonce(), "contact-one");
    let polled = sent + Duration::days(requests::REQUEST_TTL_DAYS - 1);
    mailbox::receive_mailbox_request(&pool, &recipient.identity, &message, polled)
        .await
        .unwrap();
    let row = received_row(&pool, &requester, "contact-one").await;
    let late = sent + Duration::days(requests::REQUEST_TTL_DAYS + 3);
    let trust = TrustKind::NotAllowed;
    requests::accept_request(&pool, &row.id, row.revision, trust, trust, late)
        .await
        .unwrap_err();
    assert!(store::list_contacts(&pool).await.unwrap().is_empty());
}

#[tokio::test]
async fn an_answer_that_cannot_be_made_holds_no_other() {
    let pool = migrated_memory_pool().await;
    let relay = Relay::default();
    let recipient = Person::new("Recipient");
    let (welcome, unwelcome) = (Person::new("Welcome"), Person::new("Unwelcome"));
    let card = mailbox_card(&welcome);
    let row = admit_by_mailbox(&pool, &welcome, card, &recipient, "contact-one").await;
    accept(&pool, &row).await;
    let card = mailbox_card(&unwelcome);
    let row = admit_by_mailbox(&pool, &unwelcome, card, &recipient, "contact-two").await;
    decline(&pool, &row).await;

    let now = store::now();
    let due = due_answers(&pool, now).await.unwrap();
    assert_eq!(due.len(), 2);
    let unsigned = Err("the key is unavailable");
    send_answers(
        &pool,
        &recipient.key,
        unsigned,
        due,
        now,
        async |address, message| relay.deposit(&recipient.key, &address, &message),
    )
    .await
    .unwrap();
    assert_eq!(relay.count(), 1, "the declined answer went out");
    assert!(due_answers(&pool, now).await.unwrap().is_empty());

    let later = now + Duration::minutes(1);
    assert_eq!(answer(&pool, &relay, &recipient, later, None).await, 1);
    assert_eq!(relay.count(), 2, "the acceptance follows");
}

#[tokio::test]
async fn an_acceptance_is_not_sent_to_a_removed_contact() {
    let mut pair = Pair::new().await;
    let row = pair.request("contact-one").await;
    accept(&pair.ben_pool, &row).await;
    sqlx::query("DELETE FROM contacts")
        .execute(&pair.ben_pool)
        .await
        .unwrap();

    let sent = pair.relay.count();
    assert!(pair.reply().await.is_empty());
    assert_eq!(pair.relay.count(), sent);
}

#[tokio::test]
async fn a_person_blocked_after_being_asked_is_not_added_by_their_answer() {
    let recipient = Person::new("Recipient");
    let key = recipient.key.public_key().to_text();
    for closes_request in [true, false] {
        let pool = migrated_memory_pool().await;
        let now = store::now();
        store_sent(&pool, &mailbox_card(&recipient), "contact-one", now).await;
        requests::block_person(&pool, &key, now).await.unwrap();
        if !closes_request {
            // An enrolled device's request row can arrive after the block.
            store_sent(&pool, &mailbox_card(&recipient), "contact-two", now).await;
        }

        for id in ["contact-one", "contact-two"] {
            receive(&pool, &accepting(&recipient, &recipient, id), now).await;
        }
        let contact = store::contact_by_key(&pool, &key).await.unwrap().unwrap();
        assert_eq!(contact.state, "blocked");
        assert!(sent_ids(&pool).await.is_empty());
        for row in store::list_contacts(&pool).await.unwrap() {
            assert_eq!(row.state, "blocked");
        }
    }
}

#[tokio::test]
async fn a_response_counts_only_for_a_pending_request_sent_to_its_sender() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    let stranger = Person::new("Stranger");
    let now = store::now();
    store_sent(&pool, &mailbox_card(&recipient), "contact-one", now).await;

    for message in [
        accepting(&recipient, &recipient, "contact-other"),
        accepting(&stranger, &stranger, "contact-one"),
        accepting(&stranger, &recipient, "contact-one"),
        accepting(&recipient, &stranger, "contact-one"),
        response(&stranger, "contact-one", ContactResponseOutcome::Declined),
    ] {
        assert_refused(&pool, &message, now).await;
        assert_eq!(state_of(&pool, "contact-one").await, "pending");
    }

    let late = now + Duration::days(requests::REQUEST_TTL_DAYS) + Duration::seconds(1);
    let message = accepting(&recipient, &recipient, "contact-one");
    assert_refused(&pool, &message, late).await;
    assert_eq!(state_of(&pool, "contact-one").await, "pending");
}

#[tokio::test]
async fn a_response_is_accepted_once() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    let now = store::now();
    store_sent(&pool, &mailbox_card(&recipient), "contact-one", now).await;
    let declined = response(&recipient, "contact-one", ContactResponseOutcome::Declined);
    assert_eq!(
        receive(&pool, &declined, now).await,
        MailboxResponseOutcome::Applied
    );

    let accepted = accepting(&recipient, &recipient, "contact-one");
    assert_refused(&pool, &accepted, now).await;
    assert_eq!(state_of(&pool, "contact-one").await, "declined");
}

#[tokio::test]
async fn a_response_to_a_cancelled_request_adds_nobody() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    let now = store::now();
    store_sent(&pool, &mailbox_card(&recipient), "contact-one", now).await;
    let row = store::request_by_id(&pool, "contact-one")
        .await
        .unwrap()
        .unwrap();
    requests::close_request(
        &pool,
        "contact-one",
        row.revision,
        requests::RequestClosure::Cancel,
    )
    .await
    .unwrap();

    let message = accepting(&recipient, &recipient, "contact-one");
    assert_refused(&pool, &message, now).await;
}

#[tokio::test]
async fn a_received_request_is_not_answered_by_its_own_requester() {
    let pool = migrated_memory_pool().await;
    let (recipient, requester) = (Person::new("Recipient"), Person::new("Requester"));
    let card = mailbox_card(&requester);
    let row = admit_by_mailbox(&pool, &requester, card, &recipient, "contact-one").await;

    for id in [row.id.as_str(), "contact-one"] {
        let message = accepting(&requester, &requester, id);
        assert_refused(&pool, &message, store::now()).await;
    }
    assert_eq!(state_of(&pool, &row.id).await, "pending");
}

#[tokio::test]
async fn malformed_responses_change_nothing() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    let now = store::now();
    store_sent(&pool, &mailbox_card(&recipient), "contact-one", now).await;
    let whole = accepting(&recipient, &recipient, "contact-one").body;

    for length in 0..whole.len() {
        let message = response_of(&recipient, whole[..length].to_vec());
        assert_refused(&pool, &message, now).await;
    }
    let mut trailing = whole.clone();
    trailing.push(0);
    assert_refused(&pool, &response_of(&recipient, trailing), now).await;
    for index in 0..whole.len() {
        let mut flipped = whole.clone();
        flipped[index] ^= 0xff;
        assert_refused(&pool, &response_of(&recipient, flipped), now).await;
    }
    assert_eq!(state_of(&pool, "contact-one").await, "pending");
}

#[tokio::test]
async fn a_failed_answer_waits_longer_each_time_and_ends_with_its_request() {
    let pool = migrated_memory_pool().await;
    let relay = Relay::default();
    let (recipient, requester) = (Person::new("Recipient"), Person::new("Requester"));
    let card = mailbox_card(&requester);
    let row = admit_by_mailbox(&pool, &requester, card, &recipient, "contact-one").await;
    accept(&pool, &row).await;
    let mut now = store::now();

    for minutes in [1, 2, 4] {
        let problem = Some(RelayProblem::Unreachable);
        assert_eq!(answer(&pool, &relay, &recipient, now, problem).await, 1);
        let wait = Duration::minutes(minutes);
        let early = now + wait - Duration::seconds(1);
        assert!(due_answers(&pool, early).await.unwrap().is_empty());
        now += wait;
    }
    let late = now + Duration::days(requests::REQUEST_TTL_DAYS);
    assert!(due_answers(&pool, late).await.unwrap().is_empty());
    assert!(
        due_answers(&pool, now).await.unwrap().is_empty(),
        "an answer past its request's deadline is forgotten"
    );
}

#[tokio::test]
async fn one_pass_sends_a_bounded_number_of_answers() {
    let pool = migrated_memory_pool().await;
    let relay = Relay::default();
    let recipient = Person::new("Recipient");
    let requesters: Vec<Person> = (0..6).map(|_| Person::new("Many")).collect();
    for (index, requester) in requesters.iter().enumerate() {
        let id = format!("contact-{index}");
        let card = mailbox_card(requester);
        let row = admit_by_mailbox(&pool, requester, card, &recipient, &id).await;
        decline(&pool, &row).await;
    }
    let now = store::now();
    let failed = Some(RelayProblem::Unreachable);
    assert_eq!(answer(&pool, &relay, &recipient, now, failed).await, 4);
    assert_eq!(
        answer(&pool, &relay, &recipient, now, None).await,
        2,
        "requesters whose relays fail do not hold back the others"
    );
}

#[tokio::test]
async fn only_a_request_that_came_by_mailbox_is_answered_by_mailbox() {
    let pool = migrated_memory_pool().await;
    let relay = Relay::default();
    let recipient = Person::new("Recipient");
    let by_lan = Person::new("Lan");
    let reply = requests::receive_request(
        &pool,
        &recipient.identity,
        store::now(),
        &encode_nonce(&recipient.nonce()),
        &mailbox_card(&by_lan).text(),
        "contact-lan",
        &by_lan.request_signature(&recipient.nonce(), "contact-lan"),
    )
    .await
    .unwrap();
    assert_eq!(reply, received("contact-lan"));
    let row = received_row(&pool, &by_lan, "contact-lan").await;
    accept(&pool, &row).await;
    assert!(due_answers(&pool, store::now()).await.unwrap().is_empty());

    // A requester without a mailbox polls over the LAN, so the debt is dropped.
    let no_mailbox = Person::new("No mailbox");
    let card = no_mailbox.card();
    let row = admit_by_mailbox(&pool, &no_mailbox, card, &recipient, "contact-two").await;
    decline(&pool, &row).await;
    let now = store::now();
    assert_eq!(answer(&pool, &relay, &recipient, now, None).await, 1);
    assert_eq!(relay.count(), 0);
    assert!(due_answers(&pool, now).await.unwrap().is_empty());
}

#[tokio::test]
async fn strangers_never_displace_a_known_persons_request() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    let asked = Person::new("Asked");
    store_sent(&pool, &mailbox_card(&asked), "contact-sent", store::now()).await;
    deliver(&pool, &recipient, &asked, "contact-known").await;

    let cap = usize::try_from(MAX_PENDING_RECEIVED).unwrap();
    for index in 0..cap + 2 {
        let stranger = Person::new("Stranger");
        let id = format!("contact-{index:03}");
        deliver(&pool, &recipient, &stranger, &id).await;
    }

    let ids = peer_ids(&pool).await;
    assert_eq!(ids.len(), cap);
    assert!(ids.contains(&"contact-known".to_string()));
    assert!(
        !ids.contains(&"contact-000".to_string()),
        "the oldest stranger gives way"
    );
}

#[tokio::test]
async fn a_stranger_is_dropped_when_known_people_fill_the_list() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    let cap = usize::try_from(MAX_PENDING_RECEIVED).unwrap();
    for index in 0..cap {
        let known = Person::new("Known");
        let sent = format!("sent-{index:03}");
        store_sent(&pool, &mailbox_card(&known), &sent, store::now()).await;
        let id = format!("contact-{index:03}");
        deliver(&pool, &recipient, &known, &id).await;
    }

    let stranger = Person::new("Stranger");
    assert_eq!(
        deliver(&pool, &recipient, &stranger, "contact-stranger").await,
        received("contact-stranger"),
        "the stranger cannot tell"
    );
    let ids = peer_ids(&pool).await;
    assert_eq!(ids.len(), cap);
    assert!(!ids.contains(&"contact-stranger".to_string()));
}

#[tokio::test]
async fn a_person_who_names_a_mailbox_is_not_reported_unavailable() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    let mut requester = Person::new("Requester").identity;
    let (_, key) = PersonKeyPair::generate().unwrap();
    requester.public_key = key.public_key();
    requester.key = Some(key);
    store_sent(&pool, &mailbox_card(&recipient), "by-mailbox", store::now()).await;
    assert!(
        requests::poll_sent_requests(&pool, &requester)
            .await
            .unwrap()
    );
    let row = store::request_by_id(&pool, "by-mailbox")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.last_error_code, None);
}

#[tokio::test]
async fn the_inbox_knows_contacts_and_the_people_who_owe_an_answer() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    let (contact, asked) = (Person::new("Contact"), Person::new("Asked"));
    let stranger = Person::new("Stranger");
    let now = store::now();
    insert_contact_with_card(&pool, &contact, &contact.card().text()).await;
    store_sent(&pool, &mailbox_card(&asked), "contact-sent", now).await;
    deliver(&pool, &recipient, &stranger, "contact-one").await;

    let known = known_senders(&pool, now).await.unwrap();
    assert_eq!(
        known,
        [contact.key.public_key(), asked.key.public_key()].into()
    );
    let late = now + Duration::days(requests::REQUEST_TTL_DAYS + 1);
    assert_eq!(
        known_senders(&pool, late).await.unwrap(),
        [contact.key.public_key()].into(),
        "an expired request leaves nobody known"
    );
}
