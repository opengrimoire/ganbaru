//! Direct conversation reads and posts.

use super::super::tests::{migrated_pool, seed_test_channel};
use super::*;
use ganbaru_chat::coordination::contracts::{
    ChatScheduledMessageState, EditChatMessageCommand, UpdateScheduledChatMessageCommand,
};
use ganbaru_chat_contracts::models::{NotesPageId, ProjectTaskId};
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
        references: Vec::new(),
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
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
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
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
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
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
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
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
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
    tokio::runtime::Runtime::new().expect("start a runtime").block_on(async {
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
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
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
fn a_direct_post_refuses_agents_reply_threads_and_schedules() {
    let base = json!({
        "clientCommandId": "command:one",
        "conversationId": DIRECT,
        "normalizedMarkdown": "hi",
        "richContent": { "schemaVersion": 1, "value": { "type": "doc", "content": [] } },
        "attachmentIds": [],
    });
    serde_json::from_value::<PostDirectMessageCommand>(base.clone()).unwrap();
    for (field, value) in [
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
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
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
            let references: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM chat_scheduled_message_attachment_references",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(references, 0);
        });
}

#[test]
fn scheduling_a_direct_message_refuses_a_channel_conversation_and_empty_text() {
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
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
fn editing_a_scheduled_direct_message_keeps_its_conversation_and_refuses_another_persons_mention() {
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
            let pool = seeded_pool().await;
            schedule(&pool, post("command:later", DIRECT, "draft"))
                .await
                .unwrap();
            let now = now_timestamp().unwrap();

            let mut mentioning = scheduled_edit("@someone");
            mentioning.references = vec![mention(OUTSIDER)];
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
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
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
                unattended: None,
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
                scheduled_post_ids(&person_id, SCHEDULED, ScheduledPostTarget::Message, None)
                    .unwrap();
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
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
            let pool = seeded_pool().await;
            let request = post("command:later", DIRECT, "later");
            schedule(&pool, request.clone()).await.unwrap();
            claim(&pool, "claim:a").await;
            let id = scheduled_id();
            let send = ScheduledSend {
                scheduled_message_id: &id,
                claim_token: "claim:a",
                occurrence: None,
                unattended: None,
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

#[test]
fn a_scheduled_direct_message_mentions_a_reader_and_refuses_one_who_no_longer_reads_at_send() {
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
            let pool = seeded_pool().await;
            let outsider = schedule(&pool, {
                let mut request = post("command:outsider", DIRECT, "@someone");
                request.references = vec![mention(OUTSIDER)];
                request
            })
            .await;
            assert_eq!(
                outsider.unwrap_err().field.as_deref(),
                Some("references"),
                "scheduling checks that the person reads the conversation"
            );

            // Only the local person reads this personal fixture.
            let author = local_participant_id(&pool).await.unwrap();
            let mut request = post("command:later", DIRECT, "@someone");
            request.references = vec![mention(&author)];
            let stored = schedule(&pool, request.clone()).await.unwrap();
            assert!(matches!(
                &stored.references[..],
                [ChatMessageReference::Participant { participant_id, .. }]
                    if participant_id.as_str() == author
            ));
            let columns: (Option<String>, Option<String>) = sqlx::query_as(
                "SELECT person_id, participant_id FROM chat_scheduled_message_references",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(columns, (Some(author.clone()), None));

            // The person stops reading the conversation before the send.
            sqlx::query("UPDATE chat_scheduled_message_references SET person_id = ?")
                .bind(OUTSIDER)
                .execute(&pool)
                .await
                .unwrap();
            let mut stale = request.clone();
            stale.references = vec![mention(OUTSIDER)];
            claim(&pool, "claim:a").await;
            let id = scheduled_id();
            let send = ScheduledSend {
                scheduled_message_id: &id,
                claim_token: "claim:a",
                occurrence: None,
                unattended: None,
            };
            let Err(refused) = post_scheduled_direct_message(&pool, DEVICE, &stale, send).await
            else {
                panic!("a send mentioning someone who no longer reads posted");
            };
            assert_eq!(refused.field.as_deref(), Some("references"));
            let items: i64 = sqlx::query_scalar("SELECT count(*) FROM chat_conversation_items")
                .fetch_one(&pool)
                .await
                .unwrap();
            assert_eq!(items, 0, "a refused send posts nothing");
        });
}

/// Puts one message in the fixture channel, whose history a channel link reads from.
async fn seed_channel_message(pool: &SqlitePool) {
    let author = local_participant_id(pool).await.unwrap();
    let now = now_timestamp().unwrap();
    for statement in [
        "INSERT INTO chat_conversation_items
            (id, conversation_id, reply_thread_id, item_kind, order_key, created_at)
         VALUES ('item:channel', 'conversation:test', NULL, 'message', 'a0', ?1)",
        "INSERT INTO chat_communication_messages
            (item_id, author_participant_id, author_label_snapshot, created_at)
         VALUES ('item:channel', ?2, 'Me', ?1)",
        "INSERT INTO chat_communication_message_revisions
            (id, message_item_id, normalized_markdown, rich_content_schema_version,
             rich_content_data, created_at)
         VALUES ('revision:channel', 'item:channel', 'hello', 1, '{}', ?1)",
        "UPDATE chat_communication_messages SET current_revision_id = 'revision:channel'
         WHERE item_id = 'item:channel'",
    ] {
        sqlx::query(statement)
            .bind(now.as_str())
            .bind(&author)
            .execute(pool)
            .await
            .unwrap();
    }
}

/// A link to the fixture channel as the whole text `#general`.
fn channel_link() -> ChatMessageReference {
    ChatMessageReference::Channel {
        metadata: ChatReferenceMetadata {
            reference_id: ChatMessageReferenceId::new("reference:channel").unwrap(),
            label_snapshot: "general".to_string(),
            start_offset: 0,
            end_offset: 8,
            plain_text_projection: "#general".to_string(),
        },
        channel_id: ChatChannelId::new("channel:test").unwrap(),
    }
}

/// A person who does not read the fixture's conversations.
const OUTSIDER: &str = "person:Outsider000000000000000000000000";

/// A mention of `participant_id` as the whole text `@someone`.
fn mention(participant_id: &str) -> ChatMessageReference {
    ChatMessageReference::Participant {
        metadata: ChatReferenceMetadata {
            reference_id: ChatMessageReferenceId::new("reference:mention").unwrap(),
            label_snapshot: "someone".to_string(),
            start_offset: 0,
            end_offset: 8,
            plain_text_projection: "@someone".to_string(),
        },
        participant_id: ChatParticipantId::new(participant_id).unwrap(),
        participant_kind: ChatParticipantKind::Human,
    }
}

#[test]
fn a_direct_post_links_a_project_channel_and_reads_the_link_back() {
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
            let pool = seeded_pool().await;
            seed_channel_message(&pool).await;
            let mut request = post("command:link", DIRECT, "#general");
            request.references = vec![channel_link()];
            let posted = write(&pool, &request).await.unwrap();
            assert_eq!(posted.references.len(), 1);
            let ChatMessageReference::Channel { channel_id, .. } = &posted.references[0] else {
                panic!("the link reads back as a channel");
            };
            assert_eq!(channel_id.as_str(), "channel:test");
            let destination: String = sqlx::query_scalar(
                "SELECT destination_conversation_id FROM chat_channel_reference_targets",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(destination, DIRECT);
            let title: String =
                sqlx::query_scalar("SELECT name FROM chat_channels WHERE id = 'channel:test'")
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            assert_eq!(posted.reference_targets.len(), 1);
            assert_eq!(
                posted.reference_targets[0].title.as_deref(),
                Some(title.as_str())
            );

            // A link whose channel is not on this device reads with no title, so it shows as unavailable.
            sqlx::query(
                "INSERT INTO chat_message_references
                (id, message_revision_id, reference_kind, label_snapshot, plain_text_projection,
                 start_offset, end_offset, ordinal, created_at)
             SELECT 'reference:elsewhere', message_revision_id, reference_kind, label_snapshot,
                    plain_text_projection, start_offset, end_offset, 1, created_at
             FROM chat_message_references;
             INSERT INTO chat_channel_reference_targets
                (reference_id, channel_id, source_conversation_id, destination_conversation_id)
             SELECT 'reference:elsewhere', 'channel:elsewhere', source_conversation_id,
                    destination_conversation_id
             FROM chat_channel_reference_targets;",
            )
            .execute(&pool)
            .await
            .unwrap();
            let targets = super::super::read_message(&pool, &posted.item_id)
                .await
                .unwrap()
                .reference_targets;
            assert_eq!(targets.len(), 2);
            assert_eq!(targets[1].title, None);
        });
}

#[test]
fn a_direct_post_mentions_only_its_people_and_refuses_links_outside_its_text() {
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
            let pool = seeded_pool().await;
            seed_channel_message(&pool).await;
            let mut outsider = post("command:outsider", DIRECT, "@someone");
            outsider.references = vec![mention(OUTSIDER)];
            let refused = write(&pool, &outsider).await.unwrap_err();
            assert_eq!(refused.field.as_deref(), Some("references"));
            let ChatMessageReference::Participant {
                metadata,
                participant_id,
                ..
            } = mention(OUTSIDER)
            else {
                unreachable!()
            };
            let mut agent = post("command:agent", DIRECT, "@someone");
            agent.references = vec![ChatMessageReference::Participant {
                metadata,
                participant_id,
                participant_kind: ChatParticipantKind::AiAgent,
            }];
            let refused = write(&pool, &agent).await.unwrap_err();
            assert_eq!(refused.field.as_deref(), Some("references"));
            let mut outside = post("command:outside", DIRECT, "#gen");
            outside.references = vec![channel_link()];
            let refused = write(&pool, &outside).await.unwrap_err();
            assert_eq!(refused.field.as_deref(), Some("references"));
            let count: i64 = sqlx::query_scalar("SELECT count(*) FROM chat_message_references")
                .fetch_one(&pool)
                .await
                .unwrap();
            assert_eq!(count, 0, "a refused post writes no reference");

            // Only the local person reads this personal fixture, so mentioning them posts.
            let author = local_participant_id(&pool).await.unwrap();
            let mut mentioning = post("command:mention", DIRECT, "@someone");
            mentioning.references = vec![mention(&author)];
            let posted = write(&pool, &mentioning).await.unwrap();
            assert!(matches!(
                &posted.references[..],
                [ChatMessageReference::Participant { participant_id, .. }]
                    if participant_id.as_str() == author
            ));
        });
}

#[test]
fn a_scheduled_direct_message_keeps_its_channel_link_through_an_edit() {
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
            let pool = seeded_pool().await;
            seed_channel_message(&pool).await;
            let mut message = post("command:later", DIRECT, "#general");
            message.references = vec![channel_link()];
            let stored = schedule(&pool, message).await.unwrap();
            assert_eq!(stored.references.len(), 1);
            let now = now_timestamp().unwrap();
            let mut edit = scheduled_edit("#general");
            edit.references = vec![channel_link()];
            let edited = scheduling::apply_scheduled_update(&pool, edit, &now)
                .await
                .unwrap();
            assert_eq!(edited.references.len(), 1);
            let stored: i64 =
                sqlx::query_scalar("SELECT count(*) FROM chat_scheduled_message_references")
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            assert_eq!(stored, 1);
        });
}

/// Seeds an open task `task:ship` titled `Ship` and a page `page:plan` titled `Plan` in the
/// fixture project, an archived task, a trashed page, and a task and page of another project.
async fn seed_tasks_and_pages(pool: &SqlitePool) {
    sqlx::raw_sql(
        "INSERT INTO projects (id, name) VALUES ('project:other', 'Other');
         INSERT INTO project_sections (id, project_id, name, created_at, updated_at, order_key)
         VALUES ('section:test', 'project:test', 'Backlog', '2026-01-01T00:00:00.000Z',
                 '2026-01-01T00:00:00.000Z', 'a1'),
                ('section:other', 'project:other', 'Backlog', '2026-01-01T00:00:00.000Z',
                 '2026-01-01T00:00:00.000Z', 'a1');
         INSERT INTO project_statuses
            (id, project_id, name, category, terminal, created_at, updated_at, order_key)
         VALUES ('status:test', 'project:test', 'Open', 'not_started', 0,
                 '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z', 'a1'),
                ('status:other', 'project:other', 'Open', 'not_started', 0,
                 '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z', 'a1');
         INSERT INTO project_tasks
            (id, project_id, section_id, status_id, title, section_order_key, status_order_key,
             archived_at, created_at, updated_at)
         VALUES ('task:ship', 'project:test', 'section:test', 'status:test', 'Ship', 'a1', 'a1',
                 NULL, '2026-01-01T00:00:00.000Z', '2026-01-02T00:00:00.000Z'),
                ('task:shipped', 'project:test', 'section:test', 'status:test', 'Shipped', 'a2',
                 'a2', '2026-01-03T00:00:00.000Z', '2026-01-01T00:00:00.000Z',
                 '2026-01-01T00:00:00.000Z'),
                ('task:away', 'project:other', 'section:other', 'status:other', 'Ship away', 'a1',
                 'a1', NULL, '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z');
         INSERT INTO notes_pages (id, project_id, title, in_trash, trashed_time)
         VALUES ('page:plan', 'project:test', 'Plan', 0, NULL),
                ('page:trashed', 'project:test', 'Plan old', 1, '2026-01-03T00:00:00.000Z'),
                ('page:blank', 'project:test', '', 0, NULL),
                ('page:away', 'project:other', 'Plan away', 0, NULL);",
    )
    .execute(pool)
    .await
    .unwrap();
}

fn link_metadata(id: &str, label: &str, start: u64) -> ChatReferenceMetadata {
    ChatReferenceMetadata {
        reference_id: ChatMessageReferenceId::new(id).unwrap(),
        label_snapshot: label.to_string(),
        start_offset: start,
        end_offset: start + 1 + label.chars().count() as u64,
        plain_text_projection: format!("#{label}"),
    }
}

/// A link to task `task_id` as `#Ship` at the start of the text.
fn task_link(task_id: &str) -> ChatMessageReference {
    ChatMessageReference::Task {
        metadata: link_metadata("reference:task", "Ship", 0),
        task_id: ProjectTaskId::new(task_id).unwrap(),
    }
}

/// A link to page `page_id` as `#Plan` after `#Ship `.
fn page_link(page_id: &str) -> ChatMessageReference {
    ChatMessageReference::NotesPage {
        metadata: link_metadata("reference:page", "Plan", 6),
        page_id: NotesPageId::new(page_id).unwrap(),
    }
}

#[test]
fn a_direct_post_links_a_task_and_a_page_and_reads_their_current_titles() {
    tokio::runtime::Runtime::new().expect("start a runtime").block_on(async {
        let pool = seeded_pool().await;
        seed_tasks_and_pages(&pool).await;
        let mut request = post("command:items", DIRECT, "#Ship #Plan");
        request.references = vec![task_link("task:ship"), page_link("page:plan")];
        let posted = write(&pool, &request).await.unwrap();
        assert!(
            matches!(&posted.references[0], ChatMessageReference::Task { task_id, .. } if task_id.as_str() == "task:ship")
        );
        assert!(
            matches!(&posted.references[1], ChatMessageReference::NotesPage { page_id, .. } if page_id.as_str() == "page:plan")
        );
        let titles = posted
            .reference_targets
            .iter()
            .map(|target| target.title.as_deref())
            .collect::<Vec<_>>();
        assert_eq!(titles, [Some("Ship"), Some("Plan")]);

        // A rename shows on the next read; a page moved to the trash reads as unavailable.
        sqlx::raw_sql(
            "UPDATE project_tasks SET title = 'Ship it' WHERE id = 'task:ship';
             UPDATE notes_pages SET in_trash = 1, trashed_time = '2026-01-04T00:00:00.000Z'
             WHERE id = 'page:plan';",
        )
        .execute(&pool)
        .await
        .unwrap();
        let targets = super::super::read_message(&pool, &posted.item_id)
            .await
            .unwrap()
            .reference_targets;
        let titles = targets
            .iter()
            .map(|target| target.title.as_deref())
            .collect::<Vec<_>>();
        assert_eq!(titles, [Some("Ship it"), None]);
    });
}

#[test]
fn a_post_refuses_a_task_or_page_of_another_project_or_no_longer_open() {
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
            let pool = seeded_pool().await;
            seed_tasks_and_pages(&pool).await;
            for (command, reference) in [
                ("command:away-task", task_link("task:away")),
                ("command:archived-task", task_link("task:shipped")),
                ("command:missing-task", task_link("task:missing")),
                ("command:away-page", page_link("page:away")),
                ("command:trashed-page", page_link("page:trashed")),
            ] {
                let mut request = post(command, DIRECT, "#Ship #Plan");
                request.references = vec![reference];
                let refused = write(&pool, &request).await.unwrap_err();
                assert_eq!(refused.field.as_deref(), Some("references"), "{command}");
            }
            let count: i64 = sqlx::query_scalar(
                "SELECT (SELECT count(*) FROM chat_task_reference_targets)
                  + (SELECT count(*) FROM chat_notes_page_reference_targets)",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(count, 0, "a refused post writes no link");
        });
}

#[test]
fn a_scheduled_direct_message_keeps_its_task_and_page_links() {
    tokio::runtime::Runtime::new().expect("start a runtime").block_on(async {
        let pool = seeded_pool().await;
        seed_tasks_and_pages(&pool).await;
        let mut message = post("command:later", DIRECT, "#Ship #Plan");
        message.references = vec![task_link("task:ship"), page_link("page:plan")];
        let stored = schedule(&pool, message).await.unwrap();
        assert!(
            matches!(&stored.references[0], ChatMessageReference::Task { task_id, .. } if task_id.as_str() == "task:ship")
        );
        assert!(
            matches!(&stored.references[1], ChatMessageReference::NotesPage { page_id, .. } if page_id.as_str() == "page:plan")
        );
        let rows: Vec<(Option<String>, Option<String>)> = sqlx::query_as(
            "SELECT task_id, page_id FROM chat_scheduled_message_references ORDER BY start_offset",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(
            rows,
            [
                (Some("task:ship".to_string()), None),
                (None, Some("page:plan".to_string()))
            ]
        );
    });
}

#[test]
fn the_reference_search_lists_open_titled_items_of_the_project_only() {
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
            let pool = seeded_pool().await;
            seed_tasks_and_pages(&pool).await;
            let items = crate::chat::channels::search_reference_items(&pool, "project:test", "")
                .await
                .unwrap();
            let ids = |entries: &[crate::chat::channels::ChatReferenceItem]| {
                entries
                    .iter()
                    .map(|entry| entry.id.clone())
                    .collect::<Vec<_>>()
            };
            assert_eq!(ids(&items.tasks), ["task:ship"]);
            assert_eq!(ids(&items.pages), ["page:plan"]);
            let none =
                crate::chat::channels::search_reference_items(&pool, "project:test", "PLAN X")
                    .await
                    .unwrap();
            assert!(none.tasks.is_empty() && none.pages.is_empty());
            let matched =
                crate::chat::channels::search_reference_items(&pool, "project:test", "sHi")
                    .await
                    .unwrap();
            assert_eq!(ids(&matched.tasks), ["task:ship"]);
            assert!(matched.pages.is_empty());
        });
}

/// A copy of `message` whose verified author is `person_key` as a person, or as their published
/// agent, created at `created_at`.
fn authored(
    message: &ChatMessageRead,
    person_key: &str,
    kind: ChatSharedAuthorKind,
    created_at: &str,
) -> ChatMessageRead {
    ChatMessageRead {
        shared_author: Some(ChatSharedAuthorRead {
            participant_id: Some("participant:bob".to_owned()),
            display_name: Some("Bob".to_owned()),
            published_name: None,
            full_name: None,
            kind,
            person_key: Some(person_key.to_owned()),
            hue: None,
            owner_name: None,
            is_self: false,
            standing: ChatSharedAuthorStanding::Member,
        }),
        created_at: UtcTimestamp::new(created_at).unwrap(),
        ..message.clone()
    }
}

#[test]
fn a_blocked_persons_messages_after_the_block_are_hidden_and_earlier_ones_stay() {
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
            let pool = seeded_pool().await;
            let message = write(&pool, &post("command:one", DIRECT, "hello"))
                .await
                .unwrap();
            let since = DateTime::parse_from_rfc3339("2026-12-01T12:00:00.000Z")
                .unwrap()
                .with_timezone(&Utc);
            let blocked = HashMap::from([("bob-key".to_owned(), since)]);
            let before = "2026-12-01T11:59:59.000Z";
            let after = "2026-12-01T12:00:01.000Z";

            let person = ChatSharedAuthorKind::Person;
            let agent = ChatSharedAuthorKind::PublishedAgent;
            assert!(!posted_after_block(
                &authored(&message, "bob-key", person, before),
                &blocked
            ));
            assert!(posted_after_block(
                &authored(&message, "bob-key", person, after),
                &blocked
            ));
            // Their published agent follows the same rule.
            assert!(posted_after_block(
                &authored(&message, "bob-key", agent, after),
                &blocked
            ));
            assert!(!posted_after_block(
                &authored(&message, "bob-key", agent, before),
                &blocked
            ));
            // Someone else, and a message with no verified author, always show.
            assert!(!posted_after_block(
                &authored(&message, "eve-key", person, after),
                &blocked
            ));
            assert!(!posted_after_block(&message, &blocked));
        });
}

/// Makes [`DIRECT`] a held private conversation of the seeded local person that waits to admit
/// another person, whom this vault blocks, and returns that person's key.
async fn block_partner(pool: &SqlitePool) -> String {
    let partner = ganbaru_contacts::PersonKeyPair::generate()
        .unwrap()
        .1
        .public_key()
        .to_text();
    let now = now_timestamp().unwrap();
    sqlx::query(
        "INSERT INTO sync_held_roots (scope_kind, root_key, held_at_ms)
         VALUES ('chat_conversation', ?, 0)",
    )
    .bind(DIRECT)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO collaboration_private_admissions (conversation_id, person_key, created_at_ms)
         VALUES (?, ?, 0)",
    )
    .bind(DIRECT)
    .bind(&partner)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO contacts
            (public_key, id, display_name, state, blocked_at, created_at, updated_at)
         VALUES (?1, 'contact-' || ?1, 'Bob', 'blocked', ?2, ?2, ?2)",
    )
    .bind(&partner)
    .bind(now.as_str())
    .execute(pool)
    .await
    .unwrap();
    partner
}

/// Unblocks `partner`, who stays known without becoming a contact again.
async fn unblock(pool: &SqlitePool, partner: &str) {
    sqlx::query("UPDATE contacts SET state = 'removed', blocked_at = NULL WHERE public_key = ?")
        .bind(partner)
        .execute(pool)
        .await
        .unwrap();
}

/// Asserts `result` is the refusal of a write to a direct conversation with a blocked person.
fn assert_partner_blocked<T: std::fmt::Debug>(result: ChatResult<T>) {
    let error = result.expect_err("a write to a blocked person was accepted");
    assert_eq!(error.code, ChatErrorCode::Permission);
    assert_eq!(
        error
            .details
            .as_deref()
            .and_then(|details| details["reason"].as_str()),
        Some(PARTNER_BLOCKED_REASON)
    );
}

#[test]
fn writes_to_a_direct_conversation_with_a_blocked_person_are_refused() {
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
            let pool = seeded_pool().await;
            let posted = write(&pool, &post("command:before", DIRECT, "before"))
                .await
                .unwrap();
            schedule(&pool, post("command:later", DIRECT, "later"))
                .await
                .unwrap();
            assert!(!partner_blocked(&pool, DIRECT).await.unwrap());
            block_partner(&pool).await;
            assert!(partner_blocked(&pool, DIRECT).await.unwrap());

            assert_partner_blocked(
                post_direct_message(&pool, DEVICE, &post("command:after", DIRECT, "after")).await,
            );
            let edit = EditChatMessageCommand {
                item_id: posted.item_id.clone(),
                expected_revision_id: posted.revision_id.clone(),
                normalized_markdown: "edited".to_string(),
                rich_content: posted.rich_content.clone(),
                attachment_ids: Vec::new(),
                references: Vec::new(),
            };
            assert_partner_blocked(
                super::super::message_edits::edit_own_message(&pool, DEVICE, &edit).await,
            );
            assert_partner_blocked(
                super::super::reactions::toggle_reaction(
                    &pool,
                    DEVICE,
                    &posted.item_id,
                    "emoji:👍",
                )
                .await,
            );
            let another = scheduling::schedule_direct_message(
                &pool,
                DEVICE,
                ScheduleDirectMessageCommand {
                    scheduled_message_id: ChatScheduledMessageId::new("scheduled:another").unwrap(),
                    scheduled_for: in_an_hour(),
                    message: post("command:another", DIRECT, "another"),
                    recurrence: None,
                },
            )
            .await;
            assert_partner_blocked(another);
            let now = now_timestamp().unwrap();
            assert_partner_blocked(
                scheduling::apply_scheduled_update(&pool, scheduled_edit("changed"), &now).await,
            );
            assert_partner_blocked(
                scheduling::claim_scheduled_message_for_immediate_send(
                    &pool,
                    &scheduled_id(),
                    DEVICE,
                    &now,
                    "claim:now",
                )
                .await,
            );

            // Nothing was written, and the scheduled message is still waiting, unclaimed.
            let page = read_direct_conversation_page(&pool, DEVICE, direct_id(), None, None)
                .await
                .unwrap();
            assert_eq!(page.messages.len(), 1);
            assert_eq!(page.messages[0].normalized_markdown, "before");
            let listed = scheduling::list_scheduled_direct_messages(&pool, &direct_id())
                .await
                .unwrap();
            assert_eq!(listed.len(), 1);
            assert_eq!(listed[0].normalized_markdown, "later");
            assert_eq!(listed[0].state, ChatScheduledMessageState::Scheduled);
        });
}

#[test]
fn a_due_scheduled_message_to_a_blocked_person_waits_and_is_due_again_once_unblocked() {
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
            let pool = seeded_pool().await;
            schedule(&pool, post("command:later", DIRECT, "later"))
                .await
                .unwrap();
            let partner = block_partner(&pool).await;
            let now = now_timestamp().unwrap();
            scheduling::prepare_scheduled_dispatch(&pool, DEVICE, &now)
                .await
                .unwrap();
            let dispatch_row = || async {
                sqlx::query_as::<_, (i64, Option<String>, String)>(
                    "SELECT attempt_count, claim_token, available_at
                 FROM chat_scheduled_message_dispatch WHERE scheduled_message_id = ?",
                )
                .bind(SCHEDULED)
                .fetch_one(&pool)
                .await
                .unwrap()
            };

            // A channel message, or a direct one with nobody blocked, does not wait.
            assert!(
                !scheduling::waits_for_unblock(&pool, &scheduled_id(), None, &now)
                    .await
                    .unwrap()
            );
            assert!(
                scheduling::waits_for_unblock(&pool, &scheduled_id(), Some(DIRECT), &now)
                    .await
                    .unwrap()
            );
            let (attempts, claim, available_at) = dispatch_row().await;
            assert_eq!(attempts, 0, "waiting spends no attempt");
            assert!(claim.is_none());
            assert!(
                available_at.as_str() > now.as_str(),
                "it is checked again later"
            );
            let listed = scheduling::list_scheduled_direct_messages(&pool, &direct_id())
                .await
                .unwrap();
            assert_eq!(listed[0].state, ChatScheduledMessageState::Scheduled);
            assert!(listed[0].last_error.is_none());

            unblock(&pool, &partner).await;
            assert!(
                !scheduling::waits_for_unblock(&pool, &scheduled_id(), Some(DIRECT), &now)
                    .await
                    .unwrap()
            );
            let (attempts, claim, _) = dispatch_row().await;
            assert_eq!(attempts, 0);
            assert!(claim.is_none());
        });
}
