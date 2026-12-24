use super::helpers::*;
use crate::sync_apply::refresh_after_apply;
use crate::sync_repair::repair_structure;
use ganbaru_sync::manifest::vault::notes::{ASSETS_TABLE, BLOCKS_TABLE, PAGES_TABLE};

fn chain_id(level: i64) -> String {
    format!("e0000000-0000-4000-8000-{level:012}")
}

/// Stores a chain of `levels` paragraphs on `PAGE_A`, the block of level `n` at depth `n`.
async fn insert_chain(pool: &SqlitePool, levels: i64) {
    sqlx::query(
        "WITH RECURSIVE ids(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM ids WHERE n < ?1)
         INSERT INTO notes_blocks (id, page_id, parent_type, parent_page_id, parent_block_id, type, text, plain_text, order_key)
         SELECT printf('e0000000-0000-4000-8000-%012d', n), ?2,
            CASE WHEN n = 1 THEN 'page_id' ELSE 'block_id' END,
            CASE WHEN n = 1 THEN ?2 END,
            CASE WHEN n = 1 THEN NULL ELSE printf('e0000000-0000-4000-8000-%012d', n - 1) END,
            'paragraph', '{\"rich_text\":[]}', '', 'a5' FROM ids",
    )
    .bind(levels)
    .bind(PAGE_A)
    .execute(pool)
    .await
    .unwrap();
}

async fn placement(pool: &SqlitePool, id: &str) -> (Option<String>, Option<String>, String) {
    sqlx::query_as("SELECT parent_page_id, parent_block_id, page_id FROM notes_blocks WHERE id = ?")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn max_block_depth(pool: &SqlitePool) -> i64 {
    sqlx::query_scalar(
        "WITH RECURSIVE tree(id, depth) AS (
             SELECT id, 1 FROM notes_blocks WHERE parent_page_id IS NOT NULL
             UNION ALL
             SELECT child.id, tree.depth + 1 FROM notes_blocks AS child
             JOIN tree ON child.parent_block_id = tree.id
         )
         SELECT MAX(depth) FROM tree",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

#[test]
fn repair_breaks_block_cycle_at_smallest_id_after_last_root() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        writes::append_block_children(
            &pool,
            NoteAppendBlockChildren {
                parent: block_parent(BLOCK_A),
                after: None,
                children: vec![block(BLOCK_C, "paragraph", paragraph_payload("c"))],
            },
        )
        .await
        .unwrap();
        writes::append_block_children(
            &pool,
            NoteAppendBlockChildren {
                parent: block_parent(BLOCK_C),
                after: None,
                children: vec![block(BLOCK_D, "paragraph", paragraph_payload("d"))],
            },
        )
        .await
        .unwrap();
        // A merge that nests C under D while D stays under C.
        sqlx::query("UPDATE notes_blocks SET parent_block_id = ? WHERE id = ?")
            .bind(BLOCK_D)
            .bind(BLOCK_C)
            .execute(&pool)
            .await
            .unwrap();

        let report = repair_structure(&pool, &[], &[BLOCK_C.to_string()])
            .await
            .unwrap();

        assert_eq!(report.cycle_blocks, vec![BLOCK_C.to_string()]);
        assert!(report.unplaced_blocks.is_empty());
        assert_eq!(
            placement(&pool, BLOCK_C).await,
            (Some(PAGE_A.to_string()), None, PAGE_A.to_string())
        );
        assert_eq!(
            placement(&pool, BLOCK_D).await,
            (None, Some(BLOCK_C.to_string()), PAGE_A.to_string())
        );
        let roots: Vec<String> = sqlx::query_scalar(
            "SELECT id FROM notes_blocks WHERE parent_page_id = ? ORDER BY order_key, id",
        )
        .bind(PAGE_A)
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(roots, vec![BLOCK_A.to_string(), BLOCK_C.to_string()]);
        let queued: i64 =
            sqlx::query_scalar("SELECT count(*) FROM notes_page_history_pending WHERE page_id = ?")
                .bind(PAGE_A)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(queued, 1);
        // A second pass finds nothing left to repair.
        let again = repair_structure(&pool, &[], &[BLOCK_C.to_string(), BLOCK_D.to_string()])
            .await
            .unwrap();
        assert!(again.is_empty());
    });
}

#[test]
fn repair_leaves_a_cycle_without_a_known_page_unplaced() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        insert_chain(&pool, 2).await;
        sqlx::query(
            "UPDATE notes_blocks
             SET parent_type = 'block_id', parent_page_id = NULL, parent_block_id = ?, page_id = ''
             WHERE id = ?",
        )
        .bind(chain_id(2))
        .bind(chain_id(1))
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("UPDATE notes_blocks SET page_id = '' WHERE id = ?")
            .bind(chain_id(2))
            .execute(&pool)
            .await
            .unwrap();

        let report = repair_structure(&pool, &[], &[chain_id(2)]).await.unwrap();

        assert!(report.cycle_blocks.is_empty());
        assert_eq!(report.unplaced_blocks, vec![chain_id(1)]);
        assert_eq!(
            placement(&pool, &chain_id(1)).await,
            (None, Some(chain_id(2)), String::new())
        );
    });
}

#[test]
fn repair_lifts_the_block_past_the_depth_bound_to_its_page_root() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        let levels = writes::MAX_BLOCK_DEPTH + 2;
        insert_chain(&pool, levels).await;

        let report = repair_structure(&pool, &[], &[chain_id(levels)])
            .await
            .unwrap();

        let lifted = chain_id(writes::MAX_BLOCK_DEPTH + 1);
        assert_eq!(report.deep_blocks, vec![lifted.clone()]);
        assert_eq!(
            placement(&pool, &lifted).await,
            (Some(PAGE_A.to_string()), None, PAGE_A.to_string())
        );
        assert_eq!(
            placement(&pool, &chain_id(levels)).await,
            (None, Some(lifted), PAGE_A.to_string())
        );
        assert_eq!(max_block_depth(&pool).await, writes::MAX_BLOCK_DEPTH);
    });
}

#[test]
fn repair_moves_the_smallest_page_of_a_nesting_cycle_to_the_root_and_trashes_its_block() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        create_page(&pool, PAGE_B, BLOCK_B).await;
        writes::move_page(
            &pool,
            PAGE_B,
            NoteMovePage {
                parent: page_parent(PAGE_A),
                folder_id: None,
            },
        )
        .await
        .unwrap();
        // A merge that also nests A in B through a child page block of its own.
        sqlx::query(
            "INSERT INTO notes_blocks (id, page_id, parent_type, parent_page_id, type, plain_text, order_key)
             VALUES (?1, ?2, 'page_id', ?2, 'child_page', 'First page', 'az')",
        )
        .bind(PAGE_A)
        .bind(PAGE_B)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "UPDATE notes_pages
             SET parent_type = 'page_id', parent_page_id = ?, child_block_id = id, project_id = NULL
             WHERE id = ?",
        )
        .bind(PAGE_B)
        .bind(PAGE_A)
        .execute(&pool)
        .await
        .unwrap();

        let report = repair_structure(&pool, &[PAGE_A.to_string()], &[])
            .await
            .unwrap();

        assert_eq!(report.detached_pages, vec![PAGE_A.to_string()]);
        let page_a: (String, Option<String>, Option<String>) = sqlx::query_as(
            "SELECT parent_type, parent_page_id, child_block_id FROM notes_pages WHERE id = ?",
        )
        .bind(PAGE_A)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(page_a, ("workspace".to_string(), None, None));
        // The block stays as a trashed row, the way a move out of a parent page leaves it.
        let block_a: i64 = sqlx::query_scalar("SELECT in_trash FROM notes_blocks WHERE id = ?")
            .bind(PAGE_A)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(block_a, 1);
        let page_b: (String, Option<String>) =
            sqlx::query_as("SELECT parent_type, parent_page_id FROM notes_pages WHERE id = ?")
                .bind(PAGE_B)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(page_b, ("page_id".to_string(), Some(PAGE_A.to_string())));
    });
}

async fn set_applying(pool: &SqlitePool, applying: bool) {
    sqlx::query("UPDATE sync_apply_state SET applying = ? WHERE singleton = 1")
        .bind(i64::from(applying))
        .execute(pool)
        .await
        .unwrap();
}

/// Stores `PAGE_B` at the root of a project and nests `PAGE_A` under it.
async fn nest_a_under_project_page_b(pool: &SqlitePool) {
    sqlx::query("INSERT INTO project_groups (id, name, order_key) VALUES ('group', 'Group', 'a1')")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO projects (id, name) VALUES ('project', 'Project'); INSERT INTO collaboration_placements (id, group_id, order_key) VALUES ('project', 'group', 'a1')",
    )
    .execute(pool)
    .await
    .unwrap();
    create_page(pool, PAGE_A, BLOCK_A).await;
    create_page(pool, PAGE_B, BLOCK_B).await;
    sqlx::query("UPDATE notes_pages SET project_id = 'project' WHERE id = ?")
        .bind(PAGE_B)
        .execute(pool)
        .await
        .unwrap();
    writes::move_page(
        pool,
        PAGE_A,
        NoteMovePage {
            parent: page_parent(PAGE_B),
            folder_id: None,
        },
    )
    .await
    .unwrap();
}

async fn page_nesting(
    pool: &SqlitePool,
    id: &str,
) -> (String, Option<String>, Option<String>, Option<String>) {
    sqlx::query_as(
        "SELECT parent_type, parent_page_id, child_block_id, project_id FROM notes_pages WHERE id = ?",
    )
    .bind(id)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[test]
fn repair_moves_a_page_whose_block_is_not_a_child_page_block_to_its_project_root() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        nest_a_under_project_page_b(&pool).await;
        // A merged block kind that no longer pairs with the page.
        set_applying(&pool, true).await;
        sqlx::query("UPDATE notes_blocks SET type = 'paragraph' WHERE id = ?")
            .bind(PAGE_A)
            .execute(&pool)
            .await
            .unwrap();
        set_applying(&pool, false).await;

        let report = repair_structure(&pool, &[], &[PAGE_A.to_string()])
            .await
            .unwrap();

        assert_eq!(report.unpaired_pages, vec![PAGE_A.to_string()]);
        assert_eq!(
            page_nesting(&pool, PAGE_A).await,
            (
                "workspace".to_string(),
                None,
                None,
                Some("project".to_string())
            )
        );
        let again = repair_structure(&pool, &[PAGE_A.to_string()], &[PAGE_A.to_string()])
            .await
            .unwrap();
        assert!(again.is_empty());
    });
}

#[test]
fn repair_nests_a_page_again_under_its_own_child_page_block() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        nest_a_under_project_page_b(&pool).await;
        // A merged page placement that lost its block while the block stayed in place.
        set_applying(&pool, true).await;
        sqlx::query(
            "UPDATE notes_pages
             SET parent_type = 'workspace', parent_page_id = NULL, child_block_id = NULL
             WHERE id = ?",
        )
        .bind(PAGE_A)
        .execute(&pool)
        .await
        .unwrap();
        set_applying(&pool, false).await;

        let report = repair_structure(&pool, &[PAGE_A.to_string()], &[])
            .await
            .unwrap();

        assert_eq!(report.paired_pages, vec![PAGE_A.to_string()]);
        assert_eq!(
            page_nesting(&pool, PAGE_A).await,
            (
                "page_id".to_string(),
                Some(PAGE_B.to_string()),
                Some(PAGE_A.to_string()),
                None
            )
        );
        let queued: i64 =
            sqlx::query_scalar("SELECT count(*) FROM notes_page_history_pending WHERE page_id = ?")
                .bind(PAGE_A)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(queued, 1);
    });
}

#[test]
fn a_failed_pending_repair_keeps_its_keys_and_the_next_pass_repairs_them() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        nest_a_under_project_page_b(&pool).await;
        set_applying(&pool, true).await;
        sqlx::query(
            "UPDATE notes_pages
             SET parent_type = 'workspace', parent_page_id = NULL, child_block_id = NULL
             WHERE id = ?",
        )
        .bind(PAGE_A)
        .execute(&pool)
        .await
        .unwrap();
        let mut conn = pool.acquire().await.unwrap();
        refresh_after_apply(&mut conn, PAGES_TABLE, &[PAGE_A.to_string()])
            .await
            .unwrap();
        drop(conn);
        set_applying(&pool, false).await;
        let pending = || async {
            sqlx::query_scalar::<_, String>(
                "SELECT kind || ':' || row_key FROM notes_sync_repair_pending ORDER BY kind, row_key",
            )
            .fetch_all(&pool)
            .await
            .unwrap()
        };
        assert_eq!(pending().await, vec![format!("page:{PAGE_A}")]);
        assert!(crate::sync_repair::has_pending(&pool).await.unwrap());

        sqlx::query(
            "CREATE TEMP TRIGGER fail_repair BEFORE UPDATE ON notes_pages
             BEGIN SELECT RAISE(ABORT, 'repair blocked'); END",
        )
        .execute(&pool)
        .await
        .unwrap();
        let failed = crate::sync_repair::repair_pending(&pool).await.unwrap();
        assert!(failed.is_empty());
        assert_eq!(failed.failed_keys.len(), 1);
        assert!(failed.failed_keys[0].contains("repair blocked"));
        assert_eq!(pending().await, vec![format!("page:{PAGE_A}")]);
        assert_eq!(page_nesting(&pool, PAGE_A).await.0, "workspace");

        sqlx::query("DROP TRIGGER temp.fail_repair")
            .execute(&pool)
            .await
            .unwrap();
        let report = crate::sync_repair::repair_pending(&pool).await.unwrap();
        assert_eq!(report.paired_pages, vec![PAGE_A.to_string()]);
        assert!(pending().await.is_empty());
        assert_eq!(page_nesting(&pool, PAGE_A).await.0, "page_id");
        assert!(
            crate::sync_repair::repair_pending(&pool)
                .await
                .unwrap()
                .is_empty()
        );
    });
}

#[test]
fn a_key_that_always_fails_does_not_block_other_repairs_and_gone_keys_are_dropped() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        nest_a_under_project_page_b(&pool).await;
        create_page(&pool, PAGE_C, BLOCK_C).await;
        writes::move_page(
            &pool,
            PAGE_C,
            NoteMovePage {
                parent: page_parent(PAGE_B),
                folder_id: None,
            },
        )
        .await
        .unwrap();
        set_applying(&pool, true).await;
        sqlx::query(
            "UPDATE notes_pages
             SET parent_type = 'workspace', parent_page_id = NULL, child_block_id = NULL
             WHERE id IN (?, ?)",
        )
        .bind(PAGE_A)
        .bind(PAGE_C)
        .execute(&pool)
        .await
        .unwrap();
        set_applying(&pool, false).await;
        let edited_before: Vec<String> = sqlx::query_scalar(
            "SELECT last_edited_time FROM notes_pages WHERE id IN (?, ?) ORDER BY id",
        )
        .bind(PAGE_A)
        .bind(PAGE_C)
        .fetch_all(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO notes_sync_repair_pending (kind, row_key)
             VALUES ('page', ?), ('page', ?), ('page', 'gone-page'), ('block', 'gone-block')",
        )
        .bind(PAGE_A)
        .bind(PAGE_C)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "CREATE TEMP TRIGGER fail_one_repair BEFORE UPDATE ON notes_pages
             WHEN NEW.id = '{PAGE_C}'
             BEGIN SELECT RAISE(ABORT, 'repair blocked'); END"
        )))
        .execute(&pool)
        .await
        .unwrap();

        let report = crate::sync_repair::repair_pending(&pool).await.unwrap();

        assert_eq!(report.paired_pages, vec![PAGE_A.to_string()]);
        assert_eq!(report.failed_keys.len(), 1);
        assert!(report.failed_keys[0].starts_with(&format!("page:{PAGE_C}: ")));
        let pending: Vec<String> = sqlx::query_scalar(
            "SELECT kind || ':' || row_key FROM notes_sync_repair_pending ORDER BY kind, row_key",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(pending, vec![format!("page:{PAGE_C}")]);
        assert_eq!(page_nesting(&pool, PAGE_A).await.0, "page_id");
        let edited_after: Vec<String> = sqlx::query_scalar(
            "SELECT last_edited_time FROM notes_pages WHERE id IN (?, ?) ORDER BY id",
        )
        .bind(PAGE_A)
        .bind(PAGE_C)
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(
            edited_after, edited_before,
            "repair keeps the edit time, so devices repairing the same rows write equal values"
        );
    });
}

#[test]
fn a_page_moved_out_of_its_parent_is_not_nested_again() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        nest_a_under_project_page_b(&pool).await;
        writes::move_page(
            &pool,
            PAGE_A,
            NoteMovePage {
                parent: workspace_parent(),
                folder_id: None,
            },
        )
        .await
        .unwrap();

        let report = repair_structure(&pool, &[PAGE_A.to_string()], &[PAGE_A.to_string()])
            .await
            .unwrap();

        assert!(report.is_empty());
        assert_eq!(page_nesting(&pool, PAGE_A).await.0, "workspace");
    });
}

#[test]
fn sync_hook_recomputes_derived_columns_and_queues_history_and_search() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        create_page(&pool, PAGE_B, BLOCK_B).await;
        writes::append_block_children(
            &pool,
            NoteAppendBlockChildren {
                parent: block_parent(BLOCK_A),
                after: None,
                children: vec![block(BLOCK_C, "paragraph", paragraph_payload("hello sync"))],
            },
        )
        .await
        .unwrap();
        writes::move_page(
            &pool,
            PAGE_B,
            NoteMovePage {
                parent: page_parent(PAGE_A),
                folder_id: None,
            },
        )
        .await
        .unwrap();
        search::search(&pool, "hello", None, false).await.unwrap();
        let expected_block: (String, String) =
            sqlx::query_as("SELECT page_id, plain_text FROM notes_blocks WHERE id = ?")
                .bind(BLOCK_C)
                .fetch_one(&pool)
                .await
                .unwrap();
        let expected_page: (String, Option<String>) =
            sqlx::query_as("SELECT parent_type, parent_page_id FROM notes_pages WHERE id = ?")
                .bind(PAGE_B)
                .fetch_one(&pool)
                .await
                .unwrap();
        // A received row carries only replicated columns; hook columns hold their defaults.
        set_applying(&pool, true).await;
        sqlx::query("UPDATE notes_blocks SET page_id = '', plain_text = '' WHERE id = ?")
            .bind(BLOCK_C)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "UPDATE notes_pages SET parent_type = 'workspace', parent_page_id = NULL WHERE id = ?",
        )
        .bind(PAGE_B)
        .execute(&pool)
        .await
        .unwrap();
        set_applying(&pool, false).await;

        let mut conn = pool.acquire().await.unwrap();
        refresh_after_apply(&mut conn, BLOCKS_TABLE, &[BLOCK_C.to_string()])
            .await
            .unwrap();
        refresh_after_apply(&mut conn, PAGES_TABLE, &[PAGE_B.to_string()])
            .await
            .unwrap();
        drop(conn);

        let block_row: (String, String) =
            sqlx::query_as("SELECT page_id, plain_text FROM notes_blocks WHERE id = ?")
                .bind(BLOCK_C)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(block_row, expected_block);
        let page_row: (String, Option<String>) =
            sqlx::query_as("SELECT parent_type, parent_page_id FROM notes_pages WHERE id = ?")
                .bind(PAGE_B)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(page_row, expected_page);
        let queued: Vec<String> =
            sqlx::query_scalar("SELECT page_id FROM notes_page_history_pending ORDER BY page_id")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(queued, vec![PAGE_A.to_string(), PAGE_B.to_string()]);
        let searchable: Vec<(String, String)> = sqlx::query_as(
            "SELECT kind, id FROM notes_search_dirty WHERE (kind, id) IN (('block', ?), ('page', ?))",
        )
        .bind(BLOCK_C)
        .bind(PAGE_B)
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(
            searchable,
            [
                ("block".to_string(), BLOCK_C.to_string()),
                ("page".to_string(), PAGE_B.to_string()),
            ]
        );

        let flushed = page_history::flush_pending_remote_snapshots(&pool)
            .await
            .unwrap();
        assert_eq!(flushed, 2);
        let reasons: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT reason FROM notes_page_history_snapshots WHERE page_id IN (?, ?)
               AND reason = ?",
        )
        .bind(PAGE_A)
        .bind(PAGE_B)
        .bind(page_history::REMOTE_CHANGE_REASON)
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(
            reasons,
            vec![page_history::REMOTE_CHANGE_REASON.to_string()]
        );
        // No merge state names who wrote these rows, so the snapshots name no one, and never
        // this vault's person.
        let authors: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT created_by FROM notes_page_history_snapshots WHERE reason = ?",
        )
        .bind(page_history::REMOTE_CHANGE_REASON)
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(authors, vec![page_history::UNATTRIBUTED_AUTHOR.to_string()]);
    });
}

#[test]
fn search_finds_a_word_from_a_replicated_block_edit_and_forgets_the_replaced_one() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        writes::append_block_children(
            &pool,
            NoteAppendBlockChildren {
                parent: block_parent(BLOCK_A),
                after: None,
                children: vec![block(
                    BLOCK_C,
                    "paragraph",
                    paragraph_payload("local lantern"),
                )],
            },
        )
        .await
        .unwrap();
        let before = search::search(&pool, "lantern", None, false).await.unwrap();
        assert_eq!(
            serde_json::to_value(before)
                .unwrap()
                .as_array()
                .unwrap()
                .len(),
            1
        );

        // A received edit replaces the replicated text; the derived plain text keeps its old value.
        set_applying(&pool, true).await;
        sqlx::query("UPDATE notes_blocks SET text = ? WHERE id = ?")
            .bind(paragraph_payload("remote harbor").to_string())
            .bind(BLOCK_C)
            .execute(&pool)
            .await
            .unwrap();
        set_applying(&pool, false).await;
        let mut conn = pool.acquire().await.unwrap();
        refresh_after_apply(&mut conn, BLOCKS_TABLE, &[BLOCK_C.to_string()])
            .await
            .unwrap();
        drop(conn);

        let found =
            serde_json::to_value(search::search(&pool, "harbor", None, false).await.unwrap())
                .unwrap();
        let found = found.as_array().unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0]["block_id"], BLOCK_C);
        let replaced = search::search(&pool, "lantern", None, false).await.unwrap();
        assert!(
            serde_json::to_value(replaced)
                .unwrap()
                .as_array()
                .unwrap()
                .is_empty()
        );
    });
}

#[test]
fn removing_a_database_block_removes_its_row_pages_through_nested_databases() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        create_database(
            &pool,
            DATABASE_A,
            DATA_SOURCE_A,
            DATABASE_VIEW_A,
            "Outer",
            BLOCK_A,
        )
        .await;
        insert_row_page(&pool, PAGE_B, DATA_SOURCE_A, "Row", json!({})).await;
        databases::create_database(
            &pool,
            NoteDatabaseCreate {
                id: DATABASE_B.to_string(),
                data_source_id: DATA_SOURCE_B.to_string(),
                view_id: DATABASE_VIEW_B.to_string(),
                title: "Inner".to_string(),
                parent: Some(page_parent(PAGE_B)),
                after_block_id: None,
                replace_block_id: None,
                icon: None,
                cover: None,
            },
        )
        .await
        .unwrap();
        insert_row_page(&pool, PAGE_C, DATA_SOURCE_B, "Inner row", json!({})).await;

        // Row pages cascade from their data source through foreign keys, so an apply removes
        // them the same way a local removal of the block does.
        sqlx::query("UPDATE sync_apply_state SET applying = 1 WHERE singleton = 1")
            .execute(&pool)
            .await
            .unwrap();
        let mut tx = pool.begin().await.unwrap();
        sqlx::query("DELETE FROM notes_blocks WHERE id = ?")
            .bind(DATABASE_A)
            .execute(&mut *tx)
            .await
            .unwrap();
        let kept: i64 = sqlx::query_scalar("SELECT count(*) FROM notes_pages")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        assert_eq!(kept, 1, "apply removes row pages through foreign keys");
        tx.rollback().await.unwrap();
        sqlx::query("UPDATE sync_apply_state SET applying = 0 WHERE singleton = 1")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM notes_blocks WHERE id = ?")
            .bind(DATABASE_A)
            .execute(&pool)
            .await
            .unwrap();

        let pages: Vec<String> = sqlx::query_scalar("SELECT id FROM notes_pages ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert_eq!(pages, vec![PAGE_A.to_string()]);
        let sources: i64 = sqlx::query_scalar("SELECT count(*) FROM notes_data_sources")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(sources, 0);
    });
}

#[test]
fn a_row_page_cannot_name_an_absent_data_source() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        for (id, in_trash) in [(PAGE_B, 0_i64), (PAGE_C, 1_i64)] {
            let inserted = sqlx::query(
                "INSERT INTO notes_pages
                     (id, parent_type, parent_data_source_id, title, in_trash, trashed_time)
                 VALUES (?1, 'data_source_id', 'absent-source', 'Unplaced', ?2,
                         CASE WHEN ?2 = 1 THEN strftime('%Y-%m-%dT%H:%M:%fZ', 'now') END)",
            )
            .bind(id)
            .bind(in_trash)
            .execute(&pool)
            .await;
            assert!(
                inserted.is_err(),
                "a row page's data source is a foreign key, so no read can meet an unplaced row"
            );
        }

        let listed = serde_json::to_value(reads::list_pages(&pool).await.unwrap()).unwrap();
        assert_eq!(listed.as_array().map(Vec::len), Some(1));
        assert_eq!(listed[0]["id"], PAGE_A);
        let trash = serde_json::to_value(
            reads::list_trashed_page_window(
                &pool,
                crate::models::NotePageSummaryWindowRequest {
                    cursor: None,
                    query: None,
                    page_size: Some(25),
                },
            )
            .await
            .unwrap(),
        )
        .unwrap();
        assert_eq!(trash["total_count"], 0);
        assert_eq!(trash["pages"], json!([]));
        for destination_candidates in [false, true] {
            let request = serde_json::from_value(json!({
                "project_id": null,
                "destination_candidates": destination_candidates,
            }))
            .unwrap();
            let shell = serde_json::to_value(
                workspace_shell::load_workspace_shell(&pool, request)
                    .await
                    .unwrap(),
            )
            .unwrap();
            assert_eq!(shell["total_page_count"], 1);
            let ids: Vec<&str> = shell["pages"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|page| page["id"].as_str())
                .collect();
            assert_eq!(ids, vec![PAGE_A]);
        }
    });
}

#[test]
fn purging_a_former_parent_keeps_a_moved_out_page_and_parks_its_published_block() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        create_page(&pool, PAGE_A, BLOCK_A).await;
        create_page(&pool, PAGE_B, BLOCK_B).await;
        create_page(&pool, PAGE_C, BLOCK_C).await;
        let to = |parent: NoteParent| NoteMovePage {
            parent,
            folder_id: None,
        };
        writes::move_page(&pool, PAGE_B, to(page_parent(PAGE_A)))
            .await
            .unwrap();
        writes::move_page(&pool, PAGE_B, to(workspace_parent()))
            .await
            .unwrap();
        // Sync published the block, so its key may never be created again.
        sqlx::query(
            "INSERT OR IGNORE INTO sync_spaces (space_id, vault_id, created_at_ms)
             VALUES (zeroblob(16), 'vault', 0)",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO sync_rows (table_id, row_key, space_id, state)
         VALUES (?, ?, (SELECT space_id FROM sync_spaces WHERE kind = 'personal'), 'live')",
        )
        .bind(i64::from(BLOCKS_TABLE.0))
        .bind(PAGE_B)
        .execute(&pool)
        .await
        .unwrap();
        writes::trash_page(&pool, PAGE_A, true).await.unwrap();
        let deleted = writes::permanently_delete_page(&pool, PAGE_A)
            .await
            .unwrap();

        assert_eq!(deleted, vec![PAGE_A.to_string()]);
        let parked: (String, Option<String>, Option<String>, i64) = sqlx::query_as(
            "SELECT page_id, parent_page_id, parent_block_id, in_trash FROM notes_blocks WHERE id = ?",
        )
        .bind(PAGE_B)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            parked,
            (PAGE_B.to_string(), Some(PAGE_B.to_string()), None, 1),
            "the block a moved-out page left behind is parked under that page"
        );
        writes::trash_page(&pool, PAGE_B, true).await.unwrap();
        writes::trash_page(&pool, PAGE_B, false).await.unwrap();
        let still_trashed: i64 =
            sqlx::query_scalar("SELECT in_trash FROM notes_blocks WHERE id = ?")
                .bind(PAGE_B)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(
            still_trashed, 1,
            "restoring the page keeps its parked block hidden"
        );
        let page_b: i64 = sqlx::query_scalar("SELECT in_trash FROM notes_pages WHERE id = ?")
            .bind(PAGE_B)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(page_b, 0);
        writes::move_page(&pool, PAGE_B, to(page_parent(PAGE_C)))
            .await
            .unwrap();
        let block: (String, i64) =
            sqlx::query_as("SELECT page_id, in_trash FROM notes_blocks WHERE id = ?")
                .bind(PAGE_B)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(block, (PAGE_C.to_string(), 0));
    });
}

/// Homes `key` of `table` in a shared space, recording a personal space first as a vault that
/// holds a shared space does.
async fn home_in_shared_space(
    pool: &SqlitePool,
    table: ganbaru_sync_contracts::TableId,
    key: &str,
) {
    sqlx::query(
        "INSERT OR IGNORE INTO sync_spaces (space_id, vault_id, created_at_ms)
         VALUES (zeroblob(16), 'vault', 0)",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT OR IGNORE INTO sync_spaces (space_id, vault_id, kind, parent_space_id, created_at_ms)
         VALUES (X'01010101010101010101010101010101', 'vault', 'shared', zeroblob(16), 0)",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO sync_rows (table_id, row_key, space_id, state)
         VALUES (?, ?, X'01010101010101010101010101010101', 'live')",
    )
    .bind(i64::from(table.0))
    .bind(key)
    .execute(pool)
    .await
    .unwrap();
}

async fn asset_rows(pool: &SqlitePool) -> Vec<(String, String, String)> {
    sqlx::query_as("SELECT id, source_type, storage_state FROM notes_assets ORDER BY id")
        .fetch_all(pool)
        .await
        .unwrap()
}

async fn block_reference_count(pool: &SqlitePool, block_id: &str) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM notes_asset_references WHERE block_id = ?")
        .bind(block_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// A page whose image block names the asset row of `digest`, with that row removed as on a
/// vault that received the block from another person.
async fn image_block_without_its_asset_row(pool: &SqlitePool, digest: &str) -> String {
    let asset_path = format!("notes/files/{digest}.png");
    file_block_without_its_asset_row(pool, "image", &asset_path, "image/png", 12, digest).await;
    asset_path
}

/// A page whose `block_type` block names the file `asset_path` with the given content type, size,
/// and digest, with its asset row removed as on a vault that received the block from another person.
async fn file_block_without_its_asset_row(
    pool: &SqlitePool,
    block_type: &str,
    asset_path: &str,
    content_type: &str,
    byte_size: i64,
    digest: &str,
) {
    create_page(pool, PAGE_A, BLOCK_A).await;
    writes::append_block_children(
        pool,
        NoteAppendBlockChildren {
            parent: page_parent(PAGE_A),
            after: Some(BLOCK_A.to_string()),
            children: vec![block(
                BLOCK_D,
                block_type,
                local_media_payload(asset_path, content_type, byte_size, digest, "Diagram", None),
            )],
        },
    )
    .await
    .unwrap();
    set_applying(pool, true).await;
    sqlx::query("DELETE FROM notes_assets")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM sync_capture WHERE table_id = ?")
        .bind(i64::from(ASSETS_TABLE.0))
        .execute(pool)
        .await
        .unwrap();
    set_applying(pool, false).await;
}

/// Records the bytes of `digest` locally as a Notes file upload would, through the same upsert.
async fn upload_file(
    pool: &SqlitePool,
    asset_path: &str,
    content_type: &str,
    byte_size: i64,
    digest: &str,
) {
    let mut tx = pool.begin().await.unwrap();
    crate::assets::upsert_managed_asset_tx(
        &mut tx,
        crate::assets::ManagedAssetWrite {
            relative_path: asset_path,
            original_name: Some("report.pdf"),
            content_type,
            byte_size,
            sha256: digest,
            source_type: crate::assets::ASSET_SOURCE_LOCAL_UPLOAD,
            storage_state: crate::assets::ASSET_STATE_AVAILABLE,
            missing_at: None,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn asset_content(pool: &SqlitePool) -> Vec<(String, String, i64, String, String)> {
    sqlx::query_as(
        "SELECT asset_path, content_type, byte_size, source_type, storage_state
         FROM notes_assets ORDER BY id",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

/// Runs the apply hook for `block_id` with capture suppressed, as the engine runs it.
async fn refresh_block(pool: &SqlitePool, block_id: &str) {
    set_applying(pool, true).await;
    let mut conn = pool.acquire().await.unwrap();
    refresh_after_apply(&mut conn, BLOCKS_TABLE, &[block_id.to_string()])
        .await
        .unwrap();
    drop(conn);
    set_applying(pool, false).await;
}

#[test]
fn a_replicated_block_of_a_shared_space_records_the_asset_row_its_file_names() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        let digest = "a".repeat(64);
        let asset_path = image_block_without_its_asset_row(&pool, &digest).await;

        refresh_block(&pool, BLOCK_D).await;
        assert!(
            asset_rows(&pool).await.is_empty(),
            "a personal row references only asset rows that replicated"
        );
        assert_eq!(block_reference_count(&pool, BLOCK_D).await, 0);

        home_in_shared_space(&pool, BLOCKS_TABLE, BLOCK_D).await;
        refresh_block(&pool, BLOCK_D).await;
        let id = crate::assets::managed_asset_id(&asset_path, &digest).unwrap();
        assert_eq!(
            asset_rows(&pool).await,
            vec![(id, "imported".to_string(), "missing".to_string())],
            "a derived row is missing until its bytes are read"
        );
        assert_eq!(block_reference_count(&pool, BLOCK_D).await, 1);
    });
}

#[test]
fn a_local_upload_replaces_a_derived_asset_row_a_shared_reference_misdescribed() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        let digest = "d".repeat(64);
        // A member names the bytes of a file the person will attach with a forged type and size.
        let forged_name = ganbaru_sync::assets::file_name(&digest, "application/zip").unwrap();
        let forged_path = format!("notes/files/{forged_name}");
        file_block_without_its_asset_row(
            &pool,
            "file",
            &forged_path,
            "application/zip",
            99,
            &digest,
        )
        .await;
        home_in_shared_space(&pool, BLOCKS_TABLE, BLOCK_D).await;
        refresh_block(&pool, BLOCK_D).await;
        assert_eq!(
            asset_content(&pool).await,
            vec![(
                forged_path,
                "application/zip".to_string(),
                99,
                "imported".to_string(),
                "missing".to_string()
            )]
        );

        let real_name = ganbaru_sync::assets::file_name(&digest, "application/pdf").unwrap();
        let real_path = format!("notes/files/{real_name}");
        upload_file(&pool, &real_path, "application/pdf", 2048, &digest).await;
        assert_eq!(
            asset_content(&pool).await,
            vec![(
                real_path,
                "application/pdf".to_string(),
                2048,
                "local_upload".to_string(),
                "available".to_string()
            )],
            "the verified local bytes replace the claim"
        );
        assert_eq!(
            block_reference_count(&pool, BLOCK_D).await,
            1,
            "the shared block still references the row by its digest"
        );
        let captured: i64 = sqlx::query_scalar(
            "SELECT created FROM sync_capture WHERE table_id = ? AND deleted = 0",
        )
        .bind(i64::from(ASSETS_TABLE.0))
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(captured, 1, "the replacement seals as the row's creation");
    });
}

#[test]
fn a_derived_asset_row_no_reference_names_is_deleted() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        image_block_without_its_asset_row(&pool, &"e".repeat(64)).await;
        home_in_shared_space(&pool, BLOCKS_TABLE, BLOCK_D).await;
        refresh_block(&pool, BLOCK_D).await;
        assert_eq!(asset_rows(&pool).await.len(), 1);

        // The member deletes the block, the only row that named the file.
        set_applying(&pool, true).await;
        sqlx::query("DELETE FROM notes_blocks WHERE id = ?")
            .bind(BLOCK_D)
            .execute(&pool)
            .await
            .unwrap();
        set_applying(&pool, false).await;
        refresh_block(&pool, BLOCK_D).await;
        assert_eq!(block_reference_count(&pool, BLOCK_D).await, 0);
        assert!(asset_rows(&pool).await.is_empty());
    });
}

/// Rewrites `from` to `to` in the stored image block as a remote writer's sealed row would carry
/// it, then homes the block in a shared space and refreshes its references.
async fn forge_shared_block(pool: &SqlitePool, from: &str, to: &str) {
    set_applying(pool, true).await;
    sqlx::query(
        "UPDATE notes_blocks
         SET attrs = replace(attrs, ?1, ?2), text = replace(text, ?1, ?2)
         WHERE id = ?3",
    )
    .bind(from)
    .bind(to)
    .bind(BLOCK_D)
    .execute(pool)
    .await
    .unwrap();
    set_applying(pool, false).await;
    let stored: String =
        sqlx::query_scalar("SELECT json_patch(attrs, text) FROM notes_blocks WHERE id = ?")
            .bind(BLOCK_D)
            .fetch_one(pool)
            .await
            .unwrap();
    assert!(stored.contains(to), "the forged value is stored: {stored}");
    home_in_shared_space(pool, BLOCKS_TABLE, BLOCK_D).await;
    refresh_block(pool, BLOCK_D).await;
}

#[test]
fn a_replicated_block_of_a_shared_space_records_no_asset_row_for_an_invalid_file() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        image_block_without_its_asset_row(&pool, &"b".repeat(64)).await;
        forge_shared_block(&pool, "image/png", "image/svg+xml").await;
        assert!(asset_rows(&pool).await.is_empty());
        assert_eq!(block_reference_count(&pool, BLOCK_D).await, 0);
    });
}

#[test]
fn a_replicated_block_of_a_shared_space_records_no_asset_row_for_a_digest_its_path_lacks() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        let digest = "b".repeat(64);
        image_block_without_its_asset_row(&pool, &digest).await;
        let forged = "c".repeat(64);
        forge_shared_block(
            &pool,
            &format!("\"sha256\":\"{digest}\""),
            &format!("\"sha256\":\"{forged}\""),
        )
        .await;
        assert!(asset_rows(&pool).await.is_empty());
        assert_eq!(block_reference_count(&pool, BLOCK_D).await, 0);
    });
}

#[test]
fn a_replicated_block_of_a_shared_space_records_no_asset_row_for_a_type_its_path_contradicts() {
    crate::test_block_on(async {
        let pool = migrated_memory_pool().await;
        image_block_without_its_asset_row(&pool, &"b".repeat(64)).await;
        forge_shared_block(&pool, "image/png", "text/html").await;
        assert!(asset_rows(&pool).await.is_empty());
        assert_eq!(block_reference_count(&pool, BLOCK_D).await, 0);
    });
}
