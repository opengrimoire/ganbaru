//! Reference reads of the channel lists: slower forms that the list reads must equal on any vault.

use super::{
    channel_read_query, current_failure_window_start, local_participant_sql,
    took_part_in_thread_sql,
};
use crate::chat::organization::read_memberships_by_conversation;
use ganbaru_chat_contracts::models::ChatConversationMembershipRead;
use sqlx::{AssertSqlSafe, Row, SqlitePool};
use std::collections::BTreeMap;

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
pub(crate) async fn assert_unread_replies_match_reference(
    pool: &SqlitePool,
) -> BTreeMap<String, i64> {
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

/// What a membership shows besides its participant's own fields.
type Shown = (String, String, u64, bool, bool);

/// The memberships of `conversation` read row by row, in the order a list shows them.
async fn reference_memberships(
    pool: &SqlitePool,
    conversation: &str,
    include_removed: bool,
) -> Vec<Shown> {
    let rows = sqlx::query_as::<_, (String, i64, Option<String>)>(
        "SELECT participant_id, revision, removed_at FROM chat_conversation_memberships
         WHERE conversation_id = ?1 AND (?2 OR removed_at IS NULL)
         ORDER BY membership_role = 'owner' DESC, created_at, participant_id",
    )
    .bind(conversation)
    .bind(include_removed)
    .fetch_all(pool)
    .await
    .unwrap();
    let mut memberships = Vec::new();
    for (participant_id, revision, removed_at) in rows {
        let (kind, name) = sqlx::query_as::<_, (String, String)>(
            "SELECT participant_kind, display_name FROM chat_participants WHERE id = ?",
        )
        .bind(&participant_id)
        .fetch_one(pool)
        .await
        .unwrap();
        let in_channel = sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM chat_agent_channel_memberships
             WHERE conversation_id = ? AND agent_id = ? AND removed_at IS NULL",
        )
        .bind(conversation)
        .bind(&participant_id)
        .fetch_one(pool)
        .await
        .unwrap();
        memberships.push((
            participant_id,
            name,
            u64::try_from(revision).unwrap(),
            removed_at.is_some(),
            kind == "ai_agent" && removed_at.is_none() && in_channel > 0,
        ));
    }
    memberships
}

fn shown(membership: &ChatConversationMembershipRead) -> Shown {
    (
        membership.participant.id.as_str().to_owned(),
        membership.participant.display_name.clone(),
        membership.revision,
        membership.removed_at.is_some(),
        membership.agent_in_channel,
    )
}

/// Asserts that one read of every conversation's memberships equals the reference of each, and
/// returns how many memberships there are.
pub(crate) async fn assert_memberships_match_reference(pool: &SqlitePool) -> usize {
    let mut conversations = sqlx::query_scalar::<_, String>("SELECT id FROM chat_conversations")
        .fetch_all(pool)
        .await
        .unwrap();
    conversations.push("conversation:unknown".to_owned());
    let mut count = 0;
    for include_removed in [false, true] {
        let memberships = read_memberships_by_conversation(pool, &conversations, include_removed)
            .await
            .unwrap();
        for conversation in &conversations {
            let read = memberships
                .get(conversation)
                .map(|memberships| memberships.iter().map(shown).collect::<Vec<_>>())
                .unwrap_or_default();
            assert_eq!(
                read,
                reference_memberships(pool, conversation, include_removed).await,
                "{conversation}"
            );
            count += read.len();
        }
    }
    count
}
