use super::helpers::*;

#[test]
fn undo_state_round_trips_and_clears_for_active_page() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        let state_json = r#"{"schema_version":1,"undo":[],"redo":[]}"#;

        undo_state::save_undo_state(&pool, PAGE_A, state_json)
            .await
            .unwrap();
        assert_eq!(
            undo_state::load_undo_state(&pool, PAGE_A).await.unwrap(),
            Some(state_json.to_string())
        );

        undo_state::clear_undo_state(&pool, PAGE_A).await.unwrap();
        assert_eq!(
            undo_state::load_undo_state(&pool, PAGE_A).await.unwrap(),
            None
        );
    });
}

#[test]
fn undo_state_rejects_invalid_or_oversized_json() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;

        let invalid_error = undo_state::save_undo_state(&pool, PAGE_A, "{bad")
            .await
            .unwrap_err();
        assert!(invalid_error.starts_with("parse notes undo state:"));

        let oversized = format!(r#"{{"payload":"{}"}}"#, "x".repeat(512 * 1024));
        assert_eq!(
            undo_state::save_undo_state(&pool, PAGE_A, &oversized).await,
            Err("notes undo state is too large".to_string())
        );
    });
}

#[test]
fn undo_state_rejects_inactive_pages() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        writes::trash_page(&pool, PAGE_A, true).await.unwrap();

        assert_eq!(
            undo_state::save_undo_state(&pool, PAGE_A, "{}").await,
            Err("notes page not found".to_string())
        );
    });
}

/// A 100-byte undo state whose only content names `tag`.
fn sized_state(tag: &str) -> String {
    let state = format!(r#"{{"schema_version":1,"undo":[],"redo":[],"tag":"{tag}"}}"#);
    format!(
        r#"{{"schema_version":1,"undo":[],"redo":[],"tag":"{tag}","pad":"{}"}}"#,
        "x".repeat(100 - state.len() - 9)
    )
}

async fn set_updated_at(pool: &sqlx::SqlitePool, page_id: &str, at: &str) {
    sqlx::query("UPDATE notes_undo_state SET updated_at = ? WHERE page_id = ?")
        .bind(at)
        .bind(page_id)
        .execute(pool)
        .await
        .unwrap();
}

async fn saved_pages(pool: &sqlx::SqlitePool) -> Vec<String> {
    sqlx::query_scalar("SELECT page_id FROM notes_undo_state ORDER BY page_id")
        .fetch_all(pool)
        .await
        .unwrap()
}

#[test]
fn undo_state_beyond_the_budget_evicts_the_least_recently_edited_page() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        for (page, block) in [(PAGE_A, BLOCK_A), (PAGE_B, BLOCK_B), (PAGE_C, BLOCK_C)] {
            create_page(&pool, page, block).await;
        }
        assert_eq!(sized_state("a").len(), 100);
        undo_state::save_undo_state(&pool, PAGE_A, &sized_state("a"))
            .await
            .unwrap();
        undo_state::save_undo_state(&pool, PAGE_B, &sized_state("b"))
            .await
            .unwrap();
        // Months apart: age alone never evicts.
        set_updated_at(&pool, PAGE_A, "2026-01-01T00:00:00.000Z").await;
        set_updated_at(&pool, PAGE_B, "2026-06-01T00:00:00.000Z").await;
        undo_state::save_undo_state(&pool, PAGE_C, &sized_state("c"))
            .await
            .unwrap();
        assert_eq!(saved_pages(&pool).await, [PAGE_A, PAGE_B, PAGE_C]);

        // A budget for two states keeps the two most recently edited pages.
        undo_state::save_undo_state_within(&pool, PAGE_C, &sized_state("c"), 250)
            .await
            .unwrap();
        assert_eq!(saved_pages(&pool).await, [PAGE_B, PAGE_C]);
        assert_eq!(
            undo_state::load_undo_state(&pool, PAGE_B).await.unwrap(),
            Some(sized_state("b"))
        );

        // Saving an older page makes it the newest, and the page just saved always stays.
        undo_state::save_undo_state_within(&pool, PAGE_B, &sized_state("b"), 10)
            .await
            .unwrap();
        assert_eq!(saved_pages(&pool).await, [PAGE_B]);
    });
}

#[test]
fn undo_state_goes_with_a_deleted_page() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        undo_state::save_undo_state(&pool, PAGE_A, &sized_state("a"))
            .await
            .unwrap();
        writes::trash_page(&pool, PAGE_A, true).await.unwrap();
        writes::permanently_delete_page(&pool, PAGE_A)
            .await
            .unwrap();
        assert!(saved_pages(&pool).await.is_empty());
    });
}
