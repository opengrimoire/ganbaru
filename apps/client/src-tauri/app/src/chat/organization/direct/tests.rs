//! Direct conversation reads and posts.

use super::super::tests::{migrated_pool, seed_test_channel};
use super::*;
use serde_json::json;

const DIRECT: &str = "conversation:direct";
/// The reading device; no shared space names it, so the fixture's conversations are personal.
const DEVICE: &str = "reader.desktop";

/// Seeds the channel fixture's project with direct conversation [`DIRECT`].
async fn seeded_pool() -> SqlitePool {
    let pool = migrated_pool().await;
    let now = now_timestamp().unwrap();
    seed_test_channel(&pool, &now).await;
    sqlx::query(
        "INSERT INTO chat_conversations
            (id, project_id, conversation_kind, last_activity_at, created_at, updated_at)
         VALUES (?, 'project:test', 'direct_message', ?, ?, ?)",
    )
    .bind(DIRECT)
    .bind(now.as_str())
    .bind(now.as_str())
    .bind(now.as_str())
    .execute(&pool)
    .await
    .unwrap();
    pool
}

fn post(command_id: &str, conversation_id: &str, markdown: &str) -> PostDirectMessageCommand {
    PostDirectMessageCommand {
        client_command_id: ChatCommandId::new(command_id).unwrap(),
        conversation_id: ChatConversationId::new(conversation_id).unwrap(),
        normalized_markdown: markdown.to_string(),
        rich_content: VersionedJson {
            schema_version: 1,
            value: json!({ "type": "doc", "content": [] }),
        },
    }
}

fn direct_id() -> ChatConversationId {
    ChatConversationId::new(DIRECT).unwrap()
}

#[test]
fn a_direct_post_lands_once_in_its_conversation_and_reads_back_in_order() {
    tauri::async_runtime::block_on(async {
        let pool = seeded_pool().await;
        let first = write_direct_message(&pool, &post("command:one", DIRECT, "hello"))
            .await
            .unwrap();
        let retried = write_direct_message(&pool, &post("command:one", DIRECT, "hello"))
            .await
            .unwrap();
        assert_eq!(retried.item_id, first.item_id);
        write_direct_message(&pool, &post("command:two", DIRECT, "again"))
            .await
            .unwrap();

        let page = read_direct_conversation_page(&pool, DEVICE, direct_id(), None, None)
            .await
            .unwrap();
        let texts: Vec<_> = page
            .messages
            .iter()
            .map(|message| message.normalized_markdown.as_str())
            .collect();
        assert_eq!(texts, ["hello", "again"]);
        assert!(
            page.messages
                .iter()
                .all(|message| message.conversation_id == direct_id())
        );
        assert_eq!(page.previous_cursor, None);
        assert!(page.revision > 1, "a post advances the conversation");
        assert_eq!(
            page.posting,
            DirectPosting::Allowed,
            "a personal conversation takes posts"
        );
    });
}

#[test]
fn a_direct_page_pages_back_by_cursor() {
    tauri::async_runtime::block_on(async {
        let pool = seeded_pool().await;
        for index in 0..3 {
            write_direct_message(
                &pool,
                &post(&format!("command:{index}"), DIRECT, &format!("m{index}")),
            )
            .await
            .unwrap();
        }
        let newest = read_direct_conversation_page(&pool, DEVICE, direct_id(), None, Some(2))
            .await
            .unwrap();
        let older = read_direct_conversation_page(
            &pool,
            DEVICE,
            direct_id(),
            newest.previous_cursor.as_deref(),
            Some(2),
        )
        .await
        .unwrap();
        let texts = |page: &ChatDirectConversationPageRead| {
            page.messages
                .iter()
                .map(|message| message.normalized_markdown.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(texts(&newest), ["m1", "m2"]);
        assert_eq!(texts(&older), ["m0"]);
    });
}

#[test]
fn the_direct_commands_refuse_a_channel_conversation_and_empty_text() {
    tauri::async_runtime::block_on(async {
        let pool = seeded_pool().await;
        let channel = ChatConversationId::new("conversation:test").unwrap();
        let read = read_direct_conversation_page(&pool, DEVICE, channel, None, None).await;
        assert_eq!(read.unwrap_err().code, ChatErrorCode::NotFound);
        let posted =
            write_direct_message(&pool, &post("command:c", "conversation:test", "hi")).await;
        assert_eq!(posted.unwrap_err().code, ChatErrorCode::NotFound);
        let empty = write_direct_message(&pool, &post("command:e", DIRECT, "  ")).await;
        assert_eq!(empty.unwrap_err().code, ChatErrorCode::Validation);
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM chat_conversation_items")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 0);
    });
}

#[test]
fn a_command_id_that_posted_elsewhere_is_refused() {
    tauri::async_runtime::block_on(async {
        let pool = seeded_pool().await;
        sqlx::query(
            "INSERT INTO chat_conversations
                (id, project_id, conversation_kind, last_activity_at, created_at, updated_at)
             VALUES ('conversation:other', 'project:test', 'direct_message',
                     '2026-08-04T19:00:00.000Z', '2026-08-04T19:00:00.000Z',
                     '2026-08-04T19:00:00.000Z')",
        )
        .execute(&pool)
        .await
        .unwrap();
        write_direct_message(&pool, &post("command:one", DIRECT, "hello"))
            .await
            .unwrap();
        let reused =
            write_direct_message(&pool, &post("command:one", "conversation:other", "hello")).await;
        assert_eq!(reused.unwrap_err().code, ChatErrorCode::Validation);
    });
}
