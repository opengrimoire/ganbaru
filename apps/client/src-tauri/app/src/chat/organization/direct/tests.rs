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
        attachment_ids: Vec::new(),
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

/// The attachment this device imported into the fixture project's working folder.
const ATTACHMENT: &str = "attachment:photo";

/// Seeds the fixture project's working folder with image attachment [`ATTACHMENT`].
async fn seed_attachment(pool: &SqlitePool) {
    sqlx::raw_sql(
        "INSERT INTO project_working_folders
             (id, project_id, display_name, kind, managed_relative_path)
         VALUES ('folder:test', 'project:test', 'Test', 'managed', 'projects/test');
         INSERT INTO chat_attachments
             (id, working_folder_id, kind, original_display_name, mime_type, byte_size,
              sha256, managed_relative_path, signature_kind, created_at)
         VALUES ('attachment:photo', 'folder:test', 'image', 'photo.png', 'image/png', 14,
                 '0000000000000000000000000000000000000000000000000000000000000000',
                 'assets/chat/attachments/photo.png', 'png', '2026-08-04T19:00:00.000Z');",
    )
    .execute(pool)
    .await
    .unwrap();
}

fn with_attachments(
    mut command: PostDirectMessageCommand,
    ids: &[&str],
) -> PostDirectMessageCommand {
    command.attachment_ids = ids
        .iter()
        .map(|id| ChatAttachmentId::new(*id).unwrap())
        .collect();
    command
}

#[test]
fn a_direct_post_carries_its_attachments_by_value_even_without_text() {
    tauri::async_runtime::block_on(async {
        let pool = seeded_pool().await;
        seed_attachment(&pool).await;
        let posted = write_direct_message(
            &pool,
            &with_attachments(post("command:photo", DIRECT, ""), &[ATTACHMENT]),
        )
        .await
        .unwrap();
        assert_eq!(
            posted.attachment_ids,
            [ChatAttachmentId::new(ATTACHMENT).unwrap()]
        );
        let stored: (String, String, String, i64) = sqlx::query_as(
            "SELECT reference.attachment_id, reference.working_folder_id,
                    reference.original_display_name, reference.byte_size
             FROM chat_communication_attachment_references reference
             JOIN chat_communication_message_revisions revision ON revision.id = reference.message_revision_id
             WHERE revision.message_item_id = ?",
        )
        .bind(posted.item_id.as_str())
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            stored,
            (
                ATTACHMENT.to_string(),
                "folder:test".to_string(),
                "photo.png".to_string(),
                14
            )
        );
        let page = read_direct_conversation_page(&pool, DEVICE, direct_id(), None, None)
            .await
            .unwrap();
        assert_eq!(page.messages[0].attachment_ids, posted.attachment_ids);
    });
}

#[test]
fn a_direct_post_refuses_unknown_and_repeated_attachments() {
    tauri::async_runtime::block_on(async {
        let pool = seeded_pool().await;
        seed_attachment(&pool).await;
        let unknown = write_direct_message(
            &pool,
            &with_attachments(
                post("command:unknown", DIRECT, "hi"),
                &["attachment:missing"],
            ),
        )
        .await;
        assert_eq!(unknown.unwrap_err().code, ChatErrorCode::Validation);
        let repeated = write_direct_message(
            &pool,
            &with_attachments(
                post("command:twice", DIRECT, "hi"),
                &[ATTACHMENT, ATTACHMENT],
            ),
        )
        .await;
        assert_eq!(repeated.unwrap_err().code, ChatErrorCode::Validation);
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM chat_conversation_items")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 0, "a refused post writes nothing");
    });
}

#[test]
fn a_direct_post_refuses_agents_references_reply_threads_and_schedules() {
    let base = json!({
        "clientCommandId": "command:one",
        "conversationId": DIRECT,
        "normalizedMarkdown": "hi",
        "richContent": { "schemaVersion": 1, "value": { "type": "doc", "content": [] } },
        "attachmentIds": [],
    });
    serde_json::from_value::<PostDirectMessageCommand>(base.clone()).unwrap();
    for (field, value) in [
        ("references", json!([])),
        ("replyThreadId", json!("thread:one")),
        ("scheduledFor", json!("2026-08-04T19:00:00.000Z")),
        ("invokedAgentId", json!("participant:agent")),
        ("channelId", json!("channel:test")),
    ] {
        let mut request = base.clone();
        request[field] = value;
        assert!(
            serde_json::from_value::<PostDirectMessageCommand>(request).is_err(),
            "a direct post refuses {field}"
        );
    }
}
