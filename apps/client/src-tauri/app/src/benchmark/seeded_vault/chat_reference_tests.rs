//! The Chat reads equal their reference forms on the seeded vault.

use super::{SeedOptions, SeedProfile, seeded_database};
use ganbaru_chat::local_participant::local_participant_id;
use ganbaru_chat_services::channels::reference::{
    assert_memberships_match_reference, assert_unread_replies_match_reference,
};
use ganbaru_chat_services::organization::message_reads::reference::{
    assert_page_matches_reference, newest_message_pages,
};
use ganbaru_chat_services::organization::notices::reference::assert_candidates_match_reference;

#[tokio::test]
async fn unread_replies_of_the_seeded_vault_match_the_reference() {
    let seeded = seeded_database(SeedOptions::standalone(SeedProfile::Tiny))
        .await
        .unwrap();
    let pool = ganbaru_host::vault_pools()
        .connect_path(&seeded.path)
        .await
        .unwrap();

    let counts = assert_unread_replies_match_reference(&pool).await;

    assert!(counts.values().any(|count| *count > 0));
    pool.close().await;
}

#[tokio::test]
async fn the_seeded_vault_lists_the_members_of_each_conversation() {
    let seeded = seeded_database(SeedOptions::standalone(SeedProfile::Tiny))
        .await
        .unwrap();
    let pool = ganbaru_host::vault_pools()
        .connect_path(&seeded.path)
        .await
        .unwrap();
    assert!(assert_memberships_match_reference(&pool).await > 0);
    pool.close().await;
}

#[tokio::test]
async fn the_seeded_vault_reads_every_page_as_its_messages_alone() {
    let seeded = seeded_database(SeedOptions::standalone(SeedProfile::Tiny))
        .await
        .unwrap();
    let pool = ganbaru_host::vault_pools()
        .connect_path(&seeded.path)
        .await
        .unwrap();
    let pages = newest_message_pages(&pool, 50).await;
    let mut threads = 0;
    for page in &pages {
        let reads = assert_page_matches_reference(&pool, page).await;
        threads += reads
            .iter()
            .filter(|read| read.reply_thread.is_some())
            .count();
    }
    assert!(threads > 0, "the seeded vault has reply threads");
    pool.close().await;
}

#[test]
fn candidates_of_the_seeded_vault_equal_a_read_of_every_message() {
    tokio::runtime::Runtime::new()
        .expect("start a runtime")
        .block_on(async {
            let seeded = seeded_database(SeedOptions::standalone(SeedProfile::Tiny))
                .await
                .unwrap();
            let pool = ganbaru_host::vault_pools()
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
