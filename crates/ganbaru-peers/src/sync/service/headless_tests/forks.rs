//! Fork claims of the coordinator about the phone's writer: only signed proof retires it.

use super::super::paired_vault::*;
use super::count_rows;
use crate::sync::host::SyncHost;
use crate::sync::status::{SyncErrorCode, SyncState};
use ganbaru_db::DatabasePoolRegistry;
use ganbaru_sync::{Engine, SpaceContext, local};
use ganbaru_sync_contracts::{Seq, SpaceId};
use ganbaru_sync_replica::now_ms;
use ganbaru_sync_replica::service::{ensure_device_key, sync_files};
use ganbaru_sync_replica::writer::{
    ActiveWriter, WriterCheck, check_writer, read_record, read_stored_writer,
};
use ganbaru_vault::test_support::TestDirectory;
use sqlx::SqlitePool;
use std::path::Path;
use std::sync::Arc;

async fn enrolled_phone(label: &str) -> EnrolledPhone {
    enrolled_phone_counting(label, Arc::default()).await
}

/// The writer id the phone's writer record names.
fn recorded_writer(config_dir: &Path) -> String {
    let files = sync_files(&open_host(config_dir), VAULT_ID)
        .expect("phone sync files")
        .space(&SpaceId::personal(VAULT_ID));
    read_record(&files.record_path())
        .expect("read writer record")
        .expect("writer record")
        .writer_id
}

async fn phone_writer_rows(config_dir: &Path, pool: &SqlitePool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM sync_writers WHERE device_id = ?")
        .bind(installation_device(config_dir))
        .fetch_one(pool)
        .await
        .expect("count phone writers")
}

impl EnrolledPhone {
    async fn open_phone(&self) -> (DatabasePoolRegistry, SqlitePool) {
        let registry = DatabasePoolRegistry::default();
        let pool = registry
            .connect_path(&self.phone_database)
            .await
            .expect("open phone vault");
        (registry, pool)
    }
}

/// The phone's active writer, as its next pass loads it.
async fn phone_writer(config_dir: &Path, pool: &SqlitePool, ctx: &SpaceContext) -> ActiveWriter {
    let host = open_host(config_dir);
    let files = sync_files(&host, VAULT_ID)
        .expect("phone sync files")
        .space(&SpaceId::personal(VAULT_ID));
    let keys = host.key_store().expect("phone key store");
    let device_key = ensure_device_key(&host, VAULT_ID)
        .await
        .expect("phone device key");
    let stored = read_stored_writer(&files, keys.as_ref()).expect("read phone writer");
    let mut conn = pool.acquire().await.expect("phone connection");
    match check_writer(
        &Engine::vault(),
        &mut conn,
        ctx,
        &files,
        (&host.device_id().expect("phone device id"), &device_key),
        stored,
    )
    .await
    .expect("check phone writer")
    {
        WriterCheck::Ready(writer) => *writer,
        WriterCheck::Successor(_) => panic!("the phone writer is in place"),
    }
}

/// Inserts a note into `pool` and seals it with `writer`, returning the sealed sequence.
async fn seal_note(
    pool: &SqlitePool,
    ctx: &SpaceContext,
    writer: &mut ActiveWriter,
    id: &str,
) -> Seq {
    insert_note(pool, id).await;
    let mut conn = pool.acquire().await.expect("connection");
    Engine::vault()
        .seal(
            &mut conn,
            ctx,
            &mut writer.local(),
            now_ms().expect("clock"),
        )
        .await
        .expect("seal note")
        .last_seq
        .expect("sealed operations")
}

#[tokio::test]
async fn unproven_fork_claim_keeps_the_writer_and_reports_it() {
    let enrolled = enrolled_phone("headless-unproven-fork").await;
    let writer = recorded_writer(&enrolled.config_dir);
    // The coordinator claims one more operation of the phone's writer than it sealed, and
    // holds no operation there.
    let raised =
        sqlx::query("UPDATE sync_writers SET stored_seq = stored_seq + 1 WHERE device_id = ?")
            .bind(installation_device(&enrolled.config_dir))
            .execute(&enrolled.hub_pool)
            .await
            .expect("raise the claimed head")
            .rows_affected();
    assert_eq!(raised, 1);

    for label in ["the claimed pass", "the next pass"] {
        let pass = run_pass(&enrolled.config_dir, label).await;
        assert_eq!(recorded_writer(&enrolled.config_dir), writer, "{label}");
        assert_eq!(
            pass.status.state(),
            SyncState::Error,
            "{label}: {:?}",
            pass.status
        );
        assert_eq!(
            pass.status.last_error_code(),
            Some(SyncErrorCode::ForkClaimUnproven),
            "{label}: {:?}",
            pass.status
        );
    }
    let (registry, pool) = enrolled.open_phone().await;
    assert_eq!(
        phone_writer_rows(&enrolled.config_dir, &pool).await,
        1,
        "no successor writer was sealed"
    );
    drop(pool);
    registry.close_all().await.expect("close phone pools");
    enrolled.close().await;
}

#[tokio::test]
async fn refused_reseal_consumes_no_writer() {
    let enrolled = enrolled_phone("headless-refused-reseal").await;
    let writer_id = recorded_writer(&enrolled.config_dir);
    let (registry, pool) = enrolled.open_phone().await;
    let ctx = local::space_context(
        &mut pool.acquire().await.expect("phone connection"),
        VAULT_ID,
    )
    .await
    .expect("read phone space")
    .expect("phone space context");
    let mut writer = phone_writer(&enrolled.config_dir, &pool, &ctx).await;

    // A copy of the phone continues the same writer with another note, and the coordinator
    // stores that branch before the phone's own.
    let clone_directory = TestDirectory::new("headless-refused-reseal-clone");
    let clone_path = clone_directory.path().join("clone.sqlite");
    sqlx::query("VACUUM INTO ?")
        .bind(clone_path.to_string_lossy().into_owned())
        .execute(&pool)
        .await
        .expect("copy the phone vault");
    let clone_registry = DatabasePoolRegistry::default();
    let clone_pool = clone_registry
        .connect_path(&clone_path)
        .await
        .expect("open the copy");
    let fork_seq = seal_note(&clone_pool, &ctx, &mut writer, "note-clone-branch").await;
    assert!(
        fork_seq >= 3,
        "the shared prefix holds operations past genesis"
    );
    let clone_op = Engine::vault()
        .operation_at(
            &mut clone_pool.acquire().await.expect("copy connection"),
            &ctx,
            writer.id(),
            fork_seq,
        )
        .await
        .expect("read the copy's operation")
        .expect("the copy's operation");
    drop(clone_pool);
    clone_registry.close_all().await.expect("close the copy");
    Engine::vault()
        .store(
            &mut enrolled.hub_pool.acquire().await.expect("hub connection"),
            &enrolled.hub_space.ctx,
            &clone_op,
            now_ms().expect("clock"),
        )
        .await
        .expect("store the copy's branch at the coordinator");

    let phone_seq = seal_note(&pool, &ctx, &mut writer, "note-phone-branch").await;
    assert_eq!(phone_seq, fork_seq, "both copies sealed the same sequence");
    writer
        .committed(phone_seq)
        .expect("record the phone's commit");
    // The phone's copy of the shared prefix reads as not applied, so a re-seal through the
    // proven fork point is refused.
    sqlx::query("UPDATE sync_writers SET applied_seq = ? WHERE writer_id = ?")
        .bind(i64::try_from(fork_seq - 2).expect("sequence"))
        .bind(writer.id().as_bytes().as_slice())
        .execute(&pool)
        .await
        .expect("lower the applied head");
    let writers = phone_writer_rows(&enrolled.config_dir, &pool).await;
    drop(pool);
    registry.close_all().await.expect("close phone pools");

    let refused = try_pass(&enrolled.config_dir, "the forked pass")
        .await
        .map(|pass| pass.status);
    let (registry, pool) = enrolled.open_phone().await;
    assert!(
        count_rows(&pool, "SELECT COUNT(*) FROM sync_fork_evidence").await > 0,
        "the phone holds proof of the fork: {refused:?}"
    );
    assert_eq!(
        recorded_writer(&enrolled.config_dir),
        writer_id,
        "a refused re-seal keeps the writer: {refused:?}"
    );
    assert_eq!(
        phone_writer_rows(&enrolled.config_dir, &pool).await,
        writers
    );
    drop(pool);
    registry.close_all().await.expect("close phone pools");
    enrolled.close().await;
}
