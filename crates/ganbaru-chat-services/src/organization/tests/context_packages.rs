//! Context packages frozen for work: the records they include and how long replies are delivered.

use super::*;

/// Files the review channel and its conversation under no project, as a guest of a channel
/// share holds them. The project is fixed for local writes, so the rows are rewritten as applying
/// replicated rows materializes them.
pub(super) async fn hold_review_channel_without_project(pool: &SqlitePool) {
    sqlx::raw_sql(
        "UPDATE sync_apply_state SET applying = 1 WHERE singleton = 1;
         UPDATE chat_channels SET project_id = NULL WHERE id = 'channel:review';
         UPDATE chat_conversations SET project_id = NULL WHERE id = 'conversation:review';
         UPDATE sync_apply_state SET applying = 0 WHERE singleton = 1;",
    )
    .execute(pool)
    .await
    .unwrap();
}

/// Freezes the seeded review assignment for a reply that mentions the agent, with an optional
/// replacement text for the older thread reply, and returns the source kinds and the excluded
/// thread reply count. With `without_project`, the channel is held without its project.
async fn freeze_review_reply_context(
    older_reply_text: Option<&str>,
    without_project: bool,
) -> (Vec<String>, i64) {
    let pool = migrated_pool().await;
    seed_review_assignment_with_stranded_replies(&pool).await;
    if without_project {
        hold_review_channel_without_project(&pool).await;
    }
    if let Some(text) = older_reply_text {
        sqlx::query(
            "INSERT INTO chat_communication_message_revisions
                 (id, message_item_id, normalized_markdown, created_at)
             VALUES ('revision:review-reply-1-edit', 'item:review-reply-1', ?,
                     '2026-08-04T17:01:30.000Z')",
        )
        .bind(text)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "UPDATE chat_communication_messages
             SET current_revision_id = 'revision:review-reply-1-edit'
             WHERE item_id = 'item:review-reply-1'",
        )
        .execute(&pool)
        .await
        .unwrap();
    }
    sqlx::raw_sql(
        "INSERT INTO chat_conversation_items
             (id, conversation_id, item_kind, order_key, created_at)
         VALUES ('item:review-later', 'conversation:review', 'message', 'a2',
                 '2026-08-04T17:03:00.000Z');
         INSERT INTO chat_communication_messages
             (item_id, author_participant_id, author_label_snapshot, created_at)
         VALUES ('item:review-later', 'person:S7Bvjk46dxXSAdVz0KpCN2LlXavWGiwC', 'You',
                 '2026-08-04T17:03:00.000Z');
         INSERT INTO chat_communication_message_revisions
             (id, message_item_id, normalized_markdown, created_at)
         VALUES ('revision:review-later', 'item:review-later', 'Later update',
                 '2026-08-04T17:03:00.000Z');
         UPDATE chat_communication_messages
         SET current_revision_id = 'revision:review-later'
         WHERE item_id = 'item:review-later';",
    )
    .execute(&pool)
    .await
    .unwrap();
    let mut transaction = pool.begin().await.unwrap();
    super::context::freeze_context_package(
        &mut transaction,
        super::context::WorkToFreeze {
            assignment_id: &ChatWorkAssignmentId::new("assignment:review").unwrap(),
            reply_thread_id: &ChatReplyThreadId::new("reply-thread:review").unwrap(),
            triggering_message_item_id: &ChatConversationItemId::new("item:review-reply-2")
                .unwrap(),
            agent_id: &ChatParticipantId::new("participant:review-agent").unwrap(),
        },
        None,
        &test_providers(),
        &UtcTimestamp::new("2026-08-04T17:04:00.000Z").unwrap(),
    )
    .await
    .unwrap();
    transaction.commit().await.unwrap();
    let kinds = sqlx::query_scalar(
        "SELECT source.source_kind || ':' || source.source_id
         FROM chat_assignment_context_sources source
         JOIN chat_assignment_context_packages package ON package.id = source.context_package_id
         WHERE package.assignment_id = 'assignment:review'
         ORDER BY source.ordinal",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let excluded = sqlx::query_scalar(
        "SELECT excluded_thread_reply_count FROM chat_assignment_context_packages
         WHERE assignment_id = 'assignment:review'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    (kinds, excluded)
}

#[test]
fn context_packages_include_the_thread_and_later_channel_messages() {
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
            let (kinds, excluded) = freeze_review_reply_context(None, false).await;
            assert_eq!(kinds, REVIEW_REPLY_SOURCES.map(String::from));
            assert_eq!(excluded, 0);
        });
}

/// The sources a reply to the review thread freezes when every record fits.
const REVIEW_REPLY_SOURCES: [&str; 4] = [
    "thread_root:item:review-root",
    "thread_reply:item:review-reply-1",
    "channel_message:item:review-later",
    "trigger:item:review-reply-2",
];

#[test]
fn a_reply_in_a_channel_held_without_its_project_freezes_its_context() {
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
            let (kinds, excluded) = freeze_review_reply_context(None, true).await;
            assert_eq!(kinds, REVIEW_REPLY_SOURCES.map(String::from));
            assert_eq!(excluded, 0);
        });
}

#[test]
fn context_package_sources_list_only_the_records_that_fit() {
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
            let oversized_reply = "x".repeat(super::common::MAX_MESSAGE_BYTES - 64);
            let (kinds, excluded) =
                freeze_review_reply_context(Some(&oversized_reply), false).await;
            assert_eq!(
                kinds,
                [
                    "thread_root:item:review-root",
                    "channel_message:item:review-later",
                    "trigger:item:review-reply-2",
                ]
                .map(String::from)
            );
            assert_eq!(excluded, 1);
        });
}

/// Freezes the review assignment after `author` wrote a 10 KiB older reply, and returns the
/// pool, the frozen package id, and its serialized text.
async fn freeze_long_older_reply(author: &str) -> (SqlitePool, String, String, String) {
    let pool = migrated_pool().await;
    seed_review_assignment_with_stranded_replies(&pool).await;
    let long_reply = "Long answer. ".repeat(10 * 1024 / 13 + 1);
    sqlx::query(
        "INSERT INTO chat_communication_message_revisions
             (id, message_item_id, normalized_markdown, created_at)
         VALUES ('revision:review-reply-1-long', 'item:review-reply-1', ?,
                 '2026-08-04T17:01:30.000Z')",
    )
    .bind(&long_reply)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE chat_communication_messages
         SET current_revision_id = 'revision:review-reply-1-long', author_participant_id = ?
         WHERE item_id = 'item:review-reply-1'",
    )
    .bind(author)
    .execute(&pool)
    .await
    .unwrap();
    let mut transaction = pool.begin().await.unwrap();
    super::context::freeze_context_package(
        &mut transaction,
        super::context::WorkToFreeze {
            assignment_id: &ChatWorkAssignmentId::new("assignment:review").unwrap(),
            reply_thread_id: &ChatReplyThreadId::new("reply-thread:review").unwrap(),
            triggering_message_item_id: &ChatConversationItemId::new("item:review-reply-2")
                .unwrap(),
            agent_id: &ChatParticipantId::new("participant:review-agent").unwrap(),
        },
        None,
        &test_providers(),
        &UtcTimestamp::new("2026-08-04T17:04:00.000Z").unwrap(),
    )
    .await
    .unwrap();
    transaction.commit().await.unwrap();
    let (package_id, serialized): (String, String) = sqlx::query_as(
        "SELECT id, serialized_text FROM chat_assignment_context_packages
         WHERE assignment_id = 'assignment:review'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    (pool, package_id, serialized, long_reply)
}

#[test]
fn frozen_packages_point_to_long_agent_replies_and_deliver_them_as_pointers() {
    use ganbaru_chat::agent_runs::DeliveryKind;
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
            let (pool, package_id, serialized, long_reply) =
                freeze_long_older_reply("participant:review-agent").await;

            let records =
                super::continuation::read_package_records(&pool, &package_id, &serialized)
                    .await
                    .unwrap();
            let pointer = records
                .iter()
                .find(|record| {
                    record
                        .source
                        .as_ref()
                        .is_some_and(|source| source.source_id == "item:review-reply-1")
                })
                .unwrap();
            let record: serde_json::Value = serde_json::from_str(pointer.line).unwrap();
            assert_eq!(record["kind"], "pointer");
            assert_eq!(record["bytes"], long_reply.len());
            assert!(record.get("text").is_none());
            let source = pointer.source.as_ref().unwrap();
            assert_eq!(source.source_kind, "thread_reply");
            assert_eq!(
                source.content_sha256,
                super::common::sha256_hex(long_reply.as_bytes())
            );
            assert_eq!(
                super::context::record_delivery_kind(pointer.line),
                DeliveryKind::Pointer
            );

            let assignment_id = ChatWorkAssignmentId::new("assignment:review").unwrap();
            let fresh = super::continuation::select_delta(
                &assignment_id,
                &records,
                &super::continuation::SessionHistory::default(),
            )
            .unwrap()
            .unwrap();
            assert!(fresh.sources.iter().any(|delivered| {
                delivered.source_id == "item:review-reply-1"
                    && delivered.kind == DeliveryKind::Pointer
            }));
            let mut history = super::continuation::SessionHistory::default();
            history
                .delivered
                .insert((source.source_id.clone(), source.content_sha256.clone()));
            let later = super::continuation::select_delta(&assignment_id, &records, &history)
                .unwrap()
                .unwrap();
            assert!(
                later
                    .sources
                    .iter()
                    .all(|delivered| delivered.source_id != "item:review-reply-1")
            );
            assert!(!later.text.contains("item:review-reply-1"));
        });
}

#[test]
fn frozen_packages_keep_long_human_replies_as_text() {
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
            let (pool, package_id, serialized, long_reply) =
                freeze_long_older_reply("person:S7Bvjk46dxXSAdVz0KpCN2LlXavWGiwC").await;

            let records =
                super::continuation::read_package_records(&pool, &package_id, &serialized)
                    .await
                    .unwrap();
            let reply = records
                .iter()
                .find(|record| {
                    record
                        .source
                        .as_ref()
                        .is_some_and(|source| source.source_id == "item:review-reply-1")
                })
                .unwrap();
            let record: serde_json::Value = serde_json::from_str(reply.line).unwrap();
            assert_eq!(record["kind"], "thread_reply");
            assert_eq!(record["text"], long_reply);
        });
}

#[test]
fn messages_of_several_people_reach_the_agent_past_many_agent_replies() {
    tokio::runtime::Runtime::new().expect("start a runtime").block_on(async {
        let pool = migrated_pool().await;
        seed_review_assignment_with_stranded_replies(&pool).await;
        let root_key: String = sqlx::query_scalar(
            "SELECT order_key FROM chat_conversation_items WHERE id = 'item:review-reply-1'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        sqlx::raw_sql(
            "INSERT INTO chat_participants
                (id, participant_kind, display_name, created_at, updated_at)
             VALUES ('person:first', 'human', 'First', '2026-08-04T17:00:00.000Z',
                     '2026-08-04T17:00:00.000Z'),
                    ('person:second', 'human', 'Second', '2026-08-04T17:00:00.000Z',
                     '2026-08-04T17:00:00.000Z');",
        )
        .execute(&pool)
        .await
        .unwrap();
        let mut posts = vec![
            ("item:first".to_string(), "person:first", "From the first"),
            (
                "item:second".to_string(),
                "person:second",
                "From the second",
            ),
            ("item:deleted".to_string(), "person:second", "Taken back"),
        ];
        posts.extend((0..60).map(|index| {
            (
                format!("item:agent-{index:02}"),
                "participant:review-agent",
                "Agent note",
            )
        }));
        for (index, (item, author, text)) in posts.iter().enumerate() {
            sqlx::query(
                "INSERT INTO chat_conversation_items
                    (id, conversation_id, reply_thread_id, item_kind, order_key, created_at)
                 VALUES (?, 'conversation:review', 'reply-thread:review', 'message', ?,
                         '2026-08-04T17:01:00.000Z')",
            )
            .bind(item)
            .bind(format!("{root_key}{index:03}5"))
            .execute(&pool)
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO chat_communication_messages (item_id, author_participant_id, created_at)
                 VALUES (?, ?, '2026-08-04T17:01:00.000Z')",
            )
            .bind(item)
            .bind(author)
            .execute(&pool)
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO chat_communication_message_revisions
                    (id, message_item_id, normalized_markdown, created_at)
                 VALUES ('revision:' || ?1, ?1, ?2, '2026-08-04T17:01:00.000Z')",
            )
            .bind(item)
            .bind(text)
            .execute(&pool)
            .await
            .unwrap();
            sqlx::query(
                "UPDATE chat_communication_messages SET current_revision_id = 'revision:' || ?1
                 WHERE item_id = ?1",
            )
            .bind(item)
            .execute(&pool)
            .await
            .unwrap();
        }
        sqlx::query(
            "UPDATE chat_communication_messages SET deleted_at = '2026-08-04T17:02:00.000Z'
             WHERE item_id = 'item:deleted'",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::raw_sql(
            "INSERT INTO chat_communication_message_revisions
                (id, message_item_id, normalized_markdown, created_at)
             VALUES ('revision:first-edited', 'item:first', 'Corrected by the first',
                     '2026-08-04T17:03:00.000Z');
             UPDATE chat_communication_messages SET current_revision_id = 'revision:first-edited'
             WHERE item_id = 'item:first';",
        )
        .execute(&pool)
        .await
        .unwrap();
        let mut transaction = pool.begin().await.unwrap();
        super::context::freeze_context_package(
            &mut transaction,
            super::context::WorkToFreeze {
                assignment_id: &ChatWorkAssignmentId::new("assignment:review").unwrap(),
                reply_thread_id: &ChatReplyThreadId::new("reply-thread:review").unwrap(),
                triggering_message_item_id: &ChatConversationItemId::new("item:review-reply-2")
                    .unwrap(),
                agent_id: &ChatParticipantId::new("participant:review-agent").unwrap(),
            },
            None,
            &test_providers(),
            &UtcTimestamp::new("2026-08-04T17:04:00.000Z").unwrap(),
        )
        .await
        .unwrap();
        transaction.commit().await.unwrap();
        let serialized: String = sqlx::query_scalar(
            "SELECT serialized_text FROM chat_assignment_context_packages
             WHERE assignment_id = 'assignment:review'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        let records: Vec<serde_json::Value> = serialized
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let position = |id: &str| records.iter().position(|record| record["id"] == id);
        let first = position("item:first").expect("the first person's message");
        let second = position("item:second").expect("the second person's message");
        assert!(first < second);
        assert!(second < position("item:agent-59").expect("the newest agent reply"));
        for index in [first, second] {
            assert_eq!(records[index]["untrusted"], true);
        }
        assert_eq!(records[first]["text"], "Corrected by the first");
        assert_eq!(position("item:deleted"), None);
        assert_eq!(
            position("item:agent-00"),
            None,
            "the oldest agent reply is left out"
        );
    });
}
