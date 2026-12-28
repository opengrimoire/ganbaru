//! Personal notices: which unread messages name the reader, and whose verified authorship admits them.

use super::super::tests::{migrated_pool, seed_test_channel};
use super::*;
use ganbaru_chat_contracts::models::{
    ChatConversationId, ChatProjectImageRead, ChatSharedAuthorKind, ChatSharedAuthorStanding,
    UtcTimestamp,
};

const LOCAL: &str = "person:S7Bvjk46dxXSAdVz0KpCN2LlXavWGiwC";
const BOB: &str = "participant:bob";
const EVE: &str = "participant:eve";
const DIRECT: &str = "conversation:direct";
const SINCE: &str = "2026-08-01T00:00:00.000Z";

/// The channel fixture, a direct conversation [`DIRECT`] in its project, and people Bob and Eve.
async fn seeded_pool() -> SqlitePool {
    let pool = migrated_pool().await;
    seed_test_channel(
        &pool,
        &UtcTimestamp::new("2026-08-04T10:00:00.000Z").unwrap(),
    )
    .await;
    sqlx::raw_sql(
        "INSERT INTO chat_conversations
            (id, project_id, conversation_kind, last_activity_at, created_at, updated_at)
         VALUES ('conversation:direct', 'project:test', 'direct_message',
                 '2026-08-04T10:00:00.000Z', '2026-08-04T10:00:00.000Z', '2026-08-04T10:00:00.000Z');
         INSERT INTO chat_participants (id, participant_kind, display_name, created_at, updated_at)
         VALUES ('participant:bob', 'human', 'Bob', '2026-08-04T10:00:00.000Z', '2026-08-04T10:00:00.000Z'),
                ('participant:eve', 'human', 'Eve', '2026-08-04T10:00:00.000Z', '2026-08-04T10:00:00.000Z');",
    )
    .execute(&pool)
    .await
    .unwrap();
    pool
}

/// A message `item` by `author` in `conversation`, optionally in `thread`, mentioning `mentions`.
struct Message<'a> {
    item: &'a str,
    conversation: &'a str,
    thread: Option<&'a str>,
    order_key: &'a str,
    author: &'a str,
    text: &'a str,
    mentions: &'a [&'a str],
    created_at: &'a str,
}

impl Default for Message<'_> {
    fn default() -> Self {
        Self {
            item: "item:one",
            conversation: "conversation:test",
            thread: None,
            order_key: "a1",
            author: BOB,
            text: "Hello",
            mentions: &[],
            created_at: "2026-08-04T12:00:00.000Z",
        }
    }
}

async fn insert(pool: &SqlitePool, message: Message<'_>) {
    let revision = format!("revision:{}", message.item);
    sqlx::query(
        "INSERT INTO chat_conversation_items
            (id, conversation_id, reply_thread_id, item_kind, order_key, created_at)
         VALUES (?, ?, ?, 'message', ?, ?)",
    )
    .bind(message.item)
    .bind(message.conversation)
    .bind(message.thread)
    .bind(message.order_key)
    .bind(message.created_at)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO chat_communication_messages
            (item_id, author_participant_id, author_label_snapshot, created_at)
         VALUES (?, ?, 'Snapshot', ?)",
    )
    .bind(message.item)
    .bind(message.author)
    .bind(message.created_at)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO chat_communication_message_revisions
            (id, message_item_id, normalized_markdown, created_at) VALUES (?, ?, ?, ?)",
    )
    .bind(&revision)
    .bind(message.item)
    .bind(message.text)
    .bind(message.created_at)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("UPDATE chat_communication_messages SET current_revision_id = ? WHERE item_id = ?")
        .bind(&revision)
        .bind(message.item)
        .execute(pool)
        .await
        .unwrap();
    for (ordinal, participant) in message.mentions.iter().enumerate() {
        let reference = format!("reference:{}:{ordinal}", message.item);
        sqlx::query(
            "INSERT INTO chat_message_references
                (id, message_revision_id, reference_kind, label_snapshot,
                 plain_text_projection, start_offset, end_offset, ordinal, created_at)
             VALUES (?, ?, 'participant', 'Name', '@Name', 0, 5, ?, ?)",
        )
        .bind(&reference)
        .bind(&revision)
        .bind(i64::try_from(ordinal).unwrap())
        .bind(message.created_at)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO chat_participant_reference_targets (reference_id, participant_id)
             VALUES (?, ?)",
        )
        .bind(&reference)
        .bind(participant)
        .execute(pool)
        .await
        .unwrap();
    }
}

async fn candidate_items(pool: &SqlitePool) -> Vec<(String, ChatPersonalNoticeKind)> {
    notice_candidates(pool, LOCAL, SINCE)
        .await
        .unwrap()
        .into_iter()
        .map(|candidate| (candidate.item_id, candidate.kind))
        .collect()
}

#[test]
fn only_a_mention_of_the_reader_or_a_direct_message_is_a_candidate() {
    tauri::async_runtime::block_on(async {
        let pool = seeded_pool().await;
        insert(
            &pool,
            Message {
                item: "item:plain",
                ..Message::default()
            },
        )
        .await;
        insert(
            &pool,
            Message {
                item: "item:eve",
                order_key: "a2",
                mentions: &[EVE],
                ..Message::default()
            },
        )
        .await;
        insert(
            &pool,
            Message {
                item: "item:me",
                order_key: "a3",
                mentions: &[LOCAL],
                created_at: "2026-08-04T12:01:00.000Z",
                ..Message::default()
            },
        )
        .await;
        insert(
            &pool,
            Message {
                item: "item:direct",
                conversation: DIRECT,
                created_at: "2026-08-04T12:02:00.000Z",
                ..Message::default()
            },
        )
        .await;

        assert_eq!(
            candidate_items(&pool).await,
            [
                ("item:direct".to_owned(), ChatPersonalNoticeKind::Direct),
                ("item:me".to_owned(), ChatPersonalNoticeKind::Mention),
            ]
        );
    });
}

#[test]
fn the_readers_own_messages_old_messages_and_read_messages_are_not_candidates() {
    tauri::async_runtime::block_on(async {
        let pool = seeded_pool().await;
        insert(
            &pool,
            Message {
                item: "item:own",
                conversation: DIRECT,
                author: LOCAL,
                ..Message::default()
            },
        )
        .await;
        insert(
            &pool,
            Message {
                item: "item:old",
                conversation: DIRECT,
                order_key: "a0",
                created_at: "2026-07-01T12:00:00.000Z",
                ..Message::default()
            },
        )
        .await;
        insert(
            &pool,
            Message {
                item: "item:read",
                conversation: DIRECT,
                order_key: "a2",
                ..Message::default()
            },
        )
        .await;
        assert_eq!(
            candidate_items(&pool).await,
            [("item:read".to_owned(), ChatPersonalNoticeKind::Direct)]
        );

        mark_conversation_read_for_test(&pool, DIRECT).await;
        assert!(candidate_items(&pool).await.is_empty());

        insert(
            &pool,
            Message {
                item: "item:later",
                conversation: DIRECT,
                order_key: "a3",
                ..Message::default()
            },
        )
        .await;
        assert_eq!(
            candidate_items(&pool).await,
            [("item:later".to_owned(), ChatPersonalNoticeKind::Direct)]
        );
    });
}

#[test]
fn a_mention_in_a_reply_thread_is_read_by_the_thread_cursor() {
    tauri::async_runtime::block_on(async {
        let pool = seeded_pool().await;
        insert(
            &pool,
            Message {
                item: "item:root",
                author: LOCAL,
                ..Message::default()
            },
        )
        .await;
        sqlx::raw_sql(
            "INSERT INTO chat_reply_threads
                (id, conversation_id, root_item_id, last_activity_at, created_at, updated_at)
             VALUES ('reply-thread:one', 'conversation:test', 'item:root',
                     '2026-08-04T12:00:00.000Z', '2026-08-04T12:00:00.000Z',
                     '2026-08-04T12:00:00.000Z')",
        )
        .execute(&pool)
        .await
        .unwrap();
        insert(
            &pool,
            Message {
                item: "item:reply",
                thread: Some("reply-thread:one"),
                mentions: &[LOCAL],
                ..Message::default()
            },
        )
        .await;
        // Reading the channel's root messages leaves a reply in its thread unread.
        mark_conversation_read_for_test(&pool, "conversation:test").await;
        assert_eq!(
            candidate_items(&pool).await,
            [("item:reply".to_owned(), ChatPersonalNoticeKind::Mention)]
        );

        sqlx::raw_sql(
            "INSERT INTO chat_reply_thread_read_cursors
                (reply_thread_id, participant_id, sync_key, last_read_order_key,
                 last_read_item_id, updated_at)
             VALUES ('reply-thread:one', 'person:S7Bvjk46dxXSAdVz0KpCN2LlXavWGiwC',
                     'cursor-key', 'a1', 'item:reply', '2026-08-04T12:05:00.000Z')",
        )
        .execute(&pool)
        .await
        .unwrap();
        assert!(candidate_items(&pool).await.is_empty());
    });
}

#[test]
fn a_reply_thread_in_a_direct_conversation_is_never_a_candidate() {
    tauri::async_runtime::block_on(async {
        let pool = seeded_pool().await;
        insert(
            &pool,
            Message {
                item: "item:root",
                conversation: "conversation:direct",
                author: LOCAL,
                ..Message::default()
            },
        )
        .await;
        // Only a modified client writes a reply thread into a direct conversation.
        sqlx::raw_sql(
            "INSERT INTO chat_reply_threads
                (id, conversation_id, root_item_id, last_activity_at, created_at, updated_at)
             VALUES ('reply-thread:direct', 'conversation:direct', 'item:root',
                     '2026-08-04T12:00:00.000Z', '2026-08-04T12:00:00.000Z',
                     '2026-08-04T12:00:00.000Z')",
        )
        .execute(&pool)
        .await
        .unwrap();
        insert(
            &pool,
            Message {
                item: "item:hostile",
                conversation: "conversation:direct",
                thread: Some("reply-thread:direct"),
                mentions: &[LOCAL],
                ..Message::default()
            },
        )
        .await;
        assert!(candidate_items(&pool).await.is_empty());
    });
}

#[test]
fn a_personal_space_message_is_never_a_notice() {
    tauri::async_runtime::block_on(async {
        let pool = seeded_pool().await;
        insert(
            &pool,
            Message {
                item: "item:direct",
                conversation: DIRECT,
                ..Message::default()
            },
        )
        .await;
        assert_eq!(candidate_items(&pool).await.len(), 1);
        assert!(
            list_personal_notices(&pool, SINCE)
                .await
                .unwrap()
                .is_empty()
        );
    });
}

async fn mark_conversation_read_for_test(pool: &SqlitePool, conversation: &str) {
    crate::chat::channels::mark_conversation_read(
        pool,
        &ChatConversationId::new(conversation).unwrap(),
        LOCAL,
        &UtcTimestamp::new("2026-08-04T12:30:00.000Z").unwrap(),
    )
    .await
    .unwrap();
}

fn candidate() -> NoticeCandidate {
    NoticeCandidate {
        item_id: "item:one".to_owned(),
        conversation_id: DIRECT.to_owned(),
        kind: ChatPersonalNoticeKind::Direct,
        project_id: Some("project:test".to_owned()),
        project_name: Some("Test".to_owned()),
        project_picture: None,
        channel_id: None,
        channel_name: None,
        reply_thread_id: None,
        markdown: "Hello\n\n  there".to_owned(),
        created_at: "2026-08-04T12:00:00.000Z".to_owned(),
        group_unread: 1,
    }
}

fn verified(participant_id: Option<&str>, is_self: bool) -> ChatSharedAuthorRead {
    ChatSharedAuthorRead {
        participant_id: participant_id.map(str::to_owned),
        display_name: Some("Bob".to_owned()),
        published_name: None,
        full_name: None,
        kind: ChatSharedAuthorKind::Person,
        person_key: None,
        hue: None,
        owner_name: None,
        is_self,
        standing: ChatSharedAuthorStanding::Member,
    }
}

#[test]
fn a_notice_names_the_verified_author_and_never_the_readers_own_writing() {
    let notice = admit(
        candidate(),
        Some(verified(Some(BOB), false)),
        &HashSet::new(),
    )
    .unwrap();
    assert_eq!(notice.author_name.as_deref(), Some("Bob"));
    assert_eq!(notice.preview, "Hello there");

    // A row that claims another author is judged by the signed writer, here the reader.
    assert_eq!(
        admit(
            candidate(),
            Some(verified(Some(LOCAL), true)),
            &HashSet::new()
        ),
        None
    );
    // No creating writer is known, so nothing vouches for who wrote it.
    assert_eq!(
        admit(candidate(), Some(verified(None, false)), &HashSet::new()),
        None
    );
    // The personal space.
    assert_eq!(admit(candidate(), None, &HashSet::new()), None);
}

#[test]
fn a_long_preview_is_cut_with_an_ellipsis() {
    let long = "word ".repeat(100);
    let preview = preview_of(&long);
    assert_eq!(preview.chars().count(), MAX_PREVIEW_CHARS);
    assert!(preview.ends_with('\u{2026}'));
    assert_eq!(preview_of("  short  "), "short");
}

#[test]
fn a_blocked_person_or_their_published_agent_causes_no_notice() {
    let key = "blocked-person-key".to_owned();
    let blocked = HashSet::from([key.clone()]);
    let mut person = verified(Some(BOB), false);
    person.person_key = Some(key.clone());
    assert_eq!(admit(candidate(), Some(person.clone()), &blocked), None);

    let mut agent = person;
    agent.kind = ChatSharedAuthorKind::PublishedAgent;
    assert_eq!(admit(candidate(), Some(agent), &blocked), None);

    // Someone else's message still notifies.
    let mut other = verified(Some(EVE), false);
    other.person_key = Some("another-key".to_owned());
    assert!(admit(candidate(), Some(other), &blocked).is_some());
}

/// A candidate: its item, conversation, thread, time, channel, text, whether it is a mention, and
/// how many candidates share its conversation and kind.
type CandidateRow = (
    String,
    String,
    Option<String>,
    String,
    Option<String>,
    String,
    bool,
    i64,
);

/// The candidates of `local_id` since `since` as `query` reads them.
async fn candidate_rows(
    pool: &SqlitePool,
    query: &str,
    local_id: &str,
    since: &str,
    limit: i64,
    per_group: i64,
) -> Vec<CandidateRow> {
    sqlx::query(sqlx::AssertSqlSafe(query.to_owned()))
        .bind(local_id)
        .bind(since)
        .bind(limit)
        .bind(per_group)
        .fetch_all(pool)
        .await
        .unwrap()
        .iter()
        .map(|row| {
            (
                row.get("id"),
                row.get("conversation_id"),
                row.get("reply_thread_id"),
                row.get("created_at"),
                row.get("channel_id"),
                row.get("normalized_markdown"),
                row.get("mentioned"),
                row.get("group_unread"),
            )
        })
        .collect()
}

/// Asserts that the candidates equal those found by reading every message, for each start in
/// `starts` and for a limit that cuts them, and returns how many the first start has.
async fn assert_candidates_match_reference(
    pool: &SqlitePool,
    local_id: &str,
    starts: &[&str],
) -> usize {
    // The unary plus keeps SQLite from seeking the creation time, so it walks every item.
    let reference =
        NOTICE_CANDIDATES_SQL.replace("item.created_at >= ?2", "+item.created_at >= ?2");
    assert_ne!(reference, NOTICE_CANDIDATES_SQL);
    for since in starts {
        for (limit, per_group) in [
            (i64::MAX, i64::MAX),
            (MAX_NOTICE_CANDIDATES, MAX_NOTICES_PER_GROUP),
            (2, i64::MAX),
            (i64::MAX, 1),
        ] {
            assert_eq!(
                candidate_rows(
                    pool,
                    NOTICE_CANDIDATES_SQL,
                    local_id,
                    since,
                    limit,
                    per_group
                )
                .await,
                candidate_rows(pool, &reference, local_id, since, limit, per_group).await,
                "since {since}, at most {limit}, at most {per_group} a group"
            );
        }
    }
    candidate_rows(
        pool,
        NOTICE_CANDIDATES_SQL,
        local_id,
        starts[0],
        i64::MAX,
        i64::MAX,
    )
    .await
    .len()
}

#[test]
fn candidates_equal_a_read_of_every_message() {
    tauri::async_runtime::block_on(async {
        let pool = seeded_pool().await;
        for message in [
            Message {
                item: "item:old",
                order_key: "a1",
                mentions: &[LOCAL],
                created_at: "2026-07-31T23:59:59.999Z",
                ..Message::default()
            },
            Message {
                item: "item:edge",
                order_key: "a2",
                mentions: &[LOCAL],
                created_at: SINCE,
                ..Message::default()
            },
            Message {
                item: "item:same-time-a",
                order_key: "a3",
                mentions: &[EVE, LOCAL],
                ..Message::default()
            },
            Message {
                item: "item:same-time-b",
                order_key: "a4",
                mentions: &[LOCAL],
                ..Message::default()
            },
            Message {
                item: "item:own",
                order_key: "a5",
                author: LOCAL,
                mentions: &[LOCAL],
                ..Message::default()
            },
            Message {
                item: "item:unnamed",
                order_key: "a6",
                ..Message::default()
            },
            Message {
                item: "item:direct",
                conversation: DIRECT,
                ..Message::default()
            },
            Message {
                item: "item:deleted",
                order_key: "a7",
                mentions: &[LOCAL],
                ..Message::default()
            },
        ] {
            insert(&pool, message).await;
        }
        sqlx::query("UPDATE chat_communication_messages SET deleted_at = ? WHERE item_id = ?")
            .bind("2026-08-04T13:00:00.000Z")
            .bind("item:deleted")
            .execute(&pool)
            .await
            .unwrap();

        let starts = [
            SINCE,
            "2026-08-04T12:00:00.000Z",
            "2026-09-01T00:00:00.000Z",
        ];
        assert_eq!(
            assert_candidates_match_reference(&pool, LOCAL, &starts).await,
            4
        );
    });
}

#[test]
fn candidates_of_the_seeded_vault_equal_a_read_of_every_message() {
    use crate::benchmark::seeded_vault::{SeedOptions, SeedProfile, seeded_database};
    tauri::async_runtime::block_on(async {
        let seeded = seeded_database(SeedOptions::standalone(SeedProfile::Tiny))
            .await
            .unwrap();
        let pool = crate::runtime::vault_pools()
            .connect_path(&seeded.path)
            .await
            .unwrap();
        let local_id = local_participant_id(&pool).await.unwrap();
        let middle: String = sqlx::query_scalar(
            "SELECT created_at FROM chat_conversation_items WHERE item_kind = 'message'
             ORDER BY created_at LIMIT 1
             OFFSET (SELECT count(*) / 2 FROM chat_conversation_items WHERE item_kind = 'message')",
        )
        .fetch_one(&pool)
        .await
        .unwrap();

        assert_candidates_match_reference(&pool, &local_id, &["", &middle]).await;
        // The seeded person wrote every message that mentions them and read every channel. Giving
        // half of their messages to the most active other author and forgetting what they read
        // makes those mentions candidates.
        sqlx::query(
            "UPDATE chat_communication_messages
             SET author_participant_id = (
                 SELECT author_participant_id FROM chat_communication_messages
                 WHERE author_participant_id <> ?1
                 GROUP BY author_participant_id
                 ORDER BY count(*) DESC, author_participant_id LIMIT 1
             )
             WHERE author_participant_id = ?1 AND rowid % 2 = 0",
        )
        .bind(&local_id)
        .execute(&pool)
        .await
        .unwrap();
        for table in [
            "chat_conversation_read_cursors",
            "chat_reply_thread_read_cursors",
        ] {
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "DELETE FROM {table} WHERE participant_id = ?"
            )))
            .bind(&local_id)
            .execute(&pool)
            .await
            .unwrap();
        }
        let count = assert_candidates_match_reference(&pool, &local_id, &["", &middle]).await;

        assert!(count > 0);
        pool.close().await;
    });
}

#[test]
fn a_candidate_carries_its_projects_name_and_picture() {
    tauri::async_runtime::block_on(async {
        let pool = seeded_pool().await;
        sqlx::query(
            "UPDATE projects SET color = 4, icon_name = 'sprout', icon_enabled = 1,
                 image_path = 'project-icons/test.png', image_byte_size = 1024,
                 image_center_x = 2500, image_center_y = 7500, image_zoom = 12000,
                 image_enabled = 0
             WHERE id = 'project:test'",
        )
        .execute(&pool)
        .await
        .unwrap();
        insert(
            &pool,
            Message {
                item: "item:direct",
                conversation: DIRECT,
                ..Message::default()
            },
        )
        .await;

        let candidates = notice_candidates(&pool, LOCAL, SINCE).await.unwrap();
        let [candidate] = candidates.as_slice() else {
            panic!("expected one candidate, got {candidates:?}");
        };
        assert!(candidate.project_name.is_some());
        assert_eq!(
            candidate.project_picture,
            Some(ChatProjectPictureRead {
                color: Some(4),
                icon_name: Some("sprout".to_owned()),
                icon_shown: true,
                image: Some(ChatProjectImageRead {
                    path: "project-icons/test.png".to_owned(),
                    center_x: 2500,
                    center_y: 7500,
                    zoom: 12000,
                    shown: false,
                }),
            })
        );
    });
}

#[test]
fn a_busy_conversation_keeps_its_full_count_without_crowding_out_a_quiet_one() {
    tauri::async_runtime::block_on(async {
        let pool = seeded_pool().await;
        let busy = usize::try_from(MAX_NOTICES_PER_GROUP).unwrap() + 5;
        for index in 0..busy {
            let item = format!("item:busy-{index:02}");
            let order_key = format!("b{index:02}");
            let created_at = format!("2026-08-04T13:{index:02}:00.000Z");
            insert(
                &pool,
                Message {
                    item: &item,
                    order_key: &order_key,
                    mentions: &[LOCAL],
                    created_at: &created_at,
                    ..Message::default()
                },
            )
            .await;
        }
        insert(
            &pool,
            Message {
                item: "item:quiet",
                conversation: DIRECT,
                ..Message::default()
            },
        )
        .await;

        let candidates = notice_candidates(&pool, LOCAL, SINCE).await.unwrap();
        let mentions: Vec<_> = candidates
            .iter()
            .filter(|candidate| candidate.kind == ChatPersonalNoticeKind::Mention)
            .collect();
        assert_eq!(
            mentions.len(),
            usize::try_from(MAX_NOTICES_PER_GROUP).unwrap()
        );
        assert_eq!(mentions[0].item_id, format!("item:busy-{:02}", busy - 1));
        assert!(
            mentions
                .iter()
                .all(|candidate| candidate.group_unread == u32::try_from(busy).unwrap())
        );
        let quiet = candidates
            .iter()
            .find(|candidate| candidate.item_id == "item:quiet")
            .expect("the quiet conversation keeps its notice");
        assert_eq!(quiet.group_unread, 1);
    });
}

#[test]
fn refused_candidates_leave_the_unread_count() {
    let notice = |item: &str, conversation: &str, unread_count| {
        let mut candidate = candidate();
        candidate.item_id = item.to_owned();
        candidate.conversation_id = conversation.to_owned();
        candidate.group_unread = unread_count;
        admit(candidate, Some(verified(Some(BOB), false)), &HashSet::new()).unwrap()
    };
    let mut notices = [
        notice("item:a", DIRECT, 12),
        notice("item:b", "conversation:other", 3),
    ];
    let refused = HashMap::from([((DIRECT.to_owned(), ChatPersonalNoticeKind::Direct), 2)]);

    discount_refused(&mut notices, &refused);

    assert_eq!(notices[0].unread_count, 10);
    assert_eq!(notices[1].unread_count, 3);
}
