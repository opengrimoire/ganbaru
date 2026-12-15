//! The first seal of a whole seeded vault as a device runs it when the first other device joins:
//! every row captured, and one seal call after another over the backlog. The seeder itself seals
//! in the batches of [`super::seal_order`], so these tests cover the engine's own order.

use super::super::tests::{differing_tables, open, peak_resident_memory, replicated_rows};
use super::super::{SeedProfile, SeededDatabase, seeded_database, unique_temp_dir};
use super::*;
use ganbaru_sync::assets::{AssetDigest, AssetReferenceScan};
use std::time::{Duration, Instant};

/// A founded device over the database of `seeded`, with its folder for sync files and keys.
async fn founded(seeded: &SeededDatabase, engine: &Engine, device_dir: &Path) -> (Device, u64) {
    let pool = open(&seeded.path).await;
    let seed = Seed::new(&pool, SeedOptions::standalone(SeedProfile::Tiny)).unwrap();
    convert_for_sync(&pool, device_dir).await.unwrap();
    let now = millis_u64(seed.history_start()).unwrap();
    let founded = found_space(&seed, engine, pool.clone(), device_dir, now)
        .await
        .unwrap();
    (founded.device, now + 1_000)
}

/// What the seal leaves in the log and the registers, apart from ids and nonces drawn at random.
async fn sealed_state(pool: &SqlitePool) -> Vec<(String, Vec<String>)> {
    let mut state = Vec::new();
    for (name, statement) in [
        (
            "captures",
            "SELECT table_id || ' ' || row_key FROM sync_capture ORDER BY table_id, row_key",
        ),
        (
            "operations",
            "SELECT CAST(seq AS TEXT) FROM sync_ops ORDER BY seq",
        ),
        (
            "versions",
            "SELECT table_id || ' ' || row_key || ' ' || group_id || ' ' || seq || ' '
                 || clock || ' ' || hex(value_hash)
             FROM sync_register_versions ORDER BY table_id, row_key, group_id",
        ),
    ] {
        let rows: Vec<String> = sqlx::query_scalar(statement).fetch_all(pool).await.unwrap();
        state.push((name.to_string(), rows));
    }
    state
}

#[tokio::test]
async fn a_first_seal_in_windows_leaves_the_vault_a_seal_of_the_whole_backlog_leaves() {
    let mut states = Vec::new();
    for window in [None, Some(64), Some(usize::MAX)] {
        let seeded = seeded_database(SeedOptions::standalone(SeedProfile::Tiny))
            .await
            .unwrap();
        let device_dir = unique_temp_dir("first-seal").unwrap();
        let mut engine = Engine::vault();
        if let Some(window) = window {
            engine = engine.with_seal_window(window);
        }
        let (mut device, now) = founded(&seeded, &engine, &device_dir).await;
        seal_all(&engine, &mut device, now).await.unwrap();
        let sealed = sealed_state(&device.pool).await;
        device.pool.close().await;
        let rows = replicated_rows(&seeded.path).await;
        states.push((sealed, rows));
        std::fs::remove_dir_all(&device_dir).unwrap();
    }
    let (whole, windowed) = states.split_last().unwrap();
    assert!(
        whole.0[1].1.len() > 1,
        "one operation holds the whole vault"
    );
    for state in windowed {
        for (left, right) in state.0.iter().zip(&whole.0) {
            assert!(left == right, "{} differ", left.0);
        }
        assert_eq!(differing_tables(&state.1, &whole.1), Vec::<&str>::new());
    }
}

#[tokio::test]
async fn the_asset_scan_of_a_seeded_vault_keeps_the_files_a_full_read_keeps() {
    let seeded = seeded_database(SeedOptions::standalone(SeedProfile::Tiny))
        .await
        .unwrap();
    let pool = open(&seeded.path).await;
    let engine = Engine::vault();
    let mut conn = pool.acquire().await.unwrap();
    let kept = engine.kept_asset_digests(&mut conn).await.unwrap();
    assert!(!kept.is_empty());
    let unreferenced: BTreeSet<AssetDigest> = kept
        .iter()
        .map(|(class, _)| (*class, "0".repeat(64)))
        .collect();
    let listed = kept.union(&unreferenced).cloned().collect();
    let mut scan = AssetReferenceScan::new(&engine, listed).unwrap();
    while scan.next_batch(&mut conn).await.unwrap() {}
    assert_eq!(scan.into_unnamed(), unreferenced);
    drop(conn);
    pool.close().await;
}

/// Prints the calls, the time and longest connection hold of one call, and the peak memory of a
/// first seal of `y1`. `GANBARU_SEAL_WINDOW` sets the window, and `GANBARU_SEAL_CALLS` stops
/// after that many calls, which keeps a run over the whole backlog short.
#[tokio::test]
#[ignore = "seals the y1 vault, minutes"]
async fn y1_first_seal_reports_its_cost() {
    let setting = |name: &str| -> Option<usize> {
        std::env::var(name).ok().map(|value| value.parse().unwrap())
    };
    let seeded = seeded_database(SeedOptions::standalone(SeedProfile::Y1))
        .await
        .unwrap();
    let device_dir = unique_temp_dir("first-seal").unwrap();
    let mut engine = Engine::vault();
    if let Some(window) = setting("GANBARU_SEAL_WINDOW") {
        engine = engine.with_seal_window(window);
    }
    let limit = setting("GANBARU_SEAL_CALLS").unwrap_or(usize::MAX);
    let (mut device, now) = founded(&seeded, &engine, &device_dir).await;
    let mut conn = device.pool.acquire().await.unwrap();
    let captures: i64 = sqlx::query_scalar("SELECT count(*) FROM sync_capture")
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    println!(
        "{captures} captures, peak memory before {}",
        peak_resident_memory()
    );
    let mut calls: Vec<Duration> = Vec::new();
    loop {
        let started = Instant::now();
        let report = engine
            .seal(&mut conn, &device.ctx, &mut device.writer.local(), now)
            .await
            .unwrap();
        calls.push(started.elapsed());
        if let Some(seq) = report.last_seq {
            device.writer.committed(seq).unwrap();
        }
        if !report.more || calls.len() >= limit {
            break;
        }
    }
    let total: Duration = calls.iter().sum();
    println!(
        "{} calls in {total:.1?}, first {:.0?}, last {:.0?}, longest {:.0?}, peak memory {}",
        calls.len(),
        calls[0],
        calls[calls.len() - 1],
        calls.iter().max().unwrap(),
        peak_resident_memory(),
    );
    drop(conn);
    device.pool.close().await;
    std::fs::remove_dir_all(&device_dir).unwrap();
}
