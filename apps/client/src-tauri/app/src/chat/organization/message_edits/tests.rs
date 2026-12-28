//! Editing and deleting your own messages.

use super::super::tests::{migrated_pool, seed_test_channel};
use super::super::{read_root_message_page, reads::read_reply_thread_page};
use super::*;
use serde_json::json;

/// The reading device; no shared space names it, so the fixture's channel is personal.
const DEVICE: &str = "reader.desktop";
/// The test vault's local person.
const LOCAL: &str = "person:S7Bvjk46dxXSAdVz0KpCN2LlXavWGiwC";
const ROOT: &str = "item:root";
const ROOT_REVISION: &str = "revision:root";
const REPLY: &str = "item:reply";
const AGENT_MESSAGE: &str = "item:agent";
const THREAD: &str = "reply-thread:root";
const ATTACHMENT: &str = "attachment:photo";

/// Inserts message `item_id` by `author` with text `markdown` into the fixture channel.
fn message_sql(
    item_id: &str,
    thread: Option<&str>,
    order_key: &str,
    author: &str,
    markdown: &str,
) -> String {
    let thread = thread.map_or_else(|| "NULL".to_string(), |thread| format!("'{thread}'"));
    format!(
        "INSERT INTO chat_conversation_items
             (id, conversation_id, reply_thread_id, item_kind, order_key, created_at)
         VALUES ('{item_id}', 'conversation:test', {thread}, 'message', '{order_key}',
                 '2026-08-04T19:00:00.000Z');
         INSERT INTO chat_communication_messages
             (item_id, author_participant_id, author_label_snapshot, created_at)
         VALUES ('{item_id}', '{author}', 'Author', '2026-08-04T19:00:00.000Z');
         INSERT INTO chat_communication_message_revisions
             (id, message_item_id, normalized_markdown, created_at)
         VALUES ('revision:{order_key}', '{item_id}', '{markdown}', '2026-08-04T19:00:00.000Z');
         UPDATE chat_communication_messages SET current_revision_id = 'revision:{order_key}'
         WHERE item_id = '{item_id}';"
    )
}

/// Seeds the fixture channel with the local person's root message [`ROOT`], which carries
/// attachment [`ATTACHMENT`] and has reply thread [`THREAD`] holding a collaborator's reply
/// [`REPLY`], and an agent's message [`AGENT_MESSAGE`].
async fn seeded_pool() -> SqlitePool {
    let pool = migrated_pool().await;
    let now = now_timestamp().unwrap();
    seed_test_channel(&pool, &now).await;
    let sql = format!(
        "INSERT INTO chat_participants
             (id, participant_kind, display_name, created_at, updated_at)
         VALUES ('participant:collaborator', 'human', 'Collaborator',
                 '2026-08-04T19:00:00.000Z', '2026-08-04T19:00:00.000Z'),
                ('participant:agent', 'ai_agent', 'Agent',
                 '2026-08-04T19:00:00.000Z', '2026-08-04T19:00:00.000Z');
         INSERT INTO project_working_folders
             (id, project_id, display_name, kind, managed_relative_path)
         VALUES ('folder:test', 'project:test', 'Test', 'managed', 'projects/test');
         INSERT INTO chat_attachments
             (id, working_folder_id, kind, original_display_name, mime_type, byte_size,
              sha256, managed_relative_path, signature_kind, created_at)
         VALUES ('{ATTACHMENT}', 'folder:test', 'image', 'photo.png', 'image/png', 14,
                 '0000000000000000000000000000000000000000000000000000000000000000',
                 'assets/chat/attachments/photo.png', 'png', '2026-08-04T19:00:00.000Z');
         {root}
         INSERT INTO chat_communication_attachment_references
             (message_revision_id, ordinal, attachment_id, working_folder_id, kind,
              original_display_name, mime_type, byte_size, sha256)
         SELECT 'revision:a1', 0, id, working_folder_id, kind, original_display_name,
                mime_type, byte_size, sha256
         FROM chat_attachments WHERE id = '{ATTACHMENT}';
         INSERT INTO chat_reply_threads
             (id, conversation_id, root_item_id, last_activity_at, created_at, updated_at)
         VALUES ('{THREAD}', 'conversation:test', '{ROOT}', '2026-08-04T19:00:00.000Z',
                 '2026-08-04T19:00:00.000Z', '2026-08-04T19:00:00.000Z');
         {reply}
         {agent}",
        root = message_sql(ROOT, None, "a1", LOCAL, "Original"),
        reply = message_sql(
            REPLY,
            Some(THREAD),
            "a2",
            "participant:collaborator",
            "Reply"
        ),
        agent = message_sql(AGENT_MESSAGE, None, "a3", "participant:agent", "Done"),
    );
    sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
        .execute(&pool)
        .await
        .unwrap();
    pool
}

fn item(id: &str) -> ChatConversationItemId {
    ChatConversationItemId::new(id).unwrap()
}

fn edit(item_id: &str, expected_revision_id: &str, markdown: &str) -> EditChatMessageCommand {
    EditChatMessageCommand {
        item_id: item(item_id),
        expected_revision_id: ChatMessageRevisionId::new(expected_revision_id).unwrap(),
        normalized_markdown: markdown.to_string(),
        rich_content: VersionedJson {
            schema_version: 1,
            value: json!({ "type": "doc", "content": [] }),
        },
        attachment_ids: Vec::new(),
        references: Vec::new(),
    }
}

async fn count(pool: &SqlitePool, sql: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_string()))
        .fetch_one(pool)
        .await
        .unwrap()
}

#[test]
fn an_edit_writes_a_new_revision_marked_edited_and_starts_no_work() {
    tokio::runtime::Runtime::new().expect("start a runtime").block_on(async {
        let pool = seeded_pool().await;
        let assignments = count(&pool, "SELECT COUNT(*) FROM chat_work_assignments").await;
        let mut request = edit(ROOT, "revision:a1", "Rewritten");
        request.attachment_ids = vec![ChatAttachmentId::new(ATTACHMENT).unwrap()];
        let edited = edit_own_message(&pool, DEVICE, &request).await.unwrap();

        assert_eq!(edited.normalized_markdown, "Rewritten");
        assert!(edited.edited_at.is_some());
        assert_ne!(edited.revision_id.as_str(), "revision:a1");
        assert_eq!(
            edited.attachment_ids, request.attachment_ids,
            "a kept attachment stays"
        );
        assert_eq!(
            count(&pool, "SELECT COUNT(*) FROM chat_work_assignments").await,
            assignments
        );
        let indexed: String = sqlx::query_scalar(
            "SELECT normalized_markdown FROM chat_communication_search_fts WHERE message_item_id = ?",
        )
        .bind(ROOT)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(indexed, "Rewritten");

        let stale = edit_own_message(&pool, DEVICE, &edit(ROOT, "revision:a1", "Again")).await;
        assert_eq!(stale.unwrap_err().code, ChatErrorCode::Conflict);
        let empty =
            edit_own_message(&pool, DEVICE, &edit(ROOT, edited.revision_id.as_str(), " ")).await;
        assert_eq!(empty.unwrap_err().code, ChatErrorCode::Validation);
    });
}

#[test]
fn a_delete_drops_the_content_and_attachments_and_keeps_the_reply_thread() {
    tokio::runtime::Runtime::new().expect("start a runtime").block_on(async {
        let pool = seeded_pool().await;
        let deleted = delete_own_message(&pool, DEVICE, &item(ROOT))
            .await
            .unwrap();

        assert!(deleted.deleted_at.is_some());
        assert_eq!(deleted.normalized_markdown, "");
        assert!(deleted.attachment_ids.is_empty());
        assert!(deleted.references.is_empty());
        let revisions = format!(
            "SELECT COUNT(*) FROM chat_communication_message_revisions WHERE message_item_id = '{ROOT}'"
        );
        assert_eq!(count(&pool, &revisions).await, 0);
        assert_eq!(
            count(
                &pool,
                "SELECT COUNT(*) FROM chat_communication_attachment_references"
            )
            .await,
            0
        );
        assert_eq!(
            count(
                &pool,
                "SELECT COUNT(*) FROM chat_attachments WHERE unreferenced_at IS NOT NULL"
            )
            .await,
            1,
            "the attachment file becomes reclaimable"
        );
        let search = format!(
            "SELECT COUNT(*) FROM chat_communication_search_fts WHERE message_item_id = '{ROOT}'"
        );
        assert_eq!(count(&pool, &search).await, 0);

        let page = read_root_message_page(
            &pool,
            &ChatConversationId::new("conversation:test").unwrap(),
            None,
            None,
        )
        .await
        .unwrap();
        let root = page
            .messages
            .iter()
            .find(|message| message.item_id == item(ROOT))
            .unwrap();
        assert!(root.deleted_at.is_some());
        assert!(
            root.reply_thread.is_some(),
            "the placeholder keeps its reply thread"
        );
        let thread =
            read_reply_thread_page(&pool, &ChatReplyThreadId::new(THREAD).unwrap(), None, 50)
                .await
                .unwrap();
        assert!(thread.root_message.deleted_at.is_some());
        assert_eq!(thread.replies.len(), 1);
        assert_eq!(thread.replies[0].normalized_markdown, "Reply");

        let again = delete_own_message(&pool, DEVICE, &item(ROOT))
            .await
            .unwrap();
        assert_eq!(again.deleted_at, deleted.deleted_at);
        let edited = edit_own_message(&pool, DEVICE, &edit(ROOT, ROOT_REVISION, "Back")).await;
        assert_eq!(edited.unwrap_err().code, ChatErrorCode::Conflict);
    });
}

#[test]
fn only_the_local_person_changes_their_own_messages() {
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
            let pool = seeded_pool().await;
            for (item_id, revision) in [(REPLY, "revision:a2"), (AGENT_MESSAGE, "revision:a3")] {
                let edited =
                    edit_own_message(&pool, DEVICE, &edit(item_id, revision, "Mine now")).await;
                assert_eq!(edited.unwrap_err().code, ChatErrorCode::Permission);
                let deleted = delete_own_message(&pool, DEVICE, &item(item_id)).await;
                assert_eq!(deleted.unwrap_err().code, ChatErrorCode::Permission);
            }
            assert_eq!(
                count(
                    &pool,
                    "SELECT COUNT(*) FROM chat_communication_messages WHERE deleted_at IS NOT NULL"
                )
                .await,
                0
            );
            let missing = delete_own_message(&pool, DEVICE, &item("item:missing")).await;
            assert_eq!(missing.unwrap_err().code, ChatErrorCode::NotFound);
        });
}
