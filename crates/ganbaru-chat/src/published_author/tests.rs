use super::*;
use ganbaru_db::test_support::{
    TEST_LOCAL_PARTICIPANT_ID, apply_migrated_template, seed_test_local_person,
};
use sqlx::SqlitePool;

const NOW: &str = "2026-11-28T08:00:00.000Z";
const AGENT: &str = "agent:helper";
const SHARED: &str = "conversation:shared";
const PERSONAL: &str = "conversation:personal";
const SPACE: [u8; 16] = [7; 16];

async fn pool() -> SqlitePool {
    let pool = pool_without_identity().await;
    seed_test_local_person(&pool).await.unwrap();
    pool
}

/// A migrated vault with one shared and one personal conversation and no person identity.
async fn pool_without_identity() -> SqlitePool {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    sqlx::raw_sql("PRAGMA foreign_keys=ON")
        .execute(&pool)
        .await
        .unwrap();
    apply_migrated_template(&pool).await.unwrap();
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "INSERT INTO chat_participants
            (id, participant_kind, display_name, created_at, updated_at)
         VALUES ('{AGENT}', 'ai_agent', 'Helper', '{NOW}', '{NOW}');
         INSERT INTO chat_conversations
            (id, conversation_kind, last_activity_at, created_at, updated_at)
         VALUES ('{SHARED}', 'channel', '{NOW}', '{NOW}', '{NOW}'),
                ('{PERSONAL}', 'channel', '{NOW}', '{NOW}', '{NOW}');"
    )))
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO sync_spaces (space_id, vault_id, kind, parent_space_id, membership,
                                  created_at_ms)
         VALUES (?1, 'vault-shared', 'personal', NULL, 'explicit', 0),
                (?2, 'vault-shared', 'shared', ?1, 'explicit', 0)",
    )
    .bind([8_u8; 16].as_slice())
    .bind(SPACE.as_slice())
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO sync_scopes (scope_kind, root_key, space_id, state, bound_revision)
         VALUES ('chat_conversation', ?, ?, 'active', 1)",
    )
    .bind(SHARED)
    .bind(SPACE.as_slice())
    .execute(&pool)
    .await
    .unwrap();
    pool
}

fn published() -> String {
    published_agent_key(TEST_LOCAL_PARTICIPANT_ID, AGENT).unwrap()
}

async fn publish(pool: &SqlitePool) {
    sqlx::query(
        "INSERT INTO collaboration_space_agents
            (space_id, person_id, agent_id, name, hue, provider_label, sync_key)
         VALUES (?1, ?2, ?3, 'Helper', 200, 'Codex', 'space-agent:' || ?3)",
    )
    .bind(
        ganbaru_sync_contracts::SpaceId::from_slice(&SPACE)
            .unwrap()
            .to_hex(),
    )
    .bind(TEST_LOCAL_PARTICIPANT_ID)
    .bind(published())
    .execute(pool)
    .await
    .unwrap();
}

async fn author(pool: &SqlitePool, conversation: &str) -> String {
    let mut connection = pool.acquire().await.unwrap();
    agent_message_author(&mut connection, conversation, AGENT, NOW)
        .await
        .unwrap()
}

#[tokio::test]
async fn an_agent_published_where_the_conversation_lives_writes_under_its_published_id() {
    let pool = pool().await;
    publish(&pool).await;
    assert_eq!(author(&pool, SHARED).await, published());
    let alias: (String, String, Option<String>) = sqlx::query_as(
        "SELECT participant_kind, display_name, hidden_at FROM chat_participants WHERE id = ?",
    )
    .bind(published())
    .fetch_one(&pool)
    .await
    .unwrap();
    // The alias is never a local agent, so nothing that trusts a local agent's text trusts it.
    assert_eq!(alias.0, "human");
    assert_eq!(alias.1, "Helper");
    assert!(alias.2.is_some());
    // A second message reuses the row.
    assert_eq!(author(&pool, SHARED).await, published());
}

#[tokio::test]
async fn an_agent_keeps_its_local_id_outside_the_spaces_that_publish_it() {
    let pool = pool().await;
    assert_eq!(author(&pool, SHARED).await, AGENT);
    publish(&pool).await;
    assert_eq!(author(&pool, PERSONAL).await, AGENT);
    assert_eq!(author(&pool, "conversation:unknown").await, AGENT);
}

#[tokio::test]
async fn another_persons_publication_of_the_same_space_is_not_this_agents() {
    let pool = pool().await;
    let other = "person:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    sqlx::query(
        "INSERT INTO collaboration_space_agents
            (space_id, person_id, agent_id, name, hue, provider_label, sync_key)
         VALUES (?1, ?2, ?3, 'Helper', 200, 'Codex', 'space-agent:' || ?3)",
    )
    .bind(
        ganbaru_sync_contracts::SpaceId::from_slice(&SPACE)
            .unwrap()
            .to_hex(),
    )
    .bind(other)
    .bind(published_agent_key(other, AGENT).unwrap())
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(author(&pool, SHARED).await, AGENT);
}

#[tokio::test]
async fn a_vault_without_a_person_identity_keeps_the_local_id() {
    let pool = pool_without_identity().await;
    assert_eq!(author(&pool, SHARED).await, AGENT);
}
