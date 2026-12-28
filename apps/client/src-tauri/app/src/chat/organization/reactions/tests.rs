//! Reacting to messages with emoji.

use super::super::message_edits::delete_own_message;
use super::super::tests::{migrated_pool, seed_test_channel};
use super::*;

/// The reacting device; no shared space names it, so the fixture's channel is personal.
const DEVICE: &str = "reader.desktop";
/// The test vault's local person.
const LOCAL: &str = "person:S7Bvjk46dxXSAdVz0KpCN2LlXavWGiwC";
/// Another person whose reaction replicated here.
const OTHER: &str = "person:Other0000000000000000000000000";
const OWN_MESSAGE: &str = "item:own";
const THUMBS_UP: &str = "emoji:👍";

/// Seeds the fixture channel with the local person's message [`OWN_MESSAGE`].
async fn seeded_pool() -> SqlitePool {
    let pool = migrated_pool().await;
    let now = now_timestamp().unwrap();
    seed_test_channel(&pool, &now).await;
    let sql = format!(
        "INSERT INTO chat_conversation_items
             (id, conversation_id, item_kind, order_key, created_at)
         VALUES ('{OWN_MESSAGE}', 'conversation:test', 'message', 'a1',
                 '2026-08-04T19:00:00.000Z');
         INSERT INTO chat_communication_messages
             (item_id, author_participant_id, author_label_snapshot, created_at)
         VALUES ('{OWN_MESSAGE}', '{LOCAL}', 'Me', '2026-08-04T19:00:00.000Z');
         INSERT INTO chat_communication_message_revisions
             (id, message_item_id, normalized_markdown, created_at)
         VALUES ('revision:a1', '{OWN_MESSAGE}', 'Hello', '2026-08-04T19:00:00.000Z');
         UPDATE chat_communication_messages SET current_revision_id = 'revision:a1'
         WHERE item_id = '{OWN_MESSAGE}';"
    );
    sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
        .execute(&pool)
        .await
        .unwrap();
    pool
}

/// Stores `person`'s reaction `value` as a replica would, under its derived key.
async fn store_reaction(pool: &SqlitePool, person: &str, value: &str) {
    sqlx::query(
        "INSERT INTO chat_message_reactions
             (message_item_id, person_id, emoji, sync_key, created_at)
         VALUES (?, ?, ?, ?, '2026-08-04T18:00:00.000Z')",
    )
    .bind(OWN_MESSAGE)
    .bind(person)
    .bind(value)
    .bind(reaction_key(OWN_MESSAGE, person, value).unwrap())
    .execute(pool)
    .await
    .unwrap();
}

fn item(id: &str) -> ChatConversationItemId {
    ChatConversationItemId::new(id).unwrap()
}

async fn stored(pool: &SqlitePool) -> Vec<(String, String)> {
    sqlx::query_as("SELECT person_id, emoji FROM chat_message_reactions ORDER BY person_id, emoji")
        .fetch_all(pool)
        .await
        .unwrap()
}

#[test]
fn a_toggle_adds_the_local_persons_reaction_and_a_second_removes_it() {
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
            let pool = seeded_pool().await;
            let message = toggle_reaction(&pool, DEVICE, &item(OWN_MESSAGE), THUMBS_UP)
                .await
                .unwrap();

            assert_eq!(message.reactions.len(), 1);
            assert_eq!(message.reactions[0].value, THUMBS_UP);
            assert_eq!(
                message.reactions[0].people,
                vec![ChatReactionPersonRead {
                    participant_id: LOCAL.to_string(),
                    display_name: None,
                    is_self: true,
                }]
            );
            let key: String = sqlx::query_scalar("SELECT sync_key FROM chat_message_reactions")
                .fetch_one(&pool)
                .await
                .unwrap();
            assert_eq!(key, reaction_key(OWN_MESSAGE, LOCAL, THUMBS_UP).unwrap());

            let message = toggle_reaction(&pool, DEVICE, &item(OWN_MESSAGE), THUMBS_UP)
                .await
                .unwrap();
            assert!(message.reactions.is_empty());
            assert!(stored(&pool).await.is_empty());
        });
}

#[test]
fn a_toggle_leaves_another_persons_reaction_and_reads_both_people() {
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
            let pool = seeded_pool().await;
            store_reaction(&pool, OTHER, THUMBS_UP).await;
            let message = toggle_reaction(&pool, DEVICE, &item(OWN_MESSAGE), THUMBS_UP)
                .await
                .unwrap();

            let people = &message.reactions[0].people;
            assert_eq!(people.len(), 2, "one value lists everyone who left it");
            assert_eq!(
                people[0].participant_id, OTHER,
                "earlier reactions come first"
            );
            assert!(!people[0].is_self);
            assert!(people[1].is_self);

            toggle_reaction(&pool, DEVICE, &item(OWN_MESSAGE), THUMBS_UP)
                .await
                .unwrap();
            assert_eq!(
                stored(&pool).await,
                vec![(OTHER.to_string(), THUMBS_UP.to_string())],
                "removing a reaction removes only the local person's own"
            );
        });
}

#[test]
fn a_toggle_refuses_a_malformed_value_and_a_new_value_past_the_cap() {
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
            let pool = seeded_pool().await;
            for value in ["👍", "emoji:", "emoji: 👍", "sticker:wave"] {
                let error = toggle_reaction(&pool, DEVICE, &item(OWN_MESSAGE), value)
                    .await
                    .unwrap_err();
                assert_eq!(error.code, ChatErrorCode::Validation, "{value}");
            }
            for index in 0..MAX_MESSAGE_REACTION_KINDS {
                store_reaction(&pool, OTHER, &format!("custom-emoji:kind-{index}")).await;
            }
            let error = toggle_reaction(&pool, DEVICE, &item(OWN_MESSAGE), THUMBS_UP)
                .await
                .unwrap_err();
            assert_eq!(error.code, ChatErrorCode::Validation);
            toggle_reaction(&pool, DEVICE, &item(OWN_MESSAGE), "custom-emoji:kind-0")
                .await
                .expect("a value the message already holds can still be added");
        });
}

#[test]
fn deleting_a_message_drops_the_authors_reactions_hides_the_rest_and_refuses_new_ones() {
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
            let pool = seeded_pool().await;
            store_reaction(&pool, OTHER, THUMBS_UP).await;
            toggle_reaction(&pool, DEVICE, &item(OWN_MESSAGE), "emoji:🎉")
                .await
                .unwrap();

            let deleted = delete_own_message(&pool, DEVICE, &item(OWN_MESSAGE))
                .await
                .unwrap();
            assert!(
                deleted.reactions.is_empty(),
                "a deleted message reads with no reactions"
            );
            assert_eq!(
                stored(&pool).await,
                vec![(OTHER.to_string(), THUMBS_UP.to_string())],
                "the author removes only their own reactions"
            );
            let error = toggle_reaction(&pool, DEVICE, &item(OWN_MESSAGE), THUMBS_UP)
                .await
                .unwrap_err();
            assert_eq!(error.code, ChatErrorCode::Conflict);
        });
}

#[test]
fn removing_a_message_row_removes_its_reactions() {
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
            let pool = seeded_pool().await;
            store_reaction(&pool, OTHER, THUMBS_UP).await;
            sqlx::query("DELETE FROM chat_conversation_items WHERE id = ?")
                .bind(OWN_MESSAGE)
                .execute(&pool)
                .await
                .unwrap();
            assert!(stored(&pool).await.is_empty());
        });
}
