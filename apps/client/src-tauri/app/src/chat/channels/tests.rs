use super::{
    CHANNEL_SHARED_REASON, LOCAL_PARTICIPANT_ID, delete_channel_and_wake, mark_conversation_read,
    read_channel, timestamp,
};
use crate::chat::revocation::tests::RecordingWake;
use ganbaru_chat_contracts::models::ChatErrorCode;
use ganbaru_chat_contracts::models::{ChatChannelId, ChatConversationId};
use ganbaru_sync::manifest::vault::chat::{CHANNELS_TABLE, CONVERSATIONS_TABLE};
use ganbaru_sync_contracts::TableId;

mod listing;
mod memberships;

const NOW: &str = "2026-10-20T12:00:00.000Z";
const LATER: &str = "2026-10-20T12:05:00.000Z";

async fn project_channel(pool: &sqlx::SqlitePool) -> (ChatChannelId, ChatConversationId) {
    let (channel_id, conversation_id): (String, String) = sqlx::query_as(
        "SELECT id, conversation_id FROM chat_channels WHERE project_id = 'project-chat'",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    (
        ChatChannelId::new(channel_id).unwrap(),
        ChatConversationId::new(conversation_id).unwrap(),
    )
}

async fn seed_agent_messages(
    pool: &sqlx::SqlitePool,
    conversation_id: &ChatConversationId,
    messages: &[(&str, &str, bool)],
) {
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "INSERT OR IGNORE INTO chat_participants
                (id, participant_kind, display_name, created_at, updated_at)
             VALUES ('participant:agent', 'ai_agent', 'Agent', '{NOW}', '{NOW}');"
    )))
    .execute(pool)
    .await
    .unwrap();
    for (item_id, order_key, deleted) in messages {
        let deleted_at = deleted.then_some(NOW);
        let revision_id = format!("revision:{item_id}");
        sqlx::query(
            "INSERT INTO chat_conversation_items
                    (id, conversation_id, item_kind, order_key, created_at)
                 VALUES (?, ?, 'message', ?, ?)",
        )
        .bind(item_id)
        .bind(conversation_id.as_str())
        .bind(order_key)
        .bind(NOW)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO chat_communication_messages
                    (item_id, author_participant_id, deleted_at, created_at)
                 VALUES (?, 'participant:agent', ?, ?)",
        )
        .bind(item_id)
        .bind(deleted_at)
        .bind(NOW)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO chat_communication_message_revisions
                    (id, message_item_id, normalized_markdown, created_at)
                 VALUES (?, ?, ?, ?)",
        )
        .bind(&revision_id)
        .bind(item_id)
        .bind(format!("Text of {item_id}"))
        .bind(NOW)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "UPDATE chat_communication_messages SET current_revision_id = ? WHERE item_id = ?",
        )
        .bind(&revision_id)
        .bind(item_id)
        .execute(pool)
        .await
        .unwrap();
    }
}

async fn local_cursor(
    pool: &sqlx::SqlitePool,
    conversation_id: &ChatConversationId,
) -> (String, String, String) {
    sqlx::query_as(
        "SELECT last_read_order_key, last_read_item_id, updated_at
             FROM chat_conversation_read_cursors
             WHERE conversation_id = ? AND participant_id = ?",
    )
    .bind(conversation_id.as_str())
    .bind(LOCAL_PARTICIPANT_ID)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn channel_summaries_leave_out_deleted_messages() {
    let pool = crate::chat::tests::repository::pool_with_thread().await;
    let (channel_id, conversation_id) = project_channel(&pool).await;
    seed_agent_messages(
        &pool,
        &conversation_id,
        &[("item:kept", "c000", false), ("item:deleted", "c001", true)],
    )
    .await;

    let channel = read_channel(&pool, &channel_id).await.unwrap();

    assert_eq!(channel.latest_preview.as_deref(), Some("Text of item:kept"));
    assert_eq!(channel.message_count, 1);
    assert_eq!(channel.unread_count, 1);
}

#[tokio::test]
async fn unread_counts_break_equal_order_keys_by_item_id() {
    let pool = crate::chat::tests::repository::pool_with_thread().await;
    let (channel_id, conversation_id) = project_channel(&pool).await;
    seed_agent_messages(
        &pool,
        &conversation_id,
        &[("item:a", "c000", false), ("item:b", "c000", false)],
    )
    .await;
    sqlx::query(
        "INSERT INTO chat_conversation_read_cursors
                (conversation_id, participant_id, sync_key, last_read_order_key,
                 last_read_item_id, updated_at)
             VALUES (?, ?, 'cursor-test', 'c000', 'item:a', ?)",
    )
    .bind(conversation_id.as_str())
    .bind(LOCAL_PARTICIPANT_ID)
    .bind(NOW)
    .execute(&pool)
    .await
    .unwrap();

    let channel = read_channel(&pool, &channel_id).await.unwrap();

    assert_eq!(channel.unread_count, 1);
    assert_eq!(channel.latest_preview.as_deref(), Some("Text of item:b"));
}

#[tokio::test]
async fn read_cursor_never_moves_backward_or_rewrites_an_unchanged_position() {
    let pool = crate::chat::tests::repository::pool_with_thread().await;
    let (channel_id, conversation_id) = project_channel(&pool).await;
    seed_agent_messages(
        &pool,
        &conversation_id,
        &[("item:a", "c000", false), ("item:b", "c000", false)],
    )
    .await;
    let now = timestamp(NOW.to_owned()).unwrap();
    let later = timestamp(LATER.to_owned()).unwrap();

    mark_conversation_read(&pool, &conversation_id, LOCAL_PARTICIPANT_ID, &now)
        .await
        .unwrap();
    assert_eq!(
        local_cursor(&pool, &conversation_id).await,
        ("c000".to_owned(), "item:b".to_owned(), NOW.to_owned())
    );

    mark_conversation_read(&pool, &conversation_id, LOCAL_PARTICIPANT_ID, &later)
        .await
        .unwrap();
    assert_eq!(
        local_cursor(&pool, &conversation_id).await,
        ("c000".to_owned(), "item:b".to_owned(), NOW.to_owned())
    );

    sqlx::query(
        "UPDATE chat_conversation_read_cursors
             SET last_read_order_key = 'c900', last_read_item_id = 'item:remote'
             WHERE conversation_id = ?",
    )
    .bind(conversation_id.as_str())
    .execute(&pool)
    .await
    .unwrap();
    mark_conversation_read(&pool, &conversation_id, LOCAL_PARTICIPANT_ID, &later)
        .await
        .unwrap();
    assert_eq!(
        local_cursor(&pool, &conversation_id).await,
        ("c900".to_owned(), "item:remote".to_owned(), NOW.to_owned())
    );
    assert_eq!(
        read_channel(&pool, &channel_id).await.unwrap().unread_count,
        0
    );
}

mod attention {
    use super::super::{
        LOCAL_PARTICIPANT_ID, mark_conversation_read, read_channel, read_channels, timestamp,
    };
    use crate::chat::tests::attention::{
        SeedAssignment, days_ago, minutes_after_seed, seed_agent, seed_assignment, seed_channel,
        seed_failure_update, seed_reply, seed_reply_thread, seed_reply_thread_cursor,
    };
    use ganbaru_chat_contracts::models::{
        ChatChannelId, ChatConversationId, ChatReplyThreadId, ChatReplyThreadSummaryRead,
        ChatWorkAssignmentState,
    };

    const AGENT: &str = "participant:attention-agent";

    /// Opens the channel `channel_id` at `minutes` after the seed time.
    async fn open_channel_at(pool: &sqlx::SqlitePool, channel_id: &ChatChannelId, minutes: i64) {
        let conversation_id = read_channel(pool, channel_id)
            .await
            .unwrap()
            .conversation_id;
        mark_conversation_read(
            pool,
            &conversation_id,
            LOCAL_PARTICIPANT_ID,
            &timestamp(minutes_after_seed(minutes)).unwrap(),
        )
        .await
        .unwrap();
    }

    async fn unseen_failure_of(pool: &sqlx::SqlitePool, channel_id: &ChatChannelId) -> bool {
        read_channel(pool, channel_id).await.unwrap().unseen_failure
    }

    async fn unread_replies_of(pool: &sqlx::SqlitePool, channel_id: &ChatChannelId) -> u64 {
        read_channel(pool, channel_id)
            .await
            .unwrap()
            .unread_reply_count
    }

    /// A failed assignment in `thread` with its failure message `item_id`, posted
    /// `minutes` after the seed time.
    async fn seed_failure(
        pool: &sqlx::SqlitePool,
        assignment: &SeedAssignment<'_>,
        item_id: &str,
        order_key: &str,
        minutes: i64,
    ) {
        seed_assignment(pool, assignment).await;
        seed_failure_update(
            pool,
            assignment.reply_thread_id,
            assignment.id,
            AGENT,
            item_id,
            order_key,
            &minutes_after_seed(minutes),
        )
        .await;
    }

    /// A channel of the seeded project with `threads` reply threads and an agent.
    async fn channel_with_threads(
        pool: &sqlx::SqlitePool,
        channel_id: &str,
        threads: &[&str],
    ) -> ChatChannelId {
        let conversation_id =
            seed_channel(pool, "project-chat", channel_id, channel_id, false).await;
        for thread in threads {
            seed_reply_thread(pool, &conversation_id, thread).await;
        }
        ChatChannelId::new(channel_id).unwrap()
    }

    async fn attention_of(
        pool: &sqlx::SqlitePool,
        channel_id: &ChatChannelId,
    ) -> Option<ChatWorkAssignmentState> {
        read_channel(pool, channel_id)
            .await
            .unwrap()
            .attention_state
    }

    async fn thread_summary(
        pool: &sqlx::SqlitePool,
        reply_thread_id: &str,
    ) -> ChatReplyThreadSummaryRead {
        crate::chat::organization::read_reply_thread_summary(
            pool,
            &ChatReplyThreadId::new(reply_thread_id).unwrap(),
        )
        .await
        .unwrap()
    }

    /// The time the local read cursor of `conversation_id` was last stamped.
    async fn cursor_stamp(pool: &sqlx::SqlitePool, conversation_id: &ChatConversationId) -> String {
        sqlx::query_scalar(
            "SELECT updated_at FROM chat_conversation_read_cursors
                 WHERE conversation_id = ? AND participant_id = ?",
        )
        .bind(conversation_id.as_str())
        .bind(LOCAL_PARTICIPANT_ID)
        .fetch_one(pool)
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn attention_prefers_answer_over_approval_over_review_and_leaves_out_failures() {
        let pool = crate::chat::tests::repository::pool_with_thread().await;
        seed_agent(&pool, AGENT, "Attention agent").await;
        let channel = channel_with_threads(
            &pool,
            "channel:priority",
            &["thread:a", "thread:b", "thread:c", "thread:d"],
        )
        .await;
        let mut failed = SeedAssignment::new("assignment:d", "thread:d", AGENT, "failed", 40);
        failed.settled_at = Some(days_ago(1));
        seed_failure(&pool, &failed, "item:failure:d", "a1", 40).await;
        assert_eq!(attention_of(&pool, &channel).await, None);
        assert!(unseen_failure_of(&pool, &channel).await);

        let expected = [
            (
                "assignment:c",
                "thread:c",
                "ready_for_review",
                ChatWorkAssignmentState::ReadyForReview,
            ),
            (
                "assignment:b",
                "thread:b",
                "waiting_for_approval",
                ChatWorkAssignmentState::WaitingForApproval,
            ),
            (
                "assignment:a",
                "thread:a",
                "waiting_for_answer",
                ChatWorkAssignmentState::WaitingForAnswer,
            ),
        ];
        for (id, thread, state, attention) in expected {
            seed_assignment(&pool, &SeedAssignment::new(id, thread, AGENT, state, 1)).await;
            assert_eq!(attention_of(&pool, &channel).await, Some(attention));
        }
    }

    #[tokio::test]
    async fn a_failure_continued_by_a_later_assignment_is_not_marked() {
        let pool = crate::chat::tests::repository::pool_with_thread().await;
        seed_agent(&pool, AGENT, "Attention agent").await;
        let channel = channel_with_threads(&pool, "channel:successor", &["thread:a"]).await;
        let failed = SeedAssignment::new("assignment:failed", "thread:a", AGENT, "failed", 1);
        seed_failure(&pool, &failed, "item:failure", "a1", 1).await;
        assert!(unseen_failure_of(&pool, &channel).await);

        let mut successor =
            SeedAssignment::new("assignment:successor", "thread:a", AGENT, "completed", 2);
        successor.previous_assignment_id = Some("assignment:failed");
        seed_assignment(&pool, &successor).await;

        assert!(!unseen_failure_of(&pool, &channel).await);
    }

    #[tokio::test]
    async fn a_retried_failure_is_not_marked() {
        let pool = crate::chat::tests::repository::pool_with_thread().await;
        seed_agent(&pool, AGENT, "Attention agent").await;
        let channel = channel_with_threads(&pool, "channel:retried", &["thread:a"]).await;
        let failed = SeedAssignment::new("assignment:a", "thread:a", AGENT, "failed", 1);
        seed_failure(&pool, &failed, "item:failure", "a1", 1).await;

        sqlx::query(
            "UPDATE chat_work_assignments SET state = 'queued', settled_at = NULL
                 WHERE id = 'assignment:a'",
        )
        .execute(&pool)
        .await
        .unwrap();

        assert!(!unseen_failure_of(&pool, &channel).await);
        assert_eq!(
            attention_of(&pool, &channel).await,
            Some(ChatWorkAssignmentState::Queued)
        );
    }

    #[tokio::test]
    async fn an_unseen_failure_clears_when_the_channel_is_opened_after_it() {
        let pool = crate::chat::tests::repository::pool_with_thread().await;
        seed_agent(&pool, AGENT, "Attention agent").await;
        let channel = channel_with_threads(&pool, "channel:opened", &["thread:a"]).await;
        open_channel_at(&pool, &channel, 1).await;
        let failed = SeedAssignment::new("assignment:a", "thread:a", AGENT, "failed", 5);
        seed_failure(&pool, &failed, "item:failure", "a1", 5).await;
        assert!(
            unseen_failure_of(&pool, &channel).await,
            "a failure after the last visit is unseen"
        );

        open_channel_at(&pool, &channel, 10).await;

        assert!(!unseen_failure_of(&pool, &channel).await);
        let thread = thread_summary(&pool, "thread:a").await;
        assert!(
            thread.unseen_failure,
            "the thread keeps its marker until the thread itself is read"
        );
    }

    #[tokio::test]
    async fn an_unseen_failure_clears_when_its_thread_is_read() {
        let pool = crate::chat::tests::repository::pool_with_thread().await;
        seed_agent(&pool, AGENT, "Attention agent").await;
        let channel = channel_with_threads(&pool, "channel:thread-read", &["thread:a"]).await;
        let failed = SeedAssignment::new("assignment:a", "thread:a", AGENT, "failed", 5);
        seed_failure(&pool, &failed, "item:failure", "a1", 5).await;

        seed_reply_thread_cursor(&pool, "thread:a", "a1", "item:failure").await;

        assert!(!unseen_failure_of(&pool, &channel).await);
        let thread = thread_summary(&pool, "thread:a").await;
        assert!(!thread.unseen_failure);
    }

    #[tokio::test]
    async fn a_delegated_failure_waits_on_its_open_parent() {
        let pool = crate::chat::tests::repository::pool_with_thread().await;
        seed_agent(&pool, AGENT, "Attention agent").await;
        let parent_channel =
            channel_with_threads(&pool, "channel:parent", &["thread:parent"]).await;
        let child_channel = channel_with_threads(&pool, "channel:child", &["thread:child"]).await;
        seed_assignment(
            &pool,
            &SeedAssignment::new("assignment:parent", "thread:parent", AGENT, "working", 1),
        )
        .await;
        let mut child = SeedAssignment::new("assignment:child", "thread:child", AGENT, "failed", 2);
        child.parent_assignment_id = Some("assignment:parent");
        seed_failure(&pool, &child, "item:failure:child", "a1", 2).await;

        assert_eq!(
            attention_of(&pool, &parent_channel).await,
            Some(ChatWorkAssignmentState::Working)
        );
        assert!(
            !unseen_failure_of(&pool, &child_channel).await,
            "the parent receives the failure as its outcome"
        );

        sqlx::query(
            "UPDATE chat_work_assignments SET state = 'completed', settled_at = ?
                 WHERE id = 'assignment:parent'",
        )
        .bind(days_ago(0))
        .execute(&pool)
        .await
        .unwrap();
        assert!(
            unseen_failure_of(&pool, &child_channel).await,
            "a settled parent no longer handles the failure"
        );
    }

    #[tokio::test]
    async fn unread_replies_count_only_threads_the_person_took_part_in() {
        let pool = crate::chat::tests::repository::pool_with_thread().await;
        seed_agent(&pool, AGENT, "Attention agent").await;
        let channel = channel_with_threads(
            &pool,
            "channel:replies",
            &["thread:own", "thread:joined", "thread:other"],
        )
        .await;
        // `thread:joined` and `thread:other` start from an agent's message.
        sqlx::query(
            "UPDATE chat_communication_messages SET author_participant_id = ?
                 WHERE item_id IN ('item:root:thread:joined', 'item:root:thread:other')",
        )
        .bind(AGENT)
        .execute(&pool)
        .await
        .unwrap();
        let unread_roots = read_channel(&pool, &channel).await.unwrap().unread_count;
        let at = minutes_after_seed(5);
        seed_reply(&pool, "thread:own", "item:own:1", AGENT, "a1", &at).await;
        seed_reply(&pool, "thread:own", "item:own:2", AGENT, "a2", &at).await;
        seed_reply(
            &pool,
            "thread:own",
            "item:own:mine",
            LOCAL_PARTICIPANT_ID,
            "a3",
            &at,
        )
        .await;
        seed_reply(
            &pool,
            "thread:joined",
            "item:joined:mine",
            LOCAL_PARTICIPANT_ID,
            "a1",
            &at,
        )
        .await;
        seed_reply(&pool, "thread:joined", "item:joined:1", AGENT, "a2", &at).await;
        seed_reply(&pool, "thread:other", "item:other:1", AGENT, "a1", &at).await;

        assert_eq!(unread_replies_of(&pool, &channel).await, 3);
        assert_eq!(
            read_channel(&pool, &channel).await.unwrap().unread_count,
            unread_roots,
            "replies never count as top-level messages"
        );

        seed_reply_thread_cursor(&pool, "thread:own", "a1", "item:own:1").await;
        assert_eq!(
            unread_replies_of(&pool, &channel).await,
            2,
            "a reply read in its thread no longer counts"
        );

        open_channel_at(&pool, &channel, 10).await;
        assert_eq!(unread_replies_of(&pool, &channel).await, 0);

        seed_reply(
            &pool,
            "thread:joined",
            "item:joined:2",
            AGENT,
            "a3",
            &minutes_after_seed(20),
        )
        .await;
        assert_eq!(
            unread_replies_of(&pool, &channel).await,
            1,
            "a reply after the visit counts again"
        );
    }

    #[tokio::test]
    async fn opening_a_channel_stamps_its_cursor_only_when_replies_arrived() {
        let pool = crate::chat::tests::repository::pool_with_thread().await;
        seed_agent(&pool, AGENT, "Attention agent").await;
        let channel = channel_with_threads(&pool, "channel:stamp", &["thread:a"]).await;
        open_channel_at(&pool, &channel, 1).await;
        let conversation_id = read_channel(&pool, &channel).await.unwrap().conversation_id;
        assert_eq!(
            cursor_stamp(&pool, &conversation_id).await,
            minutes_after_seed(1)
        );

        open_channel_at(&pool, &channel, 2).await;
        assert_eq!(
            cursor_stamp(&pool, &conversation_id).await,
            minutes_after_seed(1),
            "a quiet channel writes nothing"
        );

        seed_reply(
            &pool,
            "thread:a",
            "item:reply",
            AGENT,
            "a1",
            &minutes_after_seed(3),
        )
        .await;
        open_channel_at(&pool, &channel, 4).await;
        assert_eq!(
            cursor_stamp(&pool, &conversation_id).await,
            minutes_after_seed(4)
        );
    }

    #[tokio::test]
    async fn many_assignments_read_as_one_row_per_channel() {
        let pool = crate::chat::tests::repository::pool_with_thread().await;
        seed_agent(&pool, AGENT, "Attention agent").await;
        for (channel, state) in [
            ("channel:busy-a", "ready_for_review"),
            ("channel:busy-b", "working"),
        ] {
            let conversation_id = sqlx::query_scalar::<_, String>(
                "SELECT conversation_id FROM chat_channels WHERE id = ?",
            )
            .bind(channel_with_threads(&pool, channel, &[]).await.as_str())
            .fetch_one(&pool)
            .await
            .unwrap();
            for index in 0..300 {
                let thread = format!("thread:{channel}:{index}");
                seed_reply_thread(&pool, &conversation_id, &thread).await;
                let id = format!("assignment:{channel}:{index}");
                let state = if index == 150 { state } else { "completed" };
                seed_assignment(
                    &pool,
                    &SeedAssignment::new(&id, &thread, AGENT, state, index),
                )
                .await;
            }
        }

        let channels = read_channels(&pool, Some("project-chat"), false)
            .await
            .unwrap();

        let busy = channels
            .iter()
            .filter(|channel| channel.id.as_str().starts_with("channel:busy"))
            .map(|channel| (channel.id.as_str(), channel.attention_state))
            .collect::<Vec<_>>();
        assert_eq!(
            busy,
            [
                (
                    "channel:busy-a",
                    Some(ChatWorkAssignmentState::ReadyForReview)
                ),
                ("channel:busy-b", Some(ChatWorkAssignmentState::Working)),
            ]
        );
        assert_eq!(
            channels.len(),
            3,
            "the default channel and the two busy channels"
        );
    }
}

#[test]
fn channel_names_are_lowercase_with_dashes_for_spaces() {
    use super::normalized_channel_name;
    assert_eq!(normalized_channel_name("Test").unwrap(), "test");
    assert_eq!(
        normalized_channel_name("Test channel").unwrap(),
        "test-channel"
    );
    assert_eq!(
        normalized_channel_name(" # Release - notes ").unwrap(),
        "release-notes"
    );
    assert_eq!(
        normalized_channel_name("first\n\tsecond").unwrap(),
        "first-second"
    );
    assert_eq!(normalized_channel_name("a--b").unwrap(), "a--b");
    assert_eq!(normalized_channel_name("-launch-").unwrap(), "launch");
    assert_eq!(
        normalized_channel_name("Ñandú Équipe").unwrap(),
        "ñandú-équipe"
    );
}

#[test]
fn channel_names_turn_punctuation_and_symbols_into_dashes() {
    use super::normalized_channel_name;
    assert_eq!(normalized_channel_name("v1.2").unwrap(), "v1-2");
    assert_eq!(normalized_channel_name("Q&A").unwrap(), "q-a");
    assert_eq!(normalized_channel_name("a/b\\c|d").unwrap(), "a-b-c-d");
    assert_eq!(
        normalized_channel_name("rocket 🚀 launch").unwrap(),
        "rocket-launch"
    );
    assert_eq!(normalized_channel_name("🔊｜lounge").unwrap(), "lounge");
    assert_eq!(
        normalized_channel_name("design_review").unwrap(),
        "design_review"
    );
}

#[test]
fn channel_names_drop_apostrophes_and_invisible_characters() {
    use super::normalized_channel_name;
    assert_eq!(
        normalized_channel_name("Don't panic").unwrap(),
        "dont-panic"
    );
    assert_eq!(normalized_channel_name("team’s").unwrap(), "teams");
    assert_eq!(normalized_channel_name("a\u{7}b\u{200B}c").unwrap(), "abc");
    assert_eq!(normalized_channel_name("ok\u{FE0F}").unwrap(), "ok");
}

#[test]
fn channel_names_keep_letters_and_marks_of_every_script() {
    use super::normalized_channel_name;
    assert_eq!(normalized_channel_name("週次 計画").unwrap(), "週次-計画");
    assert_eq!(normalized_channel_name("ภาษาไทย").unwrap(), "ภาษาไทย");
    assert_eq!(normalized_channel_name("हिन्दी चैनल").unwrap(), "हिन्दी-चैनल");
    assert_eq!(normalized_channel_name("ΣΟΦΙΑ").unwrap(), "σοφια");
}

#[test]
fn channel_names_compose_accents_typed_either_way() {
    use super::normalized_channel_name;
    assert_eq!(
        normalized_channel_name("cafe\u{301}").unwrap(),
        normalized_channel_name("caf\u{E9}").unwrap()
    );
}

#[test]
fn channel_names_refuse_empty_and_overlong_text() {
    use super::normalized_channel_name;
    assert!(normalized_channel_name(" # - ").is_err());
    assert!(normalized_channel_name("🚀 ✨").is_err());
    assert!(normalized_channel_name(&"a".repeat(81)).is_err());
    assert!(normalized_channel_name(&"a".repeat(80)).is_ok());
}

/// Adds channel `design` with one message to the seeded project, archived when `archived` holds.
async fn design_channel(pool: &sqlx::SqlitePool, archived: bool) -> ChatChannelId {
    let archived_at = if archived {
        format!("'{NOW}'")
    } else {
        "NULL".to_string()
    };
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "INSERT INTO chat_conversations
            (id, project_id, conversation_kind, archived_at, last_activity_at, created_at,
             updated_at)
         VALUES ('conversation:design', 'project-chat', 'channel', {archived_at}, '{NOW}',
                 '{NOW}', '{NOW}');
         INSERT INTO chat_channels
            (id, project_id, conversation_id, name, archived_at, created_at, updated_at)
         VALUES ('channel:design', 'project-chat', 'conversation:design', 'design', {archived_at},
                 '{NOW}', '{NOW}');"
    )))
    .execute(pool)
    .await
    .unwrap();
    seed_agent_messages(
        pool,
        &ChatConversationId::new("conversation:design").unwrap(),
        &[("item:design", "a1", false)],
    )
    .await;
    ChatChannelId::new("channel:design").unwrap()
}

#[tokio::test]
async fn deleting_an_archived_channel_takes_its_messages_and_wakes_the_drain() {
    let pool = crate::chat::tests::repository::pool_with_thread().await;
    let channel_id = design_channel(&pool, true).await;
    let wake = RecordingWake::default();

    delete_channel_and_wake(&pool, &channel_id, 1, &wake)
        .await
        .unwrap();

    assert!(wake.woken());
    assert_eq!(
        read_channel(&pool, &channel_id).await.unwrap_err().code,
        ChatErrorCode::NotFound
    );
    let messages: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM chat_communication_messages WHERE item_id = 'item:design'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(messages, 0);
    project_channel(&pool).await;
}

/// Records the space of one row, as its first sync does.
async fn record_home(pool: &sqlx::SqlitePool, table: TableId, key: &str, space: &[u8; 16]) {
    sqlx::query(
        "INSERT OR IGNORE INTO sync_spaces
            (space_id, vault_id, kind, parent_space_id, membership, created_at_ms)
         VALUES (?1, 'vault-1', 'personal', NULL, 'explicit', 0)",
    )
    .bind([1_u8; 16].as_slice())
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT OR IGNORE INTO sync_spaces
            (space_id, vault_id, kind, parent_space_id, membership, created_at_ms)
         VALUES (?1, 'vault-1', 'shared', ?2, 'explicit', 0)",
    )
    .bind(space.as_slice())
    .bind([1_u8; 16].as_slice())
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO sync_rows (table_id, row_key, space_id, state) VALUES (?, ?, ?, 'live')",
    )
    .bind(i64::from(table.0))
    .bind(key)
    .bind(space.as_slice())
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn deleting_a_synced_channel_takes_its_conversation() {
    let pool = crate::chat::tests::repository::pool_with_thread().await;
    let channel_id = design_channel(&pool, true).await;
    record_home(&pool, CHANNELS_TABLE, channel_id.as_str(), &[2; 16]).await;
    record_home(&pool, CONVERSATIONS_TABLE, "conversation:design", &[2; 16]).await;

    delete_channel_and_wake(&pool, &channel_id, 1, &RecordingWake::default())
        .await
        .unwrap();

    let conversations: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM chat_conversations WHERE id = 'conversation:design'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(conversations, 0);
}

#[tokio::test]
async fn deleting_a_channel_keeps_a_conversation_of_another_space() {
    let pool = crate::chat::tests::repository::pool_with_thread().await;
    let design = design_channel(&pool, false).await;
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "UPDATE sync_apply_state SET applying = 1 WHERE singleton = 1;
         INSERT INTO chat_channels
            (id, project_id, conversation_id, name, archived_at, created_at, updated_at)
         VALUES ('channel:extra', 'project-chat', 'conversation:design', 'extra', '{NOW}',
                 '{NOW}', '{NOW}');
         UPDATE sync_apply_state SET applying = 0 WHERE singleton = 1;"
    )))
    .execute(&pool)
    .await
    .unwrap();
    record_home(&pool, CHANNELS_TABLE, "channel:extra", &[2; 16]).await;
    record_home(&pool, CHANNELS_TABLE, design.as_str(), &[3; 16]).await;
    record_home(&pool, CONVERSATIONS_TABLE, "conversation:design", &[3; 16]).await;
    let extra = ChatChannelId::new("channel:extra").unwrap();
    let wake = RecordingWake::default();

    let stale = delete_channel_and_wake(&pool, &extra, 2, &wake)
        .await
        .unwrap_err();
    assert_eq!(stale.code, ChatErrorCode::StaleRevision);
    delete_channel_and_wake(&pool, &extra, 1, &wake)
        .await
        .unwrap();

    assert!(wake.woken());
    assert_eq!(
        read_channel(&pool, &extra).await.unwrap_err().code,
        ChatErrorCode::NotFound
    );
    read_channel(&pool, &design).await.unwrap();
    let messages: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM chat_communication_messages WHERE item_id = 'item:design'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(messages, 1);
}

#[tokio::test]
async fn a_channel_that_is_active_changed_or_shared_on_its_own_is_not_deleted() {
    let wake = RecordingWake::default();

    let pool = crate::chat::tests::repository::pool_with_thread().await;
    let active = design_channel(&pool, false).await;
    let error = delete_channel_and_wake(&pool, &active, 1, &wake)
        .await
        .unwrap_err();
    assert_eq!(error.code, ChatErrorCode::StaleRevision);

    let pool = crate::chat::tests::repository::pool_with_thread().await;
    let archived = design_channel(&pool, true).await;
    let error = delete_channel_and_wake(&pool, &archived, 2, &wake)
        .await
        .unwrap_err();
    assert_eq!(error.code, ChatErrorCode::StaleRevision);

    sqlx::query("INSERT INTO sync_held_roots (scope_kind, root_key, held_at_ms) VALUES ('chat_channel', ?, 0)")
        .bind(archived.as_str())
        .execute(&pool)
        .await
        .unwrap();
    let error = delete_channel_and_wake(&pool, &archived, 1, &wake)
        .await
        .unwrap_err();
    assert_eq!(error.code, ChatErrorCode::Conflict);
    assert_eq!(
        error.details.unwrap()["reason"].as_str(),
        Some(CHANNEL_SHARED_REASON)
    );

    read_channel(&pool, &archived).await.unwrap();
    assert!(!wake.woken());
}

#[tokio::test]
async fn the_default_channel_is_not_deleted_even_when_archived() {
    let pool = crate::chat::tests::repository::pool_with_thread().await;
    let (channel_id, _) = project_channel(&pool).await;
    sqlx::query("UPDATE chat_channels SET archived_at = ? WHERE id = ?")
        .bind(NOW)
        .bind(channel_id.as_str())
        .execute(&pool)
        .await
        .unwrap();
    let revision = read_channel(&pool, &channel_id).await.unwrap().revision;
    let wake = RecordingWake::default();

    let error = delete_channel_and_wake(&pool, &channel_id, revision, &wake)
        .await
        .unwrap_err();

    assert_eq!(error.code, ChatErrorCode::Conflict);
    assert!(!wake.woken());
}
