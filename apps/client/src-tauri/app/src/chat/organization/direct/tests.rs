//! Direct conversation reads and posts.

use super::super::tests::{migrated_pool, seed_test_channel};
use super::*;
use ganbaru_chat::coordination::contracts::UpdateScheduledChatMessageCommand;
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

/// Writes `request` as a post sent now.
async fn write(
    pool: &SqlitePool,
    request: &PostDirectMessageCommand,
) -> ChatResult<ChatMessageRead> {
    write_direct_message(pool, request, None).await
}

#[test]
fn a_direct_post_lands_once_in_its_conversation_and_reads_back_in_order() {
    tauri::async_runtime::block_on(async {
        let pool = seeded_pool().await;
        let first = write(&pool, &post("command:one", DIRECT, "hello"))
            .await
            .unwrap();
        let retried = write(&pool, &post("command:one", DIRECT, "hello"))
            .await
            .unwrap();
        assert_eq!(retried.item_id, first.item_id);
        write(&pool, &post("command:two", DIRECT, "again"))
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
            write(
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
        let posted = write(&pool, &post("command:c", "conversation:test", "hi")).await;
        assert_eq!(posted.unwrap_err().code, ChatErrorCode::NotFound);
        let empty = write(&pool, &post("command:e", DIRECT, "  ")).await;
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
        write(&pool, &post("command:one", DIRECT, "hello"))
            .await
            .unwrap();
        let reused = write(&pool, &post("command:one", "conversation:other", "hello")).await;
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
        let posted = write(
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
        let unknown = write(
            &pool,
            &with_attachments(
                post("command:unknown", DIRECT, "hi"),
                &["attachment:missing"],
            ),
        )
        .await;
        assert_eq!(unknown.unwrap_err().code, ChatErrorCode::Validation);
        let repeated = write(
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

/// The scheduled direct message the tests store.
const SCHEDULED: &str = "scheduled:direct";

/// A delivery time an hour after the current time.
fn in_an_hour() -> UtcTimestamp {
    let at = chrono::Utc::now() + chrono::Duration::hours(1);
    UtcTimestamp::new(at.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()).unwrap()
}

fn scheduled_id() -> ChatScheduledMessageId {
    ChatScheduledMessageId::new(SCHEDULED).unwrap()
}

/// Schedules `message` as [`SCHEDULED`] from [`DEVICE`] an hour from now.
async fn schedule(
    pool: &SqlitePool,
    message: PostDirectMessageCommand,
) -> ChatResult<ChatScheduledMessageRead> {
    scheduling::schedule_direct_message(
        pool,
        DEVICE,
        ScheduleDirectMessageCommand {
            scheduled_message_id: scheduled_id(),
            scheduled_for: in_an_hour(),
            message,
            recurrence: None,
        },
    )
    .await
}

fn scheduled_edit(markdown: &str) -> UpdateScheduledChatMessageCommand {
    let content = post("command:unused", DIRECT, markdown);
    UpdateScheduledChatMessageCommand {
        scheduled_message_id: scheduled_id(),
        scheduled_for: in_an_hour(),
        normalized_markdown: content.normalized_markdown,
        rich_content: content.rich_content,
        attachment_ids: Vec::new(),
        references: Vec::new(),
        also_send_to_channel: false,
        recurrence: None,
    }
}

#[test]
fn a_scheduled_direct_message_is_listed_by_its_conversation_until_it_is_cancelled() {
    tauri::async_runtime::block_on(async {
        let pool = seeded_pool().await;
        seed_attachment(&pool).await;
        let stored = schedule(
            &pool,
            with_attachments(post("command:later", DIRECT, "later"), &[ATTACHMENT]),
        )
        .await
        .unwrap();
        assert_eq!(stored.channel_id, None);
        assert_eq!(stored.direct_conversation_id, Some(direct_id()));
        assert_eq!(stored.reply_thread_id, None);
        assert!(stored.references.is_empty());
        assert!(!stored.also_send_to_channel);
        assert_eq!(
            stored.attachment_ids,
            [ChatAttachmentId::new(ATTACHMENT).unwrap()]
        );
        let executor: String = sqlx::query_scalar(
            "SELECT executing_device_id FROM chat_scheduled_messages WHERE id = ?",
        )
        .bind(SCHEDULED)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(executor, DEVICE);

        let listed = scheduling::list_scheduled_direct_messages(&pool, &direct_id())
            .await
            .unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, scheduled_id());

        scheduling::remove_scheduled_message(&pool, &scheduled_id())
            .await
            .unwrap();
        let listed = scheduling::list_scheduled_direct_messages(&pool, &direct_id())
            .await
            .unwrap();
        assert!(listed.is_empty());
        let references: i64 =
            sqlx::query_scalar("SELECT count(*) FROM chat_scheduled_message_attachment_references")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(references, 0);
    });
}

#[test]
fn scheduling_a_direct_message_refuses_a_channel_conversation_and_empty_text() {
    tauri::async_runtime::block_on(async {
        let pool = seeded_pool().await;
        let channel = schedule(&pool, post("command:c", "conversation:test", "hi")).await;
        assert_eq!(channel.unwrap_err().code, ChatErrorCode::NotFound);
        let empty = schedule(&pool, post("command:e", DIRECT, " ")).await;
        assert_eq!(empty.unwrap_err().code, ChatErrorCode::Validation);
        let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM chat_scheduled_messages")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(rows, 0);
    });
}

#[test]
fn editing_a_scheduled_direct_message_keeps_its_conversation_and_refuses_channel_choices() {
    tauri::async_runtime::block_on(async {
        let pool = seeded_pool().await;
        schedule(&pool, post("command:later", DIRECT, "draft"))
            .await
            .unwrap();
        let now = now_timestamp().unwrap();

        let mut mentioning = scheduled_edit("hi");
        mentioning.references = vec![ChatMessageReference::Channel {
            metadata: ChatReferenceMetadata {
                reference_id: ChatMessageReferenceId::new("reference:channel").unwrap(),
                label_snapshot: "test".to_string(),
                start_offset: 0,
                end_offset: 5,
                plain_text_projection: "#test".to_string(),
            },
            channel_id: ChatChannelId::new("channel:test").unwrap(),
        }];
        let refused = scheduling::apply_scheduled_update(&pool, mentioning, &now).await;
        assert_eq!(refused.unwrap_err().field.as_deref(), Some("references"));
        let mut also = scheduled_edit("hi");
        also.also_send_to_channel = true;
        let refused = scheduling::apply_scheduled_update(&pool, also, &now).await;
        assert_eq!(
            refused.unwrap_err().field.as_deref(),
            Some("alsoSendToChannel")
        );

        let edited = scheduling::apply_scheduled_update(&pool, scheduled_edit("final"), &now)
            .await
            .unwrap();
        assert_eq!(edited.normalized_markdown, "final");
        assert_eq!(edited.direct_conversation_id, Some(direct_id()));
        let stored: PostDirectMessageCommand = serde_json::from_str(
            &sqlx::query_scalar::<_, String>(
                "SELECT request_data FROM chat_scheduled_messages WHERE id = ?",
            )
            .bind(SCHEDULED)
            .fetch_one(&pool)
            .await
            .unwrap(),
        )
        .unwrap();
        assert_eq!(stored.client_command_id.as_str(), "command:later");
        assert_eq!(stored.conversation_id, direct_id());
        assert_eq!(stored.normalized_markdown, "final");
    });
}

/// Claims [`SCHEDULED`] for an immediate send on [`DEVICE`] under `claim_token`.
async fn claim(pool: &SqlitePool, claim_token: &str) {
    scheduling::claim_scheduled_message_for_immediate_send(
        pool,
        &scheduled_id(),
        DEVICE,
        &now_timestamp().unwrap(),
        claim_token,
    )
    .await
    .unwrap();
}

#[test]
fn a_scheduled_direct_message_posts_its_stored_attachments_once_and_is_removed() {
    tauri::async_runtime::block_on(async {
        let pool = seeded_pool().await;
        seed_attachment(&pool).await;
        let request = with_attachments(post("command:later", DIRECT, "later"), &[ATTACHMENT]);
        schedule(&pool, request.clone()).await.unwrap();
        claim(&pool, "claim:a").await;
        let id = scheduled_id();
        let send = ScheduledSend {
            scheduled_message_id: &id,
            claim_token: "claim:a",
            occurrence: None,
        };

        let PostOutcome::Posted(posted) =
            post_scheduled_direct_message(&pool, DEVICE, &request, send)
                .await
                .unwrap()
        else {
            panic!("a matching scheduled direct message was refused");
        };

        let person_id = ganbaru_chat::local_participant::local_participant_id(&pool)
            .await
            .unwrap();
        let expected =
            scheduled_post_ids(&person_id, SCHEDULED, ScheduledPostTarget::Message, None).unwrap();
        assert_eq!(posted.item_id, expected.item_id);
        assert_eq!(posted.conversation_id, direct_id());
        assert_eq!(
            posted.attachment_ids,
            [ChatAttachmentId::new(ATTACHMENT).unwrap()]
        );
        let copied: (String, String) = sqlx::query_as(
            "SELECT message_revision_id, original_display_name
             FROM chat_communication_attachment_references",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            copied,
            (
                expected.revision_id.as_str().to_owned(),
                "photo.png".to_owned()
            )
        );
        let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM chat_scheduled_messages")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(rows, 0, "a one-time message is gone once it posts");

        let repeated = write_direct_message(&pool, &request, Some(send))
            .await
            .unwrap();
        assert_eq!(repeated.item_id, expected.item_id);
        let items: i64 = sqlx::query_scalar("SELECT count(*) FROM chat_conversation_items")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(items, 1);
    });
}

#[test]
fn a_scheduled_direct_request_for_another_conversation_fails_visibly() {
    tauri::async_runtime::block_on(async {
        let pool = seeded_pool().await;
        let request = post("command:later", DIRECT, "later");
        schedule(&pool, request.clone()).await.unwrap();
        claim(&pool, "claim:a").await;
        let id = scheduled_id();
        let send = ScheduledSend {
            scheduled_message_id: &id,
            claim_token: "claim:a",
            occurrence: None,
        };
        let mut foreign = request.clone();
        foreign.conversation_id = ChatConversationId::new("conversation:other").unwrap();

        let outcome = post_scheduled_direct_message(&pool, DEVICE, &foreign, send)
            .await
            .unwrap();

        assert!(matches!(outcome, PostOutcome::Refused(_)));
        let (failed, claimed): (bool, bool) = sqlx::query_as(
            "SELECT scheduled.failed_at IS NOT NULL, dispatch.claim_token IS NOT NULL
             FROM chat_scheduled_messages scheduled
             JOIN chat_scheduled_message_dispatch dispatch
               ON dispatch.scheduled_message_id = scheduled.id",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(failed, "the refusal shows as a failed message");
        assert!(!claimed, "the refusal releases the claim");
        let items: i64 = sqlx::query_scalar("SELECT count(*) FROM chat_conversation_items")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(items, 0);
    });
}
