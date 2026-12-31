//! Whether an anchor still means to admit a person to a private conversation.

use super::fixtures::person;
use super::space_read::{insert_space, pool, space};
use crate::private_admissions::admission_waits;
use ganbaru_sync_contracts::SpaceId;
use sqlx::SqlitePool;

/// Claims `root_key` of `kind` for `child`.
async fn claim(pool: &SqlitePool, child: SpaceId, kind: &str, root_key: &str) {
    sqlx::query(
        "INSERT INTO sync_scopes (scope_kind, root_key, space_id, state, bound_revision)
         VALUES (?, ?, ?, 'active', 1)",
    )
    .bind(kind)
    .bind(root_key)
    .bind(child.as_bytes().as_slice())
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn only_the_people_a_conversation_waits_for_are_admitted_later() {
    let pool = pool().await;
    let (project, channel, direct, other) = (space(1), space(2), space(3), space(4));
    insert_space(&pool, project, "shared", Some(space(8)), "explicit").await;
    for child in [channel, direct, other] {
        insert_space(&pool, child, "shared", Some(project), "explicit").await;
    }
    sqlx::raw_sql(
        "INSERT INTO projects (id, name, created_at, updated_at)
         VALUES ('p', 'Project', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');
         INSERT INTO chat_conversations
             (id, project_id, conversation_kind, last_activity_at, created_at, updated_at)
         VALUES ('conversation-a', 'p', 'channel', '2026-01-01T00:00:00Z',
                 '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'),
                ('conversation-b', 'p', 'channel', '2026-01-01T00:00:00Z',
                 '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'),
                ('direct', 'p', 'direct_message', '2026-01-01T00:00:00Z',
                 '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');
         INSERT INTO chat_channels
             (id, project_id, conversation_id, name, created_at, updated_at)
         VALUES ('channel-a', 'p', 'conversation-a', 'a',
                 '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'),
                ('channel-b', 'p', 'conversation-b', 'b',
                 '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');",
    )
    .execute(&pool)
    .await
    .unwrap();
    claim(&pool, channel, "chat_channel", "channel-a").await;
    claim(&pool, direct, "chat_conversation", "direct").await;
    claim(&pool, other, "chat_channel", "channel-b").await;
    let (bob, carol) = (person().public_key(), person().public_key());
    for (conversation, waiting) in [("conversation-a", &bob), ("direct", &carol)] {
        sqlx::query(
            "INSERT INTO collaboration_private_admissions
                 (conversation_id, person_key, created_at_ms)
             VALUES (?, ?, 0)",
        )
        .bind(conversation)
        .bind(waiting.to_text())
        .execute(&pool)
        .await
        .unwrap();
    }

    let mut conn = pool.acquire().await.unwrap();
    for (child, who, waits) in [
        (channel, &bob, true),
        (channel, &carol, false),
        (direct, &carol, true),
        (direct, &bob, false),
        (other, &bob, false),
        (project, &bob, false),
        (space(9), &bob, false),
    ] {
        assert_eq!(
            admission_waits(&mut conn, &child, who).await.unwrap(),
            waits,
            "{child:?} {who:?}"
        );
    }
}
