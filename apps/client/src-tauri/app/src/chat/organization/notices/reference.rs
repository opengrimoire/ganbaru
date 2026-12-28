//! The reference read of notice candidates, which walks every message.

use super::{MAX_NOTICE_CANDIDATES, MAX_NOTICES_PER_GROUP, NOTICE_CANDIDATES_SQL};
use sqlx::{Row, SqlitePool};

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
pub(crate) async fn assert_candidates_match_reference(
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
