//! Code issue checks, redemption routing, the approval list, and decisions against a migrated
//! vault database.

use super::*;
use crate::collaboration::mailbox::{self, PersonMailbox};
use crate::collaboration::tests::Device;
use chrono::TimeZone;
use ganbaru_collaboration::{
    AnchorAddress, InvitationDraft, InviteeStanding, InviterDevice, InviterStanding,
};
use ganbaru_contacts::{CardMailbox, ContactCard, RelayAddress, sign_card};
use ganbaru_db::test_support::migrated_memory_pool;
use ganbaru_people::identity::LocalIdentity;
use ganbaru_sync_contracts::mailbox::MailboxId;
use ganbaru_sync_contracts::{
    AdminKeyPair, Charter, RowKey, ScopeRoot, SpaceId, SpaceKind, sign_charter,
};
use ganbaru_sync_replica::service::SyncRuntime;
use std::cell::Cell;

const NOW: i64 = 1_800_000_000_000;
const DEVICE_FINGERPRINT: [u8; 32] = [7; 32];
/// The id [`DEVICE_FINGERPRINT`] derives.
const DEVICE: &str = "d-4e84x516pdbgm55ta12ddjtey1v8jvsg";

fn key(seed: u8) -> PersonKeyPair {
    PersonKeyPair::from_seed(&[seed; 32]).unwrap()
}

fn at(ms: i64) -> DateTime<Utc> {
    Utc.timestamp_millis_opt(ms).single().unwrap()
}

fn card(key: &PersonKeyPair, name: &str) -> SignedCard {
    sign_card(
        &ContactCard {
            public_key: key.public_key(),
            display_name: name.to_string(),
            color: 3,
            full_name: String::new(),
            nonce: [7; 16],
            endpoint_hint: String::new(),
            coordinator_fingerprint: None,
            encryption_key: key.encryption_key_pair().public_key(),
            mailbox: Some(CardMailbox {
                relay_address: RelayAddress::parse("relay.example.org:443").unwrap(),
                relay_pin: [5; 32],
                mailbox_id: [6; 16],
            }),
            issued_at_ms: NOW - 1_000,
        },
        key,
    )
    .unwrap()
}

fn offer(capabilities: Capabilities) -> CodeOffer {
    CodeOffer {
        target: ScopeTarget {
            kind: ScopeKind::Project,
            root_key: "p1".to_string(),
        },
        title: "Plans".to_string(),
        capabilities,
        access_end_ms: None,
    }
}

fn code(error: CollaborationError) -> &'static str {
    match error {
        CollaborationError::NotPermitted(_) => "not_permitted",
        CollaborationError::NoMailbox(_) => "no_mailbox",
        CollaborationError::Refused(_) => "refused",
        CollaborationError::InvalidRequest(_) => "invalid_request",
        CollaborationError::InvalidCode(_) => "invalid_code",
        CollaborationError::CodeExpired(_) => "code_expired",
        CollaborationError::CodeAlreadyUsed(_) => "code_already_used",
        CollaborationError::OwnCode(_) => "own_code",
        CollaborationError::NotShared(_) => "not_shared",
        _ => "other",
    }
}

/// A shared project `p1` owned by person 1, with person 2 holding comment and invite and
/// person 3 holding comment alone, anchored on this device when `anchored`.
async fn shared_project(pool: &SqlitePool, anchored: bool) {
    let space = SpaceId::from_slice(&[2; 16]).unwrap();
    sqlx::query(
        "INSERT INTO sync_spaces
            (space_id, vault_id, kind, parent_space_id, membership, created_at_ms,
             anchor_device_id, local_device_id)
         VALUES (?, 'vault-1', 'personal', NULL, 'explicit', 0, ?, 'other.desktop'),
                (?, 'vault-2', 'shared', ?, 'explicit', 0, ?, ?)",
    )
    .bind([1_u8; 16].as_slice())
    .bind(DEVICE)
    .bind(space.as_bytes().as_slice())
    .bind([1_u8; 16].as_slice())
    .bind(DEVICE)
    .bind(if anchored { DEVICE } else { "other.desktop" })
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO sync_scopes (scope_kind, root_key, space_id, state, bound_revision)
         VALUES ('project', 'p1', ?, 'active', 1)",
    )
    .bind(space.as_bytes().as_slice())
    .execute(pool)
    .await
    .unwrap();
    let inviter = Capabilities::COMMENT.union(Capabilities::INVITE);
    for (seed, owner, bits) in [
        (1, true, None),
        (2, false, Some(inviter.bits())),
        (3, false, Some(Capabilities::COMMENT.bits())),
    ] {
        sqlx::query(
            "INSERT INTO sync_people
                (space_id, person_key, is_owner, direct_capabilities, admitted_revision)
             VALUES (?, ?, ?, ?, 1)",
        )
        .bind(space.as_bytes().as_slice())
        .bind(key(seed).public_key().as_bytes().as_slice())
        .bind(i64::from(owner))
        .bind(bits.map(i64::from))
        .execute(pool)
        .await
        .unwrap();
    }
}

async fn with_mailbox(pool: &SqlitePool) {
    let created = PersonMailbox {
        relay: RelayAddress::parse("relay.example.org:7443").unwrap(),
        relay_pin: [9; 32],
        id: MailboxId::from_bytes([1; 16]),
        read_through: 0,
        seen: Vec::new(),
    };
    assert!(mailbox::insert(pool, &created).await.unwrap());
}

/// A pool with the shared project, the mailbox, and a code person 1 issued on this device.
async fn issued_code() -> (SqlitePool, InvitationCode) {
    let pool = migrated_memory_pool().await;
    shared_project(&pool, true).await;
    with_mailbox(&pool).await;
    let owner = key(1);
    let code = create_code(
        &pool,
        &owner,
        &card(&owner, "Ada"),
        DEVICE,
        &offer(Capabilities::COMMENT),
        CODE_LIFETIME_MS,
        NOW,
    )
    .await
    .unwrap();
    (pool, code)
}

fn redemption_by(code: &InvitationCode, seed: u8, now_ms: i64) -> MailboxMessage {
    let redeemer = key(seed);
    let redemption = Redemption::create(code, &card(&redeemer, "Bo"), &redeemer, now_ms).unwrap();
    redemption_message(&redemption, now_ms).unwrap()
}

async fn receive_as(
    pool: &SqlitePool,
    device_id: &str,
    message: &MailboxMessage,
    now_ms: i64,
) -> bool {
    let code_refusals = refusal::CodeRefusals::default();
    receive_with(pool, device_id, message, now_ms, &code_refusals).await
}

/// Routes a redemption as the inviter, queueing any refusal it draws in `code_refusals`.
async fn receive_with(
    pool: &SqlitePool,
    device_id: &str,
    message: &MailboxMessage,
    now_ms: i64,
    code_refusals: &refusal::CodeRefusals,
) -> bool {
    receive_stored(pool, device_id, message, now_ms, now_ms, code_refusals).await
}

/// Routes a redemption the relay stored at `received_at_ms` as the inviter at `now_ms`.
async fn receive_stored(
    pool: &SqlitePool,
    device_id: &str,
    message: &MailboxMessage,
    received_at_ms: i64,
    now_ms: i64,
    code_refusals: &refusal::CodeRefusals,
) -> bool {
    let owner = key(1);
    let identity = LocalIdentity {
        public_key: owner.public_key(),
        card_nonce: Some([7; 16]),
        card_revision: 1,
        key: None,
    };
    let runtime = SyncRuntime::default();
    let scopes = ShareableScopes::released();
    let context = PassContext {
        pool,
        identity: &identity,
        key: &owner,
        runtime: &runtime,
        device_id,
        scopes: &scopes,
        code_refusals,
        now: at(now_ms),
    };
    receive_redemption(&context, message, received_at_ms)
        .await
        .unwrap()
}

#[test]
fn code_ids_round_trip_and_malformed_ids_are_refused() {
    let id = CodeId::from_bytes([0xab; CODE_ID_BYTES]);
    let text = code_id_text(&id);
    assert_eq!(text, "ab".repeat(CODE_ID_BYTES));
    assert_eq!(parse_code_id(&text).unwrap(), id);
    for bad in [
        String::new(),
        "AB".repeat(CODE_ID_BYTES),
        "ab".repeat(CODE_ID_BYTES - 1),
        format!("{}0", "ab".repeat(CODE_ID_BYTES)),
        format!("{}+g", "ab".repeat(CODE_ID_BYTES - 1)),
    ] {
        assert_eq!(parse_code_id(&bad).map_err(code), Err("invalid_request"));
    }
}

#[tokio::test]
async fn issuing_a_code_needs_the_mailbox_the_invite_capability_and_the_anchor() {
    let pool = migrated_memory_pool().await;
    shared_project(&pool, true).await;
    let issue = async |seed: u8, offered: CodeOffer| {
        let person = key(seed);
        create_code(
            &pool,
            &person,
            &card(&person, "Ada"),
            DEVICE,
            &offered,
            CODE_LIFETIME_MS,
            NOW,
        )
        .await
        .map(|_| ())
        .map_err(code)
    };
    let comment = || offer(Capabilities::COMMENT);
    assert_eq!(issue(1, comment()).await, Err("no_mailbox"));
    with_mailbox(&pool).await;
    assert_eq!(issue(3, comment()).await, Err("not_permitted"));
    assert_eq!(
        issue(2, offer(Capabilities::ALL)).await,
        Err("not_permitted"),
        "a code offers no more than its issuer holds"
    );
    let untitled = CodeOffer {
        title: " ".to_string(),
        ..comment()
    };
    assert_eq!(issue(1, untitled).await, Err("invalid_request"));
    let unshared = CodeOffer {
        target: ScopeTarget {
            kind: ScopeKind::Project,
            root_key: "p9".to_string(),
        },
        ..comment()
    };
    assert_eq!(issue(1, unshared).await, Err("not_shared"));
    assert_eq!(issue(2, comment()).await, Ok(()));
    let records = records_store::load(&pool).await.unwrap();
    let issued: Vec<_> = records.codes.records().collect();
    assert_eq!(issued.len(), 1);
    assert!(records.issued_code_here(&issued[0].code.id, DEVICE));
    assert_eq!(
        load_offer(&pool, &issued[0].code.id, NOW).await.unwrap(),
        Some(comment())
    );

    let elsewhere = migrated_memory_pool().await;
    shared_project(&elsewhere, false).await;
    with_mailbox(&elsewhere).await;
    let owner = key(1);
    let refused = create_code(
        &elsewhere,
        &owner,
        &card(&owner, "Ada"),
        DEVICE,
        &comment(),
        CODE_LIFETIME_MS,
        NOW,
    )
    .await
    .map_err(code);
    assert_eq!(refused.map(|_| ()), Err("refused"));
}

#[tokio::test]
async fn only_the_issuing_device_holds_a_redemption_and_a_replay_is_dropped() {
    let (pool, issued) = issued_code().await;
    let message = redemption_by(&issued, 4, NOW + 1_000);
    assert!(!receive_as(&pool, "other.desktop", &message, NOW + 1_000).await);
    assert!(
        pending_approvals(&pool, &key(1).public_key(), DEVICE, NOW + 1_000)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(receive_as(&pool, DEVICE, &message, NOW + 1_000).await);
    let again = redemption_by(&issued, 5, NOW + 2_000);
    assert!(
        !receive_as(&pool, DEVICE, &again, NOW + 2_000).await,
        "a code is redeemed once"
    );
    let pending = pending_approvals(&pool, &key(1).public_key(), DEVICE, NOW + 2_000)
        .await
        .unwrap();
    assert_eq!(pending.len(), 1);
    let waiting = &pending[0];
    assert_eq!(waiting.state, "redeemed");
    assert_eq!(waiting.redeemer_key, key(4).public_key().to_text());
    assert_eq!(waiting.redeemer_name.as_deref(), Some("Bo"));
    assert_eq!(
        waiting.verification_code,
        Some(card(&key(4), "Bo").verification_code())
    );
    assert_eq!(waiting.capabilities, vec!["comment"]);
    assert!(
        pending_approvals(&pool, &key(3).public_key(), DEVICE, NOW + 2_000)
            .await
            .unwrap()
            .is_empty(),
        "a person who may not invite sees no approvals"
    );
}

#[tokio::test]
async fn a_blocked_sender_and_a_code_without_an_offer_are_dropped() {
    let (pool, issued) = issued_code().await;
    let blocked = card(&key(4), "Bo");
    let card_text = blocked.text();
    contact_store::block_contact(
        &pool,
        NewContact {
            public_key: &key(4).public_key().to_text(),
            display_name: "Bo",
            color: 3,
            card: Some(&card_text),
        },
        at(NOW),
    )
    .await
    .unwrap();
    let message = redemption_by(&issued, 4, NOW + 1_000);
    assert!(!receive_as(&pool, DEVICE, &message, NOW + 1_000).await);
    drop_offer(&pool, &issued.id, NOW).await.unwrap();
    let message = redemption_by(&issued, 5, NOW + 1_000);
    assert!(!receive_as(&pool, DEVICE, &message, NOW + 1_000).await);
}

#[tokio::test]
async fn declining_closes_the_redemption_and_forgets_the_offer() {
    let (pool, issued) = issued_code().await;
    let message = redemption_by(&issued, 4, NOW + 1_000);
    assert!(receive_as(&pool, DEVICE, &message, NOW + 1_000).await);
    let owner = key(1).public_key();
    let stranger = key(3).public_key();
    let not_inviter = decide(&pool, &stranger, DEVICE, &issued.id, false, at(NOW));
    assert_eq!(not_inviter.await.map_err(code), Err("not_permitted"));
    let elsewhere = decide(&pool, &owner, "other.desktop", &issued.id, true, at(NOW));
    assert_eq!(elsewhere.await.map_err(code), Err("refused"));
    let declined = decide(&pool, &owner, DEVICE, &issued.id, false, at(NOW + 2_000));
    assert_eq!(declined.await.unwrap(), CodeDecision::Closed);
    assert_eq!(load_offer(&pool, &issued.id, NOW).await.unwrap(), None);
    let records = records_store::load(&pool).await.unwrap();
    let state = &records.codes.records().next().unwrap().state;
    assert!(matches!(state, CodeState::Declined));
    let again = decide(&pool, &owner, DEVICE, &issued.id, true, at(NOW + 3_000));
    assert_eq!(again.await.map_err(code), Err("refused"));
}

#[tokio::test]
async fn approving_adopts_the_redeemer_and_can_be_retried_until_the_invitation_is_issued() {
    let (pool, issued) = issued_code().await;
    let message = redemption_by(&issued, 4, NOW + 1_000);
    assert!(receive_as(&pool, DEVICE, &message, NOW + 1_000).await);
    let owner = key(1).public_key();
    let redeemer = key(4).public_key();
    let expected = CodeDecision::Invite {
        redeemer,
        offer: offer(Capabilities::COMMENT),
    };
    let approved = decide(&pool, &owner, DEVICE, &issued.id, true, at(NOW + 2_000));
    assert_eq!(approved.await.unwrap(), expected);
    let contact = contact_store::contact_by_key(&pool, &redeemer.to_text())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(contact.invite_trust, TrustKind::NotAllowed.as_str());
    let pending = pending_approvals(&pool, &owner, DEVICE, NOW + 2_000)
        .await
        .unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].state, "approved");
    assert_eq!(pending[0].verification_code, None);
    assert_eq!(pending[0].redeemer_name.as_deref(), Some("Bo"));
    let retried = decide(&pool, &owner, DEVICE, &issued.id, true, at(NOW + 3_000));
    assert_eq!(retried.await.unwrap(), expected);
    let dropped = decide(&pool, &owner, DEVICE, &issued.id, false, at(NOW + 4_000));
    assert_eq!(dropped.await.unwrap(), CodeDecision::Closed);
    assert!(
        pending_approvals(&pool, &owner, DEVICE, NOW + 4_000)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn an_offer_lapses_with_its_code_and_the_wait_for_approval() {
    let (pool, issued) = issued_code().await;
    let lapses = issued.expires_at_ms + MAX_INVITATION_LIFETIME_MS;
    assert!(
        load_offer(&pool, &issued.id, lapses - 1)
            .await
            .unwrap()
            .is_some()
    );
    assert_eq!(load_offer(&pool, &issued.id, lapses).await.unwrap(), None);
    let late = redemption_by(&issued, 4, issued.expires_at_ms - 1);
    assert!(receive_as(&pool, DEVICE, &late, issued.expires_at_ms - 1).await);
    let owner = key(1).public_key();
    let decision = decide(&pool, &owner, DEVICE, &issued.id, true, at(lapses));
    assert_eq!(decision.await.map_err(code), Err("refused"));
}

#[tokio::test]
async fn adopting_a_card_keeps_existing_trust_and_refuses_blocked_people() {
    let pool = migrated_memory_pool().await;
    let inviter = card(&key(1), "Ada");
    adopt_card_contact(&pool, &inviter, TrustKind::Once, at(NOW))
        .await
        .unwrap();
    let text = key(1).public_key().to_text();
    let stored = contact_store::contact_by_key(&pool, &text)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.invite_trust, TrustKind::Once.as_str());
    adopt_card_contact(&pool, &inviter, TrustKind::NotAllowed, at(NOW + 1))
        .await
        .unwrap();
    let kept = contact_store::contact_by_key(&pool, &text)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        kept.invite_trust,
        TrustKind::Once.as_str(),
        "an existing contact keeps the trust the person gave it"
    );

    let blocked = card(&key(2), "Bo");
    let card_text = blocked.text();
    contact_store::block_contact(
        &pool,
        NewContact {
            public_key: &key(2).public_key().to_text(),
            display_name: "Bo",
            color: 3,
            card: Some(&card_text),
        },
        at(NOW),
    )
    .await
    .unwrap();
    let refused = adopt_card_contact(&pool, &blocked, TrustKind::Once, at(NOW)).await;
    assert_eq!(refused.map_err(code), Err("refused"));
}

#[tokio::test]
async fn redeeming_refuses_text_that_is_not_a_code() {
    let pool = migrated_memory_pool().await;
    let redeemer = key(4);
    let refused = redeem_code(
        &pool,
        &redeemer,
        &card(&redeemer, "Bo"),
        "GANBC-not-a-code",
        &WaitingLedger::default(),
        at(NOW),
    )
    .await;
    assert_eq!(refused.map_err(code).err(), Some("invalid_code"));
}

#[tokio::test]
async fn redeeming_names_an_expired_code_ones_own_code_and_a_code_this_device_already_redeemed() {
    let (pool, issued) = issued_code().await;
    let text = issued.to_text();
    let redeemer = key(4);
    let redeemer_card = card(&redeemer, "Bo");
    let none = WaitingLedger::default();
    let expired = redeem_code(
        &pool,
        &redeemer,
        &redeemer_card,
        &text,
        &none,
        at(issued.expires_at_ms),
    )
    .await;
    assert_eq!(expired.map_err(code).err(), Some("code_expired"));

    let owner = key(1);
    let own = redeem_code(
        &pool,
        &owner,
        &card(&owner, "Ada"),
        &text,
        &none,
        at(NOW + 1),
    )
    .await;
    assert_eq!(own.map_err(code).err(), Some("own_code"));

    let mut waiting = WaitingLedger::default();
    let records = records_store::load(&pool).await.unwrap();
    let entry = waiting::entry_for(&records, &owner.public_key(), None, NOW);
    waiting.record(code_id_text(&issued.id), entry, NOW);
    let again = redeem_code(
        &pool,
        &redeemer,
        &redeemer_card,
        &text,
        &waiting,
        at(NOW + 1),
    )
    .await;
    assert_eq!(again.map_err(code).err(), Some("code_already_used"));
}

/// Issues an invitation to `redeemer` under `offer` into the ledger from person 1's anchoring
/// device and saves it, as [`issue_invitation`] does once the anchor queued the admission.
async fn issue_into_ledger(
    pool: &SqlitePool,
    redeemer: PersonPublicKey,
    offer: CodeOffer,
    now_ms: i64,
) -> Result<SignedInvitation, CollaborationError> {
    let owner = key(1);
    let device = Device::inviting(&owner, DEVICE_FINGERPRINT);
    let parent = SpaceId::personal("vault-1");
    let mut charter = Charter {
        space: parent,
        founder: owner.public_key(),
        kind: SpaceKind::Shared {
            parent,
            root: ScopeRoot {
                kind: offer.target.kind,
                key: RowKey::new(&offer.target.root_key).unwrap(),
            },
        },
        anchor_device_id: DEVICE.to_string(),
        anchor_device_key: device.key.public_key(),
        anchor_tls_fingerprint: device.certificate.certificate.tls_fingerprint,
        anchor_admin_key: AdminKeyPair::generate().unwrap().1.public_key(),
        recovery_admin_key: AdminKeyPair::generate().unwrap().1.public_key(),
        discovery_key: [0xd1; 32],
        created_at_ms: now_ms - 1_000,
    };
    charter.space = charter.shared_space_id().unwrap();
    let mut records = records_store::load(pool).await?;
    let issued = records
        .ledger
        .issue(
            InvitationDraft {
                charter: sign_charter(&charter, &owner).unwrap(),
                title: offer.title,
                anchor: AnchorAddress {
                    device_id: DEVICE.to_string(),
                    device_key: device.key.public_key(),
                    tls_fingerprint: device.certificate.certificate.tls_fingerprint,
                    endpoints: vec!["192.168.1.20:43821".to_string()],
                },
                relay: None,
                capabilities: offer.capabilities,
                access_end_ms: offer.access_end_ms,
                invitee: redeemer,
                lifetime_ms: MAX_INVITATION_LIFETIME_MS,
            },
            InviterStanding {
                capabilities: Capabilities::ALL,
                access_end_ms: None,
            },
            InviteeStanding::New,
            InviterDevice {
                device: &device.key,
                certificate: device.certificate.clone(),
            },
            &ShareableScopes::for_tests(&[ScopeKind::Project]),
            now_ms,
        )
        .map_err(|error| CollaborationError::Refused(error.to_string()))?;
    records_store::save(pool, &records).await?;
    Ok(issued.invitation)
}

/// A pool whose code was redeemed by person 4 and waits for person 1's decision.
async fn redeemed_code() -> (SqlitePool, InvitationCode) {
    let (pool, issued) = issued_code().await;
    let message = redemption_by(&issued, 4, NOW + 1_000);
    assert!(receive_as(&pool, DEVICE, &message, NOW + 1_000).await);
    (pool, issued)
}

/// Approves the code as person 1 at `now_ms`, counting issues in `issues` and answering every
/// delivery with `delivered`.
async fn approve_at(
    pool: &SqlitePool,
    id: &CodeId,
    now_ms: i64,
    issues: &Cell<u32>,
    delivered: bool,
) -> Result<Option<ApprovedInvitation>, CollaborationError> {
    let issue = async |redeemer: PersonPublicKey, offer: CodeOffer| {
        issues.set(issues.get() + 1);
        issue_into_ledger(pool, redeemer, offer, now_ms).await
    };
    let deliver = async |_: &SignedInvitation| delivered;
    approve_redemption(
        pool,
        &key(1).public_key(),
        DEVICE,
        id,
        true,
        at(now_ms),
        issue,
        deliver,
    )
    .await
}

async fn ledger_size(pool: &SqlitePool) -> usize {
    records_store::load(pool)
        .await
        .unwrap()
        .ledger
        .records()
        .count()
}

#[tokio::test]
async fn a_failed_delivery_keeps_the_invitation_and_a_repeated_approval_never_issues_twice() {
    let (pool, issued) = redeemed_code().await;
    let issues = Cell::new(0);
    let first = approve_at(&pool, &issued.id, NOW + 2_000, &issues, false)
        .await
        .unwrap()
        .unwrap();
    assert!(!first.delivered);
    assert_eq!(issues.get(), 1);
    assert!(
        load_offer(&pool, &issued.id, NOW + 2_000)
            .await
            .unwrap()
            .is_some(),
        "an undelivered invitation keeps its offer"
    );
    let owner = key(1).public_key();
    let pending = pending_approvals(&pool, &owner, DEVICE, NOW + 2_000)
        .await
        .unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].state, "approved");
    let shown = pending[0].invitation.as_ref().unwrap();
    assert_eq!(
        shown.id,
        invitation_id_text(&first.invitation.invitation.id)
    );
    assert_eq!(shown.text, first.invitation.to_text());

    let again = approve_at(&pool, &issued.id, NOW + 3_000, &issues, false)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        again.invitation, first.invitation,
        "the same invitation is retried"
    );
    assert_eq!(issues.get(), 1);
    assert_eq!(ledger_size(&pool).await, 1, "one admission, never a second");

    let delivered = approve_at(&pool, &issued.id, NOW + 4_000, &issues, true)
        .await
        .unwrap()
        .unwrap();
    assert!(delivered.delivered);
    assert_eq!(delivered.invitation, first.invitation);
    assert_eq!(
        load_offer(&pool, &issued.id, NOW + 4_000).await.unwrap(),
        None
    );
    assert!(
        pending_approvals(&pool, &owner, DEVICE, NOW + 4_000)
            .await
            .unwrap()
            .is_empty()
    );
    let after = approve_at(&pool, &issued.id, NOW + 5_000, &issues, true).await;
    assert_eq!(after.map_err(code), Err("refused"));
    assert_eq!(issues.get(), 1);
}

#[tokio::test]
async fn an_issue_saved_before_the_offer_learned_of_it_is_found_instead_of_issued_again() {
    let (pool, issued) = redeemed_code().await;
    let owner = key(1).public_key();
    let decision = decide(&pool, &owner, DEVICE, &issued.id, true, at(NOW + 2_000))
        .await
        .unwrap();
    let CodeDecision::Invite { redeemer, offer } = decision else {
        panic!("the approval asks for an invitation");
    };
    let orphan = issue_into_ledger(&pool, redeemer, offer, NOW + 2_000)
        .await
        .unwrap();
    let issues = Cell::new(0);
    let found = approve_at(&pool, &issued.id, NOW + 3_000, &issues, false)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found.invitation, orphan);
    assert_eq!(issues.get(), 0);
    assert_eq!(
        offer_invitation(&pool, &issued.id).await.unwrap(),
        Some(orphan.invitation.id)
    );
}

#[tokio::test]
async fn an_undelivered_invitation_outlives_the_code_and_ends_with_the_invitation() {
    let (pool, issued) = redeemed_code().await;
    let lapses = issued.expires_at_ms + MAX_INVITATION_LIFETIME_MS;
    let issues = Cell::new(0);
    // The last moment the redemption made at `NOW + 1_000` can still be approved.
    let last_approval = NOW + 1_000 + MAX_INVITATION_LIFETIME_MS - 10;
    let late = approve_at(&pool, &issued.id, last_approval, &issues, false)
        .await
        .unwrap()
        .unwrap();
    let expires = late.invitation.invitation.expires_at_ms;
    assert!(expires > lapses);
    assert!(
        load_offer(&pool, &issued.id, lapses + 5)
            .await
            .unwrap()
            .is_some(),
        "the offer waits for the invitation, not the code"
    );
    let owner = key(1).public_key();
    let waiting = decide(&pool, &owner, DEVICE, &issued.id, true, at(expires - 1));
    assert!(matches!(
        waiting.await.unwrap(),
        CodeDecision::Deliver { .. }
    ));
    assert_eq!(load_offer(&pool, &issued.id, expires).await.unwrap(), None);
}

#[tokio::test]
async fn a_withdrawn_invitation_ends_the_approval_instead_of_being_offered_again() {
    let (pool, issued) = redeemed_code().await;
    let issues = Cell::new(0);
    let approved = approve_at(&pool, &issued.id, NOW + 2_000, &issues, false)
        .await
        .unwrap()
        .unwrap();
    let owner = key(1);
    let device = Device::inviting(&owner, DEVICE_FINGERPRINT);
    let mut records = records_store::load(&pool).await.unwrap();
    records
        .ledger
        .revoke(&approved.invitation.invitation.id, &device.key, NOW + 3_000)
        .unwrap();
    records_store::save(&pool, &records).await.unwrap();
    assert!(
        pending_approvals(&pool, &owner.public_key(), DEVICE, NOW + 3_000)
            .await
            .unwrap()
            .is_empty(),
        "a withdrawn invitation is no longer offered for copying"
    );
    let refused = approve_at(&pool, &issued.id, NOW + 3_000, &issues, true).await;
    assert_eq!(refused.map_err(code), Err("refused"));
    assert_eq!(issues.get(), 1);
}

#[tokio::test]
async fn the_pass_redelivers_nothing_it_cannot_and_forgets_ended_invitations() {
    let (pool, issued) = redeemed_code().await;
    let issues = Cell::new(0);
    let approved = approve_at(&pool, &issued.id, NOW + 2_000, &issues, false)
        .await
        .unwrap()
        .unwrap();
    let owner = key(1);
    let identity = LocalIdentity {
        public_key: owner.public_key(),
        card_nonce: Some([7; 16]),
        card_revision: 1,
        key: None,
    };
    let runtime = SyncRuntime::default();
    let scopes = ShareableScopes::released();
    let code_refusals = crate::collaboration::codes::refusal::CodeRefusals::default();
    let expires = approved.invitation.invitation.expires_at_ms;
    let context = PassContext {
        pool: &pool,
        identity: &identity,
        key: &owner,
        runtime: &runtime,
        device_id: DEVICE,
        scopes: &scopes,
        code_refusals: &code_refusals,
        now: at(expires),
    };
    assert!(redeliver_invitations(&context).await.unwrap());
    assert_eq!(offer_invitation(&pool, &issued.id).await.unwrap(), None);
    assert!(!redeliver_invitations(&context).await.unwrap());
}

#[tokio::test]
async fn dismissing_an_issued_approval_forgets_the_offer_and_leaves_the_invitation() {
    let (pool, issued) = redeemed_code().await;
    let issues = Cell::new(0);
    approve_at(&pool, &issued.id, NOW + 2_000, &issues, false)
        .await
        .unwrap();
    let owner = key(1).public_key();
    let dismissed = decide(&pool, &owner, DEVICE, &issued.id, false, at(NOW + 3_000));
    assert_eq!(dismissed.await.unwrap(), CodeDecision::Closed);
    assert_eq!(
        load_offer(&pool, &issued.id, NOW + 3_000).await.unwrap(),
        None
    );
    let records = records_store::load(&pool).await.unwrap();
    assert!(
        records
            .ledger
            .records()
            .all(|record| record.is_open(NOW + 3_000)),
        "the issued invitation stays pending until withdrawn"
    );
}

#[test]
fn an_undelivered_invitation_is_left_out_of_the_wire_until_one_exists() {
    let view = PendingApprovalView {
        code_id: "00".to_string(),
        state: "approved",
        redeemer_key: "k".to_string(),
        redeemer_name: None,
        verification_code: None,
        scope_kind: "project",
        root_key: "p1".to_string(),
        title: "Plans".to_string(),
        project: None,
        capabilities: Vec::new(),
        access_ends_at: None,
        redeemed_at: None,
        invitation: None,
    };
    let json = serde_json::to_value(&view).unwrap();
    assert!(json.get("invitation").is_none());
}

fn listed(views: &[ScopeCodeView]) -> Vec<serde_json::Value> {
    views
        .iter()
        .map(|view| serde_json::to_value(view).unwrap())
        .collect()
}

#[tokio::test]
async fn a_scope_lists_the_codes_this_device_issued_while_they_are_outstanding() {
    let (pool, issued) = issued_code().await;
    let target = offer(Capabilities::COMMENT).target;
    let views = listed(&scope_codes(&pool, &target, DEVICE, NOW + 10).await.unwrap());
    assert_eq!(
        views,
        [serde_json::json!({
            "id": code_id_text(&issued.id),
            "state": "issued",
            "issuedAt": time_text(issued.issued_at_ms).unwrap(),
            "expiresAt": time_text(issued.expires_at_ms).unwrap(),
            "redeemerName": null,
            "capabilities": ["comment"],
            "text": issued.to_text(),
        })]
    );
    let other_scope = ScopeTarget {
        kind: ScopeKind::Project,
        root_key: "p2".to_string(),
    };
    assert!(
        scope_codes(&pool, &other_scope, DEVICE, NOW)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        scope_codes(&pool, &target, "other.desktop", NOW)
            .await
            .unwrap()
            .is_empty(),
        "another device of the person keeps no offer for the code"
    );
    assert!(
        scope_codes(&pool, &target, DEVICE, issued.expires_at_ms)
            .await
            .unwrap()
            .is_empty(),
        "an expired code is no longer outstanding"
    );

    let message = redemption_by(&issued, 4, NOW + 1_000);
    assert!(receive_as(&pool, DEVICE, &message, NOW + 1_000).await);
    let views = listed(
        &scope_codes(&pool, &target, DEVICE, NOW + 2_000)
            .await
            .unwrap(),
    );
    assert_eq!(views[0]["state"], "redeemed");
    assert_eq!(views[0]["redeemerName"], "Bo");
    assert_eq!(
        views[0]["text"],
        serde_json::Value::Null,
        "a redeemed code is no longer shown to copy"
    );
    let records = records_store::load(&pool).await.unwrap();
    let CodeState::Redeemed { redeemed_at_ms, .. } = records.codes.records().next().unwrap().state
    else {
        panic!("the code must be redeemed");
    };
    assert_eq!(
        views[0]["expiresAt"],
        time_text(redeemed_at_ms + MAX_INVITATION_LIFETIME_MS).unwrap()
    );

    let issues = Cell::new(0);
    approve_at(&pool, &issued.id, NOW + 3_000, &issues, false)
        .await
        .unwrap();
    assert!(
        scope_codes(&pool, &target, DEVICE, NOW + 4_000)
            .await
            .unwrap()
            .is_empty(),
        "an approved code is followed by its invitation instead"
    );
}

#[tokio::test]
async fn revoking_a_code_closes_it_and_forgets_its_offer() {
    let (pool, issued) = issued_code().await;
    let target = offer(Capabilities::COMMENT).target;
    let elsewhere = revoke_code(&pool, "other.desktop", &issued.id, NOW + 10).await;
    assert_eq!(elsewhere.map_err(code), Err("refused"));
    let unknown_id = CodeId::from_bytes([0xee; CODE_ID_BYTES]);
    let unknown = revoke_code(&pool, DEVICE, &unknown_id, NOW).await;
    assert_eq!(unknown.map_err(code), Err("refused"));

    let waiting = revoke_code(&pool, DEVICE, &issued.id, NOW + 10)
        .await
        .unwrap();
    assert!(waiting.is_none(), "nobody redeemed the code yet");
    assert_eq!(load_offer(&pool, &issued.id, NOW + 10).await.unwrap(), None);
    let records = records_store::load(&pool).await.unwrap();
    assert!(matches!(
        records.codes.records().next().unwrap().state,
        CodeState::Revoked
    ));
    assert!(
        scope_codes(&pool, &target, DEVICE, NOW + 20)
            .await
            .unwrap()
            .is_empty()
    );
    let again = revoke_code(&pool, DEVICE, &issued.id, NOW + 30).await;
    assert_eq!(again.map_err(code), Err("refused"));

    let refusals = refusal::CodeRefusals::default();
    let message = redemption_by(&issued, 4, NOW + 1_000);
    assert!(
        !receive_with(&pool, DEVICE, &message, NOW + 1_000, &refusals).await,
        "a redemption of a revoked code is answered, not held"
    );
    assert_eq!(
        refusals.queued_len(),
        1,
        "the refusal waits for the end of the pass"
    );
    let records = records_store::load(&pool).await.unwrap();
    assert!(matches!(
        records.codes.records().next().unwrap().state,
        CodeState::Revoked
    ));

    // A poll that failed opens the same redemption again: it is neither queued nor sent twice.
    assert!(!receive_with(&pool, DEVICE, &message, NOW + 1_001, &refusals).await);
    assert_eq!(refusals.queued_len(), 1);
    let sent = refusals.take_to_send();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].code_id, issued.id);
    assert_eq!(sent[0].redeemer.card.public_key, key(4).public_key());
    assert_eq!(sent[0].reason, CodeRefusalReason::Revoked);
    assert!(!receive_with(&pool, DEVICE, &message, NOW + 1_002, &refusals).await);
    assert_eq!(
        refusals.queued_len(),
        0,
        "an answered redemption is not answered again"
    );

    // A stranger's redemption with a wrong token draws nothing.
    let mut forged = issued.clone();
    forged.token = [0x55; 16];
    let stranger = redemption_by(&forged, 9, NOW + 1_003);
    assert!(!receive_with(&pool, DEVICE, &stranger, NOW + 1_003, &refusals).await);
    assert_eq!(refusals.queued_len(), 0);
}

#[tokio::test]
async fn a_redeemed_code_can_be_revoked_but_an_approved_one_cannot() {
    let (pool, issued) = redeemed_code().await;
    let waiting = revoke_code(&pool, DEVICE, &issued.id, NOW + 2_000)
        .await
        .unwrap()
        .expect("the redeemer waits for approval");
    assert_eq!(waiting.card.public_key, key(4).public_key());
    let owner = key(1).public_key();
    let approval = decide(&pool, &owner, DEVICE, &issued.id, true, at(NOW + 3_000));
    assert_eq!(approval.await.map_err(code), Err("refused"));

    let (pool, issued) = redeemed_code().await;
    let issues = Cell::new(0);
    approve_at(&pool, &issued.id, NOW + 2_000, &issues, false)
        .await
        .unwrap();
    let revoked = revoke_code(&pool, DEVICE, &issued.id, NOW + 3_000).await;
    assert_eq!(revoked.map_err(code), Err("refused"));
}

#[test]
fn queued_refusals_are_capped_per_pass_and_never_answered_twice() {
    use refusal::{CodeRefusals, MAX_REFUSALS_SENT_PER_PASS, RefusalCause};

    let refusals = CodeRefusals::default();
    let redeemer = card(&key(4), "Bo");
    let code_id = |byte: u8| CodeId::from_bytes([byte; CODE_ID_BYTES]);
    for byte in 0..40 {
        refusals.queue(
            code_id(byte),
            &redeemer,
            RefusalCause::LateRedemption,
            CodeRefusalReason::Expired,
        );
    }
    assert_eq!(
        refusals.queued_len(),
        16,
        "late redemptions beyond the queue are not answered"
    );
    refusals.queue(
        code_id(0),
        &redeemer,
        RefusalCause::LateRedemption,
        CodeRefusalReason::Expired,
    );
    assert_eq!(
        refusals.queued_len(),
        16,
        "a queued code and redeemer is kept once"
    );

    // A revocation goes first even when the queue is full.
    refusals.queue(
        code_id(0xf0),
        &redeemer,
        RefusalCause::Revoked,
        CodeRefusalReason::Revoked,
    );
    assert_eq!(refusals.queued_len(), 16);
    let first = refusals.take_to_send();
    assert_eq!(first.len(), MAX_REFUSALS_SENT_PER_PASS);
    assert_eq!(first[0].code_id, code_id(0xf0));
    assert_eq!(refusals.queued_len(), 16 - MAX_REFUSALS_SENT_PER_PASS);

    // Taken refusals count as answered, so they are not queued again.
    for refusal in &first {
        refusals.queue(
            refusal.code_id,
            &redeemer,
            RefusalCause::Revoked,
            CodeRefusalReason::Revoked,
        );
    }
    assert_eq!(refusals.queued_len(), 16 - MAX_REFUSALS_SENT_PER_PASS);
    // The same code redeemed by someone else is a different answer.
    refusals.queue(
        code_id(0xf0),
        &card(&key(5), "Cy"),
        RefusalCause::LateRedemption,
        CodeRefusalReason::Revoked,
    );
    assert_eq!(refusals.queued_len(), 16 - MAX_REFUSALS_SENT_PER_PASS + 1);
    let mut drained = 0;
    while !refusals.take_to_send().is_empty() {
        drained += 1;
    }
    assert_eq!(drained, 4);
}

#[tokio::test]
async fn a_routed_code_refusal_is_kept_only_for_a_code_waiting_from_its_sender() {
    use ganbaru_collaboration::{CodeRefusal, code_refusal_message};
    use refusal::{
        CodeRefusals, ExpectedRefusal, ReceivedRefusal, expected_refusals, receive_code_refusal,
    };

    let pool = migrated_memory_pool().await;
    let redeemer = key(4);
    let identity = LocalIdentity {
        public_key: redeemer.public_key(),
        card_nonce: Some([7; 16]),
        card_revision: 1,
        key: None,
    };
    let runtime = SyncRuntime::default();
    let scopes = ShareableScopes::released();
    let code_refusals = CodeRefusals::default();
    let context = PassContext {
        pool: &pool,
        identity: &identity,
        key: &redeemer,
        runtime: &runtime,
        device_id: DEVICE,
        code_refusals: &code_refusals,
        scopes: &scopes,
        now: at(NOW + 1),
    };
    let records = records_store::load(&pool).await.unwrap();
    let waiting_id = CodeId::from_bytes([0xab; CODE_ID_BYTES]);
    let mut ledger = WaitingLedger::default();
    ledger.record(
        code_id_text(&waiting_id),
        waiting::entry_for(&records, &key(1).public_key(), None, NOW),
        NOW,
    );
    let revoked_id = CodeId::from_bytes([0xac; CODE_ID_BYTES]);
    ledger.record(
        code_id_text(&revoked_id),
        waiting::entry_for(&records, &key(2).public_key(), None, NOW),
        NOW,
    );
    assert!(ledger.mark_refused(
        &code_id_text(&revoked_id),
        &key(2).public_key().to_text(),
        CodeRefusalReason::Revoked
    ));
    code_refusals.expect(expected_refusals(&ledger));

    let refusal_from = |id: CodeId, sender: u8| {
        let refusal = CodeRefusal {
            code_id: id,
            reason: CodeRefusalReason::Expired,
        };
        code_refusal_message(&refusal, key(sender).public_key(), NOW).unwrap()
    };
    let genuine = refusal_from(waiting_id, 1);
    for message in [
        refusal_from(waiting_id, 3),
        refusal_from(CodeId::from_bytes([0xcd; CODE_ID_BYTES]), 1),
        refusal_from(revoked_id, 2),
        genuine.clone(),
        genuine.clone(),
    ] {
        assert!(!receive_code_refusal(&context, &message).unwrap());
    }
    let mut malformed = genuine.clone();
    malformed.body.push(0);
    assert!(!receive_code_refusal(&context, &malformed).unwrap());

    let kept = code_refusals.take();
    assert_eq!(
        kept,
        vec![ReceivedRefusal {
            code: ExpectedRefusal {
                code_id: code_id_text(&waiting_id),
                inviter_key: key(1).public_key().to_text(),
            },
            reason: CodeRefusalReason::Expired,
        }],
        "only the inviter's refusal of a code still waiting is kept, once, with its reason"
    );
    assert!(code_refusals.take().is_empty());
    assert!(ledger.mark_refused(
        &kept[0].code.code_id,
        &kept[0].code.inviter_key,
        kept[0].reason
    ));
    assert_eq!(
        ledger.to_value()["codes"][code_id_text(&waiting_id)]["state"],
        "expired",
        "the refused code reads as expired"
    );
    assert!(expected_refusals(&ledger).is_empty());

    // A new pass drops whatever an earlier pass left behind.
    code_refusals.expect(Vec::new());
    assert!(!receive_code_refusal(&context, &genuine).unwrap());
    assert!(code_refusals.take().is_empty());
}

#[test]
fn a_code_expiry_falls_within_an_invitations_lifetime() {
    assert_eq!(code_lifetime(None, NOW).unwrap(), CODE_LIFETIME_MS);
    let in_an_hour = time_text(NOW + 3_600_000).unwrap();
    assert_eq!(code_lifetime(Some(&in_an_hour), NOW).unwrap(), 3_600_000);
    let last = time_text(NOW + CODE_LIFETIME_MS).unwrap();
    assert_eq!(code_lifetime(Some(&last), NOW).unwrap(), CODE_LIFETIME_MS);
    let past = time_text(NOW).unwrap();
    assert_eq!(
        code_lifetime(Some(&past), NOW).map_err(code),
        Err("invalid_request")
    );
    let too_late = time_text(NOW + CODE_LIFETIME_MS + 1_000).unwrap();
    assert_eq!(
        code_lifetime(Some(&too_late), NOW).map_err(code),
        Err("invalid_request")
    );
    assert_eq!(
        code_lifetime(Some("tomorrow"), NOW).map_err(code),
        Err("invalid_request")
    );
}

#[tokio::test]
async fn a_codes_access_changes_in_place_within_the_callers_own_access() {
    let (pool, issued) = issued_code().await;
    let target = offer(Capabilities::COMMENT).target;
    let edit = Capabilities::COMMENT.union(Capabilities::EDIT_NOTES);
    set_code_access(
        &pool,
        &key(1).public_key(),
        DEVICE,
        &issued.id,
        edit,
        None,
        NOW + 10,
    )
    .await
    .unwrap();
    let views = listed(&scope_codes(&pool, &target, DEVICE, NOW + 20).await.unwrap());
    assert_eq!(
        views[0]["id"],
        code_id_text(&issued.id),
        "the code itself stays"
    );
    assert_eq!(
        views[0]["capabilities"],
        serde_json::json!(["comment", "edit_notes"])
    );
    assert_eq!(views[0]["text"], issued.to_text());

    let wider = set_code_access(
        &pool,
        &key(2).public_key(),
        DEVICE,
        &issued.id,
        edit,
        None,
        NOW + 30,
    )
    .await;
    assert_eq!(wider.map_err(code), Err("not_permitted"));
    let no_invite = set_code_access(
        &pool,
        &key(3).public_key(),
        DEVICE,
        &issued.id,
        Capabilities::COMMENT,
        None,
        NOW + 30,
    )
    .await;
    assert_eq!(no_invite.map_err(code), Err("not_permitted"));
    let elsewhere = set_code_access(
        &pool,
        &key(1).public_key(),
        "other.desktop",
        &issued.id,
        Capabilities::COMMENT,
        None,
        NOW + 30,
    )
    .await;
    assert_eq!(elsewhere.map_err(code), Err("refused"));

    revoke_code(&pool, DEVICE, &issued.id, NOW + 40)
        .await
        .unwrap();
    let revoked = set_code_access(
        &pool,
        &key(1).public_key(),
        DEVICE,
        &issued.id,
        Capabilities::COMMENT,
        None,
        NOW + 50,
    )
    .await;
    assert_eq!(revoked.map_err(code), Err("refused"));
}

const HOUR_MS: i64 = 3_600_000;

/// Issues one more code for the comment offer on `pool`, kept to expire `lifetime_ms` from
/// `now_ms`.
async fn issue_more(pool: &SqlitePool, lifetime_ms: i64, now_ms: i64) -> InvitationCode {
    let owner = key(1);
    create_code(
        pool,
        &owner,
        &card(&owner, "Ada"),
        DEVICE,
        &offer(Capabilities::COMMENT),
        lifetime_ms,
        now_ms,
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn every_code_is_signed_for_the_longest_lifetime_and_keeps_the_chosen_expiry() {
    let (pool, _) = issued_code().await;
    let code = issue_more(&pool, HOUR_MS, NOW).await;
    assert_eq!(code.expires_at_ms, NOW + CODE_LIFETIME_MS);
    assert_eq!(
        offer_expiry(&pool, &code.id).await.unwrap(),
        Some(NOW + HOUR_MS)
    );
}

#[tokio::test]
async fn a_use_at_or_after_the_kept_expiry_is_refused() {
    let (pool, _) = issued_code().await;
    let code = issue_more(&pool, HOUR_MS, NOW).await;
    let refusals = refusal::CodeRefusals::default();
    let at_expiry = redemption_by(&code, 4, NOW + HOUR_MS);
    assert!(!receive_with(&pool, DEVICE, &at_expiry, NOW + HOUR_MS, &refusals).await);
    let after = redemption_by(&code, 5, NOW + 2 * HOUR_MS);
    assert!(!receive_with(&pool, DEVICE, &after, NOW + 2 * HOUR_MS, &refusals).await);
    let sent = refusals.take_to_send();
    assert_eq!(sent.len(), 2, "each redeemer learns the code expired");
    assert!(
        sent.iter()
            .all(|refusal| refusal.reason == CodeRefusalReason::Expired)
    );
    let records = records_store::load(&pool).await.unwrap();
    let record = records
        .codes
        .records()
        .find(|record| record.code.id == code.id)
        .unwrap();
    assert_eq!(
        record.state,
        CodeState::Issued,
        "a refused use leaves the code unused"
    );
}

#[tokio::test]
async fn a_late_use_of_a_code_revoked_at_the_open_limit_is_answered_as_expired() {
    let (pool, _) = issued_code().await;
    let code = issue_more(&pool, HOUR_MS, NOW).await;
    // Making another code after the first expired revokes it, so it stops counting.
    issue_more(&pool, HOUR_MS, NOW + 2 * HOUR_MS).await;
    let records = records_store::load(&pool).await.unwrap();
    let record = records
        .codes
        .records()
        .find(|record| record.code.id == code.id)
        .unwrap();
    assert_eq!(record.state, CodeState::Revoked);

    let refusals = refusal::CodeRefusals::default();
    let late = redemption_by(&code, 4, NOW + 3 * HOUR_MS);
    assert!(!receive_with(&pool, DEVICE, &late, NOW + 3 * HOUR_MS, &refusals).await);
    let sent = refusals.take_to_send();
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0].reason,
        CodeRefusalReason::Expired,
        "the code was revoked because it expired"
    );
}

#[tokio::test]
async fn a_use_within_the_kept_expiry_is_taken() {
    let (pool, _) = issued_code().await;
    let code = issue_more(&pool, HOUR_MS, NOW).await;
    let within = redemption_by(&code, 4, NOW + HOUR_MS - 1);
    assert!(receive_as(&pool, DEVICE, &within, NOW + HOUR_MS - 1).await);
}

#[tokio::test]
async fn a_use_the_relay_stored_in_time_is_taken_when_polled_later() {
    let (pool, _) = issued_code().await;
    let code = issue_more(&pool, HOUR_MS, NOW).await;
    let sent = redemption_by(&code, 4, NOW + HOUR_MS - 1);
    let refusals = refusal::CodeRefusals::default();
    assert!(
        receive_stored(
            &pool,
            DEVICE,
            &sent,
            NOW + HOUR_MS - 1,
            NOW + HOUR_MS + 10,
            &refusals
        )
        .await,
        "the relay's storage time, not the poll, decides the kept expiry"
    );
}

#[tokio::test]
async fn a_use_the_relay_stored_at_the_kept_expiry_is_refused() {
    let (pool, _) = issued_code().await;
    let code = issue_more(&pool, HOUR_MS, NOW).await;
    let sent = redemption_by(&code, 4, NOW + HOUR_MS - 1);
    let refusals = refusal::CodeRefusals::default();
    assert!(
        !receive_stored(
            &pool,
            DEVICE,
            &sent,
            NOW + HOUR_MS,
            NOW + HOUR_MS + 10,
            &refusals
        )
        .await,
        "a redemption stored at the kept expiry is refused"
    );
}

#[tokio::test]
async fn the_signed_expiry_still_bounds_a_later_kept_expiry() {
    let (pool, issued) = issued_code().await;
    let later = issued.expires_at_ms + HOUR_MS;
    set_code_expiry(&pool, DEVICE, &issued.id, later, NOW + 10)
        .await
        .unwrap();
    assert_eq!(
        offer_expiry(&pool, &issued.id).await.unwrap(),
        Some(issued.expires_at_ms),
        "a later expiry is held to the signed one"
    );
    // A kept expiry past the signed one, however it got there, still ends at the signed one.
    store_offer_expiry(&pool, &issued.id, later).await.unwrap();
    let late = redemption_by(&issued, 4, issued.expires_at_ms - 1);
    assert!(!receive_as(&pool, DEVICE, &late, issued.expires_at_ms).await);
    let target = offer(Capabilities::COMMENT).target;
    assert!(
        scope_codes(&pool, &target, DEVICE, issued.expires_at_ms)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn a_kept_expiry_can_be_shortened_without_changing_the_code() {
    let (pool, issued) = issued_code().await;
    let target = offer(Capabilities::COMMENT).target;
    set_code_expiry(&pool, DEVICE, &issued.id, NOW + HOUR_MS, NOW + 10)
        .await
        .unwrap();
    let views = listed(&scope_codes(&pool, &target, DEVICE, NOW + 20).await.unwrap());
    assert_eq!(views.len(), 1);
    assert_eq!(views[0]["id"], code_id_text(&issued.id));
    assert_eq!(views[0]["text"], issued.to_text());
    assert_eq!(views[0]["expiresAt"], time_text(NOW + HOUR_MS).unwrap());

    let past_issue = set_code_expiry(&pool, DEVICE, &issued.id, issued.issued_at_ms, NOW + 30);
    assert_eq!(past_issue.await.map_err(code), Err("invalid_request"));
    let elsewhere = set_code_expiry(&pool, "other.desktop", &issued.id, NOW + 1_000, NOW + 30);
    assert_eq!(elsewhere.await.map_err(code), Err("refused"));

    let late = redemption_by(&issued, 4, NOW + HOUR_MS);
    assert!(!receive_as(&pool, DEVICE, &late, NOW + HOUR_MS).await);
    assert!(
        scope_codes(&pool, &target, DEVICE, NOW + HOUR_MS)
            .await
            .unwrap()
            .is_empty(),
        "a code past its kept expiry is no longer outstanding"
    );
    let expired = set_code_expiry(&pool, DEVICE, &issued.id, NOW + 2 * HOUR_MS, NOW + HOUR_MS);
    assert_eq!(
        expired.await.map_err(code),
        Err("refused"),
        "an expired code does not come back"
    );
}

#[tokio::test]
async fn a_level_change_can_move_the_kept_expiry_but_a_used_code_keeps_it() {
    let (pool, issued) = issued_code().await;
    let owner = key(1).public_key();
    let full = Capabilities::COMMENT.union(Capabilities::EDIT_NOTES);
    let day = issued.issued_at_ms + 24 * HOUR_MS;
    set_code_access(&pool, &owner, DEVICE, &issued.id, full, Some(day), NOW + 10)
        .await
        .unwrap();
    assert_eq!(offer_expiry(&pool, &issued.id).await.unwrap(), Some(day));
    set_code_access(
        &pool,
        &owner,
        DEVICE,
        &issued.id,
        Capabilities::COMMENT,
        Some(issued.issued_at_ms + 2 * CODE_LIFETIME_MS),
        NOW + 20,
    )
    .await
    .unwrap();
    assert_eq!(
        offer_expiry(&pool, &issued.id).await.unwrap(),
        Some(issued.expires_at_ms)
    );

    let message = redemption_by(&issued, 4, NOW + 1_000);
    assert!(receive_as(&pool, DEVICE, &message, NOW + 1_000).await);
    let used = set_code_access(
        &pool,
        &owner,
        DEVICE,
        &issued.id,
        Capabilities::COMMENT,
        Some(day),
        NOW + 2_000,
    );
    assert_eq!(used.await.map_err(code), Err("refused"));
    let used = set_code_expiry(&pool, DEVICE, &issued.id, NOW + HOUR_MS, NOW + 2_000);
    assert_eq!(
        used.await.map_err(code),
        Err("refused"),
        "a code someone used keeps its expiry"
    );
}

#[tokio::test]
async fn a_code_past_its_kept_expiry_stops_counting_toward_the_open_limit() {
    let (pool, issued) = issued_code().await;
    set_code_expiry(&pool, DEVICE, &issued.id, NOW + HOUR_MS, NOW + 10)
        .await
        .unwrap();
    issue_more(&pool, CODE_LIFETIME_MS, NOW + HOUR_MS).await;
    let records = records_store::load(&pool).await.unwrap();
    let record = records
        .codes
        .records()
        .find(|record| record.code.id == issued.id)
        .unwrap();
    assert_eq!(record.state, CodeState::Revoked);
}
