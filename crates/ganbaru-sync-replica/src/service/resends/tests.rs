//! The stored regrant budget and kept acceptances.

use super::*;
use ganbaru_collaboration::limits::{MAX_REGRANTS, MIN_REGRANT_SPACING_MS};
use sqlx::sqlite::SqlitePoolOptions;

const NOW: i64 = 1_800_000_000_000;

fn block_on<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("test runtime")
        .block_on(future)
}

async fn pool() -> SqlitePool {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("pool");
    sqlx::raw_sql(include_str!(
        "../../../../ganbaru-db/migrations/20261125195644_collaboration_resends.sql"
    ))
    .execute(&pool)
    .await
    .expect("resend tables");
    pool
}

#[test]
fn the_regrant_budget_survives_a_reload() {
    block_on(async {
        let pool = pool().await;
        let id = InvitationId::from_bytes([3; 16]);
        assert_eq!(
            load_regrants(&pool, &id).await.unwrap(),
            Regrants::default()
        );
        let mut at = NOW;
        for _ in 0..MAX_REGRANTS {
            assert!(load_regrants(&pool, &id).await.unwrap().permits(at));
            record_grant_attempt(&pool, &id, at).await.unwrap();
            assert!(!load_regrants(&pool, &id).await.unwrap().permits(at));
            record_grant(&pool, &id, at).await.unwrap();
            at += MIN_REGRANT_SPACING_MS;
        }
        let stored = load_regrants(&pool, &id).await.unwrap();
        assert_eq!(stored.sent, MAX_REGRANTS);
        assert!(!stored.permits(at + MIN_REGRANT_SPACING_MS));
        let other = InvitationId::from_bytes([4; 16]);
        assert!(load_regrants(&pool, &other).await.unwrap().permits(at));
    });
}

#[test]
fn a_failed_grant_attempt_spaces_the_next_one_without_spending_the_budget() {
    block_on(async {
        let pool = pool().await;
        let id = InvitationId::from_bytes([5; 16]);
        record_grant_attempt(&pool, &id, NOW).await.unwrap();
        let stored = load_regrants(&pool, &id).await.unwrap();
        assert_eq!(stored.sent, 0);
        assert_eq!(stored.last_at_ms, Some(NOW));
        assert!(!stored.permits(NOW + MIN_REGRANT_SPACING_MS - 1));
        assert!(stored.permits(NOW + MIN_REGRANT_SPACING_MS));
    });
}

#[test]
fn a_kept_acceptance_that_no_longer_decodes_is_dropped() {
    block_on(async {
        let pool = pool().await;
        for (id, body) in [([1u8; 16], vec![0u8; 3]), ([2u8; 16], vec![0xff; 8192])] {
            sqlx::query(
                "INSERT INTO collaboration_acceptances
                   (invitation_id, inviter_key, acceptance, attempts, next_at_ms)
                 VALUES (?, ?, ?, 0, ?)",
            )
            .bind(id.as_slice())
            .bind([9u8; 32].as_slice())
            .bind(body)
            .bind(NOW)
            .execute(&pool)
            .await
            .unwrap();
        }
        assert!(due_acceptances(&pool, NOW).await.unwrap().is_empty());
        let left: i64 = sqlx::query_scalar("SELECT count(*) FROM collaboration_acceptances")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(left, 0);
    });
}
