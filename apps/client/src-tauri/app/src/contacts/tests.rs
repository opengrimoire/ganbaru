use super::ContactsError;
use super::collaboration;
use super::identity::LocalIdentity;
use super::mailbox::{self, MailboxRequestOutcome};
use super::requests::{
    self, CARD_REVOKED_CODE, INVALID_REQUEST_CODE, MAX_PENDING_RECEIVED, PeerReply, StatusOutcome,
};
use super::store::{self, ContactState, NewContact, RequestDirection, TrustGrant};
use crate::sync::lan::protocol::{ContactRequestOutcome, ControlMessage};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ganbaru_collaboration::CollaborationError;
use ganbaru_contacts::{
    CARD_NONCE_BYTES, ContactCard, PersonEncryptionKey, PersonKeyPair, SignedCard, TrustKind,
    decode_card, encode_nonce, random_bytes, request_signature_payload, sign_card,
    status_signature_payload,
};
use ganbaru_sync_contracts::mailbox::{ContactRequestBody, MailboxMessage, MailboxMessageKind};
use sqlx::SqlitePool;

mod mailbox_exchange;

pub(crate) async fn migrated_memory_pool() -> SqlitePool {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    sqlx::raw_sql("PRAGMA foreign_keys=ON")
        .execute(&pool)
        .await
        .unwrap();
    ganbaru_db::test_support::apply_migrated_template(&pool)
        .await
        .unwrap();
    pool
}

struct Person {
    key: PersonKeyPair,
    identity: LocalIdentity,
    name: &'static str,
}

impl Person {
    fn new(name: &'static str) -> Self {
        let (_, key) = PersonKeyPair::generate().unwrap();
        let mut card_nonce = [0u8; CARD_NONCE_BYTES];
        random_bytes(&mut card_nonce).unwrap();
        let identity = LocalIdentity {
            public_key: key.public_key(),
            card_nonce: Some(card_nonce),
            card_revision: 1,
            key: None,
        };
        Self {
            key,
            identity,
            name,
        }
    }

    /// The nonce of the card this person hands out.
    fn nonce(&self) -> [u8; CARD_NONCE_BYTES] {
        self.identity.card_nonce.unwrap()
    }

    fn card(&self) -> SignedCard {
        self.card_with_full_name("")
    }

    /// The card this person hands out, sharing `full_name`.
    fn card_with_full_name(&self, full_name: &str) -> SignedCard {
        sign_card(
            &ContactCard {
                public_key: self.key.public_key(),
                display_name: self.name.to_string(),
                color: 7,
                full_name: full_name.to_string(),
                nonce: self.nonce(),
                endpoint_hint: "127.0.0.1:43821".to_string(),
                coordinator_fingerprint: Some([9u8; 32]),
                encryption_key: self.key.encryption_key_pair().public_key(),
                mailbox: None,
                issued_at_ms: 1_700_000_000_000,
            },
            &self.key,
        )
        .unwrap()
    }

    fn request_signature(
        &self,
        recipient_nonce: &[u8; CARD_NONCE_BYTES],
        request_id: &str,
    ) -> String {
        let payload = request_signature_payload(recipient_nonce, request_id);
        URL_SAFE_NO_PAD.encode(self.key.sign(&payload))
    }

    fn status_signature(&self, request_id: &str, issued_at_ms: i64) -> String {
        let payload = status_signature_payload(request_id, issued_at_ms);
        URL_SAFE_NO_PAD.encode(self.key.sign(&payload))
    }
}

async fn deliver(
    pool: &SqlitePool,
    recipient: &Person,
    requester: &Person,
    request_id: &str,
) -> PeerReply {
    requests::receive_request(
        pool,
        &recipient.identity,
        store::now(),
        &encode_nonce(&recipient.nonce()),
        &requester.card().text(),
        request_id,
        &requester.request_signature(&recipient.nonce(), request_id),
    )
    .await
    .unwrap()
}

/// The requester-chosen ids of stored received rows, newest first.
async fn peer_ids(pool: &SqlitePool) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT peer_request_id FROM contact_requests WHERE peer_request_id IS NOT NULL
         ORDER BY created_at DESC, id",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

fn received(request_id: &str) -> PeerReply {
    PeerReply::Received {
        request_id: request_id.to_string(),
    }
}

#[test]
fn a_closure_names_its_direction_and_a_final_state() {
    use requests::RequestClosure::{Cancel, Decline};
    use store::{ClosedRequestState, RequestState};
    assert_eq!(Decline.direction(), RequestDirection::Received);
    assert_eq!(Decline.target(), ClosedRequestState::Declined);
    assert_eq!(Cancel.direction(), RequestDirection::Sent);
    assert_eq!(Cancel.target(), ClosedRequestState::Expired);
    for closed in [
        ClosedRequestState::Accepted,
        ClosedRequestState::Declined,
        ClosedRequestState::Expired,
    ] {
        assert_ne!(
            closed.state(),
            RequestState::Pending,
            "a closed request never returns to pending"
        );
    }
}

#[tokio::test]
async fn verified_request_is_stored_as_pending_received() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    let requester = Person::new("Requester");

    assert_eq!(
        deliver(&pool, &recipient, &requester, "contact-one").await,
        received("contact-one")
    );

    let rows = store::list_requests(&pool).await.unwrap();
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!(row.direction, "received");
    assert_eq!(row.state, "pending");
    assert_eq!(row.public_key, requester.key.public_key().to_text());
    assert_eq!(row.display_name, "Requester");
    assert_eq!(row.endpoint_hint, "127.0.0.1:43821");
    assert_eq!(row.coordinator_fingerprint.len(), 64);
    let view = row.view().unwrap();
    assert_eq!(view.verification_code, requester.card().verification_code());
}

#[tokio::test]
async fn stale_nonce_is_rejected_as_revoked_without_a_row() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    let requester = Person::new("Requester");
    let mut old_nonce = [0u8; CARD_NONCE_BYTES];
    random_bytes(&mut old_nonce).unwrap();

    let reply = requests::receive_request(
        &pool,
        &recipient.identity,
        store::now(),
        &encode_nonce(&old_nonce),
        &requester.card().text(),
        "contact-old",
        &requester.request_signature(&old_nonce, "contact-old"),
    )
    .await
    .unwrap();

    assert!(matches!(
        reply,
        PeerReply::Rejected {
            code: CARD_REVOKED_CODE,
            retryable: false,
            ..
        }
    ));
    assert!(store::list_requests(&pool).await.unwrap().is_empty());
}

#[tokio::test]
async fn unreadable_own_nonce_is_rejected_as_revoked_without_a_row() {
    let pool = migrated_memory_pool().await;
    let mut recipient = Person::new("Recipient");
    let requester = Person::new("Requester");
    let handed_out = recipient.nonce();
    recipient.identity.card_nonce = None;

    let reply = requests::receive_request(
        &pool,
        &recipient.identity,
        store::now(),
        &encode_nonce(&handed_out),
        &requester.card().text(),
        "contact-old",
        &requester.request_signature(&handed_out, "contact-old"),
    )
    .await
    .unwrap();

    assert!(matches!(
        reply,
        PeerReply::Rejected {
            code: CARD_REVOKED_CODE,
            retryable: false,
            ..
        }
    ));
    assert!(store::list_requests(&pool).await.unwrap().is_empty());
}

#[tokio::test]
async fn request_signed_for_another_id_is_invalid() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    let requester = Person::new("Requester");

    let reply = requests::receive_request(
        &pool,
        &recipient.identity,
        store::now(),
        &encode_nonce(&recipient.nonce()),
        &requester.card().text(),
        "contact-b",
        &requester.request_signature(&recipient.nonce(), "contact-a"),
    )
    .await
    .unwrap();

    assert!(matches!(
        reply,
        PeerReply::Rejected {
            code: INVALID_REQUEST_CODE,
            ..
        }
    ));
    assert!(store::list_requests(&pool).await.unwrap().is_empty());
}

#[tokio::test]
async fn blocked_requester_gets_the_same_reply_and_no_row() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    let requester = Person::new("Requester");

    let open_reply = deliver(&pool, &recipient, &requester, "contact-first").await;
    requests::block_person(&pool, &requester.key.public_key().to_text(), store::now())
        .await
        .unwrap();
    let blocked_reply = deliver(&pool, &recipient, &requester, "contact-second").await;

    assert_eq!(open_reply, received("contact-first"));
    assert_eq!(blocked_reply, received("contact-second"));
    let rows = store::list_requests(&pool).await.unwrap();
    assert_eq!(
        rows.len(),
        1,
        "blocking leaves only the declined first request"
    );
    assert_eq!(rows[0].state, "declined");
    let contacts = store::list_contacts(&pool).await.unwrap();
    assert_eq!(contacts.len(), 1);
    assert_eq!(contacts[0].state, "blocked");
    assert_eq!(contacts[0].display_name, "Requester");

    let status = requests::request_state(
        &pool,
        "contact-first",
        &requester.key.public_key().to_text(),
        0,
        &requester.status_signature("contact-first", 0),
    )
    .await
    .unwrap();
    assert_eq!(status, StatusOutcome::Pending);
}

#[tokio::test]
async fn newer_request_from_the_same_person_replaces_the_pending_one() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    let requester = Person::new("Requester");

    deliver(&pool, &recipient, &requester, "contact-first").await;
    deliver(&pool, &recipient, &requester, "contact-second").await;

    assert_eq!(peer_ids(&pool).await, ["contact-second"]);
}

#[tokio::test]
async fn a_request_id_reused_by_another_person_gets_its_own_row() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    let first = Person::new("First");
    let second = Person::new("Second");

    deliver(&pool, &recipient, &first, "contact-shared").await;
    let reply = deliver(&pool, &recipient, &second, "contact-shared").await;

    assert_eq!(reply, received("contact-shared"));
    let rows = store::list_requests(&pool).await.unwrap();
    assert_eq!(rows.len(), 2);
    assert_ne!(rows[0].id, rows[1].id);
    assert_eq!(peer_ids(&pool).await, ["contact-shared", "contact-shared"]);
    for person in [&first, &second] {
        let row = store::received_request_by_peer(
            &pool,
            &person.key.public_key().to_text(),
            "contact-shared",
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(row.display_name, person.name);
    }
}

#[tokio::test]
async fn a_request_delivered_again_after_its_row_was_deleted_gets_a_fresh_local_row() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    let requester = Person::new("Requester");
    let key = requester.key.public_key().to_text();

    deliver(&pool, &recipient, &requester, "contact-one").await;
    let first = store::received_request_by_peer(&pool, &key, "contact-one")
        .await
        .unwrap()
        .unwrap();
    sqlx::query("DELETE FROM contact_requests")
        .execute(&pool)
        .await
        .unwrap();
    let reply = deliver(&pool, &recipient, &requester, "contact-one").await;

    assert_eq!(reply, received("contact-one"));
    let again = store::received_request_by_peer(&pool, &key, "contact-one")
        .await
        .unwrap()
        .unwrap();
    assert_ne!(again.id, first.id, "a deleted row's id is never reused");
    assert_eq!(again.state, "pending");
}

#[tokio::test]
async fn pending_received_requests_are_capped() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    let total = usize::try_from(MAX_PENDING_RECEIVED).unwrap() + 3;
    let requesters: Vec<Person> = (0..total).map(|_| Person::new("Many")).collect();

    for (index, requester) in requesters.iter().enumerate() {
        let id = format!("contact-{index:03}");
        assert_eq!(
            deliver(&pool, &recipient, requester, &id).await,
            received(&id)
        );
    }

    let rows = store::list_requests(&pool).await.unwrap();
    assert_eq!(rows.len(), usize::try_from(MAX_PENDING_RECEIVED).unwrap());
    assert!(rows.iter().all(|row| row.state == "pending"));
    let ids = peer_ids(&pool).await;
    let newest = format!("contact-{:03}", total - 1);
    assert!(ids.contains(&newest), "the newest request is kept");
    for evicted in ["contact-000", "contact-001", "contact-002"] {
        assert!(
            !ids.iter().any(|id| id == evicted),
            "the oldest requests are deleted"
        );
    }
}

#[tokio::test]
async fn handled_requests_are_deleted_after_the_retention_window() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    let old = Person::new("Old");
    let newer = Person::new("Newer");
    let start = store::now();
    deliver(&pool, &recipient, &old, "contact-old").await;
    let expired_at = start + chrono::Duration::days(requests::REQUEST_TTL_DAYS + 1);
    store::expire_stale_requests(&pool, expired_at)
        .await
        .unwrap();
    assert!(
        store::list_pending_requests(&pool, start)
            .await
            .unwrap()
            .is_empty(),
        "handled requests are never listed"
    );

    let later = expired_at + chrono::Duration::days(requests::HANDLED_REQUEST_RETENTION_DAYS + 1);
    let reply = requests::receive_request(
        &pool,
        &recipient.identity,
        later,
        &encode_nonce(&recipient.nonce()),
        &newer.card().text(),
        "contact-new",
        &newer.request_signature(&recipient.nonce(), "contact-new"),
    )
    .await
    .unwrap();
    assert_eq!(reply, received("contact-new"));

    assert_eq!(peer_ids(&pool).await, ["contact-new"]);
}

#[tokio::test]
async fn handled_requests_are_capped_with_the_oldest_deleted_first() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    let handled = usize::try_from(requests::MAX_HANDLED_REQUESTS).unwrap() + 3;
    let now = store::now();
    for index in 0..handled {
        let id = format!("contact-{index:03}");
        let requester = Person::new("Many");
        deliver(&pool, &recipient, &requester, &id).await;
        let row =
            store::received_request_by_peer(&pool, &requester.key.public_key().to_text(), &id)
                .await
                .unwrap()
                .unwrap();
        assert!(
            store::set_request_state(
                &pool,
                &row.id,
                None,
                store::ClosedRequestState::Declined,
                None,
                now
            )
            .await
            .unwrap()
        );
    }
    deliver(&pool, &recipient, &Person::new("Last"), "contact-last").await;

    let rows = store::list_requests(&pool).await.unwrap();
    let declined = rows.iter().filter(|row| row.state == "declined").count();
    assert_eq!(
        declined,
        usize::try_from(requests::MAX_HANDLED_REQUESTS).unwrap()
    );
    let ids = peer_ids(&pool).await;
    assert!(
        ids.iter().any(|id| id == "contact-last"),
        "the new request is kept"
    );
    let newest_handled = format!("contact-{:03}", handled - 1);
    assert!(ids.contains(&newest_handled));
    for pruned in ["contact-000", "contact-001", "contact-002"] {
        assert!(
            !ids.iter().any(|id| id == pruned),
            "the oldest handled requests are deleted"
        );
    }
}

#[tokio::test]
async fn self_addressed_request_is_invalid() {
    let pool = migrated_memory_pool().await;
    let person = Person::new("Me");

    let reply = deliver(&pool, &person, &person, "contact-self").await;

    assert!(matches!(
        reply,
        PeerReply::Rejected {
            code: INVALID_REQUEST_CODE,
            ..
        }
    ));
}

#[tokio::test]
async fn status_with_a_bad_signature_is_invalid_and_unknown_ids_look_pending() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    let requester = Person::new("Requester");
    let other = Person::new("Other");
    deliver(&pool, &recipient, &requester, "contact-one").await;

    let forged = requests::request_state(
        &pool,
        "contact-one",
        &requester.key.public_key().to_text(),
        5,
        &other.status_signature("contact-one", 5),
    )
    .await
    .unwrap();
    let wrong_time = requests::request_state(
        &pool,
        "contact-one",
        &requester.key.public_key().to_text(),
        6,
        &requester.status_signature("contact-one", 5),
    )
    .await
    .unwrap();
    let unknown = requests::request_state(
        &pool,
        "contact-missing",
        &requester.key.public_key().to_text(),
        5,
        &requester.status_signature("contact-missing", 5),
    )
    .await
    .unwrap();
    let other_person = requests::request_state(
        &pool,
        "contact-one",
        &other.key.public_key().to_text(),
        5,
        &other.status_signature("contact-one", 5),
    )
    .await
    .unwrap();
    let genuine = requests::request_state(
        &pool,
        "contact-one",
        &requester.key.public_key().to_text(),
        5,
        &requester.status_signature("contact-one", 5),
    )
    .await
    .unwrap();

    assert_eq!(forged, StatusOutcome::Invalid);
    assert_eq!(wrong_time, StatusOutcome::Invalid);
    assert_eq!(unknown, StatusOutcome::Pending);
    assert_eq!(other_person, StatusOutcome::Pending);
    assert_eq!(genuine, StatusOutcome::Pending);
}

#[tokio::test]
async fn accepting_creates_an_active_contact_with_the_chosen_trust() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    let requester = Person::new("Requester");
    deliver(&pool, &recipient, &requester, "contact-one").await;
    let row = store::received_request_by_peer(
        &pool,
        &requester.key.public_key().to_text(),
        "contact-one",
    )
    .await
    .unwrap()
    .unwrap();
    let now = store::now();

    requests::accept_request(
        &pool,
        &row.id,
        row.revision,
        TrustKind::SevenDays,
        TrustKind::UntilRevoked,
        now,
    )
    .await
    .unwrap();

    let contacts_rows = store::list_contacts(&pool).await.unwrap();
    assert_eq!(contacts_rows.len(), 1);
    let contact = contacts_rows[0].clone().view().unwrap();
    assert_eq!(contact.state, ContactState::Active);
    assert_eq!(contact.display_name, "Requester");
    assert_eq!(contact.color, 7);
    assert_eq!(contact.invite_trust, TrustKind::SevenDays);
    assert_eq!(
        contact.invite_trust_expires_at,
        TrustGrant::new(TrustKind::SevenDays, now).expires_at
    );
    assert_eq!(contact.message_trust, TrustKind::UntilRevoked);
    assert_eq!(contact.message_trust_expires_at, None);
    assert!(contact.accepted_at.is_some());

    let status = requests::request_state(
        &pool,
        "contact-one",
        &requester.key.public_key().to_text(),
        9,
        &requester.status_signature("contact-one", 9),
    )
    .await
    .unwrap();
    assert_eq!(status, StatusOutcome::Accepted);
}

#[tokio::test]
async fn an_accepted_request_answers_accepted_only_while_its_requester_is_an_active_contact() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    let requester = Person::new("Requester");
    let requester_key = requester.key.public_key().to_text();
    let now = store::now();
    let status = async || {
        requests::request_state(
            &pool,
            "contact-one",
            &requester_key,
            9,
            &requester.status_signature("contact-one", 9),
        )
        .await
        .unwrap()
    };
    deliver(&pool, &recipient, &requester, "contact-one").await;
    let row = store::received_request_by_peer(&pool, &requester_key, "contact-one")
        .await
        .unwrap()
        .unwrap();
    requests::accept_request(
        &pool,
        &row.id,
        row.revision,
        TrustKind::NotAllowed,
        TrustKind::NotAllowed,
        now,
    )
    .await
    .unwrap();
    assert_eq!(status().await, StatusOutcome::Accepted);

    let contact = store::list_contacts(&pool).await.unwrap().remove(0);
    assert!(
        store::remove_contact(
            &pool,
            &contact.id,
            contact.revision,
            ContactState::Active,
            now
        )
        .await
        .unwrap()
    );
    assert_eq!(status().await, StatusOutcome::Pending);

    // Adding the person again answers as before.
    sqlx::query("UPDATE contacts SET state = 'active' WHERE id = ?")
        .bind(&contact.id)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(status().await, StatusOutcome::Accepted);

    sqlx::query("DELETE FROM contacts")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(status().await, StatusOutcome::Pending);
}

#[tokio::test]
async fn accepting_with_a_stale_revision_is_a_conflict() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    let requester = Person::new("Requester");
    deliver(&pool, &recipient, &requester, "contact-one").await;
    let row = store::received_request_by_peer(
        &pool,
        &requester.key.public_key().to_text(),
        "contact-one",
    )
    .await
    .unwrap()
    .unwrap();

    let error = requests::accept_request(
        &pool,
        &row.id,
        row.revision + 1,
        TrustKind::Once,
        TrustKind::Once,
        store::now(),
    )
    .await
    .unwrap_err();

    assert!(matches!(error, super::ContactsError::RevisionConflict(_)));
    assert!(store::list_contacts(&pool).await.unwrap().is_empty());
}

#[tokio::test]
async fn declining_answers_declined_and_cancel_only_touches_sent_rows() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    let requester = Person::new("Requester");
    deliver(&pool, &recipient, &requester, "contact-one").await;
    let row = store::received_request_by_peer(
        &pool,
        &requester.key.public_key().to_text(),
        "contact-one",
    )
    .await
    .unwrap()
    .unwrap();

    let cancel = requests::close_request(
        &pool,
        &row.id,
        row.revision,
        requests::RequestClosure::Cancel,
    )
    .await;
    assert!(matches!(
        cancel,
        Err(super::ContactsError::RevisionConflict(_))
    ));

    requests::close_request(
        &pool,
        &row.id,
        row.revision,
        requests::RequestClosure::Decline,
    )
    .await
    .unwrap();

    let status = requests::request_state(
        &pool,
        "contact-one",
        &requester.key.public_key().to_text(),
        1,
        &requester.status_signature("contact-one", 1),
    )
    .await
    .unwrap();
    assert_eq!(status, StatusOutcome::Declined);
}

#[tokio::test]
async fn trust_updates_and_removal_respect_revisions() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    let requester = Person::new("Requester");
    deliver(&pool, &recipient, &requester, "contact-one").await;
    let row = store::received_request_by_peer(
        &pool,
        &requester.key.public_key().to_text(),
        "contact-one",
    )
    .await
    .unwrap()
    .unwrap();
    let now = store::now();
    requests::accept_request(
        &pool,
        &row.id,
        row.revision,
        TrustKind::NotAllowed,
        TrustKind::NotAllowed,
        now,
    )
    .await
    .unwrap();
    let contact = store::list_contacts(&pool).await.unwrap().remove(0);

    let stale = store::update_contact_trust(
        &pool,
        &contact.id,
        contact.revision + 1,
        TrustGrant::new(TrustKind::ThirtyDays, now),
        TrustGrant::new(TrustKind::NotAllowed, now),
        now,
    )
    .await
    .unwrap();
    let fresh = store::update_contact_trust(
        &pool,
        &contact.id,
        contact.revision,
        TrustGrant::new(TrustKind::ThirtyDays, now),
        TrustGrant::new(TrustKind::NotAllowed, now),
        now,
    )
    .await
    .unwrap();
    let updated = store::contact_by_id(&pool, &contact.id)
        .await
        .unwrap()
        .unwrap();

    assert!(!stale);
    assert!(fresh);
    assert_eq!(updated.invite_trust, "thirty_days");
    assert_eq!(updated.revision, contact.revision + 1);

    let wrong_state = store::remove_contact(
        &pool,
        &contact.id,
        updated.revision,
        ContactState::Blocked,
        now,
    )
    .await
    .unwrap();
    let removed = store::remove_contact(
        &pool,
        &contact.id,
        updated.revision,
        ContactState::Active,
        now,
    )
    .await
    .unwrap();
    assert!(!wrong_state);
    assert!(removed);
    assert!(store::list_contacts(&pool).await.unwrap().is_empty());
    assert!(
        store::contact_by_key(&pool, &contact.public_key)
            .await
            .unwrap()
            .is_none()
    );
    let kept = store::contact_by_id(&pool, &contact.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(kept.state, "removed");
    assert_eq!(
        (kept.invite_trust.as_str(), kept.message_trust.as_str()),
        ("not_allowed", "not_allowed")
    );
    assert!(kept.accepted_at.is_none());
}

#[tokio::test]
async fn blocking_an_active_contact_clears_trust_and_unblocking_removes_the_contact() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    let requester = Person::new("Requester");
    deliver(&pool, &recipient, &requester, "contact-one").await;
    let row = store::received_request_by_peer(
        &pool,
        &requester.key.public_key().to_text(),
        "contact-one",
    )
    .await
    .unwrap()
    .unwrap();
    let now = store::now();
    requests::accept_request(
        &pool,
        &row.id,
        row.revision,
        TrustKind::UntilRevoked,
        TrustKind::UntilRevoked,
        now,
    )
    .await
    .unwrap();
    let key = requester.key.public_key().to_text();

    requests::block_person(&pool, &key, now).await.unwrap();
    let blocked = store::contact_by_key(&pool, &key).await.unwrap().unwrap();
    assert_eq!(blocked.state, "blocked");
    assert_eq!(blocked.invite_trust, "not_allowed");
    assert_eq!(blocked.message_trust, "not_allowed");
    assert!(blocked.blocked_at.is_some());

    let removed = store::remove_contact(
        &pool,
        &blocked.id,
        blocked.revision,
        ContactState::Blocked,
        now,
    )
    .await
    .unwrap();
    assert!(removed);
    assert!(store::contact_by_key(&pool, &key).await.unwrap().is_none());

    // A removed person can send a new request and be accepted again.
    deliver(&pool, &recipient, &requester, "contact-two").await;
    let again = store::received_request_by_peer(&pool, &key, "contact-two")
        .await
        .unwrap()
        .unwrap();
    requests::accept_request(
        &pool,
        &again.id,
        again.revision,
        TrustKind::Once,
        TrustKind::NotAllowed,
        now,
    )
    .await
    .unwrap();
    let readded = store::contact_by_key(&pool, &key).await.unwrap().unwrap();
    assert_eq!(readded.state, "active");
    assert!(readded.blocked_at.is_none());
}

#[tokio::test]
async fn expired_requests_stop_being_pending() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    let requester = Person::new("Requester");
    deliver(&pool, &recipient, &requester, "contact-one").await;
    let key = requester.key.public_key().to_text();
    let later = store::now() + chrono::Duration::days(requests::REQUEST_TTL_DAYS + 1);

    let pending = store::received_request_by_peer(&pool, &key, "contact-one")
        .await
        .unwrap()
        .unwrap();
    assert!(
        store::list_pending_requests(&pool, later)
            .await
            .unwrap()
            .is_empty(),
        "a request past its deadline is not listed before a poll expires it"
    );
    assert!(
        store::pending_request(&pool, RequestDirection::Received, &key, later)
            .await
            .unwrap()
            .is_none()
    );
    let late_accept = requests::accept_request(
        &pool,
        &pending.id,
        pending.revision,
        TrustKind::Once,
        TrustKind::Once,
        later,
    )
    .await;
    assert!(matches!(
        late_accept,
        Err(super::ContactsError::RevisionConflict(_))
    ));
    assert!(store::list_contacts(&pool).await.unwrap().is_empty());

    store::expire_stale_requests(&pool, later).await.unwrap();

    let row = store::received_request_by_peer(
        &pool,
        &requester.key.public_key().to_text(),
        "contact-one",
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(row.state, "expired");
}

async fn insert_sent_request(pool: &SqlitePool, recipient: &Person, request_id: &str) {
    let card = recipient.card();
    let now = store::now();
    store::insert_request(
        pool,
        store::NewRequest {
            id: request_id,
            direction: RequestDirection::Sent,
            public_key: &recipient.key.public_key().to_text(),
            peer_request_id: None,
            display_name: recipient.name,
            color: 7,
            card: &card.text(),
            card_digest: &store::encode_hex(&card.digest),
            endpoint_hint: "127.0.0.1:43821",
            coordinator_fingerprint: &store::encode_hex(&[9u8; 32]),
            invite_trust: TrustKind::UntilRevoked,
            message_trust: TrustKind::UntilRevoked,
            expires_at: now + chrono::Duration::days(requests::REQUEST_TTL_DAYS),
        },
        now,
    )
    .await
    .unwrap();
}

fn accepted_by(recipient: &Person) -> Result<ControlMessage, String> {
    Ok(ControlMessage::ContactRequestState {
        state: ContactRequestOutcome::Accepted,
        recipient_card: Some(recipient.card().text()),
    })
}

#[tokio::test]
async fn an_accepted_poll_does_not_reopen_a_request_cancelled_while_in_flight() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    insert_sent_request(&pool, &recipient, "contact-one").await;
    let in_flight = store::request_by_id(&pool, "contact-one")
        .await
        .unwrap()
        .unwrap();
    requests::close_request(
        &pool,
        "contact-one",
        in_flight.revision,
        requests::RequestClosure::Cancel,
    )
    .await
    .unwrap();

    let resolved =
        requests::apply_status_response(&pool, &in_flight, accepted_by(&recipient), store::now())
            .await
            .unwrap();

    assert!(resolved);
    let row = store::request_by_id(&pool, "contact-one")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.state, "expired");
    let key = recipient.key.public_key().to_text();
    assert!(store::contact_by_key(&pool, &key).await.unwrap().is_none());
}

#[tokio::test]
async fn a_declined_poll_for_a_cancelled_request_leaves_a_newer_request_pending() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    insert_sent_request(&pool, &recipient, "contact-one").await;
    let in_flight = store::request_by_id(&pool, "contact-one")
        .await
        .unwrap()
        .unwrap();
    requests::close_request(
        &pool,
        "contact-one",
        in_flight.revision,
        requests::RequestClosure::Cancel,
    )
    .await
    .unwrap();
    insert_sent_request(&pool, &recipient, "contact-two").await;
    let declined = Ok(ControlMessage::ContactRequestState {
        state: ContactRequestOutcome::Declined,
        recipient_card: None,
    });

    let resolved = requests::apply_status_response(&pool, &in_flight, declined, store::now())
        .await
        .unwrap();

    assert!(resolved);
    let stale = store::request_by_id(&pool, "contact-one")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stale.state, "expired");
    let newer = store::request_by_id(&pool, "contact-two")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(newer.state, "pending");
}

#[tokio::test]
async fn a_late_attempt_leaves_a_closed_request_unchanged() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    insert_sent_request(&pool, &recipient, "contact-one").await;
    let pending = store::request_by_id(&pool, "contact-one")
        .await
        .unwrap()
        .unwrap();
    requests::close_request(
        &pool,
        "contact-one",
        pending.revision,
        requests::RequestClosure::Cancel,
    )
    .await
    .unwrap();
    let closed = store::request_by_id(&pool, "contact-one")
        .await
        .unwrap()
        .unwrap();

    store::touch_request_attempt(&pool, "contact-one", store::now(), Some("late-error"))
        .await
        .unwrap();

    let row = store::request_by_id(&pool, "contact-one")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.last_attempt_at, closed.last_attempt_at);
    assert_eq!(row.last_error_code, closed.last_error_code);
}

#[tokio::test]
async fn an_accepted_poll_never_clears_a_block() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    let key = recipient.key.public_key().to_text();
    insert_sent_request(&pool, &recipient, "contact-one").await;
    let in_flight = store::request_by_id(&pool, "contact-one")
        .await
        .unwrap()
        .unwrap();
    requests::block_person(&pool, &key, store::now())
        .await
        .unwrap();

    requests::apply_status_response(&pool, &in_flight, accepted_by(&recipient), store::now())
        .await
        .unwrap();
    let blocked = store::contact_by_key(&pool, &key).await.unwrap().unwrap();
    assert_eq!(blocked.state, "blocked");
    assert_eq!(blocked.invite_trust, "not_allowed");

    insert_sent_request(&pool, &recipient, "contact-two").await;
    let pending = store::request_by_id(&pool, "contact-two")
        .await
        .unwrap()
        .unwrap();
    let resolved =
        requests::apply_status_response(&pool, &pending, accepted_by(&recipient), store::now())
            .await
            .unwrap();
    assert!(resolved);
    let blocked = store::contact_by_key(&pool, &key).await.unwrap().unwrap();
    assert_eq!(blocked.state, "blocked");
    assert!(blocked.blocked_at.is_some());
    let row = store::request_by_id(&pool, "contact-two")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.state, "expired");
}

#[tokio::test]
async fn a_repeated_delivery_of_a_pending_request_writes_nothing() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    let requester = Person::new("Requester");
    let key = requester.key.public_key().to_text();

    deliver(&pool, &recipient, &requester, "contact-one").await;
    let first = store::received_request_by_peer(&pool, &key, "contact-one")
        .await
        .unwrap()
        .unwrap();
    let reply = deliver(&pool, &recipient, &requester, "contact-one").await;

    assert_eq!(reply, received("contact-one"));
    let rows = store::list_requests(&pool).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, first.id, "the pending row keeps its id");
    assert_eq!(rows[0].revision, first.revision);
}

#[tokio::test]
async fn duplicate_pending_sent_rows_list_once_and_an_answer_closes_them_all() {
    for (outcome, answered) in [
        (ContactRequestOutcome::Declined, "declined"),
        (ContactRequestOutcome::Accepted, "accepted"),
    ] {
        let pool = migrated_memory_pool().await;
        let recipient = Person::new("Recipient");
        insert_sent_request(&pool, &recipient, "contact-one").await;
        insert_sent_request(&pool, &recipient, "contact-two").await;

        let listed = store::list_pending_requests(&pool, store::now())
            .await
            .unwrap();
        assert_eq!(listed.len(), 1, "one pending row per direction and person");

        let first = store::request_by_id(&pool, "contact-one")
            .await
            .unwrap()
            .unwrap();
        let recipient_card =
            matches!(outcome, ContactRequestOutcome::Accepted).then(|| recipient.card().text());
        let response = Ok(ControlMessage::ContactRequestState {
            state: outcome,
            recipient_card,
        });
        let resolved = requests::apply_status_response(&pool, &first, response, store::now())
            .await
            .unwrap();

        assert!(resolved);
        let states: Vec<(String, String)> =
            sqlx::query_as("SELECT id, state FROM contact_requests ORDER BY id")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(
            states,
            [
                ("contact-one".to_owned(), answered.to_owned()),
                ("contact-two".to_owned(), "expired".to_owned()),
            ]
        );
        assert!(
            store::list_pending_requests(&pool, store::now())
                .await
                .unwrap()
                .is_empty()
        );
    }
}

#[tokio::test]
async fn accepting_rechecks_the_stored_card_before_granting_trust() {
    let pool = migrated_memory_pool().await;
    let requester = Person::new("Requester");
    let impostor = Person::new("Impostor");
    let key = requester.key.public_key().to_text();
    let genuine = requester.card();
    let foreign = impostor.card();
    // Rows as an enrolled device could replicate them: another person's card, a card that does
    // not decode, and the right card with a digest that does not match it.
    let tampered = [
        (
            "contact-foreign",
            foreign.text(),
            store::encode_hex(&foreign.digest),
        ),
        (
            "contact-garbage",
            "not-a-card".to_owned(),
            store::encode_hex(&genuine.digest),
        ),
        (
            "contact-digest",
            genuine.text(),
            store::encode_hex(&[1u8; 32]),
        ),
    ];
    let now = store::now();
    for (id, card, digest) in &tampered {
        store::insert_request(
            &pool,
            store::NewRequest {
                id,
                direction: RequestDirection::Received,
                public_key: &key,
                peer_request_id: Some(id),
                display_name: "Someone else",
                color: 3,
                card,
                card_digest: digest,
                endpoint_hint: "",
                coordinator_fingerprint: "",
                invite_trust: TrustKind::NotAllowed,
                message_trust: TrustKind::NotAllowed,
                expires_at: now + chrono::Duration::days(requests::REQUEST_TTL_DAYS),
            },
            now,
        )
        .await
        .unwrap();
    }

    for (id, _, _) in &tampered {
        let row = store::request_by_id(&pool, id).await.unwrap().unwrap();
        let accepted = requests::accept_request(
            &pool,
            id,
            row.revision,
            TrustKind::UntilRevoked,
            TrustKind::UntilRevoked,
            now,
        )
        .await;

        assert!(accepted.is_err(), "{id} must not be accepted");
        assert!(store::contact_by_key(&pool, &key).await.unwrap().is_none());
        let unchanged = store::request_by_id(&pool, id).await.unwrap().unwrap();
        assert_eq!(unchanged.state, "pending");
    }
}

/// Stores a pending request as a synced row can hold it, whatever its key or creation time.
async fn insert_stored_request(
    pool: &SqlitePool,
    id: &str,
    public_key: &str,
    created_at: chrono::DateTime<chrono::Utc>,
) {
    store::insert_request(
        pool,
        store::NewRequest {
            id,
            direction: RequestDirection::Received,
            public_key,
            peer_request_id: None,
            display_name: "Ada",
            color: 7,
            card: "card",
            card_digest: &store::encode_hex(&[0u8; 32]),
            endpoint_hint: "",
            coordinator_fingerprint: "",
            invite_trust: TrustKind::NotAllowed,
            message_trust: TrustKind::NotAllowed,
            expires_at: created_at + chrono::Duration::days(requests::REQUEST_TTL_DAYS),
        },
        created_at,
    )
    .await
    .unwrap();
}

/// A person public key that is not base64url and fits the stored length.
fn unparsable_key() -> String {
    "!".repeat(ganbaru_contacts::PUBLIC_KEY_TEXT_LENGTH)
}

#[tokio::test]
async fn request_views_skips_a_malformed_stored_row() {
    let pool = migrated_memory_pool().await;
    let now = store::now();
    let honest = Person::new("Honest").key.public_key().to_text();
    insert_stored_request(&pool, "contact-honest", &honest, now).await;
    insert_stored_request(&pool, "contact-malformed", &unparsable_key(), now).await;

    let rows = store::list_pending_requests(&pool, now).await.unwrap();
    assert_eq!(rows.len(), 2);
    let views = super::request_views(&rows);

    let ids: Vec<_> = views.iter().map(|view| view.id.as_str()).collect();
    assert_eq!(ids, ["contact-honest"]);
}

#[tokio::test]
async fn expiry_closes_pending_rows_no_reader_can_use() {
    let pool = migrated_memory_pool().await;
    let now = store::now();
    let key = |name| Person::new(name).key.public_key().to_text();
    let small_order = "A".repeat(ganbaru_contacts::PUBLIC_KEY_TEXT_LENGTH);
    insert_stored_request(&pool, "contact-unparsable", &unparsable_key(), now).await;
    insert_stored_request(&pool, "contact-small-order", &small_order, now).await;
    let far_ahead = now + chrono::Duration::days(30);
    insert_stored_request(&pool, "contact-far-ahead", &key("Far"), far_ahead).await;
    let slightly_ahead = now + chrono::Duration::hours(12);
    insert_stored_request(&pool, "contact-skewed", &key("Skewed"), slightly_ahead).await;
    insert_stored_request(&pool, "contact-honest", &key("Honest"), now).await;

    store::expire_stale_requests(&pool, now).await.unwrap();

    for (id, state) in [
        ("contact-unparsable", "expired"),
        ("contact-small-order", "expired"),
        ("contact-far-ahead", "expired"),
        ("contact-skewed", "pending"),
        ("contact-honest", "pending"),
    ] {
        let row = store::request_by_id(&pool, id).await.unwrap().unwrap();
        assert_eq!(row.state, state, "{id}");
    }
}

#[tokio::test]
async fn pending_list_leaves_out_a_row_created_far_ahead() {
    let pool = migrated_memory_pool().await;
    let now = store::now();
    let key = |name| Person::new(name).key.public_key().to_text();
    let far_ahead = now + chrono::Duration::days(30);
    insert_stored_request(&pool, "contact-far-ahead", &key("Far"), far_ahead).await;
    let slightly_ahead = now + chrono::Duration::hours(12);
    insert_stored_request(&pool, "contact-skewed", &key("Skewed"), slightly_ahead).await;

    let listed = store::list_pending_requests(&pool, now).await.unwrap();

    let ids: Vec<_> = listed.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(ids, ["contact-skewed"]);
}

const FAR_EXPIRY: &str = "9999-12-31T23:59:59.000Z";
const LEAP_SECOND: &str = "2026-10-22T10:51:60.000Z";
const FIVE_DIGIT_YEAR: &str = "+10000-01-01T00:00:00.000Z";
const JUNK_TIME: &str = "zzzzzzzzzzzzzzzzzzzzzzzz";

/// Stores a pending request as a snapshot copy can hold it, with times no adapter has checked.
async fn insert_request_times(
    pool: &SqlitePool,
    id: &str,
    public_key: &str,
    created_at: &str,
    expires_at: &str,
    updated_at: &str,
) {
    sqlx::query(
        "INSERT INTO contact_requests
         (id, direction, public_key, display_name, card, card_digest, expires_at, created_at,
          updated_at)
         VALUES (?, 'received', ?, 'Ada', 'card', ?, ?, ?, ?)",
    )
    .bind(id)
    .bind(public_key)
    .bind(store::encode_hex(&[0u8; 32]))
    .bind(expires_at)
    .bind(created_at)
    .bind(updated_at)
    .execute(pool)
    .await
    .unwrap();
}

/// Stores one pending request for each form of unreadable time, keyed after the form.
async fn insert_unreadable_requests(pool: &SqlitePool, now: chrono::DateTime<chrono::Utc>) {
    let key = |name| Person::new(name).key.public_key().to_text();
    let honest = store::format_time(now);
    let deadline = store::format_time(now + chrono::Duration::days(requests::REQUEST_TTL_DAYS));
    insert_request_times(
        pool,
        "contact-year",
        &key("Year"),
        FIVE_DIGIT_YEAR,
        FAR_EXPIRY,
        &honest,
    )
    .await;
    insert_request_times(
        pool,
        "contact-leap",
        &key("Leap"),
        LEAP_SECOND,
        FAR_EXPIRY,
        &honest,
    )
    .await;
    insert_request_times(
        pool,
        "contact-junk",
        &key("Junk"),
        &honest,
        &deadline,
        JUNK_TIME,
    )
    .await;
}

/// Stores an active contact as a snapshot copy can hold it, with times no adapter has checked.
async fn insert_contact_times(
    pool: &SqlitePool,
    public_key: &str,
    created_at: &str,
    updated_at: &str,
    accepted_at: Option<&str>,
) {
    sqlx::query(
        "INSERT INTO contacts (id, public_key, display_name, accepted_at, created_at, updated_at)
         VALUES ('contact-' || ?1, ?1, 'Ada', ?2, ?3, ?4)",
    )
    .bind(public_key)
    .bind(accepted_at)
    .bind(created_at)
    .bind(updated_at)
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn request_views_skips_rows_with_unreadable_times() {
    let pool = migrated_memory_pool().await;
    let now = store::now();
    let honest = Person::new("Honest").key.public_key().to_text();
    insert_stored_request(&pool, "contact-honest", &honest, now).await;
    insert_unreadable_requests(&pool, now).await;

    let rows = store::list_pending_requests(&pool, now).await.unwrap();
    assert_eq!(rows.len(), 4);
    let views = super::request_views(&rows);

    let ids: Vec<_> = views.iter().map(|view| view.id.as_str()).collect();
    assert_eq!(ids, ["contact-honest"]);
}

#[tokio::test]
async fn contact_views_skips_rows_with_unreadable_times() {
    let pool = migrated_memory_pool().await;
    let at = store::format_time(store::now());
    let key = |name| Person::new(name).key.public_key().to_text();
    let honest = key("Honest");
    insert_contact_times(&pool, &honest, &at, &at, Some(&at)).await;
    insert_contact_times(&pool, &key("Year"), FIVE_DIGIT_YEAR, &at, None).await;
    insert_contact_times(&pool, &key("Junk"), &at, JUNK_TIME, None).await;
    insert_contact_times(&pool, &key("Leap"), &at, &at, Some(LEAP_SECOND)).await;

    let rows = store::list_contacts(&pool).await.unwrap();
    assert_eq!(rows.len(), 4);
    let views = super::contact_views(rows);

    let keys: Vec<_> = views.iter().map(|view| view.public_key.as_str()).collect();
    assert_eq!(keys, [honest.as_str()]);
}

#[tokio::test]
async fn expiry_closes_pending_rows_with_unreadable_times() {
    let pool = migrated_memory_pool().await;
    let now = store::now();
    let honest = Person::new("Honest").key.public_key().to_text();
    insert_stored_request(&pool, "contact-honest", &honest, now).await;
    insert_unreadable_requests(&pool, now).await;

    store::expire_stale_requests(&pool, now).await.unwrap();

    for (id, state) in [
        ("contact-year", "expired"),
        ("contact-leap", "expired"),
        ("contact-junk", "expired"),
        ("contact-honest", "pending"),
    ] {
        let row = store::request_by_id(&pool, id).await.unwrap().unwrap();
        assert_eq!(row.state, state, "{id}");
    }
}

#[tokio::test]
async fn follower_leaves_clock_judged_rows_to_the_coordinator() {
    let pool = migrated_memory_pool().await;
    let now = store::now();
    let key = |name| Person::new(name).key.public_key().to_text();
    let lapsed = now - chrono::Duration::days(requests::REQUEST_TTL_DAYS + 1);
    insert_stored_request(&pool, "contact-lapsed", &key("Lapsed"), lapsed).await;
    let far_ahead = now + chrono::Duration::days(30);
    insert_stored_request(&pool, "contact-far-ahead", &key("Far"), far_ahead).await;
    insert_stored_request(&pool, "contact-honest", &key("Honest"), now).await;
    insert_stored_request(&pool, "contact-malformed", &unparsable_key(), now).await;
    insert_unreadable_requests(&pool, now).await;
    let state = async |id: &str| {
        let row = store::request_by_id(&pool, id).await.unwrap().unwrap();
        row.state
    };

    requests::sweep_pending_requests(&pool, true, now)
        .await
        .unwrap();

    for id in ["contact-lapsed", "contact-far-ahead", "contact-honest"] {
        assert_eq!(state(id).await, "pending", "{id}");
    }
    for id in [
        "contact-malformed",
        "contact-year",
        "contact-leap",
        "contact-junk",
    ] {
        assert_eq!(state(id).await, "expired", "{id}");
    }
    let listed = store::list_pending_requests(&pool, now).await.unwrap();
    let ids: Vec<_> = listed.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(ids, ["contact-honest"]);

    requests::sweep_pending_requests(&pool, false, now)
        .await
        .unwrap();

    for id in ["contact-lapsed", "contact-far-ahead"] {
        assert_eq!(state(id).await, "expired", "{id}");
    }
    assert_eq!(state("contact-honest").await, "pending");
}

/// A card of `person` signed by their own key but naming `encryption_key`. Ganbaru never signs
/// one, so the test forges the bytes the way another signer could: the honest encoding with the
/// encryption key swapped and the signature redone.
fn card_with_encryption_key(person: &Person, encryption_key: PersonEncryptionKey) -> SignedCard {
    let honest = person.card();
    let own_key = honest.card.encryption_key.as_bytes();
    let signature_len = person.key.sign(b"length").len();
    let mut unsigned = honest.bytes[..honest.bytes.len() - signature_len].to_vec();
    let at = unsigned
        .windows(own_key.len())
        .position(|window| window == own_key)
        .unwrap();
    unsigned[at..at + own_key.len()].copy_from_slice(encryption_key.as_bytes());
    let signature = person.key.sign(&unsigned);
    unsigned.extend_from_slice(&signature);
    let forged = decode_card(&unsigned).unwrap();
    assert!(
        !forged
            .card
            .encryption_key
            .same_point(&honest.card.encryption_key)
    );
    forged
}

/// A mailbox message from `sender` carrying a contact request of `requester` for the person
/// whose card nonce is `recipient_nonce`.
fn mailbox_request(
    sender: &Person,
    requester: &Person,
    recipient_nonce: &[u8; CARD_NONCE_BYTES],
    request_id: &str,
) -> MailboxMessage {
    let signature = requester
        .key
        .sign(&request_signature_payload(recipient_nonce, request_id));
    let body = ContactRequestBody {
        recipient_card_nonce: *recipient_nonce,
        request_id: request_id.to_string(),
        requester_card: requester.card().bytes,
        signature,
    };
    MailboxMessage::new(
        MailboxMessageKind::ContactRequest,
        sender.key.public_key(),
        store::now().timestamp_millis(),
        body.encode().unwrap(),
    )
    .unwrap()
}

async fn receive_by_mailbox(
    pool: &SqlitePool,
    recipient: &Person,
    message: &MailboxMessage,
) -> MailboxRequestOutcome {
    mailbox::receive_mailbox_request(pool, &recipient.identity, message, store::now())
        .await
        .unwrap()
}

/// Stores `person` as an active contact whose stored card is `card`.
async fn insert_contact_with_card(pool: &SqlitePool, person: &Person, card: &str) {
    let now = store::now();
    store::upsert_active_contact(
        pool,
        NewContact {
            public_key: &person.key.public_key().to_text(),
            display_name: person.name,
            color: 7,
            card: Some(card),
        },
        &TrustGrant::new(TrustKind::NotAllowed, now),
        &TrustGrant::new(TrustKind::NotAllowed, now),
        now,
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn a_mailbox_request_is_stored_as_pending_with_no_trust() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    let requester = Person::new("Requester");
    let message = mailbox_request(&requester, &requester, &recipient.nonce(), "mail-one");

    assert_eq!(
        receive_by_mailbox(&pool, &recipient, &message).await,
        MailboxRequestOutcome::Admitted
    );

    let key = requester.key.public_key().to_text();
    let row = store::received_request_by_peer(&pool, &key, "mail-one")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.state, "pending");
    assert_eq!(row.invite_trust, "not_allowed");
    assert_eq!(row.message_trust, "not_allowed");
    assert!(store::contact_by_key(&pool, &key).await.unwrap().is_none());
}

#[tokio::test]
async fn a_mailbox_request_from_a_blocked_person_is_dropped() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    let requester = Person::new("Requester");
    deliver(&pool, &recipient, &requester, "contact-one").await;
    requests::block_person(&pool, &requester.key.public_key().to_text(), store::now())
        .await
        .unwrap();
    let before = store::list_requests(&pool).await.unwrap().len();

    let message = mailbox_request(&requester, &requester, &recipient.nonce(), "mail-two");
    assert_eq!(
        receive_by_mailbox(&pool, &recipient, &message).await,
        MailboxRequestOutcome::Admitted,
        "a blocked requester sees the same outcome"
    );

    assert_eq!(store::list_requests(&pool).await.unwrap().len(), before);
    assert!(!peer_ids(&pool).await.iter().any(|id| id == "mail-two"));
}

#[tokio::test]
async fn a_mailbox_request_replaces_the_pending_lan_request_of_the_same_person() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    let requester = Person::new("Requester");
    deliver(&pool, &recipient, &requester, "contact-one").await;

    let message = mailbox_request(&requester, &requester, &recipient.nonce(), "mail-one");
    receive_by_mailbox(&pool, &recipient, &message).await;
    receive_by_mailbox(&pool, &recipient, &message).await;

    assert_eq!(peer_ids(&pool).await, vec!["mail-one".to_string()]);
}

#[tokio::test]
async fn mailbox_requests_share_the_pending_cap() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    let cap = usize::try_from(MAX_PENDING_RECEIVED).unwrap();
    let requesters: Vec<Person> = (0..=cap).map(|_| Person::new("Many")).collect();

    for (index, requester) in requesters.iter().enumerate() {
        let id = format!("mail-{index:03}");
        let message = mailbox_request(requester, requester, &recipient.nonce(), &id);
        receive_by_mailbox(&pool, &recipient, &message).await;
    }

    let ids = peer_ids(&pool).await;
    assert_eq!(ids.len(), cap);
    assert!(
        ids.contains(&format!("mail-{cap:03}")),
        "the newest is kept"
    );
    assert!(
        !ids.iter().any(|id| id == "mail-000"),
        "the oldest is deleted"
    );
}

#[tokio::test]
async fn a_mailbox_request_from_another_sender_or_for_an_old_card_stores_nothing() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    let requester = Person::new("Requester");
    let relay = Person::new("Relay");

    let forwarded = mailbox_request(&relay, &requester, &recipient.nonce(), "mail-one");
    assert_eq!(
        receive_by_mailbox(&pool, &recipient, &forwarded).await,
        MailboxRequestOutcome::Refused(CollaborationError::WrongSender)
    );
    let mut old_nonce = recipient.nonce();
    old_nonce[0] ^= 1;
    let stale = mailbox_request(&requester, &requester, &old_nonce, "mail-two");
    assert_eq!(
        receive_by_mailbox(&pool, &recipient, &stale).await,
        MailboxRequestOutcome::Refused(CollaborationError::StaleCard)
    );
    let own = mailbox_request(&recipient, &recipient, &recipient.nonce(), "mail-three");
    assert_eq!(
        receive_by_mailbox(&pool, &recipient, &own).await,
        MailboxRequestOutcome::Refused(CollaborationError::NamesOwner)
    );

    assert!(store::list_requests(&pool).await.unwrap().is_empty());
}

#[tokio::test]
async fn accepting_keeps_the_verified_card_and_its_address_needs_a_mailbox() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    let requester = Person::new("Requester");
    let key = requester.key.public_key();
    assert!(
        mailbox::contact_address(&pool, &key).await.is_err(),
        "a stranger has no address"
    );
    deliver(&pool, &recipient, &requester, "contact-one").await;
    let row = store::received_request_by_peer(&pool, &key.to_text(), "contact-one")
        .await
        .unwrap()
        .unwrap();

    requests::accept_request(
        &pool,
        &row.id,
        row.revision,
        TrustKind::SevenDays,
        TrustKind::SevenDays,
        store::now(),
    )
    .await
    .unwrap();

    let stored = store::stored_contact_card(&pool, &key.to_text())
        .await
        .unwrap();
    assert_eq!(stored, Some(requester.card().text()));
    let pinned = requests::pinned_card(&pool, &key).await.unwrap().unwrap();
    assert_eq!(pinned.digest, requester.card().digest);
    let Err(ContactsError::Failed(reason)) = mailbox::contact_address(&pool, &key).await else {
        panic!("a card without a mailbox gives no address");
    };
    assert!(reason.contains("cannot be reached"), "{reason}");
}

#[tokio::test]
async fn a_stored_card_that_names_someone_else_pins_nothing() {
    let pool = migrated_memory_pool().await;
    let person = Person::new("Person");
    let other = Person::new("Other");
    insert_contact_with_card(&pool, &person, &other.card().text()).await;

    let pinned = requests::pinned_card(&pool, &person.key.public_key())
        .await
        .unwrap();

    assert!(pinned.is_none());
}

#[tokio::test]
async fn accepting_refuses_a_card_whose_encryption_key_differs_from_the_stored_one() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    let requester = Person::new("Requester");
    let stranger = Person::new("Stranger");
    let key = requester.key.public_key().to_text();
    let pinned =
        card_with_encryption_key(&requester, stranger.key.encryption_key_pair().public_key())
            .text();
    insert_contact_with_card(&pool, &requester, &pinned).await;
    deliver(&pool, &recipient, &requester, "contact-one").await;
    let row = store::received_request_by_peer(&pool, &key, "contact-one")
        .await
        .unwrap()
        .unwrap();

    let accepted = requests::accept_request(
        &pool,
        &row.id,
        row.revision,
        TrustKind::SevenDays,
        TrustKind::SevenDays,
        store::now(),
    )
    .await;

    assert!(matches!(accepted, Err(ContactsError::Failed(_))));
    let stored = store::stored_contact_card(&pool, &key).await.unwrap();
    assert_eq!(stored, Some(pinned));
}

#[tokio::test]
async fn an_accepted_poll_refuses_a_card_whose_encryption_key_differs_from_the_stored_one() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    let stranger = Person::new("Stranger");
    let key = recipient.key.public_key().to_text();
    let pinned =
        card_with_encryption_key(&recipient, stranger.key.encryption_key_pair().public_key())
            .text();
    insert_contact_with_card(&pool, &recipient, &pinned).await;
    insert_sent_request(&pool, &recipient, "contact-one").await;
    let in_flight = store::request_by_id(&pool, "contact-one")
        .await
        .unwrap()
        .unwrap();

    let resolved =
        requests::apply_status_response(&pool, &in_flight, accepted_by(&recipient), store::now())
            .await
            .unwrap();

    assert!(!resolved);
    let row = store::request_by_id(&pool, "contact-one")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.state, "pending");
    assert_eq!(row.last_error_code.as_deref(), Some(INVALID_REQUEST_CODE));
    let stored = store::stored_contact_card(&pool, &key).await.unwrap();
    assert_eq!(stored, Some(pinned));
}

fn join_record(status: ganbaru_collaboration::JoinStatus) -> ganbaru_collaboration::JoinRecord {
    ganbaru_collaboration::JoinRecord {
        invitation: ganbaru_collaboration::InvitationId::from_bytes([3; 16]),
        device: "guest-desktop".to_string(),
        space: ganbaru_sync_contracts::SpaceId::from_bytes([4; 16]),
        charter: [5; 32],
        scope: Some(ganbaru_sync_contracts::ScopeKind::NotesPage),
        enroll_by_ms: 1_790_000_000_000,
        status,
    }
}

fn with_join(
    record: ganbaru_collaboration::JoinRecord,
) -> ganbaru_collaboration::CollaborationRecords {
    let mut records = ganbaru_collaboration::CollaborationRecords::default();
    records.joins.insert(record.invitation, record);
    records
}

#[tokio::test]
async fn collaboration_records_survive_a_reload_and_never_move_back() {
    use ganbaru_collaboration::{JoinEnd, JoinStatus};
    let pool = migrated_memory_pool().await;
    let waiting = with_join(join_record(JoinStatus::Waiting));
    let ended = with_join(join_record(JoinStatus::Ended(JoinEnd::Left)));
    let key = collaboration::save(&pool, &waiting).await.unwrap();
    assert_eq!(key.len(), 1);
    assert_eq!(collaboration::load(&pool).await.unwrap(), waiting);
    assert_eq!(collaboration::save(&pool, &ended).await.unwrap(), key);
    assert_eq!(collaboration::load(&pool).await.unwrap(), ended);

    let removed = with_join(join_record(JoinStatus::Ended(JoinEnd::Removed)));
    assert!(
        collaboration::save(&pool, &waiting)
            .await
            .unwrap()
            .is_empty(),
        "nothing is written, so nothing may be sent"
    );
    assert!(
        collaboration::save(&pool, &removed)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        collaboration::load(&pool).await.unwrap(),
        ended,
        "a stale copy keeps the later state"
    );
}

#[tokio::test]
async fn contact_reads_carry_the_full_name_of_the_stored_card() {
    let pool = migrated_memory_pool().await;
    let ada = Person::new("Ada");
    let grace = Person::new("Grace");
    let other = Person::new("Other");
    insert_contact_with_card(&pool, &ada, &ada.card().text()).await;
    insert_contact_with_card(
        &pool,
        &grace,
        &grace.card_with_full_name("Grace Hopper").text(),
    )
    .await;
    insert_contact_with_card(
        &pool,
        &other,
        &ada.card_with_full_name("Ada Lovelace").text(),
    )
    .await;

    let full_names = |views: Vec<super::ContactView>| {
        views
            .into_iter()
            .map(|view| (view.display_name, view.full_name))
            .collect::<Vec<_>>()
    };
    let views = super::contact_views(store::list_contacts(&pool).await.unwrap());
    assert_eq!(
        full_names(views),
        [
            ("Ada".to_string(), None),
            ("Grace".to_string(), Some("Grace Hopper".to_string())),
            ("Other".to_string(), None),
        ],
        "a card with no full name, or one signed by someone else, shares none"
    );

    insert_contact_with_card(&pool, &ada, &ada.card_with_full_name("Ada Lovelace").text()).await;
    let views = super::contact_views(store::list_contacts(&pool).await.unwrap());
    assert_eq!(views[0].full_name.as_deref(), Some("Ada Lovelace"));
}

#[tokio::test]
async fn a_received_request_carries_the_full_name_of_its_card() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    let requester = Person::new("Requester");
    let request_id = "request-full-name";
    requests::receive_request(
        &pool,
        &recipient.identity,
        store::now(),
        &encode_nonce(&recipient.nonce()),
        &requester.card_with_full_name("Requester Full").text(),
        request_id,
        &requester.request_signature(&recipient.nonce(), request_id),
    )
    .await
    .unwrap();

    let views = super::request_views(&store::list_requests(&pool).await.unwrap());
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].full_name.as_deref(), Some("Requester Full"));
}

#[tokio::test]
async fn a_person_known_only_from_a_shared_space_can_be_blocked_and_unblocked() {
    let pool = migrated_memory_pool().await;
    let recipient = Person::new("Recipient");
    let member = Person::new("Member");
    let key = member.key.public_key().to_text();

    let unknown = requests::block_person(&pool, &key, store::now()).await;
    assert!(
        matches!(unknown, Err(ContactsError::Failed(_))),
        "{unknown:?}"
    );

    sqlx::query(
        "INSERT INTO collaboration_space_members (space_id, person_id, name, hue, sync_key)
         VALUES ('0123456789abcdef0123456789abcdef', ?, 'Mallory', 200, 'test:member')",
    )
    .bind(member.key.public_key().contact_id())
    .execute(&pool)
    .await
    .unwrap();
    requests::block_person(&pool, &key, store::now())
        .await
        .unwrap();
    let blocked = store::contact_by_key(&pool, &key).await.unwrap().unwrap();
    assert_eq!(blocked.state, "blocked");
    assert_eq!(blocked.display_name, "Mallory");
    assert_eq!(blocked.color, 17, "hue 200 falls in palette slot 17 of 32");
    assert!(blocked.card.is_none());
    assert!(store::blocked_keys(&pool).await.unwrap().contains(&key));

    // Their contact requests are dropped like a blocked contact's.
    deliver(&pool, &recipient, &member, "member-request").await;
    assert!(store::list_requests(&pool).await.unwrap().is_empty());

    // Unblocking leaves no contact behind.
    let removed = store::remove_contact(
        &pool,
        &blocked.id,
        blocked.revision,
        ContactState::Blocked,
        store::now(),
    )
    .await
    .unwrap();
    assert!(removed);
    assert!(store::contact_by_key(&pool, &key).await.unwrap().is_none());
    assert!(store::list_contacts(&pool).await.unwrap().is_empty());
    assert!(store::blocked_keys(&pool).await.unwrap().is_empty());
}

#[tokio::test]
async fn a_person_is_named_by_their_contact_name_else_by_a_shared_space() {
    let pool = migrated_memory_pool().await;
    let member = Person::new("Member");
    let person = member.key.public_key();
    assert_eq!(
        store::known_person_name(&pool, &person).await.unwrap(),
        None
    );

    sqlx::query(
        "INSERT INTO collaboration_space_members (space_id, person_id, name, hue, sync_key)
         VALUES ('0123456789abcdef0123456789abcdef', ?, 'Mallory', 200, 'test:member')",
    )
    .bind(person.contact_id())
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        store::known_person_name(&pool, &person)
            .await
            .unwrap()
            .as_deref(),
        Some("Mallory")
    );

    requests::block_person(&pool, &person.to_text(), store::now())
        .await
        .unwrap();
    sqlx::query("UPDATE contacts SET display_name = 'Mal' WHERE public_key = ?")
        .bind(person.to_text())
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        store::known_person_name(&pool, &person)
            .await
            .unwrap()
            .as_deref(),
        Some("Mal"),
        "the contact name comes before the published one"
    );
}
