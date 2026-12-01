//! Record exchange over the authorization record store: pages by class with a cursor the
//! requester keeps, wanted lookups that chase missing parents and certificates, and storage
//! accounting for the backstop and growth alerts.

use ganbaru_sync_contracts::{
    AuthorizationRecord, Content, DeviceKeyPair, DeviceRole, Digest32, Entry, Envelope, Sequencing,
    SetRole, WriterId, WriterKeyPair, sign_certificate,
};

use super::arrival_orders;
use super::authorization::{
    admin_entry, genesis_of, head, held, remove_entry, seal_after, tag, view,
};
use super::block_on;
use super::exclusion::{edit, note};
use super::replica::{
    ANCHOR_DEVICE_ID, Identity, Replica, anchor_admin, anchor_device_key, device_admin, device_id,
    device_key, enroll_entry, person, proposal,
};
use crate::{
    AuthorizationView, EvidenceOutcome, LaneBounds, LaneItem, LaneTier, RecordClass, RecordCursor,
    RecordEnvelope, RecordRole, StoreOutcome, StoreRefusal,
};

use std::collections::BTreeSet;

const PAGE_BYTES: usize = 600 * 1024;
const PAGE_ENVELOPES: usize = 256;
const MAX_ROUNDS: usize = 64;

/// A hub anchor that sequenced admins 20, 21, and 22.
async fn anchor_with_admins(seed: u64) -> Replica {
    let mut hub = Replica::anchor(0, seed).await;
    for index in [20, 21, 22] {
        hub.sequence(admin_entry(index)).await.unwrap().unwrap();
    }
    hub
}

/// Every envelope `from` serves, paging until it reports nothing more.
async fn all_pages(from: &mut Replica, max_envelopes: usize) -> (Vec<RecordEnvelope>, usize) {
    let mut cursor = RecordCursor::default();
    let mut envelopes = Vec::new();
    let mut pages = 0;
    for _ in 0..MAX_ROUNDS {
        let page = from
            .engine
            .record_page(
                &mut from.conn,
                &from.ctx,
                &cursor,
                PAGE_BYTES,
                max_envelopes,
            )
            .await
            .unwrap();
        pages += 1;
        cursor = page.cursor;
        envelopes.extend(page.envelopes);
        if !page.more {
            return (envelopes, pages);
        }
    }
    panic!("paging did not end");
}

async fn admit(into: &mut Replica, envelopes: &[RecordEnvelope]) -> crate::RecordAdmission {
    let bytes: Vec<Vec<u8>> = envelopes
        .iter()
        .map(|envelope| envelope.bytes.clone())
        .collect();
    let now_ms = into.now_ms;
    into.engine
        .admit_records(&mut into.conn, &into.ctx, &bytes, now_ms)
        .await
        .unwrap()
}

#[test]
fn pages_carry_the_whole_store_once_and_select_the_same_head_without_operations() {
    block_on(async {
        let mut hub = anchor_with_admins(80).await;
        let mut phone = Replica::new(30, 80).await;
        let (envelopes, pages) = all_pages(&mut hub, 1).await;
        assert!(pages > 1, "one envelope per page takes several pages");
        assert!(
            envelopes
                .iter()
                .any(|envelope| envelope.role == RecordRole::Record)
        );
        assert!(
            envelopes
                .iter()
                .any(|envelope| envelope.role == RecordRole::Certificate)
        );
        let (again, _) = all_pages(&mut hub, PAGE_ENVELOPES).await;
        assert_eq!(again.len(), envelopes.len());

        let admission = admit(&mut phone, &envelopes).await;
        // The shared vault image already holds the charter's envelopes; the admins' are new.
        assert!(admission.admitted >= 3, "{admission:?}");
        assert!(admission.missing.is_empty());
        let (held, _) = all_pages(&mut phone, PAGE_ENVELOPES).await;
        assert_eq!(held.len(), envelopes.len());
        phone.apply_all().await.unwrap();
        assert_eq!(view(&mut phone).await, view(&mut hub).await);
        // A second delivery stores nothing new.
        assert_eq!(admit(&mut phone, &envelopes).await.admitted, 0);
    });
}

/// The lane selection of `replica` for a lane of `bytes`, with the bytes of each item.
async fn lane(replica: &mut Replica, bytes: u64) -> Vec<(LaneItem, Vec<u8>)> {
    let bounds = LaneBounds {
        bytes,
        records: 65_536,
        overhead: 10,
    };
    let items = replica
        .engine
        .lane_selection(&mut replica.conn, &replica.ctx, &bounds)
        .await
        .unwrap();
    let mut selected = Vec::new();
    for item in items {
        let envelope = replica
            .engine
            .lane_envelope(&mut replica.conn, &replica.ctx, &item)
            .await
            .unwrap();
        assert_eq!(item.bytes, envelope.len() as u64 + 10);
        selected.push((item, envelope));
    }
    selected
}

#[test]
fn a_lane_holds_the_chain_whole_and_verified_envelopes_within_their_shares() {
    block_on(async {
        let mut hub = anchor_with_admins(95).await;
        let (envelopes, _) = all_pages(&mut hub, PAGE_ENVELOPES).await;
        // A lane without room still lists the chain, which a fresh member selects alone.
        let chain = lane(&mut hub, 0).await;
        assert!(chain.iter().all(|(item, _)| item.tier == LaneTier::Chain));
        let records = chain
            .iter()
            .filter(|(item, _)| item.role == RecordRole::Record)
            .count();
        assert!(records >= 3, "{records}");
        let sent: Vec<Vec<u8>> = chain.iter().map(|(_, bytes)| bytes.clone()).collect();
        let mut phone = Replica::new(30, 95).await;
        let now_ms = phone.now_ms;
        phone
            .engine
            .admit_records(&mut phone.conn, &phone.ctx, &sent, now_ms)
            .await
            .unwrap();
        phone.apply_all().await.unwrap();
        assert_eq!(view(&mut phone).await, view(&mut hub).await);

        // Records outside the chain, as a member's own writer certifies them.
        let genesis = envelopes
            .iter()
            .find(|envelope| envelope.role == RecordRole::Certificate)
            .expect("a certificate");
        let identity = Identity::new([77; 32], &device_key(&person(), 22), &device_id(22), None);
        let mut junk = vec![genesis_of(&genesis.bytes, &identity)];
        let template = envelopes
            .iter()
            .rev()
            .find(|envelope| envelope.role == RecordRole::Record)
            .expect("a record");
        for index in 0..40u8 {
            let previous = Envelope::decode(junk.last().unwrap()).unwrap();
            let mut operation = Envelope::decode(&template.bytes)
                .unwrap()
                .operation()
                .unwrap();
            let Content::Authorization(record) = &mut operation.content else {
                panic!("a record");
            };
            record.previous_entry_hash = [index; 32];
            operation.writer = previous.writer;
            operation.seq = previous.seq + 1;
            operation.previous_hash = previous.hash();
            junk.push(operation.seal(&identity.key).unwrap().into_bytes());
        }
        let before = hub
            .engine
            .lane_fingerprint(&mut hub.conn, &hub.ctx)
            .await
            .unwrap();
        // Without the certificate nothing of it is verified, so nothing of it travels.
        let now_ms = hub.now_ms;
        hub.engine
            .admit_records(&mut hub.conn, &hub.ctx, &junk[1..3], now_ms)
            .await
            .unwrap();
        let wide = lane(&mut hub, 1 << 30).await;
        assert!(wide.iter().all(|(_, bytes)| !junk.contains(bytes)));
        hub.engine
            .admit_records(&mut hub.conn, &hub.ctx, &junk, now_ms)
            .await
            .unwrap();
        let after = hub
            .engine
            .lane_fingerprint(&mut hub.conn, &hub.ctx)
            .await
            .unwrap();
        assert_ne!(before, after);
        let wide = lane(&mut hub, 1 << 30).await;
        assert!(
            junk[1..]
                .iter()
                .all(|one| wide.iter().any(|(_, bytes)| bytes == one))
        );
        let bound = 64 * 1024;
        let narrow = lane(&mut hub, bound).await;
        assert!(narrow.iter().is_sorted_by_key(|(item, _)| item.tier));
        assert_eq!(narrow[..chain.len()], chain[..]);
        for tier in [LaneTier::Contest, LaneTier::Evidence, LaneTier::Rest] {
            let bytes: u64 = narrow
                .iter()
                .filter(|(item, _)| item.tier >= tier && item.tier != LaneTier::Chain)
                .map(|(item, _)| item.bytes)
                .sum();
            assert!(bytes <= bound / 8 * tier.eighths_with_later());
        }
        assert!(
            junk[1..]
                .iter()
                .any(|one| narrow.iter().all(|(_, bytes)| bytes != one))
        );
    });
}

#[test]
fn a_page_past_the_cursor_holds_only_what_was_stored_since() {
    block_on(async {
        let mut hub = Replica::anchor(0, 81).await;
        hub.sequence(admin_entry(20)).await.unwrap().unwrap();
        let mut cursor = RecordCursor::default();
        let first = hub
            .engine
            .record_page(&mut hub.conn, &hub.ctx, &cursor, PAGE_BYTES, PAGE_ENVELOPES)
            .await
            .unwrap();
        assert!(!first.more);
        cursor = first.cursor;
        hub.sequence(admin_entry(21)).await.unwrap().unwrap();
        let next = hub
            .engine
            .record_page(&mut hub.conn, &hub.ctx, &cursor, PAGE_BYTES, PAGE_ENVELOPES)
            .await
            .unwrap();
        assert_eq!(next.envelopes.len(), 1);
        assert_eq!(next.envelopes[0].role, RecordRole::Record);
        assert!(
            first
                .envelopes
                .iter()
                .all(|envelope| envelope.bytes != next.envelopes[0].bytes)
        );
    });
}

#[test]
fn a_record_without_its_parent_wants_the_parent_and_certificate_until_the_chain_closes() {
    block_on(async {
        let mut hub = anchor_with_admins(82).await;
        let mut phone = Replica::new(31, 82).await;
        let (envelopes, _) = all_pages(&mut hub, PAGE_ENVELOPES).await;
        let last = envelopes
            .iter()
            .rev()
            .find(|envelope| envelope.role == RecordRole::Record)
            .expect("a record")
            .clone();
        let mut missing = admit(&mut phone, std::slice::from_ref(&last)).await.missing;
        assert!(
            !missing.is_empty(),
            "the newest record alone lacks its ancestry"
        );
        let mut rounds = 0;
        while !missing.is_empty() {
            rounds += 1;
            assert!(
                rounds <= MAX_ROUNDS,
                "wanted lookups did not close the chain"
            );
            let mut found = hub
                .engine
                .records_by_hash(
                    &mut hub.conn,
                    &hub.ctx,
                    &missing.hashes,
                    usize::MAX,
                    usize::MAX,
                )
                .await
                .unwrap();
            found.extend(
                hub.engine
                    .certificates_of(
                        &mut hub.conn,
                        &hub.ctx,
                        &missing.writers,
                        usize::MAX,
                        usize::MAX,
                    )
                    .await
                    .unwrap(),
            );
            assert!(
                found
                    .iter()
                    .all(|envelope| envelope.class == RecordClass::Wanted)
            );
            assert!(!found.is_empty(), "the hub holds every wanted entry");
            missing = admit(&mut phone, &found).await.missing;
        }
        assert!(rounds > 1, "the chain closes one parent at a time");
        let wants = phone
            .engine
            .record_wants(
                &mut phone.conn,
                &phone.ctx,
                PAGE_ENVELOPES,
                &BTreeSet::new(),
            )
            .await
            .unwrap();
        assert!(wants.is_empty());
        phone.apply_all().await.unwrap();
        assert_eq!(view(&mut phone).await, view(&mut hub).await);
    });
}

#[test]
fn storage_counts_bytes_by_certified_device_and_names_no_fork_in_an_honest_store() {
    block_on(async {
        let mut hub = anchor_with_admins(83).await;
        let storage = hub
            .engine
            .authorization_storage(&mut hub.conn, &hub.ctx)
            .await
            .unwrap();
        let (envelopes, _) = all_pages(&mut hub, PAGE_ENVELOPES).await;
        assert_eq!(storage.envelopes, envelopes.len() as u64);
        assert_eq!(
            storage.bytes,
            envelopes
                .iter()
                .map(|envelope| envelope.bytes.len() as u64)
                .sum::<u64>()
        );
        let anchor = storage
            .by_device
            .iter()
            .find(|(device, _)| device == ANCHOR_DEVICE_ID)
            .expect("the anchor carries its records");
        assert!(anchor.1 > 0 && anchor.1 <= storage.bytes);
        assert!(storage.forked_writers.is_empty());
    });
}

/// Brings `into` every record `from` stores by record exchange alone, chasing what the pages
/// leave missing through wanted lookups, then applies what `into` stores.
async fn exchange(into: &mut Replica, from: &mut Replica) {
    let (envelopes, _) = all_pages(from, PAGE_ENVELOPES).await;
    let mut missing = admit(into, &envelopes).await.missing;
    for _ in 0..MAX_ROUNDS {
        if missing.is_empty() {
            break;
        }
        let mut found = from
            .engine
            .records_by_hash(
                &mut from.conn,
                &from.ctx,
                &missing.hashes,
                usize::MAX,
                usize::MAX,
            )
            .await
            .unwrap();
        found.extend(
            from.engine
                .certificates_of(
                    &mut from.conn,
                    &from.ctx,
                    &missing.writers,
                    usize::MAX,
                    usize::MAX,
                )
                .await
                .unwrap(),
        );
        if found.is_empty() {
            break;
        }
        missing = admit(into, &found).await.missing;
    }
    into.apply_all().await.unwrap();
}

/// The envelope bytes `replica` stores, sorted.
async fn stored(replica: &mut Replica) -> Vec<Vec<u8>> {
    let (envelopes, _) = all_pages(replica, PAGE_ENVELOPES).await;
    let mut bytes: Vec<Vec<u8>> = envelopes
        .into_iter()
        .map(|envelope| envelope.bytes)
        .collect();
    bytes.sort();
    bytes.dedup();
    bytes
}

async fn take(replica: &mut Replica, index: usize) -> Digest32 {
    let signed = replica.handover_proposal(&device_admin(index)).await;
    replica.seal_handover(&signed, None).await.unwrap().unwrap();
    head(replica).await.2
}

/// R7.6 test 18 with every lane withheld: two admins take the anchor, the contest freezes, and
/// one contestant's yield resolves it on the hub, the other contestant, and a member that see
/// only record pages.
#[test]
fn two_takes_resolve_by_a_yield_that_travels_by_record_pages_alone() {
    block_on(async {
        let mut hub = anchor_with_admins(84).await;
        hub.sequence(enroll_entry(&person(), 30, DeviceRole::Member))
            .await
            .unwrap()
            .unwrap();
        let mut first = Replica::new(20, 84).await;
        let mut second = Replica::new(21, 84).await;
        let mut member = Replica::new(30, 84).await;
        for replica in [&mut first, &mut second, &mut member] {
            exchange(replica, &mut hub).await;
        }
        let point = view(&mut hub).await.revision;
        let to_first = take(&mut first, 20).await;
        take(&mut second, 21).await;
        exchange(&mut hub, &mut first).await;
        exchange(&mut hub, &mut second).await;
        assert_eq!(view(&mut hub).await.frozen_at, Some(point));
        exchange(&mut second, &mut hub).await;
        exchange(&mut member, &mut hub).await;
        assert_eq!(view(&mut member).await.frozen_at, Some(point));

        second
            .seal_yield(&device_admin(21), &to_first)
            .await
            .unwrap()
            .unwrap();
        exchange(&mut hub, &mut second).await;
        let resolved = view(&mut hub).await;
        assert_eq!(
            (resolved.anchor_device_id.as_str(), resolved.frozen_at),
            (device_id(20).as_str(), None)
        );
        for replica in [&mut first, &mut member] {
            exchange(replica, &mut hub).await;
            assert_eq!(view(replica).await, resolved);
        }
        assert_eq!(stored(&mut member).await, stored(&mut hub).await);
    });
}

/// The second take of a contest follows a row change of its author, whom the contest holds. The
/// holder's lane stops at that row change, so the member selects the first take alone, and the
/// record pages then bring it the contest without the row change.
#[test]
fn record_pages_carry_a_take_past_a_held_row_change_and_no_data() {
    block_on(async {
        let mut hub = anchor_with_admins(86).await;
        hub.sequence(enroll_entry(&person(), 30, DeviceRole::Member))
            .await
            .unwrap()
            .unwrap();
        let mut first = Replica::new(20, 86).await;
        let mut second = Replica::new(21, 86).await;
        let mut member = Replica::new(30, 86).await;
        for replica in [&mut first, &mut second, &mut member] {
            replica.pull(&mut hub).await;
        }
        let point = view(&mut hub).await.revision;

        take(&mut first, 20).await;
        let removal = proposal(
            first.ctx.space,
            &device_admin(20),
            first.now_ms,
            remove_entry(&device_id(21)),
        );
        first.sequence_signed(&removal).await.unwrap().unwrap();
        tag(&mut second, "held-row").await;
        take(&mut second, 21).await;
        let removal = proposal(
            second.ctx.space,
            &device_admin(21),
            second.now_ms,
            remove_entry(&device_id(20)),
        );
        second.sequence_signed(&removal).await.unwrap().unwrap();
        hub.pull(&mut first).await;
        hub.pull(&mut second).await;
        let contested = view(&mut hub).await;
        assert_eq!(contested.frozen_at, Some(point));
        assert!(
            held(&mut hub, 21).await,
            "the contest holds the second take"
        );

        member.pull(&mut hub).await;
        assert_eq!(
            view(&mut member).await.anchor_device_id,
            device_id(20),
            "the lane stops before the second take"
        );
        let lanes = member.stored_vector().await;

        exchange(&mut member, &mut hub).await;
        assert_eq!(view(&mut member).await, contested);
        assert!(held(&mut member, 21).await, "the next apply holds it too");
        assert_eq!(
            member.stored_vector().await,
            lanes,
            "pages bring no operation"
        );
        let rows: Vec<String> = sqlx::query_scalar("SELECT id FROM quick_note_tags")
            .fetch_all(&mut member.conn)
            .await
            .unwrap();
        assert!(!rows.contains(&"held-row".to_owned()));
    });
}

/// Entries the Q2 sequence chains past the hub's admins. The design's figure is 100,000; each
/// entry here is sequenced and rederived on the hub in a debug build, so the chain is shorter.
const Q2_CHAIN: usize = 2_000;

/// R7.6 test 30 (Q2): one replica receives the anchor's chain ascending and the other
/// descending, with a take between; both store the same envelopes, want nothing, and select
/// the same head.
#[test]
fn a_chain_received_ascending_or_descending_beside_a_take_stores_and_selects_the_same() {
    block_on(async {
        let mut hub = anchor_with_admins(85).await;
        hub.sequence(enroll_entry(&person(), 30, DeviceRole::Member))
            .await
            .unwrap()
            .unwrap();
        let mut first = Replica::new(20, 85).await;
        exchange(&mut first, &mut hub).await;
        for index in 0..Q2_CHAIN {
            let role = if index % 2 == 0 {
                DeviceRole::Admin(device_admin(30).public_key())
            } else {
                DeviceRole::Member
            };
            hub.sequence(Entry::SetRole(SetRole::Device {
                device_id: device_id(30),
                role,
            }))
            .await
            .unwrap()
            .unwrap();
        }
        take(&mut first, 20).await;
        let (chain, _) = all_pages(&mut hub, PAGE_ENVELOPES).await;
        let chain_set: Vec<Vec<u8>> = chain
            .iter()
            .map(|envelope| envelope.bytes.clone())
            .collect();
        let (taken, _) = all_pages(&mut first, PAGE_ENVELOPES).await;
        let taken: Vec<RecordEnvelope> = taken
            .into_iter()
            .filter(|envelope| !chain_set.contains(&envelope.bytes))
            .collect();
        assert!(!taken.is_empty());

        let mut ascending = Replica::new(31, 85).await;
        let mut descending = Replica::new(32, 85).await;
        let half = chain.len() / 2;
        for (replica, reverse) in [(&mut ascending, false), (&mut descending, true)] {
            let mut order = chain.clone();
            if reverse {
                order.reverse();
            }
            order.splice(half..half, taken.iter().cloned());
            for page in order.chunks(16) {
                admit(replica, page).await;
            }
        }
        exchange(&mut ascending, &mut descending).await;
        exchange(&mut descending, &mut ascending).await;
        for replica in [&mut ascending, &mut descending] {
            let wants = replica
                .engine
                .record_wants(
                    &mut replica.conn,
                    &replica.ctx,
                    PAGE_ENVELOPES,
                    &BTreeSet::new(),
                )
                .await
                .unwrap();
            assert!(wants.is_empty(), "{wants:?}");
        }
        assert_eq!(stored(&mut ascending).await, stored(&mut descending).await);
        let selected = view(&mut ascending).await;
        assert_eq!(selected, view(&mut descending).await);
        assert_eq!(selected.anchor_device_id, device_id(20));
    });
}

/// Every envelope the record store holds, with its role and whether it is verified, sorted.
async fn store_set(replica: &mut Replica) -> Vec<(String, Vec<u8>, i64)> {
    sqlx::query_as(
        "SELECT role, envelope_hash, verified FROM sync_auth_envelopes
         ORDER BY role, envelope_hash",
    )
    .fetch_all(&mut replica.conn)
    .await
    .unwrap()
}

/// The stored genesis certificate envelope of `writer`.
async fn genesis_of_writer(replica: &mut Replica, writer: WriterId) -> Vec<u8> {
    sqlx::query_scalar(
        "SELECT envelope FROM sync_auth_envelopes WHERE role = 'certificate' AND writer_id = ?",
    )
    .bind(writer.as_bytes().as_slice())
    .fetch_one(&mut replica.conn)
    .await
    .unwrap()
}

/// A second genesis of the writer `key` signs, re-sealed from `genesis` with a certificate that
/// names the same device and device key and a later creation time, as a reinstalled copy of the
/// installation would seal.
fn resealed_genesis(genesis: &[u8], key: &WriterKeyPair, device: &DeviceKeyPair) -> Vec<u8> {
    let mut operation = Envelope::decode(genesis).unwrap().operation().unwrap();
    let Content::Genesis(signed) = &operation.content else {
        panic!("a genesis operation");
    };
    let mut certificate = signed.certificate.clone();
    certificate.created_at_ms += 1;
    operation.content = Content::Genesis(sign_certificate(&certificate, device).unwrap());
    operation.seal(key).unwrap().into_bytes()
}

/// What a fresh member selects and stores once it admits `envelopes` one at a time in each
/// arrival order of [`arrival_orders`]. Asserts that every order derives the same view, head,
/// and stored set, and returns them.
async fn admitted_in_every_order(
    envelopes: &[Vec<u8>],
    salt: u64,
) -> (AuthorizationView, Digest32, Vec<(String, Vec<u8>, i64)>) {
    let mut agreed = None;
    for order in arrival_orders(envelopes.len()) {
        let mut member = Replica::new(31, salt).await;
        for index in &order {
            let now_ms = member.now_ms;
            member
                .engine
                .admit_records(
                    &mut member.conn,
                    &member.ctx,
                    std::slice::from_ref(&envelopes[*index]),
                    now_ms,
                )
                .await
                .unwrap();
        }
        member.apply_all().await.unwrap();
        let derived = (
            view(&mut member).await,
            head(&mut member).await.2,
            store_set(&mut member).await,
        );
        let first = agreed.get_or_insert_with(|| derived.clone());
        assert_eq!(*first, derived, "arrival order {order:?}");
    }
    agreed.unwrap()
}

/// The anchor with admin 20 enrolled, and admin 20's replica holding its log.
async fn anchor_and_admin(salt: u64) -> (Replica, Replica) {
    let mut anchor = Replica::anchor(0, salt).await;
    anchor.sequence(admin_entry(20)).await.unwrap().unwrap();
    let mut admin = Replica::new(20, salt).await;
    admin.pull(&mut anchor).await;
    (anchor, admin)
}

/// Every envelope `replica` serves on record pages, as bytes.
async fn page_bytes(replica: &mut Replica) -> Vec<Vec<u8>> {
    let (envelopes, _) = all_pages(replica, PAGE_ENVELOPES).await;
    envelopes
        .into_iter()
        .map(|envelope| envelope.bytes)
        .collect()
}

/// R7.6 test 47: the founder, removed by a take, re-seals a second genesis certificate for its
/// old writer and seals a branch from the charter under a new writer certified by its device
/// key. Its old writer stays bound, so the take and the removal keep their authority; head the
/// removal, unfrozen, in every arrival order.
#[test]
fn a_founders_second_genesis_after_its_removal_keeps_the_take_and_the_removal_selected() {
    block_on(async {
        let salt = 86;
        let (mut founder, mut admin) = anchor_and_admin(salt).await;
        let taken = take(&mut admin, 20).await;
        let signed = proposal(
            admin.ctx.space,
            &device_admin(20),
            admin.now_ms,
            remove_entry(ANCHOR_DEVICE_ID),
        );
        admin.sequence_signed(&signed).await.unwrap().unwrap();
        let removal = head(&mut admin).await.2;
        let mut envelopes = page_bytes(&mut admin).await;

        let device = anchor_device_key(&person());
        let founder_writer = founder.writer();
        let genesis = genesis_of_writer(&mut founder, founder_writer).await;
        envelopes.push(resealed_genesis(&genesis, &founder.identity.key, &device));
        let fresh = Identity::new([86; 32], &device, ANCHOR_DEVICE_ID, None);
        let mut previous = genesis_of(&genesis, &fresh);
        envelopes.push(previous.clone());
        let charter = founder
            .engine
            .charter(&mut founder.conn, &founder.ctx)
            .await
            .unwrap()
            .unwrap();
        let mut parent = charter.hash();
        for (revision, index) in [(1, 22), (2, 23), (3, 24)] {
            let record = AuthorizationRecord {
                epoch: 0,
                revision,
                previous_entry_hash: parent,
                anchor_device_id: ANCHOR_DEVICE_ID.to_owned(),
                proposal: proposal(
                    founder.ctx.space,
                    &anchor_admin(&person()),
                    founder.now_ms + revision,
                    admin_entry(index),
                ),
                sequencing: Sequencing::Empty,
            };
            parent = record.hash();
            previous = seal_after(
                &previous,
                &fresh.key,
                Content::Authorization(Box::new(record)),
                revision - 1,
                founder.now_ms,
            );
            envelopes.push(previous.clone());
        }

        let (selected, selected_head, stored) = admitted_in_every_order(&envelopes, salt).await;
        assert_eq!(selected_head, removal);
        assert_ne!(selected_head, taken);
        assert_eq!(selected.anchor_device_id, device_id(20));
        assert_eq!(selected.frozen_at, None);
        assert!(selected.devices.iter().any(
            |device| device.device_id == ANCHOR_DEVICE_ID && device.removed_revision.is_some()
        ));
        assert_eq!(selected, view(&mut admin).await);
        assert!(!stored.is_empty());
        let mut member = Replica::new(31, salt).await;
        admit_bytes(&mut member, &envelopes).await;
        let founder_certificates: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sync_auth_envelopes WHERE role = 'certificate' AND writer_id = ?",
        )
        .bind(founder_writer.as_bytes().as_slice())
        .fetch_one(&mut member.conn)
        .await
        .unwrap();
        assert_eq!(founder_certificates, 2);
    });
}

/// R7.6 test 48: an honest installation re-seals its genesis, and a member's take and later
/// records descend from its entries. Nothing loses its authority: every arrival order selects
/// the head and view of the run without the second genesis, unfrozen, and the twin shows as a
/// forked writer.
#[test]
fn an_honest_second_genesis_changes_no_selection() {
    block_on(async {
        let salt = 87;
        let (mut anchor, mut admin) = anchor_and_admin(salt).await;
        take(&mut admin, 20).await;
        let signed = proposal(
            admin.ctx.space,
            &device_admin(20),
            admin.now_ms,
            enroll_entry(&person(), 21, DeviceRole::Member),
        );
        admin.sequence_signed(&signed).await.unwrap().unwrap();
        let later = head(&mut admin).await.2;
        let single = page_bytes(&mut admin).await;
        let anchor_writer = anchor.writer();
        let genesis = genesis_of_writer(&mut anchor, anchor_writer).await;
        let mut twinned = single.clone();
        twinned.push(resealed_genesis(
            &genesis,
            &anchor.identity.key,
            &anchor_device_key(&person()),
        ));

        let (single_view, single_head, _) = admitted_in_every_order(&single, salt).await;
        let (twinned_view, twinned_head, _) = admitted_in_every_order(&twinned, salt).await;
        assert_eq!(single_head, later);
        assert_eq!(twinned_head, single_head);
        assert_eq!(twinned_view, single_view);
        assert_eq!(twinned_view.frozen_at, None);

        let mut member = Replica::new(31, salt).await;
        admit_bytes(&mut member, &twinned).await;
        member.apply_all().await.unwrap();
        let storage = member
            .engine
            .authorization_storage(&mut member.conn, &member.ctx)
            .await
            .unwrap();
        assert!(
            storage
                .forked_writers
                .iter()
                .any(|forked| forked.writer == anchor.writer())
        );
        assert!(member.evidence().await.is_empty());
    });
}

async fn admit_bytes(into: &mut Replica, envelopes: &[Vec<u8>]) -> crate::RecordAdmission {
    let now_ms = into.now_ms;
    into.engine
        .admit_records(&mut into.conn, &into.ctx, envelopes, now_ms)
        .await
        .unwrap()
}

/// R7.6 test 49: a record of a writer with a bad writer-key signature, stored as pending before
/// the writer's certificate on one replica and offered after it on another, is purged on the
/// first and refused on the second, so both hold the same set, in every arrival order.
#[test]
fn a_pending_record_with_a_bad_signature_is_purged_when_its_certificate_arrives() {
    block_on(async {
        let salt = 88;
        let (_, mut admin) = anchor_and_admin(salt).await;
        take(&mut admin, 20).await;
        let honest = page_bytes(&mut admin).await;
        let admin_writer = admin.writer();
        let certificate = genesis_of_writer(&mut admin, admin_writer).await;
        let (epoch, revision, parent) = head(&mut admin).await;
        let record = AuthorizationRecord {
            epoch,
            revision: revision + 1,
            previous_entry_hash: parent,
            anchor_device_id: device_id(20),
            proposal: proposal(
                admin.ctx.space,
                &device_admin(20),
                admin.now_ms,
                enroll_entry(&person(), 21, DeviceRole::Member),
            ),
            sequencing: Sequencing::Empty,
        };
        let last = admin.own_ops().await.pop().unwrap();
        let mut bad = seal_after(
            &last,
            &admin.identity.key,
            Content::Authorization(Box::new(record)),
            revision,
            admin.now_ms,
        );
        *bad.last_mut().unwrap() ^= 1;
        let bad_hash = Envelope::decode(&bad).unwrap().hash();

        // Replica A stores the record pending, then purges it with the certificate; replica B
        // refuses it once the certificate is stored.
        let mut first = Replica::new(31, salt).await;
        admit_bytes(&mut first, std::slice::from_ref(&bad)).await;
        assert!(
            store_set(&mut first)
                .await
                .iter()
                .any(|(_, hash, verified)| *hash == bad_hash.to_vec() && *verified == 0)
        );
        admit_bytes(&mut first, std::slice::from_ref(&certificate)).await;
        let mut second = Replica::new(32, salt).await;
        admit_bytes(&mut second, std::slice::from_ref(&certificate)).await;
        admit_bytes(&mut second, std::slice::from_ref(&bad)).await;
        let first_set = store_set(&mut first).await;
        assert_eq!(first_set, store_set(&mut second).await);
        assert!(
            first_set
                .iter()
                .all(|(_, hash, _)| *hash != bad_hash.to_vec())
        );

        let mut envelopes = honest;
        envelopes.push(bad);
        let (_, _, stored) = admitted_in_every_order(&envelopes, salt).await;
        assert!(
            stored
                .iter()
                .all(|(_, hash, verified)| *hash != bad_hash.to_vec() && *verified == 1)
        );
    });
}

/// R7.6 tests 21, 25, 26, and 38 at the store: the anchor's writer seals three twins at one
/// sequence above a shared prefix, and an admin's take descends from below them. Every arrival
/// order, including twins before their prefix, stores every twin and agrees: frozen at the last
/// record below the twins without the take, and the take selected and unfrozen with it.
#[test]
fn twins_above_a_take_store_alike_and_freeze_or_select_the_same_in_every_order() {
    block_on(async {
        let salt = 89;
        let (mut anchor, mut admin) = anchor_and_admin(salt).await;
        let (_, below_revision, below_hash) = head(&mut anchor).await;
        let below = anchor.own_ops().await.pop().unwrap();
        let taken = take(&mut admin, 20).await;
        for index in [21, 22] {
            anchor
                .sequence(enroll_entry(&person(), index, DeviceRole::Member))
                .await
                .unwrap()
                .unwrap();
        }
        let twins: Vec<Vec<u8>> = [23_usize, 24]
            .into_iter()
            .map(|index| {
                let record = AuthorizationRecord {
                    epoch: 0,
                    revision: below_revision + 1,
                    previous_entry_hash: below_hash,
                    anchor_device_id: ANCHOR_DEVICE_ID.to_owned(),
                    proposal: proposal(
                        anchor.ctx.space,
                        &anchor_admin(&person()),
                        anchor.now_ms + u64::try_from(index).unwrap(),
                        enroll_entry(&person(), index, DeviceRole::Member),
                    ),
                    sequencing: Sequencing::Empty,
                };
                seal_after(
                    &below,
                    &anchor.identity.key,
                    Content::Authorization(Box::new(record)),
                    below_revision,
                    anchor.now_ms,
                )
            })
            .collect();
        let twin_hashes: Vec<Vec<u8>> = twins
            .iter()
            .map(|bytes| Envelope::decode(bytes).unwrap().hash().to_vec())
            .collect();

        let mut without_take = page_bytes(&mut anchor).await;
        without_take.extend(twins.iter().cloned());
        let (frozen, _, stored) = admitted_in_every_order(&without_take, salt).await;
        assert_eq!(frozen.frozen_at, Some(below_revision));
        assert!(
            twin_hashes
                .iter()
                .all(|hash| stored.iter().any(|(_, stored, _)| stored == hash))
        );
        for index in [21, 22, 23, 24] {
            assert!(
                !frozen
                    .devices
                    .iter()
                    .any(|device| device.device_id == device_id(index))
            );
        }

        let mut with_take = without_take.clone();
        for bytes in page_bytes(&mut admin).await {
            if !with_take.contains(&bytes) {
                with_take.push(bytes);
            }
        }
        let (selected, selected_head, stored) = admitted_in_every_order(&with_take, salt).await;
        assert_eq!(selected_head, taken);
        assert_eq!(selected.anchor_device_id, device_id(20));
        assert_eq!(selected.frozen_at, None);
        assert!(
            twin_hashes
                .iter()
                .all(|hash| stored.iter().any(|(_, stored, _)| stored == hash))
        );

        let one_twin: Vec<Vec<u8>> = with_take
            .iter()
            .filter(|bytes| Envelope::decode(bytes).unwrap().hash().to_vec() != twin_hashes[1])
            .cloned()
            .collect();
        let (fewer, fewer_head, _) = admitted_in_every_order(&one_twin, salt).await;
        assert_eq!(fewer_head, selected_head);
        assert_eq!(fewer, selected);
    });
}

/// A record of `admin`'s writer one revision above its selected head, sealed honestly, and a
/// copy of it with one signature byte flipped. Both copies have the same envelope hash, since
/// the hash leaves out the signature.
async fn honest_and_bad_copy(admin: &mut Replica) -> (Vec<u8>, Vec<u8>) {
    let (epoch, revision, parent) = head(admin).await;
    let record = AuthorizationRecord {
        epoch,
        revision: revision + 1,
        previous_entry_hash: parent,
        anchor_device_id: device_id(20),
        proposal: proposal(
            admin.ctx.space,
            &device_admin(20),
            admin.now_ms,
            enroll_entry(&person(), 21, DeviceRole::Member),
        ),
        sequencing: Sequencing::Empty,
    };
    let last = admin.own_ops().await.pop().unwrap();
    let honest = seal_after(
        &last,
        &admin.identity.key,
        Content::Authorization(Box::new(record)),
        revision,
        admin.now_ms,
    );
    let mut bad = honest.clone();
    *bad.last_mut().unwrap() ^= 1;
    assert_eq!(
        Envelope::decode(&bad).unwrap().hash(),
        Envelope::decode(&honest).unwrap().hash()
    );
    (honest, bad)
}

/// The envelope hashes `replica` holds for refetch, sorted.
async fn refetch_rows(replica: &mut Replica) -> Vec<Vec<u8>> {
    sqlx::query_scalar("SELECT envelope_hash FROM sync_auth_refetch ORDER BY envelope_hash")
        .fetch_all(&mut replica.conn)
        .await
        .unwrap()
}

/// Chases `missing` against `from` by wanted lookups until nothing more is found.
async fn chase(into: &mut Replica, from: &mut Replica, mut missing: crate::RecordWants) {
    for _ in 0..MAX_ROUNDS {
        if missing.is_empty() {
            return;
        }
        let mut found = from
            .engine
            .records_by_hash(
                &mut from.conn,
                &from.ctx,
                &missing.hashes,
                usize::MAX,
                usize::MAX,
            )
            .await
            .unwrap();
        found.extend(
            from.engine
                .certificates_of(
                    &mut from.conn,
                    &from.ctx,
                    &missing.writers,
                    usize::MAX,
                    usize::MAX,
                )
                .await
                .unwrap(),
        );
        if found.is_empty() {
            return;
        }
        missing = admit(into, &found).await.missing;
    }
}

/// The refetch amendment to R7.7: a copy with a bad signature stored pending first makes the
/// store drop the honest copy of the same hash, and the certificate then purges the bad copy.
/// The purged hash stays on the request list, so chasing that list against an honest peer
/// stores the honest envelope verified in every arrival order of the bad copy, the honest copy,
/// and the certificate, and the hash leaves the list once it is stored.
#[test]
fn a_purged_pending_hash_is_requested_until_an_honest_copy_is_stored() {
    block_on(async {
        let salt = 90;
        let (_, mut admin) = anchor_and_admin(salt).await;
        take(&mut admin, 20).await;
        let admin_writer = admin.writer();
        let certificate = genesis_of_writer(&mut admin, admin_writer).await;
        let (honest, bad) = honest_and_bad_copy(&mut admin).await;
        let hash = Envelope::decode(&honest).unwrap().hash().to_vec();
        let mut source = Replica::new(32, salt).await;
        let mut held = page_bytes(&mut admin).await;
        held.push(honest.clone());
        admit_bytes(&mut source, &held).await;
        assert!(
            store_set(&mut source)
                .await
                .iter()
                .any(|(_, stored, verified)| *stored == hash && *verified == 1)
        );

        let arrivals = [bad, honest, certificate];
        let mut dropped = false;
        for order in arrival_orders(arrivals.len()) {
            let mut member = Replica::new(31, salt).await;
            for index in &order {
                admit_bytes(&mut member, std::slice::from_ref(&arrivals[*index])).await;
            }
            let wants = member
                .engine
                .record_wants(
                    &mut member.conn,
                    &member.ctx,
                    PAGE_ENVELOPES,
                    &BTreeSet::new(),
                )
                .await
                .unwrap();
            if order == [0, 1, 2] {
                dropped = true;
                assert_eq!(refetch_rows(&mut member).await, vec![hash.clone()]);
                assert!(
                    store_set(&mut member)
                        .await
                        .iter()
                        .all(|(_, stored, _)| *stored != hash)
                );
                assert!(wants.hashes.iter().any(|wanted| wanted.to_vec() == hash));
            }
            chase(&mut member, &mut source, wants).await;
            assert!(
                store_set(&mut member)
                    .await
                    .iter()
                    .any(|(_, stored, verified)| *stored == hash && *verified == 1),
                "arrival order {order:?}"
            );
            assert!(
                refetch_rows(&mut member).await.is_empty(),
                "arrival order {order:?}"
            );
            let wants = member
                .engine
                .record_wants(
                    &mut member.conn,
                    &member.ctx,
                    PAGE_ENVELOPES,
                    &BTreeSet::new(),
                )
                .await
                .unwrap();
            assert!(wants.hashes.iter().all(|wanted| wanted.to_vec() != hash));
        }
        assert!(dropped, "the forward order drops the honest copy");
    });
}

/// The envelope hashes of `writer` that `replica` stores, with whether each is verified, sorted.
async fn writer_rows(replica: &mut Replica, writer: WriterId) -> Vec<(Vec<u8>, i64)> {
    sqlx::query_as(
        "SELECT envelope_hash, verified FROM sync_auth_envelopes WHERE writer_id = ?
         ORDER BY envelope_hash",
    )
    .bind(writer.as_bytes().as_slice())
    .fetch_all(&mut replica.conn)
    .await
    .unwrap()
}

/// A copy of `genesis` sealed by `forger` whose envelope names `writer`: the writer id field is
/// rewritten and the signed bytes signed again with the forger's key, so the signature verifies
/// under the key the certificate names but the id does not derive from it.
fn forged_for(genesis: &[u8], forger: &Identity, writer: WriterId) -> Vec<u8> {
    let mut bytes = genesis_of(genesis, forger);
    let signed = Envelope::decode(&bytes).unwrap().signed.len();
    let own = forger.id();
    let at = bytes[..signed]
        .windows(own.as_bytes().len())
        .position(|window| window == own.as_bytes().as_slice())
        .expect("the envelope names its writer");
    bytes[at..at + own.as_bytes().len()].copy_from_slice(writer.as_bytes().as_slice());
    let signature = forger.key.sign_operation(&bytes[..signed]);
    let end = bytes.len();
    bytes[end - signature.len()..].copy_from_slice(&signature);
    bytes
}

/// A genesis is admitted only when its envelope's writer is the id derived from the key it
/// certifies. A forged genesis that names another writer, with a matching or a mismatching
/// signature, is refused, and that writer's pending envelopes stay pending, neither verified nor
/// purged; the real certificate then verifies them.
#[test]
fn a_forged_genesis_for_another_writer_settles_and_purges_nothing() {
    block_on(async {
        let salt = 91;
        let (_, mut admin) = anchor_and_admin(salt).await;
        take(&mut admin, 20).await;
        let admin_writer = admin.writer();
        let certificate = genesis_of_writer(&mut admin, admin_writer).await;
        let (honest, _) = honest_and_bad_copy(&mut admin).await;
        let mut pending: Vec<Vec<u8>> = page_bytes(&mut admin)
            .await
            .into_iter()
            .filter(|bytes| {
                let envelope = Envelope::decode(bytes).unwrap();
                envelope.writer == admin_writer && envelope.genesis().is_err()
            })
            .collect();
        pending.push(honest);
        let mut member = Replica::new(31, salt).await;
        admit_bytes(&mut member, &pending).await;
        let before = store_set(&mut member).await;
        let pending_rows = writer_rows(&mut member, admin_writer).await;
        assert!(pending_rows.len() >= 2);
        assert!(pending_rows.iter().all(|(_, verified)| *verified == 0));

        let forger = Identity::new(
            [91; 32],
            &anchor_device_key(&person()),
            &device_id(20),
            None,
        );
        let named = forged_for(&certificate, &forger, admin_writer);
        let mut resigned = certificate.clone();
        let signed = Envelope::decode(&resigned).unwrap().signed.len();
        let signature = forger.key.sign_operation(&resigned[..signed]);
        let end = resigned.len();
        resigned[end - signature.len()..].copy_from_slice(&signature);
        for forged in [named, resigned] {
            let envelope = Envelope::decode(&forged).unwrap();
            assert_eq!(envelope.writer, admin_writer);
            assert!(envelope.genesis().is_err());
            let admission = admit_bytes(&mut member, std::slice::from_ref(&forged)).await;
            assert_eq!(admission.admitted, 0);
            assert_eq!(store_set(&mut member).await, before);
            assert!(refetch_rows(&mut member).await.is_empty());
        }

        admit_bytes(&mut member, std::slice::from_ref(&certificate)).await;
        let after = writer_rows(&mut member, admin_writer).await;
        assert_eq!(after.len(), pending_rows.len() + 1);
        assert!(after.iter().all(|(_, verified)| *verified == 1));
        assert!(refetch_rows(&mut member).await.is_empty());
    });
}

/// A data envelope a peer sends is kept only as fork evidence beside a stored twin, see the
/// R7.3 A2 rule. Alone, or beside its own twin in the same batch, it is refused and never
/// served on record pages; once a record of the same writer at the same sequence is stored, it
/// is kept as evidence.
#[test]
fn a_lone_data_envelope_is_refused_and_a_twin_of_a_stored_record_or_a_data_pair_is_kept() {
    block_on(async {
        let salt = 92;
        let (mut anchor, _) = anchor_and_admin(salt).await;
        let (_, revision, parent) = head(&mut anchor).await;
        let last = anchor.own_ops().await.pop().unwrap();
        let now_ms = anchor.now_ms;
        let key = &anchor.identity.key;
        let data = seal_after(&last, key, Content::Changes(Vec::new()), revision, now_ms);
        let data_twin = seal_after(&last, key, Content::Acknowledgement, revision, now_ms);
        let record = AuthorizationRecord {
            epoch: 0,
            revision: revision + 1,
            previous_entry_hash: parent,
            anchor_device_id: ANCHOR_DEVICE_ID.to_owned(),
            proposal: proposal(
                anchor.ctx.space,
                &anchor_admin(&person()),
                now_ms + 1,
                enroll_entry(&person(), 23, DeviceRole::Member),
            ),
            sequencing: Sequencing::Empty,
        };
        let record_twin = seal_after(
            &last,
            key,
            Content::Authorization(Box::new(record)),
            revision,
            now_ms,
        );

        let mut member = Replica::new(31, salt).await;
        let before = store_set(&mut member).await;
        let admission = admit_bytes(&mut member, std::slice::from_ref(&data)).await;
        assert_eq!(admission.admitted, 0);
        assert_eq!(store_set(&mut member).await, before);
        let served = page_bytes(&mut member).await;
        assert!(!served.contains(&data));

        admit_bytes(&mut member, std::slice::from_ref(&record_twin)).await;
        let admission = admit_bytes(&mut member, std::slice::from_ref(&data)).await;
        assert_eq!(admission.admitted, 1);
        let data_hash = Envelope::decode(&data).unwrap().hash().to_vec();
        assert!(
            store_set(&mut member)
                .await
                .iter()
                .any(|(role, hash, _)| role == "evidence" && *hash == data_hash)
        );

        // Two data envelopes at one sequence number that verify under the writer's certified
        // key prove a fork alone, so one page carrying both keeps both.
        let mut held = Replica::new(32, salt).await;
        let admission = admit_bytes(&mut held, &[data.clone(), data_twin.clone()]).await;
        assert_eq!(admission.admitted, 2);
        let twin_hash = Envelope::decode(&data_twin).unwrap().hash().to_vec();
        let stored = store_set(&mut held).await;
        for hash in [&data_hash, &twin_hash] {
            assert!(
                stored
                    .iter()
                    .any(|(role, stored, _)| role == "evidence" && stored == hash)
            );
        }
    });
}

/// A pending envelope is no twin: a writer's data operation offered beside a forged pending
/// record at its sequence number is refused, and once the certificate purges the forgery the
/// store holds neither, as on a replica that had the certificate first.
#[test]
fn a_data_operation_beside_a_pending_forgery_is_not_kept_as_fork_evidence() {
    block_on(async {
        let salt = 93;
        let (_, mut admin) = anchor_and_admin(salt).await;
        take(&mut admin, 20).await;
        let admin_writer = admin.writer();
        let certificate = genesis_of_writer(&mut admin, admin_writer).await;
        let (_, revision, _) = head(&mut admin).await;
        let (_, bad) = honest_and_bad_copy(&mut admin).await;
        let last = admin.own_ops().await.pop().unwrap();
        let data = seal_after(
            &last,
            &admin.identity.key,
            Content::Changes(Vec::new()),
            revision,
            admin.now_ms,
        );
        let data_hash = Envelope::decode(&data).unwrap().hash().to_vec();
        let bad_hash = Envelope::decode(&bad).unwrap().hash().to_vec();

        let mut first = Replica::new(31, salt).await;
        admit_bytes(&mut first, std::slice::from_ref(&bad)).await;
        let admission = admit_bytes(&mut first, std::slice::from_ref(&data)).await;
        assert_eq!(admission.admitted, 0);
        admit_bytes(&mut first, std::slice::from_ref(&certificate)).await;
        let mut second = Replica::new(32, salt).await;
        admit_bytes(&mut second, std::slice::from_ref(&certificate)).await;
        admit_bytes(&mut second, &[bad, data]).await;
        let first_set = store_set(&mut first).await;
        assert_eq!(first_set, store_set(&mut second).await);
        assert!(
            first_set
                .iter()
                .all(|(_, hash, _)| *hash != data_hash && *hash != bad_hash)
        );
    });
}

/// Fork evidence whose only twin a certificate purges is purged with it when the writer's
/// pending envelopes settle.
#[test]
fn evidence_whose_twin_is_purged_is_purged_when_the_writer_settles() {
    block_on(async {
        let salt = 94;
        let (_, mut admin) = anchor_and_admin(salt).await;
        take(&mut admin, 20).await;
        let admin_writer = admin.writer();
        let certificate = genesis_of_writer(&mut admin, admin_writer).await;
        let (_, revision, _) = head(&mut admin).await;
        let (_, bad) = honest_and_bad_copy(&mut admin).await;
        let last = admin.own_ops().await.pop().unwrap();
        let data = seal_after(
            &last,
            &admin.identity.key,
            Content::Changes(Vec::new()),
            revision,
            admin.now_ms,
        );
        let data_hash = Envelope::decode(&data).unwrap().hash().to_vec();

        let mut member = Replica::new(31, salt).await;
        admit_bytes(&mut member, std::slice::from_ref(&bad)).await;
        // Evidence whose only twin is the pending forgery.
        sqlx::query(
            "INSERT INTO sync_auth_envelopes
                 (space_id, role, envelope_hash, writer_id, seq, previous_hash, stamp, envelope,
                  verified, stored_order, stored_at_ms)
             SELECT space_id, 'evidence', ?, writer_id, seq, previous_hash, stamp, ?, 1,
                    (SELECT max(stored_order) + 1 FROM sync_auth_envelopes), stored_at_ms
             FROM sync_auth_envelopes WHERE envelope_hash = ?",
        )
        .bind(data_hash.as_slice())
        .bind(data.as_slice())
        .bind(Envelope::decode(&bad).unwrap().hash().as_slice())
        .execute(&mut member.conn)
        .await
        .unwrap();
        assert!(
            store_set(&mut member)
                .await
                .iter()
                .any(|(_, hash, _)| *hash == data_hash)
        );
        admit_bytes(&mut member, std::slice::from_ref(&certificate)).await;
        assert!(
            store_set(&mut member)
                .await
                .iter()
                .all(|(_, hash, _)| *hash != data_hash)
        );
    });
}

/// The genesis of `identity`, re-sealed from `genesis`, and a copy of the stored record `record`
/// that its writer carries right after it.
fn carried_by(identity: &Identity, genesis: &[u8], record: &[u8]) -> [Vec<u8>; 2] {
    let certificate = genesis_of(genesis, identity);
    let mut operation = Envelope::decode(record).unwrap().operation().unwrap();
    operation.writer = identity.id();
    operation.seq = 2;
    operation.previous_hash = Envelope::decode(&certificate).unwrap().hash();
    let carried = operation.seal(&identity.key).unwrap().into_bytes();
    [certificate, carried]
}

/// The roles and classes a page serves the envelopes of `writer` in.
fn classes_of(envelopes: &[RecordEnvelope], writer: WriterId) -> Vec<(RecordRole, RecordClass)> {
    envelopes
        .iter()
        .filter(|envelope| Envelope::decode(&envelope.bytes).unwrap().writer == writer)
        .map(|envelope| (envelope.role, envelope.class))
        .collect()
}

/// A certificate that pairs a live device id with a key the chain does not enroll for that
/// device puts its writer in the Rest class, whether the key is unknown or another device's,
/// while a successor writer of a live device that names its enrolled key stays Live.
#[test]
fn a_certificate_pairing_a_live_id_with_another_key_stays_in_the_rest_class() {
    block_on(async {
        let mut hub = anchor_with_admins(94).await;
        let hub_writer = hub.writer();
        let genesis = genesis_of_writer(&mut hub, hub_writer).await;
        let (envelopes, _) = all_pages(&mut hub, PAGE_ENVELOPES).await;
        let record = envelopes
            .iter()
            .find(|envelope| {
                envelope.role == RecordRole::Record
                    && Envelope::decode(&envelope.bytes).unwrap().writer == hub_writer
            })
            .expect("the hub carries its records")
            .bytes
            .clone();

        let stranger = DeviceKeyPair::from_seed(&[94; 32]).unwrap();
        let unknown = Identity::new([95; 32], &stranger, &device_id(20), None);
        let borrowed = Identity::new(
            [96; 32],
            &anchor_device_key(&person()),
            &device_id(21),
            None,
        );
        let successor = Identity::new([97; 32], &device_key(&person(), 22), &device_id(22), None);
        for identity in [&unknown, &borrowed, &successor] {
            let admission = admit_bytes(&mut hub, &carried_by(identity, &genesis, &record)).await;
            assert_eq!(admission.admitted, 2);
        }

        let (envelopes, _) = all_pages(&mut hub, PAGE_ENVELOPES).await;
        for attacker in [&unknown, &borrowed] {
            assert_eq!(
                classes_of(&envelopes, attacker.id()),
                [
                    (RecordRole::Certificate, RecordClass::Rest),
                    (RecordRole::Record, RecordClass::Rest),
                ],
                "a key the chain does not enroll for the named device earns no Live class"
            );
        }
        let honest = classes_of(&envelopes, successor.id());
        assert_eq!(honest.len(), 2);
        assert!(
            honest.iter().all(|(_, class)| *class == RecordClass::Live),
            "the enrolled key keeps its writers Live: {honest:?}"
        );
    });
}

/// The stored genesis of the hub's own writer and two records that writer carries.
async fn hub_records(hub: &mut Replica) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let hub_writer = hub.writer();
    let genesis = genesis_of_writer(hub, hub_writer).await;
    let (envelopes, _) = all_pages(hub, PAGE_ENVELOPES).await;
    let mut records = envelopes.into_iter().filter(|envelope| {
        envelope.role == RecordRole::Record
            && Envelope::decode(&envelope.bytes).unwrap().writer == hub_writer
    });
    let first = records.next().expect("the hub carries records").bytes;
    let second = records
        .next()
        .expect("the hub carries a second record")
        .bytes;
    (genesis, first, second)
}

async fn storage_of(replica: &mut Replica) -> crate::AuthorizationStorage {
    replica
        .engine
        .authorization_storage(&mut replica.conn, &replica.ctx)
        .await
        .unwrap()
}

/// A certificate that names a live device id with a key the chain does not enroll for it charges
/// no bytes to that device, and its writer's fork names no device, while a writer certified by
/// the enrolled key is still charged to its device.
#[test]
fn a_forged_certificate_charges_nothing_to_the_device_it_names() {
    block_on(async {
        let mut hub = anchor_with_admins(95).await;
        let (genesis, first, second) = hub_records(&mut hub).await;
        let stranger = DeviceKeyPair::from_seed(&[98; 32]).unwrap();
        let forger = Identity::new([99; 32], &stranger, &device_id(20), None);
        let [certificate, carried] = carried_by(&forger, &genesis, &first);
        let [_, twin] = carried_by(&forger, &genesis, &second);
        let admission = admit_bytes(&mut hub, &[certificate, carried, twin]).await;
        assert_eq!(admission.admitted, 3);
        let successor = Identity::new([100; 32], &device_key(&person(), 22), &device_id(22), None);
        let admission = admit_bytes(&mut hub, &carried_by(&successor, &genesis, &first)).await;
        assert_eq!(admission.admitted, 2);

        let storage = storage_of(&mut hub).await;
        assert!(
            storage
                .by_device
                .iter()
                .all(|(device, _)| *device != device_id(20)),
            "a forged certificate charges its junk to the device it names: {:?}",
            storage.by_device
        );
        assert!(
            storage
                .by_device
                .iter()
                .any(|(device, bytes)| *device == device_id(22) && *bytes > 0)
        );
        assert_eq!(
            storage.forked_writers,
            [crate::ForkedWriter {
                writer: forger.id(),
                device_id: None,
            }]
        );
    });
}

/// Two pending envelopes at one sequence of a writer the store holds no certificate for prove
/// nothing and raise no fork alert.
#[test]
fn pending_envelopes_raise_no_fork_alert() {
    block_on(async {
        let mut hub = anchor_with_admins(96).await;
        let (genesis, first, second) = hub_records(&mut hub).await;
        let stranger = DeviceKeyPair::from_seed(&[101; 32]).unwrap();
        let unknown = Identity::new([102; 32], &stranger, &device_id(20), None);
        let [_, carried] = carried_by(&unknown, &genesis, &first);
        let [_, twin] = carried_by(&unknown, &genesis, &second);
        let admission = admit_bytes(&mut hub, &[carried, twin]).await;
        assert_eq!(admission.admitted, 2);
        assert!(
            writer_rows(&mut hub, unknown.id())
                .await
                .iter()
                .all(|(_, verified)| *verified == 0)
        );

        let storage = storage_of(&mut hub).await;
        assert!(
            storage.forked_writers.is_empty(),
            "pending envelopes raise a fork alert: {:?}",
            storage.forked_writers
        );
    });
}

/// Two verified certificates of one writer sit at one sequence and stay a fork alert that names
/// the device whose enrolled key signed them.
#[test]
fn two_verified_certificates_at_one_sequence_stay_a_fork_alert() {
    block_on(async {
        let mut hub = anchor_with_admins(97).await;
        let (genesis, _, _) = hub_records(&mut hub).await;
        let device = device_key(&person(), 22);
        let successor = Identity::new([103; 32], &device, &device_id(22), None);
        let certificate = genesis_of(&genesis, &successor);
        let second = resealed_genesis(&certificate, &successor.key, &device);
        let admission = admit_bytes(&mut hub, &[certificate, second]).await;
        assert_eq!(admission.admitted, 2);

        let storage = storage_of(&mut hub).await;
        assert_eq!(
            storage.forked_writers,
            [crate::ForkedWriter {
                writer: successor.id(),
                device_id: Some(device_id(22)),
            }]
        );
    });
}

async fn totals_of(replica: &mut Replica) -> crate::AuthorizationTotals {
    replica
        .engine
        .authorization_totals(&mut replica.conn, &replica.ctx)
        .await
        .unwrap()
}

/// The totals the backstop and the apply trigger read agree with the totals of the full
/// breakdown, and grow by exactly the admitted envelopes, pending and forked ones included,
/// while the breakdown keeps its device and fork attribution.
#[test]
fn storage_totals_match_the_breakdown_through_pending_and_forked_records() {
    block_on(async {
        let mut hub = anchor_with_admins(104).await;
        let honest = totals_of(&mut hub).await;
        let storage = storage_of(&mut hub).await;
        assert_eq!(
            (honest.bytes, honest.envelopes),
            (storage.bytes, storage.envelopes)
        );
        assert!(storage.forked_writers.is_empty());

        let (genesis, first, second) = hub_records(&mut hub).await;
        let stranger = DeviceKeyPair::from_seed(&[105; 32]).unwrap();
        let unknown = Identity::new([106; 32], &stranger, &device_id(20), None);
        let [_, pending] = carried_by(&unknown, &genesis, &first);
        let [_, pending_twin] = carried_by(&unknown, &genesis, &second);
        let forger = Identity::new([107; 32], &stranger, &device_id(20), None);
        let [certificate, carried] = carried_by(&forger, &genesis, &first);
        let [_, twin] = carried_by(&forger, &genesis, &second);
        let added = [pending, pending_twin, certificate, carried, twin];
        let admission = admit_bytes(&mut hub, &added).await;
        assert_eq!(admission.admitted, added.len());

        let grown = totals_of(&mut hub).await;
        assert_eq!(
            grown,
            crate::AuthorizationTotals {
                bytes: honest.bytes + added.iter().map(|bytes| bytes.len() as u64).sum::<u64>(),
                envelopes: honest.envelopes + added.len() as u64,
            }
        );
        let storage = storage_of(&mut hub).await;
        assert_eq!(
            (grown.bytes, grown.envelopes),
            (storage.bytes, storage.envelopes)
        );
        assert!(
            storage
                .by_device
                .iter()
                .any(|(device, bytes)| device == ANCHOR_DEVICE_ID && *bytes > 0)
        );
        assert!(
            storage
                .by_device
                .iter()
                .all(|(device, _)| *device != device_id(20))
        );
        assert_eq!(
            storage.forked_writers,
            [crate::ForkedWriter {
                writer: forger.id(),
                device_id: None,
            }]
        );
    });
}

/// Whether `needle` occurs in `haystack`.
fn holds(haystack: &[u8], needle: &str) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle.as_bytes())
}

/// A member's writer forks with data operations, and its evidence is served through record pages
/// to a peer the vault never enrolled. Evidence carries only the signed parts of the forked
/// operations and the shared prefix: the stored rows and every served envelope hold no body and
/// no value text, while the fork still verifies and blocks both branches on every receiver.
#[test]
fn fork_evidence_is_stored_without_bodies() {
    block_on(async {
        let salt = 96;
        let secrets = ["PrefixSecret", "OriginalSecret", "CloneSecret"];
        let mut original = Replica::new(1, salt).await;
        edit(&mut original, &note("note-1", secrets[0], 0)).await;
        let mut clone = original.clone_device().await;
        edit(
            &mut original,
            &format!("UPDATE quick_notes SET title = '{}'", secrets[1]),
        )
        .await;
        edit(
            &mut clone,
            &format!("UPDATE quick_notes SET title = '{}'", secrets[2]),
        )
        .await;
        let ours = original.own_ops().await;
        let theirs = clone.own_ops().await;
        assert_eq!(ours[..2], theirs[..2]);
        assert!(holds(&ours[1], secrets[0]) && holds(&ours[2], secrets[1]));
        assert!(holds(&theirs[2], secrets[2]));
        let forked = Envelope::decode(&ours[2]).unwrap().seq;

        let mut member = Replica::new(2, salt).await;
        member.receive(&ours).await;
        member.apply_all().await.unwrap();
        assert_eq!(
            member.receive(&theirs[2..]).await,
            vec![StoreOutcome::Refused(StoreRefusal::Fork { seq: forked })]
        );
        let evidence = member.evidence().await;
        assert_eq!(evidence.len(), 1);
        let rows: Vec<Vec<u8>> =
            sqlx::query_scalar("SELECT envelope FROM sync_auth_envelopes WHERE role = 'evidence'")
                .fetch_all(&mut member.conn)
                .await
                .unwrap();
        assert_eq!(rows.len(), 3, "both branches and the shared prefix");
        let stored = rows
            .iter()
            .map(Vec::as_slice)
            .chain([evidence[0].first.as_slice(), evidence[0].second.as_slice()]);
        for bytes in stored {
            assert!(
                Envelope::decode(bytes).unwrap().body.is_empty(),
                "stored fork evidence keeps a body"
            );
            assert!(secrets.iter().all(|secret| !holds(bytes, secret)));
        }

        let (served, _) = all_pages(&mut member, PAGE_ENVELOPES).await;
        let served_evidence = served
            .iter()
            .filter(|envelope| envelope.role == RecordRole::Evidence)
            .count();
        assert_eq!(served_evidence, 3);
        for envelope in &served {
            assert!(
                secrets.iter().all(|secret| !holds(&envelope.bytes, secret)),
                "a record page serves value text as {:?}",
                envelope.role
            );
            if envelope.role == RecordRole::Evidence {
                assert!(Envelope::decode(&envelope.bytes).unwrap().body.is_empty());
            }
        }

        let mut stranger = Replica::new(9, salt).await;
        admit(&mut stranger, &served).await;
        assert!(
            storage_of(&mut stranger)
                .await
                .forked_writers
                .iter()
                .any(|fork| fork.writer == original.writer())
        );
        assert_eq!(
            store_set(&mut stranger)
                .await
                .iter()
                .filter(|(role, _, verified)| role == "evidence" && *verified == 1)
                .count(),
            3
        );

        let mut peer = Replica::new(3, salt).await;
        peer.receive(&ours[..2]).await;
        peer.apply_all().await.unwrap();
        assert_eq!(
            peer.take_evidence(&mut member).await,
            vec![EvidenceOutcome::Stored]
        );
        let revoked = vec![StoreOutcome::Refused(StoreRefusal::Revoked)];
        assert_eq!(peer.receive(&ours[2..]).await, revoked);
        assert_eq!(peer.receive(&theirs[2..]).await, revoked);
    });
}
