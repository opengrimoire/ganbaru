//! Checkpoint bootstrap: a guest device joins a shared space from one checkpoint and converges
//! with its source; only rows of the space arrive; a tampered, truncated, misaddressed, forged,
//! incomplete, colliding, or unauthorized checkpoint leaves the joiner unchanged; and a source
//! that compacted the space builds none.

use ganbaru_contacts::PersonKeyPair;
use ganbaru_sync_contracts::checkpoint::seal_checkpoint;
use ganbaru_sync_contracts::{
    AccessLevel, Change, ChangeAction, ChildSpace, Content, DeviceCertificate, DeviceKeyPair,
    DeviceKind, EncryptionKeyPair, Entry, Envelope, Field, GroupValue, RowKey, ScopeKind,
    ScopeRoot, SignedCharter, SpaceId, SpaceMembership, Value, VersionVector, sign_charter,
};

use super::authorization;
use super::bind::{MESSAGE, agent_message_sql};
use super::block_on;
use super::containment::{next_op, receive};
use super::people::{admit, device_named, guest, propose_in_child, proven_device, tls_identity_of};
use super::projects::{CREATED, PROJECT, project_sql, task_sql};
use super::replica::{ANCHOR_DEVICE_ID, Identity, Replica, anchor_device_key, device_key, person};
use super::seal_firewall::{NOTE_SQL, Shared, row_space, sealed_create};
use crate::checkpoint::{
    MAX_CHECKPOINT_OPERATIONS, MAX_STORE_ROUNDS, decode_operations, encode_payload,
};
use crate::manifest::vault::{chat, projects, quick_notes};
use crate::merge;
use crate::{
    CheckpointBuilder, CheckpointImport, CheckpointRefusal, CompactionReport, HistoryBoundary,
    JOIN_NONCE_LIFETIME_MS, JoinConfirmation, Joiner, SelectedHead, SpaceContext, StoreRefusal,
    SyncError,
};
use ganbaru_sync_contracts::checkpoint::CheckpointError;

mod budgets;
mod space_key;

const GUEST_VAULT: &str = "vault-guest";
const GUEST_LABEL: &str = "guest-desktop";
const EDITOR_LABEL: &str = "editor-desktop";
/// A creation time no replica wrote.
const FORGED: &str = "2027-02-02T00:00:00.000Z";

/// A founder's shared space of [`PROJECT`] with a project and tasks sealed in it and a note in
/// the founder's personal space, the guest it admits with `capabilities`, and the encryption
/// key the guest device's certificate names.
pub(super) struct Source {
    pub(super) founder: Replica,
    pub(super) shared: Shared,
    pub(super) guest: PersonKeyPair,
    encryption: EncryptionKeyPair,
}

/// The id of the guest's device.
pub(super) fn guest_device() -> String {
    device_named(GUEST_LABEL)
}

/// The id of the editor's device.
fn editor_device() -> String {
    device_named(EDITOR_LABEL)
}

/// Certifies the device of `holder` labeled `label` with key `index` and encryption key
/// `encryption`.
pub(super) fn certified(
    holder: &PersonKeyPair,
    label: &str,
    index: usize,
    encryption: &EncryptionKeyPair,
) -> Entry {
    let certificate = DeviceCertificate {
        person_key: holder.public_key(),
        device_id: device_named(label),
        device_key: device_key(holder, index).public_key(),
        tls_fingerprint: [0; 32],
        encryption_key: encryption.public_key(),
        device_kind: DeviceKind::Desktop,
        issued_at_ms: 1,
    };
    Entry::PersonDevice(proven_device(certificate, holder, &tls_identity_of(label)))
}

/// How the rows of a [`Source`] reach its shared space.
enum Rows {
    /// The root scope is recorded before the rows are written, so they seal into the space.
    InSpace,
    /// The rows are sealed into the founder's personal space first, then the second statement,
    /// and the space is bound over them through the parent's log.
    Bound(&'static str),
    /// The rows are sealed into the founder's personal space and bound, and the second
    /// statement runs after the bind, before the baseline seals.
    ChangedAfterBind(&'static str),
}

pub(super) async fn source(salt: u8, tasks: u32) -> Source {
    let mut sql = format!("{NOTE_SQL}{}", project_sql());
    for position in 1..=tasks {
        sql.push_str(&task_sql(&format!("task-{position}"), "Write", position));
    }
    source_with(salt, &sql, Rows::InSpace).await
}

/// Sequences and applies the child space entry that binds [`PROJECT`] into `shared`.
async fn bind_project(founder: &mut Replica, shared: &Shared) {
    founder
        .sequence(Entry::ChildSpace(ChildSpace {
            charter_digest: shared.charter,
            space: shared.ctx.space,
            root: ScopeRoot {
                kind: ScopeKind::Project,
                key: RowKey::new(PROJECT).unwrap(),
            },
            membership: SpaceMembership::Explicit,
        }))
        .await
        .unwrap()
        .unwrap();
    founder.apply_all().await.unwrap();
}

/// A [`Source`] whose founder writes `sql`, its rows reaching the space as `rows` says.
async fn source_with(salt: u8, sql: &str, rows: Rows) -> Source {
    let mut founder = Replica::anchor(0, u64::from(salt)).await;
    let mut shared = Shared::found(&mut founder, PROJECT, salt).await;
    match rows {
        Rows::InSpace => {
            shared.root(&mut founder, PROJECT, "active").await;
            founder.exec(sql).await;
            assert!(founder.seal().await.unwrap().invalid_rows.is_empty());
        }
        Rows::Bound(then) => {
            for sql in [sql, then] {
                founder.exec(sql).await;
                assert!(founder.seal().await.unwrap().invalid_rows.is_empty());
            }
            bind_project(&mut founder, &shared).await;
        }
        Rows::ChangedAfterBind(then) => {
            founder.exec(sql).await;
            assert!(founder.seal().await.unwrap().invalid_rows.is_empty());
            bind_project(&mut founder, &shared).await;
            founder.exec(then).await;
        }
    }
    assert!(shared.seal(&mut founder).await.invalid_rows.is_empty());
    admit_guest(founder, shared, salt).await
}

/// A [`Source`] of `founder` and its `shared` space that admits a guest device with edit access.
async fn admit_guest(mut founder: Replica, mut shared: Shared, salt: u8) -> Source {
    let holder = guest(salt);
    let encryption = EncryptionKeyPair::generate().unwrap();
    let owner = anchor_device_key(&person());
    let edit = AccessLevel::CanEdit.capabilities();
    propose_in_child(
        &mut founder,
        &mut shared,
        &owner,
        admit(&holder.public_key(), edit, None),
    )
    .await
    .unwrap();
    propose_in_child(
        &mut founder,
        &mut shared,
        &device_key(&holder, 0),
        certified(&holder, GUEST_LABEL, 0, &encryption),
    )
    .await
    .unwrap();
    Source {
        founder,
        shared,
        guest: holder,
        encryption,
    }
}

/// The builder `device_id` with `device_key`, which holds no space key.
pub(super) fn builder<'a>(
    device_id: &'a str,
    device_key: &'a DeviceKeyPair,
) -> CheckpointBuilder<'a> {
    CheckpointBuilder {
        device_id,
        device_key,
        space_key: None,
    }
}

impl Source {
    /// A checkpoint the anchor builds for the guest device.
    pub(super) async fn build(&mut self) -> Vec<u8> {
        self.founder
            .engine
            .build_checkpoint(
                &mut self.founder.conn,
                &self.shared.ctx,
                HistoryBoundary::Full,
                builder(ANCHOR_DEVICE_ID, &anchor_device_key(&person())),
                &self.encryption.public_key(),
            )
            .await
            .unwrap()
    }

    /// The charter and every operation of the space, as a checkpoint payload carries them.
    async fn parts(&mut self) -> (Vec<u8>, Vec<Vec<u8>>) {
        let space = self.shared.ctx.space;
        let charter: Vec<u8> =
            sqlx::query_scalar("SELECT charter FROM sync_spaces WHERE space_id = ?")
                .bind(space.as_bytes().as_slice())
                .fetch_one(&mut self.founder.conn)
                .await
                .unwrap();
        let personal = std::mem::replace(&mut self.founder.ctx, self.shared.ctx.clone());
        let ops = self.founder.ops_since(&VersionVector::new()).await;
        self.founder.ctx = personal;
        (charter, ops)
    }

    /// A checkpoint of `charter` and `ops` signed by `device` with `key`.
    fn forge(&self, charter: &[u8], ops: &[Vec<u8>], device: &str, key: &DeviceKeyPair) -> Vec<u8> {
        let payload = encode_payload(charter, None, ops).unwrap();
        self.sealed(&payload, device, key)
    }

    fn sealed(&self, payload: &[u8], device: &str, key: &DeviceKeyPair) -> Vec<u8> {
        seal_checkpoint(
            &self.shared.ctx.space,
            &self.encryption.public_key(),
            device,
            key,
            payload,
        )
        .unwrap()
    }

    /// The guest's fresh installation.
    pub(super) async fn joiner(&self, salt: u8) -> Replica {
        Replica::with_space(1, u64::from(salt), GUEST_VAULT, guest(salt)).await
    }
}

pub(super) async fn import(
    joiner: &mut Replica,
    bytes: &[u8],
    source: &Source,
    device: &str,
) -> Result<CheckpointImport, SyncError> {
    joiner
        .engine
        .import_checkpoint(
            &mut joiner.conn,
            bytes,
            &source.encryption,
            &source.shared.charter,
            Joiner {
                device_id: device,
                device_key: &device_key(&source.guest, 0).public_key(),
            },
            joiner.now_ms,
        )
        .await
}

/// Imports `bytes`, expects `refusal`, and checks the joiner's database did not change.
async fn refused(
    joiner: &mut Replica,
    bytes: &[u8],
    source: &Source,
    check: impl Fn(&CheckpointRefusal) -> bool,
) {
    let before = joiner.snapshot().await;
    match import(joiner, bytes, source, &guest_device()).await {
        Err(SyncError::Checkpoint(refusal)) => assert!(check(&refusal), "{refusal:?}"),
        other => panic!("expected a checkpoint refusal, got {other:?}"),
    }
    assert!(
        joiner.snapshot().await == before,
        "a refused import left state"
    );
}

/// Rows with sync state in `space`, as `(table, key)`.
async fn rows_in(replica: &mut Replica, space: SpaceId) -> Vec<(i64, String)> {
    sqlx::query_as(
        "SELECT table_id, row_key FROM sync_rows WHERE space_id = ? ORDER BY table_id, row_key",
    )
    .bind(space.as_bytes().as_slice())
    .fetch_all(&mut replica.conn)
    .await
    .unwrap()
}

#[test]
fn a_guest_joins_from_a_checkpoint_and_converges_with_its_source() {
    block_on(async {
        let mut source = source(0x51, 3).await;
        let bytes = source.build().await;
        let mut joiner = source.joiner(0x51).await;
        let space = source.shared.ctx.space;
        let imported = import(&mut joiner, &bytes, &source, &guest_device())
            .await
            .unwrap();
        assert_eq!(imported.ctx, source.shared.ctx);
        assert!(imported.child_spaces.is_empty());
        for table in ["projects", "project_tasks"] {
            assert!(
                imported.changes.tables.contains(table),
                "{:?}",
                imported.changes
            );
        }
        assert_eq!(
            rows_in(&mut joiner, space).await,
            rows_in(&mut source.founder, space).await
        );
        assert_eq!(
            joiner
                .count(&format!(
                    "SELECT count(*) FROM project_tasks WHERE project_id = '{PROJECT}'"
                ))
                .await,
            3
        );
        // Nothing of the founder's personal space arrives.
        let personal = source.founder.ctx.space;
        assert_eq!(joiner.count("SELECT count(*) FROM quick_notes").await, 0);
        assert!(rows_in(&mut joiner, personal).await.is_empty());
        let foreign: i64 =
            sqlx::query_scalar("SELECT count(*) FROM sync_ops WHERE space_id NOT IN (?, ?)")
                .bind(space.as_bytes().as_slice())
                .bind(joiner.ctx.space.as_bytes().as_slice())
                .fetch_one(&mut joiner.conn)
                .await
                .unwrap();
        assert_eq!(foreign, 0);
        joiner.check_invariants().await;

        // Both sides continue from the imported vector.
        let guest_key = device_key(&source.guest, 0);
        joiner.hold(
            imported.ctx.clone(),
            Identity::new([0x52; 32], &guest_key, &guest_device(), None),
        );
        joiner.enter(space);
        assert_eq!(joiner.applied_vector().await, imported.applied);
        joiner.exec(&task_sql("task-guest", "Review", 9)).await;
        // Until the anchor confirms the join, a seal keeps the capture.
        let gated = joiner.seal().await.unwrap();
        assert!(gated.joining, "{gated:?}");
        assert_eq!(gated.changes, 0, "{gated:?}");
        assert_eq!(joiner.count("SELECT count(*) FROM sync_capture").await, 1);
        confirm(&mut joiner, space).await;
        let sealed = joiner.seal().await.unwrap();
        assert!(
            !sealed.joining && sealed.invalid_rows.is_empty(),
            "{sealed:?}"
        );
        assert_eq!(sealed.changes, 1, "{sealed:?}");
        assert_eq!(joiner.count("SELECT count(*) FROM sync_capture").await, 0);
        let Shared { ctx, anchor, .. } = source.shared;
        source.founder.hold(ctx, anchor);
        source.founder.enter(space);
        source.founder.pull(&mut joiner).await;
        source
            .founder
            .exec(&task_sql("task-founder", "Ship", 10))
            .await;
        source.founder.seal().await.unwrap();
        joiner.pull(&mut source.founder).await;
        assert_eq!(
            joiner.applied_vector().await,
            source.founder.applied_vector().await
        );
        assert_eq!(
            rows_in(&mut joiner, space).await,
            rows_in(&mut source.founder, space).await
        );
        assert_eq!(
            row_space(&mut source.founder, projects::TASKS_TABLE, "task-guest").await,
            Some(space)
        );
    });
}

#[test]
fn an_imported_space_stays_joining_until_a_head_extending_the_import_confirms_it() {
    block_on(async {
        let mut source = source(0x5b, 1).await;
        let bytes = source.build().await;
        let mut joiner = source.joiner(0x5b).await;
        let space = source.shared.ctx.space;
        import(&mut joiner, &bytes, &source, &guest_device())
            .await
            .unwrap();
        let engine = crate::Engine::vault();
        let imported = engine
            .joining_head(&mut joiner.conn, space)
            .await
            .unwrap()
            .expect("the import leaves the space joining");
        assert_eq!(
            engine.selected_head(&mut joiner.conn, space).await.unwrap(),
            Some(imported)
        );
        let now = 5_000_000_000;
        let conn = &mut joiner.conn;
        assert_eq!(engine.join_nonce(conn, space, now).await.unwrap(), None);
        let nonce = engine.draw_join_nonce(conn, space, now).await.unwrap();
        assert!(nonce.is_some());
        let last = now + JOIN_NONCE_LIFETIME_MS - 1;
        for (at, expected) in [
            (now, nonce),
            (last, nonce),
            (last + 1, None),
            (now - 1, None),
        ] {
            assert_eq!(engine.join_nonce(conn, space, at).await.unwrap(), expected);
        }
        assert_eq!(
            engine.draw_join_nonce(conn, space, last).await.unwrap(),
            nonce
        );
        let rotated = engine.draw_join_nonce(conn, space, last + 1).await.unwrap();
        assert!(rotated.is_some() && rotated != nonce);
        crate::joining::record_joining(conn, space).await.unwrap();
        assert_eq!(
            engine.join_nonce(conn, space, last + 1).await.unwrap(),
            None
        );
        engine.draw_join_nonce(conn, space, now).await.unwrap();

        let unheld = SelectedHead {
            revision: imported.revision + 1,
            entry_hash: [0x77; 32],
        };
        let forged = SelectedHead {
            entry_hash: [0x78; 32],
            ..imported
        };
        let behind = SelectedHead {
            revision: imported.revision - 1,
            ..imported
        };
        for reported in [unheld, forged, behind] {
            assert_eq!(
                engine
                    .confirm_join(&mut joiner.conn, space, &reported)
                    .await
                    .unwrap(),
                JoinConfirmation::NotExtended,
                "{reported:?}"
            );
        }
        assert_eq!(
            engine.joining_head(&mut joiner.conn, space).await.unwrap(),
            Some(imported)
        );
        assert_eq!(
            engine
                .confirm_join(&mut joiner.conn, space, &imported)
                .await
                .unwrap(),
            JoinConfirmation::Confirmed
        );
        assert_eq!(
            engine.joining_head(&mut joiner.conn, space).await.unwrap(),
            None
        );
        assert_eq!(
            engine
                .confirm_join(&mut joiner.conn, space, &imported)
                .await
                .unwrap(),
            JoinConfirmation::NotJoining
        );
        let conn = &mut joiner.conn;
        assert_eq!(engine.join_nonce(conn, space, now).await.unwrap(), None);
        assert_eq!(
            engine.draw_join_nonce(conn, space, now).await.unwrap(),
            None
        );
        // The founder's own space never joins.
        assert_eq!(
            source
                .founder
                .engine
                .joining_head(&mut source.founder.conn, space)
                .await
                .unwrap(),
            None
        );
    });
}

/// Checkpoints of several sizes carry exactly the rows of the space, never one of another.
#[test]
fn every_imported_row_belongs_to_the_space() {
    block_on(async {
        for (salt, tasks) in [(0x61, 0), (0x62, 1), (0x63, 17)] {
            let mut source = source(salt, tasks).await;
            let bytes = source.build().await;
            let mut joiner = source.joiner(salt).await;
            let space = source.shared.ctx.space;
            import(&mut joiner, &bytes, &source, &guest_device())
                .await
                .unwrap();
            let homes: Vec<Vec<u8>> = sqlx::query_scalar("SELECT DISTINCT space_id FROM sync_rows")
                .fetch_all(&mut joiner.conn)
                .await
                .unwrap();
            assert!(
                homes.iter().all(|home| home.as_slice() == space.as_bytes()),
                "{salt}"
            );
            assert_eq!(
                rows_in(&mut joiner, space).await,
                rows_in(&mut source.founder, space).await,
                "{salt}"
            );
        }
    });
}

#[test]
fn a_tampered_truncated_or_misaddressed_checkpoint_changes_nothing() {
    block_on(async {
        let mut source = source(0x71, 2).await;
        let bytes = source.build().await;
        let mut joiner = source.joiner(0x71).await;
        let mut tampered = bytes.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 1;
        refused(&mut joiner, &tampered, &source, |refusal| {
            *refusal == CheckpointRefusal::Protection(CheckpointError::Authentication)
        })
        .await;
        refused(&mut joiner, &bytes[..bytes.len() - 1], &source, |refusal| {
            matches!(refusal, CheckpointRefusal::Protection(_))
        })
        .await;

        // Another invitation's charter digest.
        let before = joiner.snapshot().await;
        let error = joiner
            .engine
            .import_checkpoint(
                &mut joiner.conn,
                &bytes,
                &source.encryption,
                &[0x5a; 32],
                Joiner {
                    device_id: &guest_device(),
                    device_key: &device_key(&source.guest, 0).public_key(),
                },
                joiner.now_ms,
            )
            .await
            .unwrap_err();
        assert!(matches!(
            error,
            SyncError::Checkpoint(CheckpointRefusal::Charter)
        ));
        assert!(joiner.snapshot().await == before);

        // Another device's encryption key.
        let error = joiner
            .engine
            .import_checkpoint(
                &mut joiner.conn,
                &bytes,
                &EncryptionKeyPair::generate().unwrap(),
                &source.shared.charter,
                Joiner {
                    device_id: &guest_device(),
                    device_key: &device_key(&source.guest, 0).public_key(),
                },
                joiner.now_ms,
            )
            .await
            .unwrap_err();
        assert!(matches!(
            error,
            SyncError::Checkpoint(CheckpointRefusal::Protection(CheckpointError::Key))
        ));
        assert!(joiner.snapshot().await == before);

        // The real checkpoint still imports, and only once.
        import(&mut joiner, &bytes, &source, &guest_device())
            .await
            .unwrap();
        refused(&mut joiner, &bytes, &source, |refusal| {
            *refusal == CheckpointRefusal::Exists
        })
        .await;
    });
}

#[test]
fn malformed_payload_counts_and_lengths_are_refused_before_reading() {
    block_on(async {
        let mut source = source(0x72, 1).await;
        let (charter, ops) = source.parts().await;
        let anchor = anchor_device_key(&person());
        let mut joiner = source.joiner(0x72).await;
        let valid = encode_payload(&charter, None, &ops).unwrap();
        let key_at = 4 + charter.len();
        let count_at = key_at + 4;
        let mut forged = Vec::new();
        // A space key length past the end, and one that is not a key's.
        for length in [u32::MAX, 4, 101] {
            let mut key_long = valid.clone();
            key_long[key_at..count_at].copy_from_slice(&length.to_be_bytes());
            forged.push(key_long);
        }
        // A count no remaining bytes can hold.
        let mut huge = valid.clone();
        huge[count_at..count_at + 4].copy_from_slice(&u32::MAX.to_be_bytes());
        forged.push(huge);
        // A charter length past the end.
        let mut charter_long = valid.clone();
        charter_long[..4].copy_from_slice(&u32::MAX.to_be_bytes());
        forged.push(charter_long);
        // An empty operation and an operation length past the end.
        for length in [0u32, u32::MAX] {
            let mut op_long = valid.clone();
            op_long[count_at + 4..count_at + 8].copy_from_slice(&length.to_be_bytes());
            forged.push(op_long);
        }
        // A trailing byte, and a payload cut inside its last operation.
        let mut trailing = valid.clone();
        trailing.push(0);
        forged.push(trailing);
        forged.push(valid[..valid.len() - 1].to_vec());
        for payload in forged {
            let bytes = source.sealed(&payload, ANCHOR_DEVICE_ID, &anchor);
            refused(&mut joiner, &bytes, &source, |refusal| {
                *refusal == CheckpointRefusal::Malformed
            })
            .await;
        }
        // The charter is checked before any operation is read.
        let mut other_charter = valid.clone();
        other_charter[4] ^= 1;
        other_charter[count_at..count_at + 4].copy_from_slice(&u32::MAX.to_be_bytes());
        let bytes = source.sealed(&other_charter, ANCHOR_DEVICE_ID, &anchor);
        refused(&mut joiner, &bytes, &source, |refusal| {
            *refusal == CheckpointRefusal::Charter
        })
        .await;
    });
}

#[test]
fn a_charter_whose_anchor_id_does_not_derive_from_its_certificate_is_refused() {
    block_on(async {
        let mut source = source(0x73, 1).await;
        let (charter, _) = source.parts().await;
        let mut joiner = source.joiner(0x73).await;
        let anchor = anchor_device_key(&person());
        // The operation count is malformed, and the charter is checked before it, so a charter
        // the import accepts is refused as malformed.
        for (anchor_id, expected) in [
            (ANCHOR_DEVICE_ID.to_owned(), CheckpointRefusal::Malformed),
            (guest_device(), CheckpointRefusal::Charter),
        ] {
            let mut founded = SignedCharter::decode(&charter).unwrap().charter;
            founded.anchor_device_id = anchor_id.clone();
            founded.space = founded.shared_space_id().unwrap();
            let signed = sign_charter(&founded, &person()).unwrap();
            let bytes = signed.encode();
            let mut payload = encode_payload(&bytes, None, &[]).unwrap();
            let count_at = 4 + bytes.len() + 4;
            payload[count_at..count_at + 4].copy_from_slice(&u32::MAX.to_be_bytes());
            source.shared.ctx.space = founded.space;
            source.shared.charter = signed.hash();
            let checkpoint = source.sealed(&payload, &anchor_id, &anchor);
            refused(&mut joiner, &checkpoint, &source, |refusal| {
                *refusal == expected
            })
            .await;
        }
    });
}

/// One-byte operations past [`MAX_CHECKPOINT_OPERATIONS`] are refused whatever bytes remain.
#[test]
fn the_operation_count_is_capped() {
    let part = |count: usize| {
        let mut bytes = u32::try_from(count).unwrap().to_be_bytes().to_vec();
        for _ in 0..count {
            bytes.extend_from_slice(&1u32.to_be_bytes());
            bytes.push(0);
        }
        bytes
    };
    assert_eq!(
        decode_operations(&part(MAX_CHECKPOINT_OPERATIONS)).map(|ops| ops.len()),
        Some(MAX_CHECKPOINT_OPERATIONS)
    );
    assert!(decode_operations(&part(MAX_CHECKPOINT_OPERATIONS + 1)).is_none());
}

#[test]
fn a_forged_or_missing_operation_fails_the_whole_import() {
    block_on(async {
        let mut source = source(0x73, 2).await;
        let (charter, ops) = source.parts().await;
        let anchor = anchor_device_key(&person());
        let mut joiner = source.joiner(0x73).await;
        let last = ops.len() - 1;
        for index in [0, ops.len() / 2, last] {
            let mut forged = ops.clone();
            let byte = forged[index].len() - 1;
            forged[index][byte] ^= 1;
            let bytes = source.forge(&charter, &forged, ANCHOR_DEVICE_ID, &anchor);
            refused(&mut joiner, &bytes, &source, |refusal| {
                matches!(refusal, CheckpointRefusal::Store(_))
            })
            .await;
        }
        // An operation left out of a writer's chain: the next one never stores.
        let mut gapped = ops.clone();
        gapped.remove(1);
        let bytes = source.forge(&charter, &gapped, ANCHOR_DEVICE_ID, &anchor);
        refused(&mut joiner, &bytes, &source, |refusal| {
            matches!(
                refusal,
                CheckpointRefusal::Store(StoreRefusal::Gap { .. } | StoreRefusal::Unenrolled)
            )
        })
        .await;
        // Another space's operation.
        let personal = source.founder.ops_since(&VersionVector::new()).await;
        let mut mixed = ops.clone();
        mixed.push(personal[0].clone());
        let bytes = source.forge(&charter, &mixed, ANCHOR_DEVICE_ID, &anchor);
        refused(&mut joiner, &bytes, &source, |refusal| {
            matches!(refusal, CheckpointRefusal::Store(StoreRefusal::WrongSpace))
        })
        .await;
        // Every operation twice.
        let mut doubled = ops.clone();
        doubled.extend(ops.iter().cloned());
        let bytes = source.forge(&charter, &doubled, ANCHOR_DEVICE_ID, &anchor);
        refused(&mut joiner, &bytes, &source, |refusal| {
            *refusal == CheckpointRefusal::Malformed
        })
        .await;
    });
}

/// Import sorts operations into chains, so a payload ordered against them imports without a
/// store round per operation.
#[test]
fn a_payload_ordered_against_its_chains_imports_in_chain_order() {
    block_on(async {
        let mut source = source(0x77, 0).await;
        for position in 1..=u32::try_from(MAX_STORE_ROUNDS).unwrap() + 1 {
            source
                .founder
                .exec(&task_sql(&format!("task-{position}"), "Write", position))
                .await;
            let sealed = source.shared.seal(&mut source.founder).await;
            assert!(sealed.invalid_rows.is_empty(), "{sealed:?}");
        }
        let (charter, mut ops) = source.parts().await;
        assert!(ops.len() > MAX_STORE_ROUNDS);
        ops.reverse();
        let anchor = anchor_device_key(&person());
        let bytes = source.forge(&charter, &ops, ANCHOR_DEVICE_ID, &anchor);
        let mut joiner = source.joiner(0x77).await;
        import(&mut joiner, &bytes, &source, &guest_device())
            .await
            .unwrap();
        let space = source.shared.ctx.space;
        assert_eq!(
            rows_in(&mut joiner, space).await,
            rows_in(&mut source.founder, space).await
        );
    });
}

/// A charter rooted at a row the joiner already holds never makes it a scope root, whether the
/// row is local only or sealed into the joiner's personal space, and a payload that leaves the
/// root's creation out does not get around it.
#[test]
fn a_root_the_joiner_already_holds_aborts_the_import() {
    block_on(async {
        let mut source = source_with(0x78, NOTE_SQL, Rows::InSpace).await;
        assert_eq!(
            row_space(&mut source.founder, projects::PROJECTS_TABLE, PROJECT).await,
            None,
            "the payload leaves the root out"
        );
        let bytes = source.build().await;
        for sealed in [false, true] {
            let mut joiner = source.joiner(0x78).await;
            joiner.exec(&project_sql()).await;
            if sealed {
                assert!(joiner.seal().await.unwrap().invalid_rows.is_empty());
            }
            refused(&mut joiner, &bytes, &source, |refusal| {
                *refusal
                    == CheckpointRefusal::KeyCollision {
                        table: projects::PROJECTS_TABLE,
                        key: PROJECT.to_owned(),
                    }
            })
            .await;
        }
        // A joiner without the row imports the same checkpoint.
        let mut joiner = source.joiner(0x78).await;
        import(&mut joiner, &bytes, &source, &guest_device())
            .await
            .unwrap();
    });
}

/// Confirms the join of `space` at the head its import recorded.
pub(super) async fn confirm(joiner: &mut Replica, space: SpaceId) {
    let head = joiner
        .engine
        .joining_head(&mut joiner.conn, space)
        .await
        .unwrap()
        .expect("the import leaves the space joining");
    assert_eq!(
        joiner
            .engine
            .confirm_join(&mut joiner.conn, space, &head)
            .await
            .unwrap(),
        JoinConfirmation::Confirmed
    );
}

/// Live rows with sync state in `space`, as `(table, key)`.
async fn live_rows_in(replica: &mut Replica, space: SpaceId) -> Vec<(i64, String)> {
    sqlx::query_as(
        "SELECT table_id, row_key FROM sync_rows WHERE space_id = ? AND state = 'live'
         ORDER BY table_id, row_key",
    )
    .bind(space.as_bytes().as_slice())
    .fetch_all(&mut replica.conn)
    .await
    .unwrap()
}

/// The register versions and the creations by writers of `space` of its rows, as
/// `(table, key, group, writer, hash)` with group 0 for a creation.
pub(super) async fn merge_state_in(
    replica: &mut Replica,
    space: SpaceId,
) -> Vec<(i64, String, i64, Vec<u8>, Vec<u8>)> {
    sqlx::query_as(
        "SELECT v.table_id, v.row_key, v.group_id, v.writer_id, v.value_hash
         FROM sync_register_versions v JOIN sync_rows r USING (table_id, row_key)
         WHERE r.space_id = ?1
         UNION ALL
         SELECT c.table_id, c.row_key, 0, c.writer_id, X''
         FROM sync_row_creations c JOIN sync_rows r USING (table_id, row_key)
         WHERE r.space_id = ?1
            AND c.writer_id IN (SELECT writer_id FROM sync_writers WHERE space_id = ?1)
         ORDER BY 1, 2, 3, 4",
    )
    .bind(space.as_bytes().as_slice())
    .fetch_all(&mut replica.conn)
    .await
    .unwrap()
}

/// Builds a checkpoint of the founder's `shared` space for an arbitrary recipient.
pub(super) async fn try_build(
    founder: &mut Replica,
    shared: &Shared,
) -> Result<Vec<u8>, SyncError> {
    let recipient = EncryptionKeyPair::generate().unwrap();
    founder
        .engine
        .build_checkpoint(
            &mut founder.conn,
            &shared.ctx,
            HistoryBoundary::Full,
            builder(ANCHOR_DEVICE_ID, &anchor_device_key(&person())),
            &recipient.public_key(),
        )
        .await
}

/// A space bound over rows that already lived in its parent's log restates them in its own
/// log: a joiner that never held the parent's log imports every live row with the founder's
/// versions and creator, never a row deleted before the bind, and edits them as the founder's
/// own rows.
#[test]
fn a_space_bound_over_existing_rows_carries_them_to_a_joiner_without_the_parent_log() {
    block_on(async {
        let sql = format!(
            "{NOTE_SQL}{}{}{}",
            project_sql(),
            task_sql("task-1", "Write", 1),
            task_sql("task-2", "Drop", 2)
        );
        let deleted = "DELETE FROM project_tasks WHERE id = 'task-2';";
        let mut source = source_with(0x79, &sql, Rows::Bound(deleted)).await;
        let space = source.shared.ctx.space;
        for task in ["task-1", "task-2"] {
            assert_eq!(
                row_space(&mut source.founder, projects::TASKS_TABLE, task).await,
                Some(space)
            );
        }
        let bytes = source.build().await;
        let mut joiner = source.joiner(0x79).await;
        let imported = import(&mut joiner, &bytes, &source, &guest_device())
            .await
            .unwrap();
        assert_eq!(
            rows_in(&mut joiner, space).await,
            live_rows_in(&mut source.founder, space).await
        );
        assert!(
            live_rows_in(&mut source.founder, space).await.len()
                < rows_in(&mut source.founder, space).await.len(),
            "the deleted task moved tombstoned"
        );
        assert_eq!(
            merge_state_in(&mut joiner, space).await,
            merge_state_in(&mut source.founder, space)
                .await
                .into_iter()
                .filter(|(_, key, ..)| key != "task-2")
                .collect::<Vec<_>>()
        );
        assert_eq!(
            joiner.count("SELECT count(*) FROM project_tasks").await,
            1,
            "only the live task arrives"
        );
        assert_eq!(
            joiner
                .count(&format!(
                    "SELECT count(*) FROM projects WHERE id = '{PROJECT}'"
                ))
                .await,
            1
        );
        joiner.check_invariants().await;

        // The guest edits a restated task and the founder applies it.
        joiner.hold(
            imported.ctx.clone(),
            Identity::new(
                [0x7a; 32],
                &device_key(&source.guest, 0),
                &guest_device(),
                None,
            ),
        );
        joiner.enter(space);
        confirm(&mut joiner, space).await;
        joiner
            .exec("UPDATE project_tasks SET title = 'Reviewed' WHERE id = 'task-1'")
            .await;
        let edited = joiner.seal().await.unwrap();
        assert_eq!(edited.changes, 1, "{edited:?}");
        let Shared { ctx, anchor, .. } = source.shared;
        source.founder.hold(ctx, anchor);
        source.founder.enter(space);
        source.founder.pull(&mut joiner).await;
        assert_eq!(
            source
                .founder
                .scalar_text("SELECT title FROM project_tasks WHERE id = 'task-1'")
                .await
                .as_deref(),
            Some("Reviewed")
        );
        assert_eq!(
            merge_state_in(&mut joiner, space).await,
            merge_state_in(&mut source.founder, space)
                .await
                .into_iter()
                .filter(|(_, key, ..)| key != "task-2")
                .collect::<Vec<_>>()
        );
    });
}

/// Until the baseline seals, the bound rows hold versions only the parent's log carries and
/// the space builds no checkpoint; the first seal of the space restates them.
#[test]
fn a_bound_space_builds_no_checkpoint_until_its_baseline_seals() {
    block_on(async {
        let mut founder = Replica::anchor(0, 0x7b).await;
        let mut shared = Shared::found(&mut founder, PROJECT, 0x7b).await;
        founder
            .exec(&format!(
                "{}{}",
                project_sql(),
                task_sql("task-1", "Write", 1)
            ))
            .await;
        founder.seal().await.unwrap();
        bind_project(&mut founder, &shared).await;
        match try_build(&mut founder, &shared).await {
            Err(SyncError::Checkpoint(CheckpointRefusal::ForeignVersions { table, key })) => {
                assert_eq!((table, key.as_str()), (projects::PROJECTS_TABLE, PROJECT));
            }
            other => panic!("expected a foreign versions refusal, got {other:?}"),
        }
        let space = shared.ctx.space;
        let report = shared.seal(&mut founder).await;
        assert!(report.invalid_rows.is_empty(), "{report:?}");
        assert_eq!(
            report.changes,
            live_rows_in(&mut founder, space).await.len()
        );
        try_build(&mut founder, &shared).await.unwrap();
        // The baseline restates each row once.
        assert_eq!(shared.seal(&mut founder).await.changes, 0);
    });
}

/// A bound project larger than one seal transaction is restated over several seals, each
/// within the seal budget, and checkpoints whole.
#[test]
fn a_large_bound_project_is_restated_over_several_seals() {
    block_on(async {
        let mut founder = Replica::anchor(0, 0x7c).await;
        let mut shared = Shared::found(&mut founder, PROJECT, 0x7c).await;
        let mut sql = project_sql();
        for position in 1..=crate::MAX_CHANGES_PER_SEAL as u32 {
            sql.push_str(&task_sql(&format!("task-{position}"), "Write", position));
        }
        founder.exec(&sql).await;
        while founder.seal().await.unwrap().more {}
        bind_project(&mut founder, &shared).await;
        let space = shared.ctx.space;
        let mut seals = 0;
        let mut changes = 0;
        loop {
            let report = shared.seal(&mut founder).await;
            assert!(report.invalid_rows.is_empty(), "{report:?}");
            assert!(report.changes <= crate::MAX_CHANGES_PER_SEAL);
            seals += 1;
            changes += report.changes;
            if !report.more {
                break;
            }
        }
        assert!(seals > 1, "the baseline took one seal");
        assert_eq!(changes, live_rows_in(&mut founder, space).await.len());
        try_build(&mut founder, &shared).await.unwrap();
    });
}

#[test]
fn an_out_of_scope_operation_is_held_and_never_materialized() {
    block_on(async {
        let mut source = source(0x74, 1).await;
        let personal = source.founder.ctx.clone();
        let note = sealed_create(
            &mut source.founder,
            &personal,
            quick_notes::NOTES_TABLE,
            "note-1",
        )
        .await;
        let ctx = source.shared.ctx.clone();
        let escaping = next_op(
            &mut source.founder,
            &ctx,
            &source.shared.anchor,
            vec![note],
            Vec::new(),
        )
        .await;
        let (charter, mut ops) = source.parts().await;
        ops.push(escaping);
        let anchor = anchor_device_key(&person());
        let bytes = source.forge(&charter, &ops, ANCHOR_DEVICE_ID, &anchor);
        let mut joiner = source.joiner(0x74).await;
        import(&mut joiner, &bytes, &source, &guest_device())
            .await
            .unwrap();
        assert_eq!(joiner.count("SELECT count(*) FROM quick_notes").await, 0);
        assert_eq!(
            row_space(&mut joiner, quick_notes::NOTES_TABLE, "note-1").await,
            None
        );
        assert_eq!(
            joiner
                .count("SELECT count(*) FROM sync_ops WHERE state = 'held'")
                .await,
            1
        );
    });
}

#[test]
fn a_key_the_joiner_already_holds_aborts_the_import() {
    block_on(async {
        let mut source = source(0x75, 1).await;
        let bytes = source.build().await;
        // A sealed row of the joiner's own space, and an unsealed domain row.
        let mut sealed = source.joiner(0x75).await;
        sealed.exec(&project_sql()).await;
        sealed.seal().await.unwrap();
        refused(&mut sealed, &bytes, &source, |refusal| {
            matches!(refusal, CheckpointRefusal::KeyCollision { .. })
        })
        .await;
        let mut unsealed = source.joiner(0x75).await;
        unsealed.exec(&project_sql()).await;
        refused(&mut unsealed, &bytes, &source, |refusal| {
            matches!(refusal, CheckpointRefusal::KeyCollision { .. })
        })
        .await;
    });
}

#[test]
fn only_a_member_manager_builds_and_only_the_admitted_device_imports() {
    block_on(async {
        let mut source = source(0x76, 1).await;
        let owner = anchor_device_key(&person());
        // An editor of the space, who may not manage members.
        let editor = guest(0x77);
        let encryption = EncryptionKeyPair::generate().unwrap();
        propose_in_child(
            &mut source.founder,
            &mut source.shared,
            &owner,
            admit(
                &editor.public_key(),
                AccessLevel::CanEdit.capabilities(),
                None,
            ),
        )
        .await
        .unwrap();
        propose_in_child(
            &mut source.founder,
            &mut source.shared,
            &device_key(&editor, 0),
            certified(&editor, EDITOR_LABEL, 0, &encryption),
        )
        .await
        .unwrap();
        let editor_key = device_key(&editor, 0);
        let error = source
            .founder
            .engine
            .build_checkpoint(
                &mut source.founder.conn,
                &source.shared.ctx,
                HistoryBoundary::Full,
                builder(&editor_device(), &editor_key),
                &source.encryption.public_key(),
            )
            .await
            .unwrap_err();
        assert!(matches!(
            error,
            SyncError::Checkpoint(CheckpointRefusal::Builder)
        ));
        let (charter, ops) = source.parts().await;
        let mut joiner = source.joiner(0x76).await;
        // The editor signs, an unknown device signs, or the anchor's id carries another key.
        for (device, key) in [
            (editor_device().as_str(), editor_key),
            (
                "device-unknown",
                DeviceKeyPair::from_seed(&[0x78; 32]).unwrap(),
            ),
            (
                ANCHOR_DEVICE_ID,
                DeviceKeyPair::from_seed(&[0x79; 32]).unwrap(),
            ),
        ] {
            let bytes = source.forge(&charter, &ops, device, &key);
            refused(&mut joiner, &bytes, &source, |refusal| {
                *refusal == CheckpointRefusal::Builder
            })
            .await;
        }
        // The anchor's checkpoint for a device the log does not enroll.
        let bytes = source.build().await;
        let before = joiner.snapshot().await;
        let error = import(&mut joiner, &bytes, &source, "guest-phone")
            .await
            .unwrap_err();
        assert!(matches!(
            error,
            SyncError::Checkpoint(CheckpointRefusal::NotAdmitted)
        ));
        assert!(joiner.snapshot().await == before);
        // The owner's member device builds too, since the owner manages members.
        source
            .founder
            .engine
            .build_checkpoint(
                &mut source.founder.conn,
                &source.shared.ctx,
                HistoryBoundary::Full,
                builder(&super::replica::device_id(0), &device_key(&person(), 0)),
                &source.encryption.public_key(),
            )
            .await
            .unwrap();
    });
}

#[test]
fn a_shared_space_is_never_compacted_and_still_builds_a_checkpoint() {
    block_on(async {
        let mut source = source(0x7e, 2).await;
        let before = source.parts().await;
        let personal = std::mem::replace(&mut source.founder.ctx, source.shared.ctx.clone());
        let applied = source.founder.applied_vector().await;
        let report = source.founder.compact(&applied, 64).await.unwrap();
        source.founder.ctx = personal;
        assert_eq!(report, CompactionReport::default());
        assert!(source.parts().await == before);
        assert!(!source.build().await.is_empty());
    });
}

#[test]
fn a_source_that_lost_an_operation_body_builds_no_checkpoint() {
    block_on(async {
        let mut source = source(0x7a, 2).await;
        let space = source.shared.ctx.space;
        for statement in [
            "UPDATE sync_ops SET envelope = x'' WHERE space_id = ?1 AND seq = 2",
            "UPDATE sync_writers SET compacted_seq = 2 WHERE space_id = ?1",
        ] {
            sqlx::query(statement)
                .bind(space.as_bytes().as_slice())
                .execute(&mut source.founder.conn)
                .await
                .unwrap();
        }
        let error = source
            .founder
            .engine
            .build_checkpoint(
                &mut source.founder.conn,
                &source.shared.ctx,
                HistoryBoundary::Full,
                builder(ANCHOR_DEVICE_ID, &anchor_device_key(&person())),
                &source.encryption.public_key(),
            )
            .await
            .unwrap_err();
        assert!(matches!(error, SyncError::Compacted { .. }), "{error:?}");
    });
}

#[test]
fn a_failpoint_partway_through_an_import_leaves_nothing_and_a_retry_imports() {
    block_on(async {
        let mut source = source(0x7c, 2).await;
        let bytes = source.build().await;
        let mut joiner = source.joiner(0x7c).await;
        let before = joiner.snapshot().await;
        crate::error::failpoints::arm("apply.before_commit");
        let result = import(&mut joiner, &bytes, &source, &guest_device()).await;
        crate::error::failpoints::clear();
        match result {
            Err(SyncError::Failpoint(hit)) => assert_eq!(hit, "apply.before_commit"),
            other => panic!("the import did not reach the failpoint: {other:?}"),
        }
        assert!(
            joiner.snapshot().await == before,
            "an interrupted import left state"
        );
        joiner.check_invariants().await;
        import(&mut joiner, &bytes, &source, &guest_device())
            .await
            .unwrap();
    });
}

#[test]
fn the_recipient_comes_from_the_log_and_a_departing_device_neither_gets_one_nor_imports() {
    block_on(async {
        let mut source = source(0x7d, 1).await;
        let recipient = source
            .founder
            .engine
            .checkpoint_recipient(
                &mut source.founder.conn,
                &source.shared.ctx,
                &guest_device(),
            )
            .await
            .unwrap();
        assert_eq!(recipient, Some(source.encryption.public_key()));
        let unknown = source
            .founder
            .engine
            .checkpoint_recipient(&mut source.founder.conn, &source.shared.ctx, "guest-phone")
            .await
            .unwrap();
        assert_eq!(unknown, None);
        // A checkpoint built while the guest was a member, then one whose log names every
        // device of the guest in a removal.
        let bytes = source.build().await;
        let owner = anchor_device_key(&person());
        propose_in_child(
            &mut source.founder,
            &mut source.shared,
            &owner,
            super::people::remove_person(&source.guest.public_key()),
        )
        .await
        .unwrap();
        let recipient = source
            .founder
            .engine
            .checkpoint_recipient(
                &mut source.founder.conn,
                &source.shared.ctx,
                &guest_device(),
            )
            .await
            .unwrap();
        assert_eq!(recipient, None);
        let (charter, ops) = source.parts().await;
        let forged = source.forge(&charter, &ops, ANCHOR_DEVICE_ID, &owner);
        let mut joiner = source.joiner(0x7d).await;
        refused(&mut joiner, &forged, &source, |refusal| {
            *refusal == CheckpointRefusal::NotAdmitted
        })
        .await;
        // The older checkpoint still imports: its log predates the removal, which is why a
        // joiner exchanges with the anchor before the space is usable.
        import(&mut joiner, &bytes, &source, &guest_device())
            .await
            .unwrap();
    });
}

/// `bytes` as SQLite's `hex()` spells them.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02X}")).collect()
}

/// A message in an agent's name bound before the cutoff is a row the baseline may not restate:
/// the space leaves it out, builds a checkpoint without it, and the joiner imports the rest.
#[test]
fn a_bound_row_the_baseline_may_not_restate_is_left_out_of_the_checkpoint() {
    block_on(async {
        let sql = format!(
            "{}{}{}",
            project_sql(),
            task_sql("task-1", "Write", 1),
            agent_message_sql()
        );
        let mut source = source_with(0x7d, &sql, Rows::Bound("")).await;
        let space = source.shared.ctx.space;
        assert_eq!(
            row_space(&mut source.founder, chat::MESSAGES_TABLE, MESSAGE).await,
            Some(space)
        );
        let bytes = source.build().await;
        let mut joiner = source.joiner(0x7d).await;
        import(&mut joiner, &bytes, &source, &guest_device())
            .await
            .unwrap();
        let joined = rows_in(&mut joiner, space).await;
        let message = (i64::from(chat::MESSAGES_TABLE.0), MESSAGE.to_owned());
        assert!(!joined.contains(&message), "{joined:?}");
        assert!(joined.iter().any(|(_, key)| key == "task-1"), "{joined:?}");
        assert_eq!(
            joiner
                .count("SELECT count(*) FROM chat_communication_messages")
                .await,
            0
        );
        joiner.check_invariants().await;
    });
}

/// A bound row deleted after the bind and before the baseline is never published: the space
/// holds no creation of it and the joiner imports the space without it.
#[test]
fn a_row_deleted_after_the_bind_never_reaches_the_checkpoint() {
    block_on(async {
        let sql = format!(
            "{}{}{}",
            project_sql(),
            task_sql("task-1", "Write", 1),
            task_sql("task-2", "Drop", 2)
        );
        let deleted = "DELETE FROM project_tasks WHERE id = 'task-2';";
        let mut source = source_with(0x7e, &sql, Rows::ChangedAfterBind(deleted)).await;
        let space = source.shared.ctx.space;
        let creations = format!(
            "SELECT count(*) FROM sync_row_creations c JOIN sync_writers w USING (writer_id)
             WHERE w.space_id = X'{}' AND c.row_key = 'task-2'",
            hex(space.as_bytes())
        );
        assert_eq!(source.founder.count(&creations).await, 0);
        let bytes = source.build().await;
        let mut joiner = source.joiner(0x7e).await;
        import(&mut joiner, &bytes, &source, &guest_device())
            .await
            .unwrap();
        let joined = rows_in(&mut joiner, space).await;
        assert!(joined.iter().all(|(_, key)| key != "task-2"), "{joined:?}");
        assert!(joined.iter().any(|(_, key)| key == "task-1"), "{joined:?}");
        assert_eq!(
            joiner
                .count("SELECT count(*) FROM project_tasks WHERE id = 'task-2'")
                .await,
            0
        );
        joiner.check_invariants().await;
    });
}

/// The genesis of `writer` in `ctx` at `revision`, sealed outside the engine after the shape of
/// the first operation `source` holds there.
async fn forged_genesis(
    source: &mut Replica,
    ctx: &SpaceContext,
    writer: &Identity,
    revision: u64,
) -> Vec<u8> {
    let first = source
        .engine
        .ops_after(&mut source.conn, ctx, &VersionVector::new(), 1 << 20)
        .await
        .unwrap()
        .ops
        .into_iter()
        .next()
        .unwrap();
    let mut operation = Envelope::decode(&first).unwrap().operation().unwrap();
    operation.writer = writer.id();
    operation.seq = 1;
    operation.header.authorization_revision = revision;
    operation.header.dependencies = Vec::new();
    operation.content = Content::Genesis(writer.certificate.clone());
    operation.seal(&writer.key).unwrap().into_bytes()
}

/// The selected authorization revision of `space` on `replica`.
async fn revision_of(replica: &mut Replica, space: SpaceId) -> u64 {
    let revision: i64 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(revision), 0) FROM sync_auth_selected WHERE space_id = ?",
    )
    .bind(space.as_bytes().as_slice())
    .fetch_one(&mut replica.conn)
    .await
    .unwrap();
    u64::try_from(revision).unwrap()
}

/// A Create of `key` carrying the winning version of every group `replica` holds with the
/// title and creation time replaced, as a writer that learned the key could seal before the baseline.
async fn racing_create(replica: &mut Replica, key: &str) -> Change {
    let table = replica
        .engine
        .manifest()
        .table(projects::TASKS_TABLE)
        .unwrap();
    let versions = merge::versions(&replica.engine, &mut replica.conn, table.id, key)
        .await
        .unwrap();
    let groups = merge::winners(&replica.engine, table, &versions)
        .into_values()
        .map(|version| {
            let fields = version
                .value
                .fields()
                .iter()
                .map(|field| match field {
                    Field::Text(text) if text == "Write" => Field::Text("Raced".into()),
                    Field::Text(text) if text == CREATED => Field::Text(FORGED.into()),
                    other => other.clone(),
                })
                .collect();
            GroupValue::new(table.id, version.group, Value::new(fields).unwrap())
        })
        .collect();
    Change {
        table: table.id,
        row: RowKey::new(key).unwrap(),
        action: ChangeAction::Create,
        groups,
        replaced_by: None,
        cause: None,
    }
}

/// A Create of a bound row from a writer of the space that does not emit the baseline, here
/// another device of the sharer racing it, waits on a replica that holds the row's base until
/// the baseline lands, so it never takes the row over there; afterwards it enters as a
/// concurrent Create, as it does on a guest that joined from a checkpoint and never held the
/// base, and the sharer, the holder, and the guest end with the same merge state.
#[test]
fn a_racing_create_of_a_bound_row_waits_for_the_baseline_and_converges_with_a_guest() {
    block_on(async {
        let mut founder = Replica::anchor(0, 0x7f).await;
        let mut shared = Shared::found(&mut founder, PROJECT, 0x7f).await;
        let space = shared.ctx.space;
        founder
            .exec(&format!(
                "{}{}",
                project_sql(),
                task_sql("task-1", "Write", 1)
            ))
            .await;
        founder.seal().await.unwrap();
        bind_project(&mut founder, &shared).await;
        let other = shared.enroll(&mut founder, 1, 0x80).await;
        let revision = revision_of(&mut founder, space).await;
        let genesis = forged_genesis(&mut founder, &shared.ctx, &other, revision).await;
        let racing = authorization::seal_after(
            &genesis,
            &other.key,
            Content::Changes(vec![racing_create(&mut founder, "task-1").await]),
            revision,
            founder.now_ms + 1,
        );
        let raced = vec![genesis, racing];
        let mut holder = founder.clone_installation(2).await;
        let title = "SELECT title FROM project_tasks WHERE id = 'task-1'";

        let early = receive(&mut holder, &shared.ctx, &raced).await;
        assert_eq!(early.changes, 0, "{early:?}");
        assert_eq!(holder.scalar_text(title).await.as_deref(), Some("Write"));

        let baseline = shared.seal(&mut founder).await;
        assert!(baseline.invalid_rows.is_empty(), "{baseline:?}");
        assert!(baseline.changes >= 2, "{baseline:?}");
        let mut source = admit_guest(founder, shared, 0x7f).await;
        let bytes = source.build().await;
        let mut joiner = source.joiner(0x7f).await;
        import(&mut joiner, &bytes, &source, &guest_device())
            .await
            .unwrap();
        let ops = source
            .founder
            .engine
            .ops_after(
                &mut source.founder.conn,
                &source.shared.ctx,
                &VersionVector::new(),
                1 << 20,
            )
            .await
            .unwrap()
            .ops;
        receive(&mut holder, &source.shared.ctx, &ops).await;
        receive(&mut source.founder, &source.shared.ctx, &raced).await;
        receive(&mut joiner, &source.shared.ctx, &raced).await;

        let state = merge_state_in(&mut source.founder, space).await;
        assert_eq!(merge_state_in(&mut holder, space).await, state);
        assert_eq!(merge_state_in(&mut joiner, space).await, state);
        let expected = source.founder.scalar_text(title).await;
        let created = "SELECT created_at FROM project_tasks WHERE id = 'task-1'";
        let creation = source.founder.scalar_text(created).await;
        assert_eq!(
            creation.as_deref(),
            Some(CREATED),
            "the racing Create took the row over"
        );
        for replica in [&mut source.founder, &mut holder, &mut joiner] {
            assert_eq!(replica.scalar_text(title).await, expected);
            assert_eq!(replica.scalar_text(created).await, creation);
            replica.check_invariants().await;
        }
    });
}
