//! Channel lists: every count equals its reference read, on fixtures for the cases where a
//! rewritten read could differ and on the seeded vault.

use super::super::{
    LOCAL_PARTICIPANT_ID, channel_read_query, current_failure_window_start, local_participant_sql,
    mark_conversation_read, took_part_in_thread_sql,
};
use super::timestamp;
use crate::benchmark::seeded_vault::{SeedOptions, SeedProfile, seeded_database};
use crate::chat::tests::attention::{SEEDED_AT, minutes_after_seed, seed_agent, seed_channel};
use ganbaru_chat_contracts::models::{ChatConversationId, ChatReplyThreadId};
use sqlx::{AssertSqlSafe, Row, SqlitePool};
use std::collections::BTreeMap;

const AGENT: &str = "participant:listing-agent";
const OTHER_AGENT: &str = "participant:listing-other";

/// The reference form of [`took_part_in_thread_sql`]: one condition over roots and replies.
fn took_part_reference_sql(local_sql: &str) -> String {
    format!(
        "EXISTS (
            SELECT 1 FROM chat_conversation_items own
            JOIN chat_communication_messages own_message ON own_message.item_id = own.id
            WHERE (own.id = thread.root_item_id OR own.reply_thread_id = thread.id)
              AND own_message.author_participant_id = {local_sql}
        )"
    )
}

/// Writes the message `item_id` by `author`, a root when `thread_id` is missing.
async fn seed_item(
    pool: &SqlitePool,
    conversation_id: &str,
    thread_id: Option<&str>,
    item_id: &str,
    author: Option<&str>,
    order_key: &str,
    minutes: i64,
) {
    let at = minutes_after_seed(minutes);
    sqlx::query(
        "INSERT INTO chat_conversation_items
            (id, conversation_id, reply_thread_id, item_kind, order_key, created_at)
         VALUES (?, ?, ?, 'message', ?, ?)",
    )
    .bind(item_id)
    .bind(conversation_id)
    .bind(thread_id)
    .bind(order_key)
    .bind(&at)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO chat_communication_messages (item_id, author_participant_id, created_at)
         VALUES (?, ?, ?)",
    )
    .bind(item_id)
    .bind(author)
    .bind(&at)
    .execute(pool)
    .await
    .unwrap();
}

/// Writes the reply thread `thread_id` whose root `author` wrote, with one reply per entry of
/// `replies`: its author and its minutes after the seed time. Item ids are `{thread_id}.{n}`.
async fn seed_thread(
    pool: &SqlitePool,
    conversation_id: &str,
    thread_id: &str,
    author: Option<&str>,
    replies: &[(Option<&str>, i64)],
) {
    let root = format!("{thread_id}.root");
    seed_item(pool, conversation_id, None, &root, author, "a1", 0).await;
    sqlx::query(
        "INSERT INTO chat_reply_threads
            (id, conversation_id, root_item_id, last_activity_at, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(thread_id)
    .bind(conversation_id)
    .bind(&root)
    .bind(SEEDED_AT)
    .bind(SEEDED_AT)
    .bind(SEEDED_AT)
    .execute(pool)
    .await
    .unwrap();
    for (index, (author, minutes)) in replies.iter().enumerate() {
        seed_item(
            pool,
            conversation_id,
            Some(thread_id),
            &format!("{thread_id}.{index}"),
            *author,
            &format!("a{}", index + 1),
            *minutes,
        )
        .await;
    }
}

/// One channel per way a reply can count or not count as unread, named after it, with the
/// count each must show.
async fn seed_unread_reply_cases(pool: &SqlitePool) -> BTreeMap<String, i64> {
    seed_agent(pool, AGENT, "Listing agent").await;
    seed_agent(pool, OTHER_AGENT, "Other agent").await;
    let local = Some(LOCAL_PARTICIPANT_ID);
    let agent = Some(AGENT);
    let mut expected = BTreeMap::new();
    let mut conversations = BTreeMap::new();
    for (name, count) in [
        ("own-root", 2),
        ("own-reply", 1),
        ("only-others", 0),
        ("only-own", 0),
        ("opened", 1),
        ("deleted", 1),
        ("authorless", 1),
        ("read-thread", 1),
        ("two-threads", 1),
    ] {
        let channel_id = format!("channel:{name}");
        let conversation = seed_channel(pool, "project-chat", &channel_id, name, false).await;
        expected.insert(channel_id, count);
        conversations.insert(name, conversation);
    }
    let conversation = |name: &str| conversations[name].as_str();

    let replies = [(agent, 1), (Some(OTHER_AGENT), 2)];
    seed_thread(
        pool,
        conversation("own-root"),
        "thread:own-root",
        local,
        &replies,
    )
    .await;
    let replies = [(local, 1), (agent, 2)];
    seed_thread(
        pool,
        conversation("own-reply"),
        "thread:own-reply",
        agent,
        &replies,
    )
    .await;
    let replies = [(agent, 1), (Some(OTHER_AGENT), 2)];
    seed_thread(
        pool,
        conversation("only-others"),
        "thread:only-others",
        agent,
        &replies,
    )
    .await;
    seed_thread(
        pool,
        conversation("only-own"),
        "thread:only-own",
        local,
        &[(local, 1)],
    )
    .await;
    let replies = [(agent, 1), (agent, 10)];
    seed_thread(
        pool,
        conversation("opened"),
        "thread:opened",
        local,
        &replies,
    )
    .await;
    mark_conversation_read(
        pool,
        &ChatConversationId::new(conversation("opened")).unwrap(),
        LOCAL_PARTICIPANT_ID,
        &timestamp(minutes_after_seed(5)).unwrap(),
    )
    .await
    .unwrap();
    let replies = [(agent, 1), (agent, 2)];
    seed_thread(
        pool,
        conversation("deleted"),
        "thread:deleted",
        local,
        &replies,
    )
    .await;
    sqlx::query("UPDATE chat_communication_messages SET deleted_at = ? WHERE item_id = ?")
        .bind(SEEDED_AT)
        .bind("thread:deleted.0")
        .execute(pool)
        .await
        .unwrap();
    seed_thread(
        pool,
        conversation("authorless"),
        "thread:authorless",
        local,
        &[(None, 1)],
    )
    .await;
    let replies = [(agent, 1), (agent, 2)];
    seed_thread(
        pool,
        conversation("read-thread"),
        "thread:read",
        local,
        &replies,
    )
    .await;
    crate::chat::tests::attention::seed_reply_thread_cursor(
        pool,
        "thread:read",
        "a1",
        "thread:read.0",
    )
    .await;
    seed_thread(
        pool,
        conversation("two-threads"),
        "thread:mine",
        local,
        &[(agent, 1)],
    )
    .await;
    seed_item(
        pool,
        conversation("two-threads"),
        None,
        "item:plain",
        agent,
        "a2",
        3,
    )
    .await;
    sqlx::raw_sql(AssertSqlSafe(format!(
        "INSERT INTO chat_reply_threads
            (id, conversation_id, root_item_id, last_activity_at, created_at, updated_at)
         VALUES ('thread:theirs', '{}', 'item:plain', '{SEEDED_AT}', '{SEEDED_AT}', '{SEEDED_AT}')",
        conversation("two-threads")
    )))
    .execute(pool)
    .await
    .unwrap();
    seed_item(
        pool,
        conversation("two-threads"),
        Some("thread:theirs"),
        "item:theirs",
        agent,
        "a3",
        4,
    )
    .await;
    expected
}

async fn unread_reply_counts(pool: &SqlitePool, query: &str) -> BTreeMap<String, i64> {
    sqlx::query(AssertSqlSafe(query.to_owned()))
        .bind(current_failure_window_start())
        .fetch_all(pool)
        .await
        .unwrap()
        .iter()
        .map(|row| (row.get("id"), row.get("unread_reply_count")))
        .collect()
}

/// Asserts that every channel counts the unread replies of the reference read and returns them.
async fn assert_unread_replies_match_reference(pool: &SqlitePool) -> BTreeMap<String, i64> {
    let local_id = ganbaru_chat::local_participant::local_participant_id(pool)
        .await
        .unwrap();
    let local_sql = local_participant_sql(&local_id).unwrap();
    let query = channel_read_query(&local_sql, "1", None);
    let reference = query.replace(
        &took_part_in_thread_sql(&local_sql),
        &took_part_reference_sql(&local_sql),
    );
    assert_ne!(query, reference, "the reference form is not in place");
    let counts = unread_reply_counts(pool, &query).await;
    assert_eq!(counts, unread_reply_counts(pool, &reference).await);
    counts
}

#[tokio::test]
async fn unread_replies_count_only_threads_the_person_took_part_in() {
    let pool = crate::chat::tests::repository::pool_with_thread().await;
    let expected = seed_unread_reply_cases(&pool).await;

    let counts = assert_unread_replies_match_reference(&pool).await;

    for (channel_id, count) in expected {
        assert_eq!(counts[&channel_id], count, "{channel_id}");
    }
}

#[tokio::test]
async fn unread_replies_of_the_seeded_vault_match_the_reference() {
    let seeded = seeded_database(SeedOptions::standalone(SeedProfile::Tiny))
        .await
        .unwrap();
    let pool = crate::runtime::vault_pools()
        .connect_path(&seeded.path)
        .await
        .unwrap();

    let counts = assert_unread_replies_match_reference(&pool).await;

    assert!(counts.values().any(|count| *count > 0));
    pool.close().await;
}

#[tokio::test]
async fn thread_summaries_show_the_three_authors_who_joined_last() {
    let pool = crate::chat::tests::repository::pool_with_thread().await;
    let authors = ["first", "second", "third", "fourth"].map(|name| format!("participant:{name}"));
    for author in &authors {
        seed_agent(&pool, author, author).await;
    }
    let conversation =
        seed_channel(&pool, "project-chat", "channel:authors", "authors", false).await;
    let replies = [0, 1, 2, 3, 0].map(|index: usize| (Some(authors[index].as_str()), 1));
    seed_thread(&pool, &conversation, "thread:authors", None, &replies).await;
    // The reference form leaves the choice among an author's replies to the scan order, which
    // this index fixes.
    let reference = sqlx::query_scalar::<_, String>(
        "SELECT DISTINCT message.author_participant_id
         FROM chat_conversation_items item INDEXED BY idx_chat_conversation_items_order
         CROSS JOIN chat_communication_messages message ON message.item_id = item.id
         WHERE item.reply_thread_id = ? AND message.author_participant_id IS NOT NULL
         ORDER BY item.order_key DESC, item.id DESC LIMIT 3",
    )
    .bind("thread:authors")
    .fetch_all(&pool)
    .await
    .unwrap();

    let summary = crate::chat::organization::read_reply_thread_summary(
        &pool,
        &ChatReplyThreadId::new("thread:authors").unwrap(),
    )
    .await
    .unwrap();

    let shown: Vec<&str> = summary
        .participants
        .iter()
        .map(|participant| participant.id.as_str())
        .collect();
    assert_eq!(
        shown,
        [
            "participant:fourth",
            "participant:third",
            "participant:second"
        ]
    );
    assert_eq!(shown, reference);
}
