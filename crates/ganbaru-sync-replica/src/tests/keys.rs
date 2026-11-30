//! The installation's space keys: the device encryption key in each key store, publication of
//! its device key entry, the epoch keys opened from the log, and quarantined devices.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::{
    DEVICE_ID, NOW_MS, TestDirectory, VAULT_ID, acquire, anchor_keys, block_on, context,
    create_vault, device, test_wrapper,
};
use crate::authority::{
    self, DeviceKeyPublication, Enrollment, device_key_proposal, propose, recovery_key_entry,
};
use crate::keys::SpaceKeys;
use crate::outbox::Outbox;
use crate::writer::{
    FileKeyStore, MemoryKeyStore, SuccessorPlan, SyncKey, SyncKeyStore, create_writer,
};
use ganbaru_db::DatabasePoolRegistry;
use ganbaru_handoff::key_wrap::is_envelope;
use ganbaru_sync::Engine;
use ganbaru_sync_contracts::{
    DeviceKeyPair, DeviceKind, EncryptionKeyPair, ProposalRejection, RecoverySeed, SpaceId,
    VersionVector,
};

const PHONE_ID: &str = "device-phone";
const PHONE_SEED: u8 = 30;

fn phone() -> DeviceKeyPair {
    DeviceKeyPair::from_seed(&[PHONE_SEED; 32]).expect("phone seed")
}

fn phone_enrollment() -> Enrollment {
    Enrollment {
        device_id: PHONE_ID.to_string(),
        device_key: phone().public_key(),
        tls_fingerprint: [PHONE_SEED; 32],
        label: PHONE_ID.to_string(),
        device_kind: DeviceKind::Mobile,
    }
}

#[test]
fn the_device_encryption_key_is_created_once_and_kept_sealed_in_the_file_store() {
    let directory = TestDirectory::new("space-keys-file");
    let keys = FileKeyStore::new(directory.path().join("keys"), test_wrapper());
    let created = SpaceKeys::load(&keys, VAULT_ID).expect("create keys");
    let path = directory
        .path()
        .join("keys")
        .join(format!("device-encryption-key-{VAULT_ID}.key"));
    let stored = std::fs::read(&path).expect("stored encryption key");
    assert!(is_envelope(&stored), "the encryption key is stored wrapped");

    let secret = keys
        .read(VAULT_ID, SyncKey::DeviceEncryption)
        .expect("read")
        .expect("stored");
    assert!(
        !stored.windows(secret.len()).any(|window| window == secret),
        "the stored file never holds the plaintext key"
    );
    let reloaded = SpaceKeys::load(&keys, VAULT_ID).expect("reload keys");
    assert_eq!(reloaded.public_key(), created.public_key());
    assert!(!format!("{reloaded:?}").contains(&format!("{:?}", secret.as_slice())));

    let memory = MemoryKeyStore::default();
    let first = SpaceKeys::load(&memory, VAULT_ID).expect("memory keys");
    assert_eq!(
        SpaceKeys::load(&memory, VAULT_ID)
            .expect("memory keys again")
            .public_key(),
        first.public_key()
    );
    assert_ne!(first.public_key(), created.public_key());

    memory
        .write(VAULT_ID, SyncKey::DeviceEncryption, &[1; 16])
        .expect("write malformed");
    assert!(SpaceKeys::load(&memory, VAULT_ID).is_err());
}

#[test]
fn the_anchor_publishes_its_key_and_opens_each_epoch_it_seals() {
    block_on(async {
        let directory = TestDirectory::new("space-keys-anchor");
        let registry = DatabasePoolRegistry::default();
        let engine = Engine::vault();
        let files = directory.files();
        let store = MemoryKeyStore::default();
        let pool = create_vault(&registry, &directory.path().join("vault.sqlite")).await;
        let mut conn = acquire(&pool).await;
        let ctx = context(&mut conn).await;
        let mut writer = create_writer(
            &files,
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
        let mut outbox = Outbox::load(&files.outbox_path()).expect("load outbox");

        let published = authority::publish_device_key(
            &engine,
            &mut conn,
            &ctx,
            &mut writer.local(),
            keys.as_ref(),
            &mut outbox,
            NOW_MS,
        )
        .await
        .expect("publish");
        assert!(matches!(published, DeviceKeyPublication::Sequenced(_)));
        assert_eq!(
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
            .expect("publish again"),
            DeviceKeyPublication::Current
        );
        assert_eq!(
            keys.open_epochs(&engine, &mut conn, &ctx)
                .await
                .expect("open"),
            None,
            "no epoch before the first recovery key"
        );

        let charter = authority::charter_hash(&engine, &mut conn, &ctx)
            .await
            .expect("charter");
        let recovery = EncryptionKeyPair::generate().expect("recovery key");
        let entry = recovery_key_entry(recovery.public_key());
        let signed = propose(ctx.space, charter, &anchor_keys().admin, entry, NOW_MS + 1)
            .expect("sign recovery key");
        authority::sequence(
            &engine,
            &mut conn,
            &ctx,
            &mut writer.local(),
            &signed,
            NOW_MS + 1,
        )
        .await
        .expect("sequence")
        .expect("recovery key accepted");
        assert_eq!(
            keys.open_epochs(&engine, &mut conn, &ctx)
                .await
                .expect("open"),
            Some(1)
        );
        let first = keys.epoch_key(1).expect("epoch 1 key");

        authority::enroll(
            &engine,
            &mut conn,
            &ctx,
            &anchor_keys().admin,
            &mut writer.local(),
            phone_enrollment(),
            NOW_MS + 2,
        )
        .await
        .expect("enroll phone");
        authority::remove(
            &engine,
            &mut conn,
            &ctx,
            &anchor_keys().admin,
            &mut writer.local(),
            PHONE_ID,
            NOW_MS + 3,
        )
        .await
        .expect("remove phone");
        assert_eq!(
            keys.open_epochs(&engine, &mut conn, &ctx)
                .await
                .expect("open"),
            Some(2)
        );
        assert_eq!(keys.newest_epoch(), Some(2));
        assert_eq!(keys.epoch_key(1).expect("chained").bytes(), first.bytes());
        assert_ne!(keys.epoch_key(2).expect("epoch 2").bytes(), first.bytes());
        drop(conn);
        registry.close_all().await.expect("close pools");
    });
}

#[test]
fn the_anchor_refuses_the_device_key_of_a_quarantined_device() {
    block_on(async {
        let directory = TestDirectory::new("space-keys-quarantine");
        let registry = DatabasePoolRegistry::default();
        let engine = Engine::vault();
        let files = directory.files();
        let store = MemoryKeyStore::default();
        let pool = create_vault(&registry, &directory.path().join("vault.sqlite")).await;
        let mut conn = acquire(&pool).await;
        let ctx = context(&mut conn).await;
        let mut writer = create_writer(
            &files,
            &store,
            SuccessorPlan::default(),
            &device(),
            DEVICE_ID,
            NOW_MS,
        )
        .expect("create writer");
        authority::enroll(
            &engine,
            &mut conn,
            &ctx,
            &anchor_keys().admin,
            &mut writer.local(),
            phone_enrollment(),
            NOW_MS,
        )
        .await
        .expect("enroll phone");
        let charter = authority::charter_hash(&engine, &mut conn, &ctx)
            .await
            .expect("charter");
        let phone_keys = SpaceKeys::new(phone(), EncryptionKeyPair::generate().expect("key"));
        let proposal = device_key_proposal(ctx.space, charter, PHONE_ID, &phone_keys, NOW_MS)
            .expect("sign device key");

        let quarantined = BTreeSet::from([PHONE_ID.to_string()]);
        let refused = authority::sequence_covering(
            &engine,
            &mut conn,
            &ctx,
            &mut writer.local(),
            &proposal,
            &VersionVector::new(),
            &quarantined,
            NOW_MS + 1,
        )
        .await
        .expect("sequence");
        assert_eq!(refused, Err(ProposalRejection::DeviceQuarantined));

        authority::sequence_covering(
            &engine,
            &mut conn,
            &ctx,
            &mut writer.local(),
            &proposal,
            &VersionVector::new(),
            &BTreeSet::new(),
            NOW_MS + 1,
        )
        .await
        .expect("sequence")
        .expect("an unquarantined device publishes its key");
        drop(conn);
        registry.close_all().await.expect("close pools");
    });
}

/// The founding kit starts the key epochs once, after the anchor's own device key, and only a
/// kit whose admin key the charter names does. A desktop opens the current epoch without the
/// kit only once the log names its encryption key.
#[test]
fn the_founding_kit_starts_the_key_epochs_after_the_anchor_key() {
    block_on(async {
        let directory = TestDirectory::new("space-keys-founding-kit");
        let registry = DatabasePoolRegistry::default();
        let engine = Engine::vault();
        let files = directory.files();
        let store = MemoryKeyStore::default();
        let pool = create_vault(&registry, &directory.path().join("vault.sqlite")).await;
        let mut conn = acquire(&pool).await;
        let ctx = context(&mut conn).await;
        let mut writer = create_writer(
            &files,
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
        let mut outbox = Outbox::load(&files.outbox_path()).expect("load outbox");
        let admin = anchor_keys().admin;
        let kit = anchor_keys().recovery;
        macro_rules! start {
            ($kit:expr) => {
                authority::start_key_epochs(
                    &engine,
                    &mut conn,
                    &ctx,
                    &admin,
                    &mut writer.local(),
                    &$kit,
                    NOW_MS,
                )
                .await
                .expect("start key epochs")
            };
        }

        let view = engine
            .authorization(&mut conn, &ctx)
            .await
            .expect("read")
            .expect("charter");
        assert!(authority::opens_current_epoch(&view, DEVICE_ID, None));
        assert_eq!(
            start!(kit),
            Err(ProposalRejection::KeyUnavailable),
            "the anchor seals no key epoch before its own key is published"
        );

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
        .expect("publish");
        let other = RecoverySeed::from_bytes([0x77; 32])
            .public_keys()
            .expect("other kit");
        assert_eq!(
            start!(other),
            Ok(None),
            "a kit the charter does not name starts nothing"
        );
        assert!(start!(kit).expect("started").is_some());
        let view = engine
            .authorization(&mut conn, &ctx)
            .await
            .expect("read")
            .expect("charter");
        assert_eq!(view.key_epoch, 1);
        assert_eq!(view.recovery_encryption_key, Some(kit.encryption));
        assert_eq!(start!(kit), Ok(None), "the epochs start once");

        assert!(authority::opens_current_epoch(
            &view,
            DEVICE_ID,
            Some(keys.as_ref())
        ));
        assert!(!authority::opens_current_epoch(&view, DEVICE_ID, None));
        let unpublished = SpaceKeys::new(
            device(),
            EncryptionKeyPair::generate().expect("encryption key"),
        );
        assert!(
            !authority::opens_current_epoch(&view, DEVICE_ID, Some(&unpublished)),
            "an unpublished key opens no envelope"
        );
        drop(conn);
        registry.close_all().await.expect("close pools");
    });
}

/// A space of the vault other than its personal one.
fn shared_space() -> SpaceId {
    SpaceId::from_bytes([0x5a; 16])
}

#[test]
fn two_spaces_never_share_a_writer_or_admin_key() {
    let keys = MemoryKeyStore::default();
    let personal = SpaceId::personal(VAULT_ID);
    let shared = shared_space();
    assert!(
        keys.writer_key(VAULT_ID, &personal, 0)
            .expect("read")
            .is_none(),
        "a vault without a root secret derives nothing"
    );
    assert!(keys.admin_key(VAULT_ID, &personal).expect("read").is_none());

    let writer = |vault: &str, space: &SpaceId, index: u64| {
        keys.ensure_writer_key(vault, space, index)
            .expect("derive writer key")
            .public_key()
    };
    let admin = |vault: &str, space: &SpaceId| {
        keys.ensure_admin_key(vault, space)
            .expect("derive admin key")
            .public_key()
    };
    assert_ne!(writer(VAULT_ID, &personal, 0), writer(VAULT_ID, &shared, 0));
    assert_ne!(
        writer(VAULT_ID, &personal, 0),
        writer(VAULT_ID, &personal, 1)
    );
    assert_ne!(admin(VAULT_ID, &personal), admin(VAULT_ID, &shared));
    assert_ne!(
        writer(VAULT_ID, &personal, 0).as_bytes(),
        admin(VAULT_ID, &personal).as_bytes(),
        "the writer and admin labels separate the two keys of one space"
    );
    assert_ne!(
        writer(VAULT_ID, &shared, 0),
        writer("vault-other", &shared, 0),
        "each vault has its own root secret"
    );

    assert_eq!(writer(VAULT_ID, &shared, 7), writer(VAULT_ID, &shared, 7));
    assert_eq!(
        keys.writer_key(VAULT_ID, &shared, 7)
            .expect("read")
            .expect("derived")
            .public_key(),
        writer(VAULT_ID, &shared, 7),
        "reading derives the key the store created"
    );
    assert_eq!(
        keys.admin_key(VAULT_ID, &shared)
            .expect("read")
            .expect("derived")
            .public_key(),
        admin(VAULT_ID, &shared)
    );
}

/// Every regular file under `directory`, with its bytes.
fn files_under(directory: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    let mut pending = vec![directory.to_path_buf()];
    while let Some(next) = pending.pop() {
        for entry in std::fs::read_dir(&next).expect("read directory") {
            let path = entry.expect("directory entry").path();
            if path.is_dir() {
                pending.push(path);
            } else {
                let bytes = std::fs::read(&path).expect("read file");
                found.push((path, bytes));
            }
        }
    }
    found
}

#[test]
fn the_root_secret_never_leaves_the_key_store() {
    let directory = TestDirectory::new("device-root");
    let keys = FileKeyStore::new(directory.path().join("keys"), test_wrapper());
    let vault_files = directory.vault_files();
    let spaces = [SpaceId::personal(VAULT_ID), shared_space()];
    let mut writers = BTreeSet::new();
    for space in &spaces {
        let files = vault_files.space(space);
        let writer = create_writer(
            &files,
            &keys,
            SuccessorPlan::default(),
            &device(),
            DEVICE_ID,
            NOW_MS,
        )
        .expect("create writer");
        keys.ensure_admin_key(VAULT_ID, space).expect("admin key");
        assert!(files.record_path().starts_with(files.space_directory()));
        writers.insert(writer.id());
    }
    assert_eq!(writers.len(), spaces.len(), "each space has its own writer");

    let root = keys
        .read(VAULT_ID, SyncKey::DeviceRoot)
        .expect("read root")
        .expect("the first derived key created the root");
    let stored = files_under(&directory.path().join("keys"));
    let names: Vec<_> = stored
        .iter()
        .filter_map(|(path, _)| path.file_name()?.to_str())
        .collect();
    assert_eq!(
        names,
        [format!("device-root-{VAULT_ID}.key")],
        "derived writer and admin keys are never stored"
    );
    let synced = files_under(&vault_files.directory);
    assert_eq!(synced.len(), spaces.len(), "one writer record per space");
    for (path, bytes) in stored.iter().chain(&synced) {
        assert!(
            !bytes.windows(root.len()).any(|window| window == root),
            "{} holds the root secret in the clear",
            path.display()
        );
    }
    assert!(stored.iter().all(|(_, bytes)| is_envelope(bytes)));
}
