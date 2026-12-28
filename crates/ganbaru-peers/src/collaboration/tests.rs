//! Person mailbox row, sender standing, mailbox routing, and invitation command checks
//! against a migrated vault database.

use super::CollaborationError;
use super::invitations::{
    capability_names, invitation_id_text, invitation_views, inviter_trust, join_view,
    parse_invitation_id, refuse_owned_space, time_text,
};
use super::mailbox::{self, PersonMailbox};
use super::pass::{
    ChildRequests, PassContext, handle, reopen_deferred, resend_acceptances, route,
    sender_standing, serve_child_requests,
};
use crate::contacts::collaboration as records_store;
use chrono::{TimeZone, Utc};
use ganbaru_collaboration::{
    AcceptingDevice, AnchorAddress, ChildEnrollRequest, CollaborationRecords, InvitationDraft,
    InvitationId, InviteeStanding, InviterDevice, InviterStanding, Join, JoinEnd, JoinStatus,
    Regrants, SenderStanding, ShareableScopes, SignedAcceptance, SignedInvitation,
    accept_invitation, acceptance_message, child_enroll_request_message, invitation_message,
};
use ganbaru_contacts::{PersonKeyPair, RelayAddress, TrustKind};
use ganbaru_db::test_support::migrated_memory_pool;
use ganbaru_people::identity::LocalIdentity;
use ganbaru_people::store as contact_store;
use ganbaru_sync_contracts::mailbox::{
    MailboxId, MailboxMessage, MailboxMessageKind, NewerMailboxMessage,
};
use ganbaru_sync_contracts::{
    AdminKeyPair, AdminPublicKey, Capabilities, Charter, DeviceCertificate, DeviceKeyPair,
    DeviceKind, EncryptionKeyPair, Entry, PersonDevice, Proposal, RowKey, ScopeKind, ScopeRoot,
    SignedCharter, SignedDeviceCertificate, SpaceId, SpaceKind, device_id_for_fingerprint,
    sign_charter, sign_device_certificate, sign_device_proposal, tls_fingerprint,
};
use ganbaru_sync_replica::relay::mailbox::person_inbox_key;
use ganbaru_sync_replica::service::{SyncRuntime, resends};
use sqlx::SqlitePool;

fn person_mailbox(id: u8) -> PersonMailbox {
    PersonMailbox {
        relay: RelayAddress::parse("relay.example.org:7443").unwrap(),
        relay_pin: [9; 32],
        id: MailboxId::from_bytes([id; 16]),
        read_through: 0,
        seen: Vec::new(),
    }
}

async fn read_through(pool: &SqlitePool) -> u64 {
    mailbox::load(pool).await.unwrap().unwrap().read_through
}

#[tokio::test]
async fn a_device_keeps_one_mailbox_and_its_sequence_only_rises() {
    let pool = migrated_memory_pool().await;
    assert_eq!(mailbox::load(&pool).await.unwrap(), None);
    let first = person_mailbox(1);
    assert!(mailbox::insert(&pool, &first).await.unwrap());
    assert!(
        !mailbox::insert(&pool, &person_mailbox(2)).await.unwrap(),
        "a second mailbox never replaces the one cards already name"
    );
    assert_eq!(mailbox::load(&pool).await.unwrap(), Some(first.clone()));

    mailbox::acknowledged(&pool, &first.id, 7, &[5; 24])
        .await
        .unwrap();
    assert_eq!(read_through(&pool).await, 7);
    mailbox::acknowledged(&pool, &first.id, 3, &[6; 48])
        .await
        .unwrap();
    assert_eq!(read_through(&pool).await, 7, "a late page never moves back");
    assert_eq!(
        mailbox::load(&pool).await.unwrap().unwrap().seen,
        vec![6; 48],
        "the admitted ids are the latest written"
    );
    mailbox::acknowledged(&pool, &MailboxId::from_bytes([2; 16]), 40, &[])
        .await
        .unwrap();
    assert_eq!(
        read_through(&pool).await,
        7,
        "another mailbox is left alone"
    );

    let card = first.card_mailbox();
    assert_eq!(card.relay_address.as_str(), "relay.example.org:7443");
    assert_eq!(card.relay_pin, [9; 32]);
    assert_eq!(card.mailbox_id, [1; 16]);
}

#[tokio::test]
async fn a_mailbox_follows_the_address_of_its_own_relay_only() {
    let pool = migrated_memory_pool().await;
    let moved = RelayAddress::parse("home.example.org:43824").unwrap();
    assert!(
        !mailbox::follow_relay(&pool, &moved, &[9; 32])
            .await
            .unwrap()
    );
    let first = person_mailbox(1);
    assert!(mailbox::insert(&pool, &first).await.unwrap());
    assert!(
        !mailbox::follow_relay(&pool, &moved, &[8; 32])
            .await
            .unwrap(),
        "another relay never takes the mailbox over"
    );
    assert_eq!(mailbox::load(&pool).await.unwrap(), Some(first.clone()));
    assert!(
        mailbox::follow_relay(&pool, &moved, &[9; 32])
            .await
            .unwrap()
    );
    assert_eq!(
        mailbox::load(&pool).await.unwrap(),
        Some(PersonMailbox {
            relay: moved,
            ..first
        })
    );
}

#[tokio::test]
async fn a_stored_relay_a_card_cannot_carry_is_refused() {
    let pool = migrated_memory_pool().await;
    sqlx::query(
        "INSERT INTO collaboration_mailbox
           (singleton, relay_address, relay_pin, mailbox_id, read_through)
         VALUES (1, 'localhost:7443', ?, ?, 0)",
    )
    .bind([9u8; 32].as_slice())
    .bind([1u8; 16].as_slice())
    .execute(&pool)
    .await
    .unwrap();
    assert!(mailbox::load(&pool).await.is_err());
}

#[tokio::test]
async fn the_mailbox_row_rejects_malformed_values() {
    let pool = migrated_memory_pool().await;
    for (relay, pin, id, read_through) in [
        ("relay.example.org:7443", vec![9u8; 31], vec![1u8; 16], 0i64),
        ("relay.example.org:7443", vec![9u8; 32], vec![1u8; 17], 0),
        ("relay.example.org:7443", vec![9u8; 32], vec![1u8; 16], -1),
        ("", vec![9u8; 32], vec![1u8; 16], 0),
    ] {
        let inserted = sqlx::query(
            "INSERT INTO collaboration_mailbox
               (singleton, relay_address, relay_pin, mailbox_id, read_through)
             VALUES (1, ?, ?, ?, ?)",
        )
        .bind(relay)
        .bind(pin)
        .bind(id)
        .bind(read_through)
        .execute(&pool)
        .await;
        assert!(inserted.is_err(), "{relay:?} {read_through} was stored");
    }
    for seen in [vec![1u8; 23], vec![1u8; 98_304 + 24]] {
        let inserted = sqlx::query(
            "INSERT INTO collaboration_mailbox
               (singleton, relay_address, relay_pin, mailbox_id, read_through, seen)
             VALUES (1, 'relay.example.org:7443', ?, ?, 0, ?)",
        )
        .bind([9u8; 32].as_slice())
        .bind([1u8; 16].as_slice())
        .bind(seen.as_slice())
        .execute(&pool)
        .await;
        assert!(inserted.is_err(), "{} seen bytes were stored", seen.len());
    }
}

async fn insert_contact(
    pool: &SqlitePool,
    person: &PersonKeyPair,
    state: &str,
    invite_trust: &str,
    expires_at: Option<&str>,
) {
    sqlx::query(
        "INSERT INTO contacts
           (id, public_key, display_name, state, invite_trust, invite_trust_expires_at,
            created_at, updated_at)
         VALUES ('contact-' || ?1, ?1, 'Ada', ?2, ?3, ?4,
                 '2026-11-01T00:00:00.000Z', '2026-11-01T00:00:00.000Z')",
    )
    .bind(person.public_key().to_text())
    .bind(state)
    .bind(invite_trust)
    .bind(expires_at)
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn the_sender_standing_follows_the_contacts_store() {
    let pool = migrated_memory_pool().await;
    let stranger = PersonKeyPair::from_seed(&[1; 32]).unwrap();
    let blocked = PersonKeyPair::from_seed(&[2; 32]).unwrap();
    let trusted = PersonKeyPair::from_seed(&[3; 32]).unwrap();
    let removed = PersonKeyPair::from_seed(&[4; 32]).unwrap();
    let garbled = PersonKeyPair::from_seed(&[5; 32]).unwrap();
    insert_contact(&pool, &blocked, "blocked", "until_revoked", None).await;
    insert_contact(
        &pool,
        &trusted,
        "active",
        "seven_days",
        Some("2026-12-01T10:00:00.000Z"),
    )
    .await;
    insert_contact(&pool, &removed, "removed", "until_revoked", None).await;
    insert_contact(
        &pool,
        &garbled,
        "active",
        "until_revoked",
        Some("not a stored time at all"),
    )
    .await;

    let standing = |person: &PersonKeyPair| {
        let pool = pool.clone();
        let key = person.public_key();
        async move { sender_standing(&pool, &key).await.unwrap() }
    };
    assert_eq!(standing(&stranger).await, SenderStanding::Unknown);
    assert_eq!(standing(&blocked).await, SenderStanding::Blocked);
    assert_eq!(standing(&removed).await, SenderStanding::Unknown);
    assert_eq!(
        standing(&garbled).await,
        SenderStanding::Unknown,
        "an unreadable expiry never widens trust"
    );
    assert_eq!(
        standing(&trusted).await,
        SenderStanding::Contact {
            invite_trust: TrustKind::SevenDays,
            trust_expires_at: Some(Utc.with_ymd_and_hms(2026, 12, 1, 10, 0, 0).unwrap()),
        }
    );
}

/// The routing tests' clock.
const NOW_MS: i64 = 1_790_000_000_000;
const DAY_MS: i64 = 86_400_000;

/// A device of a person with its certificate and TLS identity.
pub(super) struct Device {
    pub(super) key: DeviceKeyPair,
    pub(super) certificate: SignedDeviceCertificate,
    tls_certificate: Vec<u8>,
    tls_key: Vec<u8>,
}

impl Device {
    /// A desktop device of `owner` with a fresh TLS identity.
    pub(super) fn of(owner: &PersonKeyPair) -> Self {
        let tls = rcgen::KeyPair::generate().unwrap();
        let tls_certificate = rcgen::CertificateParams::new(vec!["ganbaru-device.local".into()])
            .unwrap()
            .self_signed(&tls)
            .unwrap()
            .der()
            .to_vec();
        Self {
            tls_key: tls.serialize_der(),
            ..Self::with_fingerprint(owner, tls_fingerprint(&tls_certificate), tls_certificate)
        }
    }

    /// A desktop device of `owner` with the TLS fingerprint `fingerprint` and no certificate
    /// behind it, for tests in which it opens no connection and proves no possession.
    pub(super) fn inviting(owner: &PersonKeyPair, fingerprint: [u8; 32]) -> Self {
        Self::with_fingerprint(owner, fingerprint, Vec::new())
    }

    /// The id the device's TLS fingerprint derives.
    fn id(&self) -> &str {
        &self.certificate.certificate.device_id
    }

    fn with_fingerprint(
        owner: &PersonKeyPair,
        fingerprint: [u8; 32],
        tls_certificate: Vec<u8>,
    ) -> Self {
        let key = DeviceKeyPair::generate().unwrap().1;
        let certificate = sign_device_certificate(
            &DeviceCertificate {
                person_key: owner.public_key(),
                device_id: device_id_for_fingerprint(&fingerprint).unwrap(),
                device_key: key.public_key(),
                tls_fingerprint: fingerprint,
                encryption_key: EncryptionKeyPair::generate().unwrap().public_key(),
                device_kind: DeviceKind::Desktop,
                issued_at_ms: NOW_MS - DAY_MS,
            },
            owner,
        )
        .unwrap();
        Self {
            key,
            certificate,
            tls_certificate,
            tls_key: Vec::new(),
        }
    }
}

/// An owner who shares a Notes page from a desktop, and a guest on another desktop.
struct World {
    owner: PersonKeyPair,
    owner_device: Device,
    guest: PersonKeyPair,
    guest_device: Device,
}

impl World {
    fn new() -> Self {
        let owner = PersonKeyPair::generate().unwrap().1;
        let guest = PersonKeyPair::generate().unwrap().1;
        Self {
            owner_device: Device::of(&owner),
            guest_device: Device::of(&guest),
            owner,
            guest,
        }
    }

    fn charter(&self) -> SignedCharter {
        let parent = SpaceId::personal("vault-owner");
        let anchor = &self.owner_device;
        let mut charter = Charter {
            space: parent,
            founder: self.owner.public_key(),
            kind: SpaceKind::Shared {
                parent,
                root: ScopeRoot {
                    kind: ScopeKind::NotesPage,
                    key: RowKey::new("page-1").unwrap(),
                },
            },
            anchor_device_id: anchor.certificate.certificate.device_id.clone(),
            anchor_device_key: anchor.key.public_key(),
            anchor_tls_fingerprint: anchor.certificate.certificate.tls_fingerprint,
            anchor_admin_key: AdminKeyPair::generate().unwrap().1.public_key(),
            recovery_admin_key: AdminKeyPair::generate().unwrap().1.public_key(),
            discovery_key: [0xd1; 32],
            created_at_ms: NOW_MS - 2 * DAY_MS,
        };
        charter.space = charter.shared_space_id().unwrap();
        sign_charter(&charter, &self.owner).unwrap()
    }

    /// Issues an invitation for the guest into `records`, from the owner's device.
    fn issue(&self, records: &mut CollaborationRecords) -> SignedInvitation {
        self.issue_ending(records, None)
    }

    /// Issues an invitation whose access ends at `access_end_ms`.
    fn issue_ending(
        &self,
        records: &mut CollaborationRecords,
        access_end_ms: Option<i64>,
    ) -> SignedInvitation {
        let certificate = &self.owner_device.certificate.certificate;
        let draft = InvitationDraft {
            charter: self.charter(),
            title: "Trip plans".to_string(),
            anchor: AnchorAddress {
                device_id: certificate.device_id.clone(),
                device_key: certificate.device_key,
                tls_fingerprint: certificate.tls_fingerprint,
                endpoints: vec!["192.168.1.20:43821".to_string()],
            },
            relay: None,
            capabilities: Capabilities::COMMENT,
            access_end_ms,
            invitee: self.guest.public_key(),
            lifetime_ms: 7 * DAY_MS,
        };
        records
            .ledger
            .issue(
                draft,
                InviterStanding {
                    capabilities: Capabilities::ALL,
                    access_end_ms: None,
                },
                InviteeStanding::New,
                InviterDevice {
                    device: &self.owner_device.key,
                    certificate: self.owner_device.certificate.clone(),
                },
                &scopes(),
                NOW_MS,
            )
            .unwrap()
            .invitation
    }

    fn accept(&self, invitation: &SignedInvitation) -> SignedAcceptance {
        accept_invitation(
            invitation,
            &self.guest,
            AcceptingDevice {
                device: &self.guest_device.key,
                certificate: self.guest_device.certificate.clone(),
                tls_certificate: self.guest_device.tls_certificate.clone(),
                tls_private_key_pkcs8: &self.guest_device.tls_key,
            },
            NOW_MS + DAY_MS / 24,
        )
        .unwrap()
    }
}

fn scopes() -> ShareableScopes {
    ShareableScopes::for_tests(&[ScopeKind::NotesPage])
}

fn identity_of(person: &PersonKeyPair) -> LocalIdentity {
    LocalIdentity {
        public_key: person.public_key(),
        card_nonce: Some([7; 16]),
        card_revision: 1,
        key: None,
    }
}

/// Routes `message` as the pass on `device_id` of `person` would, an hour after acceptance.
async fn route_as(
    pool: &SqlitePool,
    person: &PersonKeyPair,
    device_id: &str,
    message: &MailboxMessage,
) -> bool {
    let identity = identity_of(person);
    let runtime = SyncRuntime::default();
    let scopes = scopes();
    let code_refusals = crate::collaboration::codes::refusal::CodeRefusals::default();
    let context = PassContext {
        pool,
        identity: &identity,
        key: person,
        runtime: &runtime,
        device_id,
        scopes: &scopes,
        code_refusals: &code_refusals,
        now: Utc
            .timestamp_millis_opt(NOW_MS + DAY_MS / 12)
            .single()
            .unwrap(),
    };
    route(&context, message, NOW_MS + DAY_MS / 12)
        .await
        .unwrap()
}

#[tokio::test]
async fn an_acceptance_is_answered_only_by_the_issuing_device_of_its_inviter() {
    let world = World::new();
    let pool = migrated_memory_pool().await;
    let mut records = CollaborationRecords::default();
    let invitation = world.issue(&mut records);
    records_store::save(&pool, &records).await.unwrap();
    let message = acceptance_message(&world.accept(&invitation), NOW_MS + DAY_MS / 24).unwrap();

    let stranger = PersonKeyPair::generate().unwrap().1;
    assert!(
        !route_as(&pool, &stranger, world.owner_device.id(), &message).await,
        "an acceptance naming another inviter is dropped"
    );
    assert!(
        !route_as(&pool, &world.owner, "owner-laptop", &message).await,
        "an invitation issued on another device is not answered here"
    );
    assert_eq!(records_store::load(&pool).await.unwrap(), records);
    let regrants = resends::load_regrants(&pool, &invitation.invitation.id)
        .await
        .unwrap();
    assert_eq!(regrants, Regrants::default(), "no regrant budget was spent");
}

#[tokio::test]
async fn an_invitation_from_a_blocked_sender_is_dropped() {
    let world = World::new();
    let pool = migrated_memory_pool().await;
    insert_contact(&pool, &world.owner, "blocked", "until_revoked", None).await;
    let invitation = world.issue(&mut CollaborationRecords::default());
    let message = invitation_message(&invitation, NOW_MS).unwrap();

    assert!(!route_as(&pool, &world.guest, world.guest_device.id(), &message).await);
    assert_eq!(
        records_store::load(&pool)
            .await
            .unwrap()
            .inbox
            .entries()
            .count(),
        0
    );
}

#[tokio::test]
async fn a_one_time_invitation_grant_is_spent_by_the_invitation_it_presents() {
    let world = World::new();
    let pool = migrated_memory_pool().await;
    insert_contact(&pool, &world.owner, "active", "once", None).await;
    let invitation = world.issue(&mut CollaborationRecords::default());
    let message = invitation_message(&invitation, NOW_MS).unwrap();

    assert!(route_as(&pool, &world.guest, world.guest_device.id(), &message).await);
    let received = records_store::load(&pool).await.unwrap();
    assert!(received.inbox.get(&invitation.invitation.id).is_some());
    let contact = contact_store::contact_by_key(&pool, &world.owner.public_key().to_text())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        TrustKind::parse(&contact.invite_trust),
        Some(TrustKind::NotAllowed)
    );
}

/// A child enrollment request from `person`'s device for a child of a parent space this vault
/// does not hold.
fn stranger_child_request(world: &World, person: &PersonKeyPair) -> MailboxMessage {
    let device = Device::of(person);
    let entry = PersonDevice::prove(
        device.certificate.clone(),
        device.tls_certificate.clone(),
        &device.tls_key,
    )
    .unwrap();
    let proposal = sign_device_proposal(
        &Proposal {
            space: SpaceId::personal("vault-child"),
            charter: world.charter().hash(),
            author: AdminPublicKey::from_bytes(*device.key.public_key().as_bytes()),
            created_at_ms: NOW_MS,
            entry: Entry::PersonDevice(entry),
        },
        &device.key,
    )
    .unwrap();
    let request = ChildEnrollRequest {
        parent: SpaceId::personal("vault-parent"),
        proposal,
    };
    child_enroll_request_message(&request, NOW_MS).unwrap()
}

#[tokio::test]
async fn a_child_request_from_a_non_member_does_not_delay_a_following_invitation() {
    let world = World::new();
    let pool = migrated_memory_pool().await;
    insert_contact(&pool, &world.owner, "active", "until_revoked", None).await;
    let stranger = PersonKeyPair::generate().unwrap().1;
    let request = stranger_child_request(&world, &stranger);
    let invitation = world.issue(&mut CollaborationRecords::default());
    let message = invitation_message(&invitation, NOW_MS).unwrap();

    let identity = identity_of(&world.guest);
    let runtime = SyncRuntime::default();
    let scopes = scopes();
    let code_refusals = crate::collaboration::codes::refusal::CodeRefusals::default();
    let context = PassContext {
        pool: &pool,
        identity: &identity,
        key: &world.guest,
        runtime: &runtime,
        device_id: world.guest_device.id(),
        scopes: &scopes,
        code_refusals: &code_refusals,
        now: Utc
            .timestamp_millis_opt(NOW_MS + DAY_MS / 12)
            .single()
            .unwrap(),
    };
    let mut kept = ChildRequests::default();
    // No sync service runs here, so a request that reached it would wait out the whole upload
    // wait; the poll keeps it instead and the invitation behind it is routed at once.
    let handled = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        assert!(
            !handle(&context, &request, NOW_MS + DAY_MS / 12, &mut kept)
                .await
                .unwrap()
        );
        handle(&context, &message, NOW_MS + DAY_MS / 12, &mut kept)
            .await
            .unwrap()
    })
    .await
    .expect("the poll does not wait for the child request");
    assert!(handled, "the invitation is routed");
    assert_eq!(kept.len(), 1, "the request is kept for the end of the pass");
    let received = records_store::load(&pool).await.unwrap();
    assert!(received.inbox.get(&invitation.invitation.id).is_some());

    tokio::time::timeout(
        std::time::Duration::from_secs(5),
        serve_child_requests(&context, kept),
    )
    .await
    .expect("a request from a non-member never reaches the sync service");
}

#[tokio::test]
async fn a_kept_acceptance_of_a_finished_join_is_dropped_instead_of_resent() {
    let world = World::new();
    let pool = migrated_memory_pool().await;
    let invitation = world.issue(&mut CollaborationRecords::default());
    let acceptance = world.accept(&invitation);
    resends::queue_acceptance(&pool, &world.owner.public_key(), &acceptance, NOW_MS)
        .await
        .unwrap();
    let mut join = Join::accepted(&invitation, world.guest_device.id()).record();
    join.status = JoinStatus::Ended(JoinEnd::Left);
    let mut records = CollaborationRecords::default();
    records.joins.insert(join.invitation, join);
    records_store::save(&pool, &records).await.unwrap();

    let identity = identity_of(&world.guest);
    let runtime = SyncRuntime::default();
    let scopes = scopes();
    let code_refusals = crate::collaboration::codes::refusal::CodeRefusals::default();
    let context = PassContext {
        pool: &pool,
        identity: &identity,
        key: &world.guest,
        runtime: &runtime,
        device_id: world.guest_device.id(),
        scopes: &scopes,
        code_refusals: &code_refusals,
        now: Utc.timestamp_millis_opt(NOW_MS + DAY_MS).single().unwrap(),
    };
    assert!(resend_acceptances(&context).await.unwrap());
    assert!(
        resends::due_acceptances(&pool, i64::MAX)
            .await
            .unwrap()
            .is_empty()
    );
}

#[test]
fn an_invitation_id_is_read_only_as_32_lowercase_hex_digits() {
    let id = InvitationId::from_bytes([0xab; 16]);
    let text = invitation_id_text(&id);
    assert_eq!(text, "ab".repeat(16));
    assert_eq!(parse_invitation_id(&text).unwrap(), id);
    for malformed in [
        "AB".repeat(16),
        "ab".repeat(15),
        format!("{}a", "ab".repeat(16)),
        format!("{}zz", "ab".repeat(15)),
        format!("{}é", "a".repeat(30)),
        format!(" {}", &"ab".repeat(16)[1..]),
        String::new(),
    ] {
        assert!(
            matches!(
                parse_invitation_id(&malformed),
                Err(CollaborationError::InvalidRequest(_))
            ),
            "{malformed:?} must be refused"
        );
    }
}

#[test]
fn capability_names_leave_out_unknown_bits() {
    let mask =
        Capabilities::from_bits(Capabilities::COMMENT.bits() | 1 << 31).union(Capabilities::INVITE);
    assert_eq!(capability_names(mask), ["comment", "invite"]);
    assert!(capability_names(Capabilities::from_bits(1 << 30)).is_empty());
}

#[tokio::test]
async fn invitation_views_show_the_inviter_and_the_join_this_device_drives() {
    let world = World::new();
    let pool = migrated_memory_pool().await;
    insert_contact(&pool, &world.owner, "active", "until_revoked", None).await;
    let invitation = world.issue(&mut CollaborationRecords::default());
    let message = invitation_message(&invitation, NOW_MS).unwrap();
    assert!(route_as(&pool, &world.guest, world.guest_device.id(), &message).await);

    let records = records_store::load(&pool).await.unwrap();
    let views = invitation_views(&pool, &records, world.guest_device.id(), NOW_MS)
        .await
        .unwrap();
    assert_eq!(views.len(), 1);
    let view = serde_json::to_value(&views[0]).unwrap();
    assert_eq!(view["id"], invitation_id_text(&invitation.invitation.id));
    assert_eq!(view["title"], "Trip plans");
    assert_eq!(view["inviterName"], "Ada");
    assert_eq!(view["scopeKind"], "notes_page");
    assert_eq!(view["capabilities"], serde_json::json!(["comment"]));
    assert_eq!(view["state"], "pending");
    assert_eq!(view["held"], false);
    assert_eq!(view["inviterKnown"], true);
    assert_eq!(view["inviterTrust"], "until_revoked");
    assert!(view["inviterTrustExpiresAt"].is_null());
    assert_eq!(view["inviterTrustActive"], true);
    assert_eq!(
        view["inviterVerificationCode"],
        world.owner.public_key().verification_code()
    );
    assert_eq!(view["includesHistory"], true);
    assert!(view["join"].is_null());
    assert!(view["accessEndsAt"].is_null());
    let expires = view["expiresAt"].as_str().unwrap();
    assert_eq!(
        chrono::DateTime::parse_from_rfc3339(expires)
            .unwrap()
            .timestamp_millis(),
        invitation.invitation.expires_at_ms
    );
    assert!(expires.ends_with('Z'));

    let mut records = records;
    records
        .accept_received(
            &invitation.invitation.id,
            &world.guest,
            AcceptingDevice {
                device: &world.guest_device.key,
                certificate: world.guest_device.certificate.clone(),
                tls_certificate: world.guest_device.tls_certificate.clone(),
                tls_private_key_pkcs8: &world.guest_device.tls_key,
            },
            NOW_MS + DAY_MS / 24,
        )
        .unwrap();
    let here = invitation_views(&pool, &records, world.guest_device.id(), NOW_MS)
        .await
        .unwrap();
    let here = serde_json::to_value(&here[0]).unwrap();
    assert_eq!(here["state"], "accepted");
    assert_eq!(
        here["join"],
        serde_json::json!({ "status": "waiting", "end": null, "onThisDevice": true })
    );
    let elsewhere = invitation_views(&pool, &records, "guest-laptop", NOW_MS)
        .await
        .unwrap();
    assert_eq!(
        serde_json::to_value(&elsewhere[0]).unwrap()["join"]["onThisDevice"],
        false
    );

    sqlx::query("UPDATE contacts SET state = 'blocked'")
        .execute(&pool)
        .await
        .unwrap();
    let blocked = invitation_views(&pool, &records, world.guest_device.id(), NOW_MS)
        .await
        .unwrap();
    let blocked = serde_json::to_value(&blocked[0]).unwrap();
    assert!(
        blocked["inviterName"].is_null(),
        "a blocked sender shows no contact name"
    );
    assert_eq!(blocked["inviterKnown"], false);
    assert!(blocked["inviterTrust"].is_null());
    assert_eq!(blocked["inviterTrustActive"], false);
    assert_eq!(
        blocked["inviterVerificationCode"],
        world.owner.public_key().verification_code(),
        "the verification code derives from the key alone"
    );
}

#[tokio::test]
async fn an_invitation_to_a_space_is_refused_only_when_this_person_owns_it() {
    let world = World::new();
    let pool = migrated_memory_pool().await;
    let personal = SpaceId::from_slice(&[1; 16]).unwrap();
    let shared = SpaceId::from_slice(&[2; 16]).unwrap();
    let owner = world.owner.public_key();
    let guest = world.guest.public_key();
    assert_eq!(refuse_owned_space(&pool, shared, &owner).await, Ok(()));

    sqlx::query(
        "INSERT INTO sync_spaces
            (space_id, vault_id, kind, parent_space_id, membership, created_at_ms,
             anchor_device_id, local_device_id)
         VALUES (?1, 'vault-1', 'personal', NULL, 'explicit', 0, 'desktop', 'desktop'),
                (?2, 'vault-1', 'shared', ?1, 'explicit', 0, 'desktop', 'desktop')",
    )
    .bind(personal.as_bytes().as_slice())
    .bind(shared.as_bytes().as_slice())
    .execute(&pool)
    .await
    .unwrap();
    for (person, is_owner) in [(&owner, true), (&guest, false)] {
        sqlx::query(
            "INSERT INTO sync_people
                (space_id, person_key, is_owner, direct_capabilities, admitted_revision)
             VALUES (?, ?, ?, ?, 1)",
        )
        .bind(shared.as_bytes().as_slice())
        .bind(person.as_bytes().as_slice())
        .bind(is_owner)
        .bind((!is_owner).then_some(i64::from(Capabilities::COMMENT.bits())))
        .execute(&pool)
        .await
        .unwrap();
    }

    for space in [shared, personal] {
        assert!(matches!(
            refuse_owned_space(&pool, space, &owner).await,
            Err(CollaborationError::AlreadyOwned(_))
        ));
    }
    assert_eq!(
        refuse_owned_space(&pool, shared, &guest).await,
        Ok(()),
        "a member may still accept a direct invitation"
    );
}

fn contact_with_trust(kind: &str, expires_at: Option<&str>) -> ganbaru_people::store::ContactRow {
    let stored = "2026-11-01T00:00:00.000Z".to_owned();
    ganbaru_people::store::ContactRow {
        id: "contact-ada".to_owned(),
        public_key: "ada".to_owned(),
        display_name: "Ada".to_owned(),
        color: 0,
        card: None,
        state: "active".to_owned(),
        invite_trust: kind.to_owned(),
        invite_trust_expires_at: expires_at.map(str::to_owned),
        message_trust: "not_allowed".to_owned(),
        message_trust_expires_at: None,
        accepted_at: None,
        blocked_at: None,
        revision: 1,
        created_at: stored.clone(),
        updated_at: stored,
    }
}

#[test]
fn inviter_trust_reports_a_lapsed_grant_as_inactive() {
    let ends = "2026-09-21T13:33:20.000Z";
    let ends_ms = chrono::DateTime::parse_from_rfc3339(ends)
        .unwrap()
        .timestamp_millis();
    let contact = contact_with_trust("seven_days", Some(ends));
    let before = inviter_trust(Some(&contact), ends_ms - 1);
    assert_eq!(
        (
            before.known,
            before.kind,
            before.expires_at.as_deref(),
            before.active
        ),
        (true, Some("seven_days"), Some(ends), true)
    );
    let after = inviter_trust(Some(&contact), ends_ms + 1);
    assert_eq!((after.kind, after.active), (Some("seven_days"), false));
}

#[test]
fn inviter_trust_shows_no_kind_for_a_grant_that_does_not_decode() {
    for contact in [
        contact_with_trust("forever", None),
        contact_with_trust("seven_days", Some("next week")),
    ] {
        let trust = inviter_trust(Some(&contact), NOW_MS);
        assert_eq!(
            (trust.known, trust.kind, trust.expires_at, trust.active),
            (true, None, None, false)
        );
    }
    let blocked = inviter_trust(Some(&contact_with_trust("not_allowed", None)), NOW_MS);
    assert_eq!((blocked.kind, blocked.active), (Some("not_allowed"), false));
    let stranger = inviter_trust(None, NOW_MS);
    assert!(!stranger.known && stranger.kind.is_none() && !stranger.active);
}

#[test]
fn an_ended_join_names_how_it_ended() {
    let view = join_view(&JoinStatus::Ended(JoinEnd::Removed), false);
    assert_eq!(
        serde_json::to_value(&view).unwrap(),
        serde_json::json!({ "status": "ended", "end": "removed", "onThisDevice": false })
    );
}

#[test]
fn invitation_times_are_shown_only_with_a_four_digit_year() {
    assert_eq!(time_text(0).as_deref(), Some("1970-01-01T00:00:00.000Z"));
    assert_eq!(
        time_text(253_402_300_799_999).as_deref(),
        Some("9999-12-31T23:59:59.999Z")
    );
    assert_eq!(time_text(253_402_300_800_000), None);
    assert_eq!(time_text(-1), None);
    assert_eq!(time_text(i64::MAX), None);
}

#[tokio::test]
async fn an_invitation_with_an_unreadable_access_end_is_left_out_of_the_list() {
    let world = World::new();
    let pool = migrated_memory_pool().await;
    insert_contact(&pool, &world.owner, "active", "until_revoked", None).await;
    let mut issued = CollaborationRecords::default();
    let readable = world.issue(&mut issued);
    let unreadable = world.issue_ending(&mut issued, Some(i64::MAX));
    for invitation in [&readable, &unreadable] {
        let message = invitation_message(invitation, NOW_MS).unwrap();
        assert!(route_as(&pool, &world.guest, world.guest_device.id(), &message).await);
    }

    let records = records_store::load(&pool).await.unwrap();
    assert_eq!(records.inbox.entries().count(), 2);
    let views = invitation_views(&pool, &records, world.guest_device.id(), NOW_MS)
        .await
        .unwrap();
    let ids: Vec<_> = views
        .iter()
        .map(|view| serde_json::to_value(view).unwrap()["id"].clone())
        .collect();
    assert_eq!(
        ids,
        [serde_json::json!(invitation_id_text(
            &readable.invitation.id
        ))]
    );
}

#[test]
fn withdrawing_revokes_a_pending_invitation_of_the_space_once_and_names_its_invitee() {
    let world = World::new();
    let mut records = CollaborationRecords::default();
    let invitation = world.issue(&mut records);
    let id = invitation.invitation.id;
    let space = invitation.invitation.charter.charter.space;
    let device = &world.owner_device.key;
    let other = SpaceId::from_slice(&[0x55; 16]).unwrap();

    let refused = super::scoped::plan_withdraw(&mut records, &id, other, device, NOW_MS);
    assert!(matches!(refused, Err(CollaborationError::Refused(_))));
    let unknown = InvitationId::generate().unwrap();
    let refused = super::scoped::plan_withdraw(&mut records, &unknown, space, device, NOW_MS);
    assert!(matches!(refused, Err(CollaborationError::Refused(_))));

    let remove = super::scoped::plan_withdraw(&mut records, &id, space, device, NOW_MS).unwrap();
    assert_eq!(remove.proposal.space, space);
    assert_eq!(
        remove.proposal.entry,
        ganbaru_sync_contracts::Entry::PersonRemove(ganbaru_sync_contracts::PersonRemove {
            person_key: world.guest.public_key(),
        })
    );
    let again = super::scoped::plan_withdraw(&mut records, &id, space, device, NOW_MS);
    assert!(
        matches!(again, Err(CollaborationError::Refused(_))),
        "already revoked"
    );
}

/// Answers the queued space proposals with `outcome` once the command has queued one.
async fn answer_proposals(
    runtime: &SyncRuntime,
    outcome: Result<(), String>,
) -> Vec<(SpaceId, ganbaru_sync_replica::service::SpaceProposal)> {
    loop {
        let (_, answered) = runtime.answer_queued_for_tests("no pass", outcome.clone());
        if !answered.is_empty() {
            return answered;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
}

#[tokio::test]
async fn a_proposal_the_pass_never_answers_is_cancelled_so_it_cannot_land_after_the_failure() {
    let world = World::new();
    let mut records = CollaborationRecords::default();
    let invitation = world.issue(&mut records);
    let id = invitation.invitation.id;
    let space = invitation.invitation.charter.charter.space;
    let remove =
        super::scoped::plan_withdraw(&mut records, &id, space, &world.owner_device.key, NOW_MS)
            .unwrap();
    let proposal = ganbaru_sync_replica::service::SpaceProposal::Signed(remove);
    let runtime = SyncRuntime::default();
    let wait = std::time::Duration::from_millis(20);

    let failed = super::scoped::place_proposal(&runtime, space, proposal.clone(), "queue", wait)
        .await
        .unwrap_err();
    assert!(matches!(failed, CollaborationError::Failed(_)));
    let (_, left) = runtime.answer_queued_for_tests("no pass", Ok(()));
    assert!(left.is_empty(), "the request is no longer queued");

    let (placed, answered) = tokio::join!(
        super::scoped::place_proposal(
            &runtime,
            space,
            proposal.clone(),
            "queue",
            std::time::Duration::from_secs(60),
        ),
        answer_proposals(&runtime, Ok(())),
    );
    placed.unwrap();
    assert_eq!(answered, [(space, proposal)]);
}

#[tokio::test]
async fn a_withdrawn_invitation_is_saved_revoked_only_after_its_removal_is_queued() {
    let world = World::new();
    let pool = migrated_memory_pool().await;
    let mut records = CollaborationRecords::default();
    let invitation = world.issue(&mut records);
    let id = invitation.invitation.id;
    let space = invitation.invitation.charter.charter.space;
    records_store::save(&pool, &records).await.unwrap();
    let state = |records: &CollaborationRecords| records.ledger.get(&id).unwrap().state;
    let runtime = SyncRuntime::default();

    let mut withdrawn = records.clone();
    let remove =
        super::scoped::plan_withdraw(&mut withdrawn, &id, space, &world.owner_device.key, NOW_MS)
            .unwrap();
    let (refused, answered) = tokio::join!(
        super::scoped::withdraw(&pool, &runtime, space, &withdrawn, remove.clone()),
        answer_proposals(&runtime, Err("not live in the space".to_string())),
    );
    assert!(matches!(refused, Err(CollaborationError::Refused(_))));
    assert_eq!(answered.len(), 1);
    let stored = records_store::load(&pool).await.unwrap();
    assert_eq!(
        state(&stored),
        ganbaru_collaboration::IssuedState::Pending,
        "a removal the pass did not place leaves the invitation pending"
    );

    let (placed, answered) = tokio::join!(
        super::scoped::withdraw(&pool, &runtime, space, &withdrawn, remove.clone()),
        answer_proposals(&runtime, Ok(())),
    );
    placed.unwrap();
    assert!(matches!(
        answered.as_slice(),
        [(of, ganbaru_sync_replica::service::SpaceProposal::Signed(queued))]
            if *of == space && *queued == remove
    ));
    let stored = records_store::load(&pool).await.unwrap();
    assert!(matches!(
        state(&stored),
        ganbaru_collaboration::IssuedState::Revoked { .. }
    ));
}

#[tokio::test]
async fn a_contact_response_is_refused_without_touching_contacts_or_records() {
    let world = World::new();
    let pool = migrated_memory_pool().await;
    let sender = PersonKeyPair::generate().unwrap().1;
    let message = MailboxMessage::new(
        MailboxMessageKind::ContactResponse,
        sender.public_key(),
        NOW_MS,
        vec![1, 2, 3],
    )
    .unwrap();
    assert!(!route_as(&pool, &world.owner, world.owner_device.id(), &message).await);
    let contacts: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM contacts")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(contacts, 0);
    assert_eq!(
        records_store::load(&pool).await.unwrap(),
        CollaborationRecords::default()
    );
}

#[tokio::test]
async fn only_a_finished_invitation_is_hidden_and_its_record_stays() {
    let world = World::new();
    let pool = migrated_memory_pool().await;
    insert_contact(&pool, &world.owner, "active", "until_revoked", None).await;
    let invitation = world.issue(&mut CollaborationRecords::default());
    let message = invitation_message(&invitation, NOW_MS).unwrap();
    assert!(route_as(&pool, &world.guest, world.guest_device.id(), &message).await);
    let id = invitation_id_text(&invitation.invitation.id);
    let ids = vec![id.clone(), "fedcba9876543210fedcba9876543210".to_string()];

    let mut records = records_store::load(&pool).await.unwrap();
    let mut hidden = super::hidden::HiddenInvitations::default();
    assert_eq!(
        hidden.hide(&records, &ids, NOW_MS),
        0,
        "an open offer stays"
    );
    let expires_at_ms = invitation.invitation.expires_at_ms;
    assert_eq!(
        hidden.hide(&records, &ids, expires_at_ms),
        1,
        "an offer past its expiry is finished"
    );

    let mut declined = super::hidden::HiddenInvitations::default();
    records.inbox.decline(&invitation.invitation.id).unwrap();
    assert_eq!(declined.hide(&records, &ids, NOW_MS), 1);
    assert!(declined.hides(&id));
    assert!(
        records.inbox.get(&invitation.invitation.id).is_some(),
        "hiding never forgets the record"
    );
    declined.prune(expires_at_ms);
    assert!(!declined.hides(&id));
}

/// Keeps `message` sealed by `sender` into `mailbox` for `recipient` as a poll that found it
/// newer would.
async fn keep_sealed(
    pool: &SqlitePool,
    mailbox: &MailboxId,
    sender: &PersonKeyPair,
    recipient: &PersonKeyPair,
    message: &MailboxMessage,
) {
    let pair = person_inbox_key(recipient).unwrap();
    let sealed = message.seal(sender, mailbox, &pair.public_key()).unwrap();
    let newer = NewerMailboxMessage {
        message_id: message.message_id,
        created_at_ms: message.created_at_ms,
        expires_at_ms: message.expires_at_ms,
        sender: message.sender,
    };
    mailbox::defer(pool, mailbox, &newer, &sealed, message.created_at_ms)
        .await
        .unwrap();
}

#[tokio::test]
async fn kept_messages_are_routed_once_this_build_reads_them_and_the_rest_wait() {
    let world = World::new();
    let pool = migrated_memory_pool().await;
    insert_contact(&pool, &world.owner, "active", "until_revoked", None).await;
    let mailbox_id = MailboxId::from_bytes([4; 16]);
    let invitation = world.issue(&mut CollaborationRecords::default());
    let readable = invitation_message(&invitation, NOW_MS).unwrap();
    keep_sealed(&pool, &mailbox_id, &world.owner, &world.guest, &readable).await;
    let mut newer =
        invitation_message(&world.issue(&mut CollaborationRecords::default()), NOW_MS).unwrap();
    newer.body[0] = u8::MAX;
    keep_sealed(&pool, &mailbox_id, &world.owner, &world.guest, &newer).await;
    let other_mailbox =
        invitation_message(&world.issue(&mut CollaborationRecords::default()), NOW_MS).unwrap();
    keep_sealed(
        &pool,
        &MailboxId::from_bytes([5; 16]),
        &world.owner,
        &world.owner,
        &other_mailbox,
    )
    .await;
    assert_eq!(mailbox::deferred_count(&pool).await.unwrap(), 3);

    let identity = identity_of(&world.guest);
    let runtime = SyncRuntime::default();
    let scopes = scopes();
    let code_refusals = crate::collaboration::codes::refusal::CodeRefusals::default();
    let context = PassContext {
        pool: &pool,
        identity: &identity,
        key: &world.guest,
        runtime: &runtime,
        device_id: world.guest_device.id(),
        scopes: &scopes,
        code_refusals: &code_refusals,
        now: Utc
            .timestamp_millis_opt(NOW_MS + DAY_MS / 12)
            .single()
            .unwrap(),
    };
    let mut child_requests = ChildRequests::default();
    assert!(
        reopen_deferred(&context, &mut child_requests)
            .await
            .unwrap()
    );
    let received = records_store::load(&pool).await.unwrap();
    assert!(received.inbox.get(&invitation.invitation.id).is_some());
    // The readable message was routed and the one sealed for another key dropped; the newer
    // one waits.
    let kept = mailbox::deferred(&pool, NOW_MS).await.unwrap();
    assert_eq!(
        kept.iter()
            .map(|entry| entry.message_id)
            .collect::<Vec<_>>(),
        vec![newer.message_id]
    );
    assert!(
        !reopen_deferred(&context, &mut child_requests)
            .await
            .unwrap()
    );
    assert_eq!(mailbox::deferred_count(&pool).await.unwrap(), 1);
    // A kept message leaves with its expiry.
    assert!(
        mailbox::deferred(&pool, newer.expires_at_ms)
            .await
            .unwrap()
            .is_empty()
    );
}
