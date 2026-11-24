//! Person maintenance on the anchor: each discovery key a pass draws is fresh, and a grant
//! ends once its end date passes, exactly once.

use std::collections::BTreeSet;
use std::sync::Arc;

use super::{DEVICE_ID, NOW_MS, TestDirectory, acquire, block_on, context, create_vault, device};
use crate::authority::{self, RotatedDiscoveryKeys};
use crate::keys::SpaceKeys;
use crate::outbox::Outbox;
use crate::writer::{MemoryKeyStore, SuccessorPlan, create_writer};
use ganbaru_contacts::PersonKeyPair;
use ganbaru_db::DatabasePoolRegistry;
use ganbaru_sync::Engine;
use ganbaru_sync_contracts::{
    AccessLevel, AdminPublicKey, EncryptionKeyPair, Entry, PersonAdmit, Proposal,
    sign_device_proposal,
};

#[test]
fn rotated_discovery_keys_never_repeat_within_or_across_sources() {
    let mut first = RotatedDiscoveryKeys::generate().expect("first source");
    let mut second = RotatedDiscoveryKeys::generate().expect("second source");
    let mut seen = BTreeSet::new();
    for _ in 0..64 {
        assert!(seen.insert(first.next_key()));
        assert!(seen.insert(second.next_key()));
    }
}

#[test]
fn the_anchor_ends_a_grant_once_its_end_date_passes() {
    block_on(async {
        let directory = TestDirectory::new("people-maintenance");
        let registry = DatabasePoolRegistry::default();
        let engine = Engine::vault();
        let pool = create_vault(&registry, &directory.path().join("vault.sqlite")).await;
        let mut conn = acquire(&pool).await;
        let ctx = context(&mut conn).await;
        let store = MemoryKeyStore::default();
        let mut writer = create_writer(
            &directory.files(),
            &store,
            SuccessorPlan::default(),
            &device(),
            DEVICE_ID,
            NOW_MS,
        )
        .expect("create writer");
        let keys = Arc::new(SpaceKeys::new(
            device(),
            EncryptionKeyPair::generate().expect("encryption key"),
        ));
        writer.attach_keys(keys.clone());
        let mut outbox = Outbox::load(&directory.files().outbox_path()).expect("load outbox");
        authority::publish_device_key(
            &engine,
            &mut conn,
            &ctx,
            &mut writer.local(),
            keys.as_ref(),
            &mut outbox,
            NOW_MS,
        )
        .await
        .expect("publish the anchor's device key");
        let guest = PersonKeyPair::from_seed(&[0x6c; 32]).expect("guest seed");
        let ends = NOW_MS + 60_000;
        let owner = device();
        let proposal = sign_device_proposal(
            &Proposal {
                space: ctx.space,
                charter: authority::charter_hash(&engine, &mut conn, &ctx)
                    .await
                    .expect("charter hash"),
                author: AdminPublicKey::from_bytes(*owner.public_key().as_bytes()),
                created_at_ms: i64::try_from(NOW_MS).expect("clock"),
                entry: Entry::PersonAdmit(PersonAdmit {
                    person_key: guest.public_key(),
                    capabilities: AccessLevel::CanEdit.capabilities(),
                    expires_at_ms: Some(i64::try_from(ends).expect("end date")),
                }),
            },
            &owner,
        )
        .expect("sign admission");
        authority::sequence(
            &engine,
            &mut conn,
            &ctx,
            &mut writer.local(),
            &proposal,
            NOW_MS,
        )
        .await
        .expect("sequence admission")
        .expect("the anchor admits the guest");

        let maintain = async |conn: &mut sqlx::SqliteConnection,
                              writer: &mut crate::writer::ActiveWriter,
                              now_ms: u64| {
            authority::maintain_people(&engine, conn, &ctx, &mut writer.local(), now_ms)
                .await
                .expect("maintain people")
                .expect("the anchor maintains people")
        };
        let before = maintain(&mut conn, &mut writer, ends - 1).await;
        assert_eq!(before.revisions, Vec::<u64>::new());
        assert!(!before.more);
        let ended = maintain(&mut conn, &mut writer, ends).await;
        assert_eq!(ended.revisions.len(), 1, "{ended:?}");
        assert!(!ended.more);
        let again = maintain(&mut conn, &mut writer, ends + 1).await;
        assert_eq!(again.revisions, Vec::<u64>::new());
    });
}
