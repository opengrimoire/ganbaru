//! The ownership offer exchange between an owner's and a candidate's vault databases.

use super::*;
use chrono::{DateTime, TimeZone};
use ganbaru_collaboration::ShareableScopes;
use ganbaru_db::test_support::migrated_memory_pool;
use ganbaru_people::identity::LocalIdentity;
use ganbaru_sync_contracts::{AdminKeyPair, Capabilities, ScopeKind};
use ganbaru_sync_replica::service::SyncRuntime;

const NOW: i64 = 1_800_000_000_000;
const DAY: i64 = 86_400_000;

fn key(seed: u8) -> PersonKeyPair {
    PersonKeyPair::from_seed(&[seed; 32]).unwrap()
}

fn at(ms: i64) -> DateTime<Utc> {
    Utc.timestamp_millis_opt(ms).single().unwrap()
}

fn space() -> SpaceId {
    SpaceId::from_slice(&[2; 16]).unwrap()
}

fn project() -> ScopeTarget {
    ScopeTarget {
        kind: ScopeKind::Project,
        root_key: "p1".to_string(),
    }
}

fn taking() -> TakingDevice {
    TakingDevice {
        device_id: "candidate.desktop".to_string(),
        admin_key: AdminKeyPair::from_seed(&[8; 32]).unwrap().public_key(),
        endpoints: vec!["192.168.1.20:43821".to_string()],
    }
}

fn code(error: CollaborationError) -> &'static str {
    match error {
        CollaborationError::NotPermitted(_) => "not_permitted",
        CollaborationError::Refused(_) => "refused",
        CollaborationError::InvalidRequest(_) => "invalid_request",
        CollaborationError::MainDeviceWaiting(_) => "main_device_waiting",
        CollaborationError::HasChildSpaces(_) => "has_child_spaces",
        _ => "other",
    }
}

/// A vault where the shared project `p1` is owned by person 1, with persons 2 and 3 as
/// commenters, anchored on this device when `anchored`.
async fn shared_project(anchored: bool) -> SqlitePool {
    let pool = migrated_memory_pool().await;
    sqlx::query(
        "INSERT INTO sync_spaces
            (space_id, vault_id, kind, parent_space_id, membership, created_at_ms,
             anchor_device_id, local_device_id)
         VALUES (?, 'vault-1', 'personal', NULL, 'explicit', 0, 'anchor.desktop', 'other.desktop'),
                (?, 'vault-2', 'shared', ?, 'explicit', 0, 'anchor.desktop', ?)",
    )
    .bind([1_u8; 16].as_slice())
    .bind(space().as_bytes().as_slice())
    .bind([1_u8; 16].as_slice())
    .bind(if anchored {
        "anchor.desktop"
    } else {
        "candidate.desktop"
    })
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO sync_scopes (scope_kind, root_key, space_id, state, bound_revision)
         VALUES ('project', 'p1', ?, 'active', 1)",
    )
    .bind(space().as_bytes().as_slice())
    .execute(&pool)
    .await
    .unwrap();
    for (seed, owner) in [(1, true), (2, false), (3, false)] {
        sqlx::query(
            "INSERT INTO sync_people
                (space_id, person_key, is_owner, direct_capabilities, admitted_revision)
             VALUES (?, ?, ?, ?, 1)",
        )
        .bind(space().as_bytes().as_slice())
        .bind(key(seed).public_key().as_bytes().as_slice())
        .bind(i64::from(owner))
        .bind((!owner).then(|| i64::from(Capabilities::COMMENT.bits())))
        .execute(&pool)
        .await
        .unwrap();
    }
    pool
}

/// Routes `message` through the pass of person `seed` on `pool` at `now_ms`.
async fn receive(pool: &SqlitePool, seed: u8, message: &MailboxMessage, now_ms: i64) -> bool {
    let person = key(seed);
    let identity = LocalIdentity {
        public_key: person.public_key(),
        card_nonce: Some([7; 16]),
        card_revision: 1,
        key: None,
    };
    let runtime = SyncRuntime::default();
    let scopes = ShareableScopes::released();
    let code_refusals = crate::collaboration::codes::refusal::CodeRefusals::default();
    let context = PassContext {
        pool,
        identity: &identity,
        key: &person,
        runtime: &runtime,
        device_id: "this.desktop",
        scopes: &scopes,
        code_refusals: &code_refusals,
        now: at(now_ms),
    };
    match message.kind {
        ganbaru_sync_contracts::mailbox::MailboxMessageKind::TransferOffer => {
            receive_offer(&context, message).await.unwrap()
        }
        _ => receive_answer(&context, message).await.unwrap(),
    }
}

async fn offer_to_three(owner_pool: &SqlitePool) -> (TransferOffer, MailboxMessage) {
    offer_transfer(
        owner_pool,
        &key(1).public_key(),
        &project(),
        &key(3).public_key(),
        NOW,
    )
    .await
    .unwrap()
}

async fn states(pool: &SqlitePool, now_ms: i64) -> Vec<(&'static str, &'static str)> {
    list_offers(pool, now_ms)
        .await
        .unwrap()
        .into_iter()
        .map(|view| (view.direction, view.state))
        .collect()
}

#[test]
fn offer_ids_parse_only_as_lowercase_hex_of_their_length() {
    let id = TransferOfferId::from_bytes([0xcd; 16]);
    assert_eq!(parse_offer_id(&hex(id.as_bytes())).unwrap(), id);
    for bad in ["", &"CD".repeat(16), &"cd".repeat(15), &"cd".repeat(17)] {
        assert_eq!(parse_offer_id(bad).map_err(code), Err("invalid_request"));
    }
}

#[tokio::test]
async fn only_the_anchoring_owner_offers_and_a_space_with_children_keeps_its_owner() {
    let elsewhere = shared_project(false).await;
    let offer = |pool: SqlitePool, own: u8, candidate: u8| async move {
        offer_transfer(
            &pool,
            &key(own).public_key(),
            &project(),
            &key(candidate).public_key(),
            NOW,
        )
        .await
        .map(|_| ())
        .map_err(code)
    };
    assert_eq!(offer(elsewhere, 1, 3).await, Err("refused"));
    let pool = shared_project(true).await;
    assert_eq!(offer(pool.clone(), 2, 3).await, Err("not_permitted"));
    assert_eq!(offer(pool.clone(), 1, 1).await, Err("refused"));
    assert_eq!(offer(pool.clone(), 1, 3).await, Ok(()));
    assert_eq!(offer(pool.clone(), 1, 2).await, Ok(()));
    assert_eq!(
        states(&pool, NOW).await,
        [("sent", "open")],
        "a new offer replaces the earlier one for the space"
    );
}

#[tokio::test]
async fn an_accepted_offer_reaches_the_owner_with_the_taking_desktop() {
    let owner_pool = shared_project(true).await;
    let candidate_pool = shared_project(false).await;
    let (offer, message) = offer_to_three(&owner_pool).await;
    assert!(receive(&candidate_pool, 3, &message, NOW).await);
    assert!(
        !receive(&candidate_pool, 3, &message, NOW).await,
        "a replayed offer is stored once"
    );
    let listed = list_offers(&candidate_pool, NOW).await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].direction, "received");
    assert_eq!(listed[0].scope_kind, Some("project"));
    assert_eq!(listed[0].root_key.as_deref(), Some("p1"));

    let own = key(3).public_key();
    let pending = answer_offer(&candidate_pool, &own, &offer.id, Some(taking()), NOW + 1)
        .await
        .unwrap();
    assert_eq!(pending.owner, key(1).public_key());
    record_answer(&candidate_pool, &pending.answer)
        .await
        .unwrap();
    assert_eq!(
        states(&candidate_pool, NOW + 1).await,
        [("received", "accepted")]
    );
    assert_eq!(
        answer_offer(&candidate_pool, &own, &offer.id, None, NOW + 2)
            .await
            .map(|_| ())
            .map_err(code),
        Err("refused"),
        "an answered offer is not answered again"
    );

    let mut forged = pending.message.clone();
    forged.sender = key(2).public_key();
    assert!(!receive(&owner_pool, 1, &forged, NOW + 2).await);
    assert!(receive(&owner_pool, 1, &pending.message, NOW + 2).await);
    assert!(!receive(&owner_pool, 1, &pending.message, NOW + 2).await);
    let stored = load(&owner_pool, &offer.id, Direction::Sent, NOW + 2)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.taking, Some(taking()));
}

#[tokio::test]
async fn a_declined_offer_is_forgotten_on_both_sides() {
    let owner_pool = shared_project(true).await;
    let candidate_pool = shared_project(false).await;
    let (offer, message) = offer_to_three(&owner_pool).await;
    assert!(receive(&candidate_pool, 3, &message, NOW).await);
    let pending = answer_offer(&candidate_pool, &key(3).public_key(), &offer.id, None, NOW)
        .await
        .unwrap();
    record_answer(&candidate_pool, &pending.answer)
        .await
        .unwrap();
    assert!(states(&candidate_pool, NOW).await.is_empty());
    assert!(receive(&owner_pool, 1, &pending.message, NOW).await);
    assert!(states(&owner_pool, NOW).await.is_empty());
}

#[tokio::test]
async fn an_offer_from_someone_the_log_does_not_name_as_owner_is_refused() {
    let candidate_pool = shared_project(false).await;
    let impostor = key(2);
    let forged = TransferOffer::new(space(), key(3).public_key(), DAY, NOW).unwrap();
    let message = transfer_offer_message(&forged, impostor.public_key(), NOW).unwrap();
    assert!(!receive(&candidate_pool, 3, &message, NOW).await);
    let unknown_space = TransferOffer::new(
        SpaceId::from_slice(&[9; 16]).unwrap(),
        key(3).public_key(),
        DAY,
        NOW,
    )
    .unwrap();
    let message = transfer_offer_message(&unknown_space, key(1).public_key(), NOW).unwrap();
    assert!(!receive(&candidate_pool, 3, &message, NOW).await);
    let genuine = TransferOffer::new(space(), key(3).public_key(), DAY, NOW).unwrap();
    let message = transfer_offer_message(&genuine, key(1).public_key(), NOW).unwrap();
    assert!(
        !receive(&candidate_pool, 2, &message, NOW).await,
        "an offer for another candidate is refused"
    );
    assert!(states(&candidate_pool, NOW).await.is_empty());
}

#[tokio::test]
async fn an_expired_offer_is_dropped_and_cannot_be_answered() {
    let owner_pool = shared_project(true).await;
    let candidate_pool = shared_project(false).await;
    let (offer, message) = offer_to_three(&owner_pool).await;
    assert!(!receive(&candidate_pool, 3, &message, offer.expires_at_ms).await);

    assert!(receive(&candidate_pool, 3, &message, NOW).await);
    let own = key(3).public_key();
    assert_eq!(
        answer_offer(
            &candidate_pool,
            &own,
            &offer.id,
            Some(taking()),
            offer.expires_at_ms
        )
        .await
        .map(|_| ())
        .map_err(code),
        Err("refused")
    );
    let pending = answer_offer(&candidate_pool, &own, &offer.id, Some(taking()), NOW)
        .await
        .unwrap();
    assert!(
        !receive(&owner_pool, 1, &pending.message, offer.expires_at_ms).await,
        "an answer after the offer lapsed is dropped"
    );
    assert!(states(&owner_pool, offer.expires_at_ms).await.is_empty());
    assert!(
        states(&candidate_pool, offer.expires_at_ms)
            .await
            .is_empty()
    );
}

#[tokio::test]
async fn an_accepted_offer_stays_until_the_sync_service_reports_it_past_its_expiry() {
    let owner_pool = shared_project(true).await;
    let candidate_pool = shared_project(false).await;
    let (offer, message) = offer_to_three(&owner_pool).await;
    assert!(receive(&candidate_pool, 3, &message, NOW).await);
    let pending = answer_offer(
        &candidate_pool,
        &key(3).public_key(),
        &offer.id,
        Some(taking()),
        NOW + 1,
    )
    .await
    .unwrap();
    assert!(receive(&owner_pool, 1, &pending.message, NOW + 2).await);

    let person = key(1);
    let identity = LocalIdentity {
        public_key: person.public_key(),
        card_nonce: Some([7; 16]),
        card_revision: 1,
        key: None,
    };
    let runtime = SyncRuntime::default();
    let scopes = ShareableScopes::released();
    let code_refusals = crate::collaboration::codes::refusal::CodeRefusals::default();
    let pass_at = |now_ms| PassContext {
        pool: &owner_pool,
        identity: &identity,
        key: &person,
        runtime: &runtime,
        device_id: "this.desktop",
        scopes: &scopes,
        code_refusals: &code_refusals,
        now: at(now_ms),
    };
    let lapsed = offer.expires_at_ms + 1;
    assert!(!carry_out_transfers(&pass_at(lapsed)).await.unwrap());
    assert_eq!(
        runtime.transfer_progress(offer.space),
        None,
        "the request waits for a pass of the space"
    );
    assert_eq!(
        states(&owner_pool, lapsed).await,
        [("sent", "accepted")],
        "an accepted offer outlives its expiry so the service can still report or demote"
    );
    let retained = offer.expires_at_ms + ACCEPTED_RETENTION_MS;
    assert!(!carry_out_transfers(&pass_at(retained)).await.unwrap());
    assert_eq!(
        states(&owner_pool, retained).await,
        [("sent", "accepted")],
        "a sent offer stays past any retention, since only its request demotes the desktop"
    );
    assert!(
        matches!(
            offer_transfer(
                &owner_pool,
                &key(1).public_key(),
                &project(),
                &key(3).public_key(),
                NOW + 3
            )
            .await,
            Err(CollaborationError::Refused(_))
        ),
        "a new offer waits until the accepted one is carried out"
    );

    runtime.record_transfer_progress_for_tests(offer.space, TransferProgress::Lapsed);
    assert!(carry_out_transfers(&pass_at(retained)).await.unwrap());
    assert!(states(&owner_pool, retained).await.is_empty());
    assert_eq!(runtime.transfer_progress(offer.space), None);
}

#[tokio::test]
async fn an_accepted_received_offer_goes_after_its_retention() {
    let candidate_pool = shared_project(false).await;
    let owner_pool = shared_project(true).await;
    let (offer, message) = offer_to_three(&owner_pool).await;
    assert!(receive(&candidate_pool, 3, &message, NOW).await);
    let pending = answer_offer(
        &candidate_pool,
        &key(3).public_key(),
        &offer.id,
        Some(taking()),
        NOW + 1,
    )
    .await
    .unwrap();
    record_answer(&candidate_pool, &pending.answer)
        .await
        .unwrap();
    let before = offer.expires_at_ms + ACCEPTED_RETENTION_MS - 1;
    prune(&candidate_pool, before).await.unwrap();
    assert_eq!(
        states(&candidate_pool, before).await,
        [("received", "accepted")]
    );
    prune(&candidate_pool, before + 1).await.unwrap();
    assert!(states(&candidate_pool, before + 1).await.is_empty());
}

/// The owner's offer to person 3 made at `now_ms`.
async fn offer_to_three_at(
    owner_pool: &SqlitePool,
    now_ms: i64,
) -> (TransferOffer, MailboxMessage) {
    offer_transfer(
        owner_pool,
        &key(1).public_key(),
        &project(),
        &key(3).public_key(),
        now_ms,
    )
    .await
    .unwrap()
}

/// The ids of the received offers the candidate holds at `now_ms`.
async fn received_ids(pool: &SqlitePool, now_ms: i64) -> Vec<String> {
    list_offers(pool, now_ms)
        .await
        .unwrap()
        .into_iter()
        .filter(|view| view.direction == "received")
        .map(|view| view.offer_id)
        .collect()
}

#[tokio::test]
async fn the_candidate_holds_one_offer_per_space_and_a_replay_never_brings_one_back() {
    let owner_pool = shared_project(true).await;
    let candidate_pool = shared_project(false).await;
    let (older, older_message) = offer_to_three_at(&owner_pool, NOW).await;
    let (newer, newer_message) = offer_to_three_at(&owner_pool, NOW + 1).await;
    let later = NOW + 2;
    assert!(receive(&candidate_pool, 3, &older_message, later).await);
    assert!(receive(&candidate_pool, 3, &newer_message, later).await);
    assert_eq!(
        received_ids(&candidate_pool, later).await,
        [hex(newer.id.as_bytes())],
        "a newer offer replaces the open one"
    );
    assert!(
        !receive(&candidate_pool, 3, &older_message, later).await,
        "an older offer never replaces a newer one"
    );

    let pending = answer_offer(
        &candidate_pool,
        &key(3).public_key(),
        &newer.id,
        None,
        later,
    )
    .await
    .unwrap();
    record_answer(&candidate_pool, &pending.answer)
        .await
        .unwrap();
    assert!(received_ids(&candidate_pool, later).await.is_empty());
    for replayed in [&newer_message, &older_message] {
        assert!(!receive(&candidate_pool, 3, replayed, later).await);
    }
    assert!(
        received_ids(&candidate_pool, later).await.is_empty(),
        "a declined offer stays declined"
    );
    assert!(
        load(&candidate_pool, &older.id, Direction::Received, later)
            .await
            .unwrap()
            .is_none()
    );

    // A later offer is held again, and none replaces it once it was accepted.
    let (accepted, accepted_message) = offer_to_three_at(&owner_pool, NOW + 3).await;
    assert!(receive(&candidate_pool, 3, &accepted_message, NOW + 3).await);
    let pending = answer_offer(
        &candidate_pool,
        &key(3).public_key(),
        &accepted.id,
        Some(taking()),
        NOW + 3,
    )
    .await
    .unwrap();
    record_answer(&candidate_pool, &pending.answer)
        .await
        .unwrap();
    let (_, next_message) = offer_to_three_at(&owner_pool, NOW + 4).await;
    assert!(!receive(&candidate_pool, 3, &next_message, NOW + 4).await);
    assert_eq!(
        states(&candidate_pool, NOW + 4).await,
        [("received", "accepted")]
    );

    // The declined marker goes once every offer made before it has expired.
    let forget = newer.offered_at_ms + MAX_TRANSFER_OFFER_LIFETIME_MS;
    prune(&candidate_pool, forget - 1).await.unwrap();
    let declined = || async {
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM collaboration_declined_transfer_offers")
            .fetch_one(&candidate_pool)
            .await
            .unwrap()
    };
    assert_eq!(declined().await, 1);
    prune(&candidate_pool, forget).await.unwrap();
    assert_eq!(declined().await, 0);
}

#[tokio::test]
async fn a_withdrawn_offer_ignores_a_later_acceptance_and_an_accepted_one_cannot_be_withdrawn() {
    let owner_pool = shared_project(true).await;
    let candidate_pool = shared_project(false).await;
    let (offer, message) = offer_to_three(&owner_pool).await;
    assert!(receive(&candidate_pool, 3, &message, NOW).await);
    assert_eq!(
        withdraw_offer(&candidate_pool, &offer.id)
            .await
            .map_err(code),
        Err("refused"),
        "the candidate cannot withdraw an offer it received"
    );
    withdraw_offer(&owner_pool, &offer.id).await.unwrap();
    assert!(states(&owner_pool, NOW).await.is_empty());
    let pending = answer_offer(
        &candidate_pool,
        &key(3).public_key(),
        &offer.id,
        Some(taking()),
        NOW + 1,
    )
    .await
    .unwrap();
    assert!(!receive(&owner_pool, 1, &pending.message, NOW + 1).await);
    assert!(states(&owner_pool, NOW + 1).await.is_empty());

    // A fresh candidate vault, since the first one still holds its answered copy of the withdrawn offer.
    let candidate_pool = shared_project(false).await;
    let (second, message) = offer_to_three(&owner_pool).await;
    let pending = {
        assert!(receive(&candidate_pool, 3, &message, NOW + 2).await);
        answer_offer(
            &candidate_pool,
            &key(3).public_key(),
            &second.id,
            Some(taking()),
            NOW + 2,
        )
        .await
        .unwrap()
    };
    assert!(receive(&owner_pool, 1, &pending.message, NOW + 2).await);
    assert_eq!(
        withdraw_offer(&owner_pool, &second.id).await.map_err(code),
        Err("refused"),
        "an accepted offer is being carried out"
    );
}

#[tokio::test]
async fn an_offer_names_no_title_for_an_item_this_vault_does_not_hold_and_cuts_a_long_one() {
    let owner_pool = shared_project(true).await;
    offer_to_three(&owner_pool).await;
    let listed = list_offers(&owner_pool, NOW).await.unwrap();
    assert_eq!(listed[0].title, None);
    let long = "é".repeat(MAX_TITLE_BYTES);
    let cut = bounded_title(&long);
    assert!(cut.len() <= MAX_TITLE_BYTES && long.starts_with(&cut));
    assert_eq!(bounded_title("Plans"), "Plans");
}
