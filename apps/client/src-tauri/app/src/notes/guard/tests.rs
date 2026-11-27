//! Notes command guards against a migrated vault database: personal rows, each access level,
//! space root placement, spaces still binding, unconfirmed homes, a missing identity, page
//! names per space, and command coverage.

use super::*;
use crate::contacts::tests::migrated_memory_pool;
use ganbaru_contacts::PersonKeyPair;

const NOW: i64 = 1_800_000_000_000;

fn person(seed: u8) -> PersonPublicKey {
    PersonKeyPair::from_seed(&[seed; 32]).unwrap().public_key()
}

fn space(tag: u8) -> SpaceId {
    SpaceId::from_slice(&[tag; 16]).unwrap()
}

async fn insert_space(pool: &SqlitePool, id: SpaceId, parent: Option<SpaceId>) {
    sqlx::query(
        "INSERT INTO sync_spaces
            (space_id, vault_id, kind, parent_space_id, membership, created_at_ms,
             anchor_device_id, local_device_id)
         VALUES (?, 'vault', ?, ?, 'explicit', 0, 'anchor.desktop', 'anchor.desktop')",
    )
    .bind(id.as_bytes().as_slice())
    .bind(if parent.is_some() {
        "shared"
    } else {
        "personal"
    })
    .bind(parent.map(|parent| parent.as_bytes().to_vec()))
    .execute(pool)
    .await
    .unwrap();
}

async fn bind_page(pool: &SqlitePool, root: &str, id: SpaceId, state: &str) {
    sqlx::query(
        "INSERT INTO sync_scopes (scope_kind, root_key, space_id, state, bound_revision)
         VALUES ('notes_page', ?, ?, ?, CASE WHEN ? = 'active' THEN 1 END)",
    )
    .bind(root)
    .bind(id.as_bytes().as_slice())
    .bind(state)
    .bind(state)
    .execute(pool)
    .await
    .unwrap();
}

async fn insert_person(pool: &SqlitePool, id: SpaceId, key: &PersonPublicKey, bits: u32) {
    sqlx::query(
        "INSERT INTO sync_people
            (space_id, person_key, is_owner, direct_capabilities, direct_expires_at_ms,
             admitted_revision, removed_revision)
         VALUES (?, ?, 0, ?, NULL, 1, NULL)",
    )
    .bind(id.as_bytes().as_slice())
    .bind(key.as_bytes().as_slice())
    .bind(i64::from(bits))
    .execute(pool)
    .await
    .unwrap();
}

/// Inserts a top-level page, or a nested page together with its own `child_page` block in its
/// parent, as the nesting trigger requires.
async fn insert_page(pool: &SqlitePool, id: &str, parent_page: Option<&str>) {
    let Some(parent) = parent_page else {
        sqlx::query("INSERT INTO notes_pages (id, parent_type) VALUES (?, 'workspace')")
            .bind(id)
            .execute(pool)
            .await
            .unwrap();
        return;
    };
    let mut tx = pool.begin().await.unwrap();
    sqlx::query(
        "INSERT INTO notes_pages (id, parent_type, parent_page_id, child_block_id)
         VALUES (?, 'page_id', ?, ?)",
    )
    .bind(id)
    .bind(parent)
    .bind(id)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO notes_blocks (id, page_id, parent_type, parent_page_id, type, order_key)
         VALUES (?, ?, 'page_id', ?, 'child_page', ?)",
    )
    .bind(id)
    .bind(parent)
    .bind(parent)
    .bind(
        ganbaru_sync_contracts::OrderKey::rank(1)
            .unwrap()
            .into_string(),
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// A shared page `n1` with a child page `n2`, where person 1 may view, person 2 may comment,
/// person 3 may edit Notes, and person 4 may also manage the space.
async fn shared_page(pool: &SqlitePool) -> SpaceId {
    insert_space(pool, space(1), None).await;
    insert_space(pool, space(2), Some(space(1))).await;
    insert_page(pool, "n1", None).await;
    insert_page(pool, "n2", Some("n1")).await;
    bind_page(pool, "n1", space(2), "active").await;
    insert_person(pool, space(2), &person(1), 0).await;
    insert_person(pool, space(2), &person(2), Capabilities::COMMENT.bits()).await;
    let edit = Capabilities::COMMENT.union(Capabilities::EDIT_NOTES);
    insert_person(pool, space(2), &person(3), edit.bits()).await;
    let manage = edit.union(Capabilities::MANAGE_SPACE);
    insert_person(pool, space(2), &person(4), manage.bits()).await;
    space(2)
}

async fn check(pool: &SqlitePool, items: &[Item], write: NoteWrite, who: u8) -> Result<(), String> {
    let needs = needs(pool, items, write).await?;
    check_needs(pool, &needs, Some(&person(who)), NOW).await
}

#[test]
fn each_write_asks_for_its_capability() {
    assert_eq!(
        capability(NoteWrite::Content, false),
        Capabilities::EDIT_NOTES
    );
    assert_eq!(
        capability(NoteWrite::Content, true),
        Capabilities::EDIT_NOTES
    );
    assert_eq!(
        capability(NoteWrite::Decide, false),
        Capabilities::EDIT_NOTES
    );
    assert_eq!(capability(NoteWrite::Comment, true), Capabilities::COMMENT);
    assert_eq!(
        capability(NoteWrite::Placement, false),
        Capabilities::EDIT_NOTES
    );
    assert_eq!(
        capability(NoteWrite::Placement, true),
        Capabilities::MANAGE_SPACE
    );
}

#[tokio::test]
async fn a_vault_without_spaces_lets_every_write_through() {
    let pool = migrated_memory_pool().await;
    insert_page(&pool, "n1", None).await;
    for write in [NoteWrite::Content, NoteWrite::Placement, NoteWrite::Comment] {
        require(&pool, &[Item::page("n1")], write).await.unwrap();
        assert!(allows(&pool, &[Item::page("n1")], write).await.unwrap());
    }
}

#[tokio::test]
async fn a_personal_row_needs_no_identity_beside_a_shared_space() {
    let pool = migrated_memory_pool().await;
    shared_page(&pool).await;
    insert_page(&pool, "mine", None).await;
    require(&pool, &[Item::page("mine")], NoteWrite::Placement)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_viewer_cannot_edit_or_comment() {
    let pool = migrated_memory_pool().await;
    shared_page(&pool).await;
    for write in [NoteWrite::Content, NoteWrite::Comment, NoteWrite::Decide] {
        let refused = check(&pool, &[Item::page("n2")], write, 1).await;
        assert_eq!(refused, Err(NOT_PERMITTED.to_string()));
    }
}

#[tokio::test]
async fn a_commenter_comments_but_does_not_edit_or_decide() {
    let pool = migrated_memory_pool().await;
    shared_page(&pool).await;
    check(&pool, &[Item::page("n2")], NoteWrite::Comment, 2)
        .await
        .unwrap();
    for write in [NoteWrite::Content, NoteWrite::Decide, NoteWrite::Placement] {
        let refused = check(&pool, &[Item::page("n2")], write, 2).await;
        assert_eq!(refused, Err(NOT_PERMITTED.to_string()));
    }
}

#[tokio::test]
async fn an_editor_moves_a_child_page_but_not_the_space_root() {
    let pool = migrated_memory_pool().await;
    shared_page(&pool).await;
    check(&pool, &[Item::page("n1")], NoteWrite::Content, 3)
        .await
        .unwrap();
    check(&pool, &[Item::page("n2")], NoteWrite::Placement, 3)
        .await
        .unwrap();
    let refused = check(&pool, &[Item::page("n1")], NoteWrite::Placement, 3).await;
    assert_eq!(refused, Err(NOT_PERMITTED.to_string()));
    check(&pool, &[Item::page("n1")], NoteWrite::Placement, 4)
        .await
        .unwrap();
}

#[tokio::test]
async fn one_refused_row_refuses_the_whole_command() {
    let pool = migrated_memory_pool().await;
    shared_page(&pool).await;
    insert_page(&pool, "mine", None).await;
    let rows = [Item::page("mine"), Item::page("n1")];
    let refused = check(&pool, &rows, NoteWrite::Placement, 3).await;
    assert_eq!(refused, Err(NOT_PERMITTED.to_string()));
}

#[tokio::test]
async fn a_person_outside_the_space_is_refused() {
    let pool = migrated_memory_pool().await;
    shared_page(&pool).await;
    let refused = check(&pool, &[Item::page("n2")], NoteWrite::Comment, 9).await;
    assert_eq!(refused, Err(NOT_PERMITTED.to_string()));
}

#[tokio::test]
async fn a_shared_row_without_an_identity_is_refused() {
    let pool = migrated_memory_pool().await;
    shared_page(&pool).await;
    let refused = require(&pool, &[Item::page("n2")], NoteWrite::Comment).await;
    assert_eq!(refused, Err(NO_IDENTITY.to_string()));
    assert!(
        !allows(&pool, &[Item::page("n2")], NoteWrite::Comment)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn a_space_still_binding_lets_the_sharer_keep_writing() {
    let pool = migrated_memory_pool().await;
    insert_space(&pool, space(1), None).await;
    insert_space(&pool, space(2), Some(space(1))).await;
    insert_page(&pool, "n1", None).await;
    bind_page(&pool, "n1", space(2), "pending").await;
    require(&pool, &[Item::page("n1")], NoteWrite::Placement)
        .await
        .unwrap();
}

#[tokio::test]
async fn require_reads_the_local_person_identity() {
    let pool = migrated_memory_pool().await;
    shared_page(&pool).await;
    sqlx::query(
        "INSERT INTO contacts_local_identity (singleton, public_key, created_at)
         VALUES (1, ?, '2026-11-26T00:00:00.000Z')",
    )
    .bind(person(3).to_text())
    .execute(&pool)
    .await
    .unwrap();
    require(&pool, &[Item::page("n2")], NoteWrite::Content)
        .await
        .unwrap();
    let refused = require(&pool, &[Item::page("n1")], NoteWrite::Placement).await;
    assert_eq!(refused, Err(NOT_PERMITTED.to_string()));
    assert!(
        !allows(&pool, &[Item::page("n1")], NoteWrite::Placement)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn a_missing_row_in_a_vault_with_spaces_is_refused() {
    let pool = migrated_memory_pool().await;
    shared_page(&pool).await;
    let refused = needs(&pool, &[Item::page("gone")], NoteWrite::Content).await;
    assert_eq!(refused, Err(UNRESOLVED.to_string()));
}

/// Inserts a `child_database` block `block` on `page` that shows the data source `ds`.
async fn insert_database_block(pool: &SqlitePool, block: &str, page: &str, ds: &str, rank: u32) {
    sqlx::query(
        "INSERT INTO notes_blocks (id, page_id, parent_type, parent_page_id, type, attrs, order_key)
         VALUES (?, ?, 'page_id', ?, 'child_database', json_object('data_source_id', ?), ?)",
    )
    .bind(block)
    .bind(page)
    .bind(page)
    .bind(ds)
    .bind(
        ganbaru_sync_contracts::OrderKey::rank(rank)
            .unwrap()
            .into_string(),
    )
    .execute(pool)
    .await
    .unwrap();
}

fn linked_request(source: &str) -> ganbaru_notes::models::NoteLinkedDatabaseCreate {
    ganbaru_notes::models::NoteLinkedDatabaseCreate {
        id: "linked".to_string(),
        view_id: "linked-view".to_string(),
        source_block_id: source.to_string(),
        title: None,
        parent: None,
        after_block_id: None,
        replace_block_id: None,
    }
}

#[tokio::test]
async fn a_linked_view_without_a_placement_guards_the_page_of_its_source() {
    let pool = migrated_memory_pool().await;
    shared_page(&pool).await;
    insert_database_block(&pool, "db1", "n2", "ds1", 2).await;
    let rows = linked_database_rows(&pool, &linked_request("db1"))
        .await
        .unwrap();
    assert_eq!(rows, vec![Item::block("db1"), Item::data_source("ds1")]);
    // The new block lands beside the source in the shared page.
    let refused = check(&pool, &rows[..1], NoteWrite::Content, 1).await;
    assert_eq!(refused, Err(NOT_PERMITTED.to_string()));
    check(&pool, &rows[..1], NoteWrite::Content, 3)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_linked_view_needs_the_space_of_its_source_data_source() {
    let pool = migrated_memory_pool().await;
    shared_page(&pool).await;
    insert_page(&pool, "mine", None).await;
    insert_database_block(&pool, "db1", "n2", "ds1", 2).await;
    sqlx::query(
        "INSERT INTO notes_databases (id, block_id, parent_type, parent_page_id)
         VALUES ('database1', 'db1', 'page_id', 'n2')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO notes_data_sources (id, database_id) VALUES ('ds1', 'database1')")
        .execute(&pool)
        .await
        .unwrap();
    // A personal linked view of the shared data source: the view homes with the data source.
    insert_database_block(&pool, "personal-db", "mine", "ds1", 1).await;
    let rows = linked_database_rows(&pool, &linked_request("personal-db"))
        .await
        .unwrap();
    assert_eq!(
        rows,
        vec![Item::block("personal-db"), Item::data_source("ds1")]
    );
    let refused = check(&pool, &rows, NoteWrite::Content, 1).await;
    assert_eq!(refused, Err(NOT_PERMITTED.to_string()));
    check(&pool, &rows, NoteWrite::Content, 3).await.unwrap();
}

#[tokio::test]
async fn a_page_name_is_taken_only_within_its_own_space() {
    let pool = migrated_memory_pool().await;
    shared_page(&pool).await;
    insert_page(&pool, "n3", None).await;
    insert_page(&pool, "n4", None).await;
    for (id, page) in [("a1", "n1"), ("a3", "n3")] {
        sqlx::query(
            "INSERT INTO notes_page_aliases (id, page_id, alias, normalized_alias)
             VALUES (?, ?, 'Home', 'home')",
        )
        .bind(id)
        .bind(page)
        .execute(&pool)
        .await
        .unwrap();
    }
    let holders: Vec<Item> = ganbaru_notes::links::pages_with_alias(&pool, " HOME ")
        .await
        .unwrap()
        .iter()
        .map(|id| Item::page(id))
        .collect();
    assert_eq!(holders, vec![Item::page("n1"), Item::page("n3")]);

    // The shared child sees the name its space root holds, and a personal page the name of
    // another personal page, but neither sees the other space's.
    assert!(
        shares_space_with(
            &mut pool.acquire().await.unwrap(),
            &Item::page("n2"),
            &holders[..1]
        )
        .await
        .unwrap()
    );
    assert!(
        !shares_space_with(
            &mut pool.acquire().await.unwrap(),
            &Item::page("n2"),
            &holders[1..]
        )
        .await
        .unwrap()
    );
    assert!(
        shares_space_with(
            &mut pool.acquire().await.unwrap(),
            &Item::page("n4"),
            &holders
        )
        .await
        .unwrap()
    );
    assert!(
        !shares_space_with(
            &mut pool.acquire().await.unwrap(),
            &Item::page("n4"),
            &holders[..1]
        )
        .await
        .unwrap()
    );
    assert!(
        !shares_space_with(&mut pool.acquire().await.unwrap(), &Item::page("n4"), &[])
            .await
            .unwrap()
    );
    assert_eq!(
        shares_space_with(
            &mut pool.acquire().await.unwrap(),
            &Item::page("gone"),
            &holders
        )
        .await,
        Err(UNRESOLVED.to_string())
    );
}

#[tokio::test]
async fn shared_roots_name_the_space_a_page_lives_in() {
    let pool = migrated_memory_pool().await;
    assert_eq!(
        shared_roots_of(&pool, &Item::page("any")).await,
        Ok(Vec::new())
    );
    shared_page(&pool).await;
    insert_page(&pool, "n3", None).await;
    let root = SharedRoot {
        kind: "notes_page".to_string(),
        root_key: "n1".to_string(),
    };
    assert_eq!(
        shared_roots_of(&pool, &Item::page("n2")).await,
        Ok(vec![root.clone()])
    );
    assert_eq!(
        shared_roots_of(&pool, &Item::page("n1")).await,
        Ok(vec![root])
    );
    assert_eq!(
        shared_roots_of(&pool, &Item::page("n3")).await,
        Ok(Vec::new())
    );
    assert_eq!(
        shared_roots_of(&pool, &Item::page("gone")).await,
        Err(UNRESOLVED.to_string())
    );
}

#[tokio::test]
async fn name_resolution_groups_pages_by_the_engine_space() {
    let pool = migrated_memory_pool().await;
    shared_page(&pool).await;
    insert_page(&pool, "n3", None).await;
    insert_page(&pool, "n4", Some("n3")).await;
    // A pending folder space with a page in the folder, and a row page of a shared database.
    insert_space(&pool, space(3), Some(space(1))).await;
    sqlx::query(
        "INSERT INTO projects (id, name) VALUES ('p1', 'Garden');
         INSERT INTO notes_folders (id, project_id, name) VALUES ('f1', 'p1', 'Beds');
         INSERT INTO notes_pages (id, parent_type, project_id, folder_id)
         VALUES ('n5', 'workspace', 'p1', 'f1');
         INSERT INTO notes_pages (id, parent_type, project_id) VALUES ('n6', 'workspace', 'p1');
         INSERT INTO sync_scopes (scope_kind, root_key, space_id, state)
         VALUES ('notes_folder', 'f1', x'03030303030303030303030303030303', 'pending');",
    )
    .execute(&pool)
    .await
    .unwrap();
    insert_database_block(&pool, "db1", "n2", "ds1", 2).await;
    sqlx::query(
        "INSERT INTO notes_databases (id, block_id, parent_type, parent_page_id)
         VALUES ('database1', 'db1', 'page_id', 'n2');
         INSERT INTO notes_data_sources (id, database_id) VALUES ('ds1', 'database1');
         INSERT INTO notes_pages (id, parent_type, parent_data_source_id)
         VALUES ('row1', 'data_source_id', 'ds1');",
    )
    .execute(&pool)
    .await
    .unwrap();
    let spaces = ganbaru_notes::links::spaces::page_spaces(&pool)
        .await
        .unwrap();
    let pages = ["n1", "n2", "n3", "n4", "n5", "n6", "row1"];
    for page in pages {
        assert!(
            matches!(spaces.get(page), Some(Some(_))),
            "{page} has a space"
        );
    }
    for a in pages {
        for b in pages {
            let engine = shares_space_with(
                &mut pool.acquire().await.unwrap(),
                &Item::page(a),
                &[Item::page(b)],
            )
            .await
            .unwrap();
            assert_eq!(engine, spaces[a] == spaces[b], "{a} and {b}");
        }
    }
}

/// Every Notes command source, by file, for the guard coverage check.
const COMMAND_SOURCES: [(&str, &str); 14] = [
    (
        "notes.rs",
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/notes.rs")),
    ),
    (
        "conflicts.rs",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/notes/conflicts.rs"
        )),
    ),
    (
        "data_source_layouts.rs",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/notes/data_source_layouts.rs"
        )),
    ),
    (
        "data_source_row_hierarchy.rs",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/notes/data_source_row_hierarchy.rs"
        )),
    ),
    (
        "database_management.rs",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/notes/database_management.rs"
        )),
    ),
    (
        "export_dialogs.rs",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/notes/export_dialogs.rs"
        )),
    ),
    (
        "external_links.rs",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/notes/external_links.rs"
        )),
    ),
    (
        "file_assets.rs",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/notes/file_assets.rs"
        )),
    ),
    (
        "notion_api_import.rs",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/notes/notion_api_import.rs"
        )),
    ),
    (
        "page_cover_assets.rs",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/notes/page_cover_assets.rs"
        )),
    ),
    (
        "page_icon_assets.rs",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/notes/page_icon_assets.rs"
        )),
    ),
    (
        "project_history.rs",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/notes/project_history.rs"
        )),
    ),
    (
        "working_markdown.rs",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/notes/working_markdown.rs"
        )),
    ),
    (
        "desktop runtime",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/runtime/desktop.rs"
        )),
    ),
];

/// Notes commands that write no replicated Notes row, so they run without a guard: reads,
/// exports to a picked file, the person's own read, mute, notification, history settings, and
/// undo state, device-local history versions, managed asset bytes (their rows are personal and
/// a page or block only names them through a guarded write), working Markdown files in the
/// project's folder, external links, and the import cancel.
const UNGUARDED: &[&str] = &[
    "notes_load_workspace_shell",
    "notes_list_folders",
    "notes_list_backlinks",
    "notes_page_breadcrumb",
    "notes_page_location",
    "notes_page_shared_roots",
    "notes_list_mention_scope",
    "notes_search",
    "notes_list_page_aliases",
    "notes_list_unresolved_links",
    "notes_cancel_notion_api_import",
    "notes_pick_and_write_html_archive",
    "notes_pick_and_write_json_graph",
    "notes_pick_and_write_agent_bridge",
    "notes_local_user",
    "notes_list_page_templates",
    "notes_load_page_history_settings",
    "notes_update_page_history_settings",
    "notes_list_page_history_snapshots",
    "notes_load_page_history_snapshot",
    "notes_list_comments",
    "notes_mark_comment_threads_read",
    "notes_set_comment_thread_muted",
    "notes_list_suggestions",
    "notes_list_pending_mention_notifications",
    "notes_mark_mention_notifications_delivered",
    "notes_get_page_notification_settings",
    "notes_set_page_notification_level",
    "notes_database_reference",
    "notes_list_database_views",
    "notes_list_data_sources",
    "notes_data_source_schema",
    "notes_list_data_source_row_pages",
    "notes_pick_and_write_data_source_csv",
    "notes_list_data_source_templates",
    "notes_load_page",
    "notes_open_page",
    "notes_block_frontier",
    "notes_block_outline_frontier",
    "notes_hydrate_blocks",
    "notes_block_children",
    "notes_load_undo_state",
    "notes_save_undo_state",
    "notes_clear_undo_state",
    "notes_conflicts",
    "notes_preview_mismatched_value",
    "notes_data_source_table_view",
    "notes_data_source_board_view",
    "notes_data_source_gallery_view",
    "notes_data_source_list_view",
    "notes_data_source_calendar_view",
    "notes_data_source_timeline_view",
    "notes_get_data_source_row_page_context",
    "notes_open_external_url",
    "notes_pick_file_asset",
    "notes_file_asset_data_url",
    "notes_pick_page_cover_file",
    "notes_save_page_cover_data_url",
    "notes_page_cover_asset_data_url",
    "notes_pick_page_icon_file",
    "notes_save_page_icon_data_url",
    "notes_page_icon_asset_data_url",
    "notes_preview_project_history_restore",
    "notes_list_project_history_versions",
    "notes_load_project_history_tree",
    "notes_load_project_history_page",
    "notes_history_retention_impact",
    "notes_prune_project_history",
    "notes_initialize_project_history",
    "notes_flush_due_project_history",
    "notes_list_working_markdown",
    "notes_read_working_markdown",
    "notes_save_working_markdown",
    "notes_open_working_markdown",
];

/// Calls that count as a guard in a command body.
const GUARD_CALLS: [&str; 6] = [
    "require(",
    "guard_folder_update(",
    "guard_page_update(",
    "purge_expired_trashed_pages(",
    "require_trash(",
    "require_permanent_delete(",
];

/// Each Tauri command in `source` with whether its own body runs a guard. A body ends at the
/// closing brace indented like its `fn` line, so a helper defined after it does not count.
fn commands(source: &str) -> Vec<(String, bool)> {
    source
        .split("#[tauri::command]")
        .skip(1)
        .filter_map(|after| {
            let signature = after.lines().find(|line| line.contains("fn notes_"))?;
            let indent = &signature[..signature.len() - signature.trim_start().len()];
            let body = after
                .split(&format!("\n{indent}}}\n"))
                .next()
                .unwrap_or(after);
            let name = signature.split("fn ").nth(1)?;
            let end = name.find(|c: char| !(c.is_alphanumeric() || c == '_'))?;
            let guarded = GUARD_CALLS.iter().any(|call| body.contains(call));
            Some((name[..end].to_string(), guarded))
        })
        .collect()
}

#[test]
fn every_notes_command_is_guarded_or_named_as_writing_no_shared_row() {
    let (runtime, sources) = COMMAND_SOURCES.split_last().unwrap();
    let mut found = Vec::new();
    for (file, source) in sources {
        for (name, guarded) in commands(source) {
            let listed = UNGUARDED.contains(&name.as_str());
            assert!(
                guarded != listed,
                "{file}: {name} guarded {guarded}, listed {listed}"
            );
            found.push(name);
        }
    }
    for name in UNGUARDED {
        assert!(
            found.iter().any(|known| known == name),
            "{name} is not a command"
        );
    }
    for registered in runtime.1.split("notes::").skip(1) {
        let path: String = registered
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == ':')
            .collect();
        let name = path.rsplit("::").next().unwrap_or_default();
        if name.starts_with("notes_") {
            assert!(
                found.iter().any(|known| known == name),
                "{name} source is not checked"
            );
        }
    }
}

#[tokio::test]
async fn a_notion_import_under_a_shared_page_names_the_importer_as_comment_author() {
    use crate::notes::notion_comment_authors;
    use ganbaru_notes::transfers::notion_api_import::NotionCommentAuthors;
    let pool = migrated_memory_pool().await;
    shared_page(&pool).await;
    insert_page(&pool, "mine", None).await;
    assert_eq!(
        notion_comment_authors(&pool, &[Item::page("mine")])
            .await
            .unwrap(),
        NotionCommentAuthors::Source
    );
    assert_eq!(
        notion_comment_authors(&pool, &[]).await.unwrap(),
        NotionCommentAuthors::Source
    );
    assert_eq!(
        notion_comment_authors(&pool, &[Item::page("mine"), Item::page("n2")])
            .await
            .unwrap(),
        NotionCommentAuthors::Importer
    );
}

async fn set_own_person(pool: &SqlitePool, seed: u8) {
    sqlx::query(
        "INSERT INTO contacts_local_identity (singleton, public_key, created_at)
         VALUES (1, ?, '2026-11-26T00:00:00.000Z')",
    )
    .bind(person(seed).to_text())
    .execute(pool)
    .await
    .unwrap();
}

async fn trash_states(pool: &SqlitePool) -> Vec<(String, i64)> {
    sqlx::query_as("SELECT id, in_trash FROM notes_pages ORDER BY id")
        .fetch_all(pool)
        .await
        .unwrap()
}

const MINE: &str = "11111111-1111-4111-8111-111111111111";
const SHARED: &str = "22222222-2222-4222-8222-222222222222";

/// Builds a personal page holding a page shared in a space where person 1
/// views and person 4 manages, with the local identity set to `own`.
async fn shared_page_nested_in_a_personal_one(own: u8) -> SqlitePool {
    let pool = migrated_memory_pool().await;
    insert_space(&pool, space(1), None).await;
    insert_space(&pool, space(2), Some(space(1))).await;
    insert_page(&pool, MINE, None).await;
    insert_page(&pool, SHARED, Some(MINE)).await;
    bind_page(&pool, SHARED, space(2), "active").await;
    insert_person(&pool, space(2), &person(1), 0).await;
    let manage = Capabilities::COMMENT
        .union(Capabilities::EDIT_NOTES)
        .union(Capabilities::MANAGE_SPACE);
    insert_person(&pool, space(2), &person(4), manage.bits()).await;
    set_own_person(&pool, own).await;
    pool
}

#[tokio::test]
async fn a_viewer_of_a_shared_page_nested_in_a_personal_one_cannot_trash_restore_or_delete_it() {
    use crate::notes::{require_permanent_delete, require_trash};
    use ganbaru_notes::writes::{self, NoteTrashRoot};
    let pool = shared_page_nested_in_a_personal_one(1).await;
    let page = [NoteTrashRoot::Page(MINE.to_string())];
    let block = [NoteTrashRoot::Block(SHARED.to_string())];
    let live = trash_states(&pool).await;

    for roots in [&page[..], &block[..]] {
        assert_eq!(
            require_trash(&pool, roots, true).await,
            Err(NOT_PERMITTED.to_string()),
            "trashing {roots:?} would trash the shared page"
        );
    }
    assert_eq!(trash_states(&pool).await, live);

    writes::trash_page(&pool, MINE, true).await.unwrap();
    let trashed = trash_states(&pool).await;
    assert!(trashed.iter().all(|(_, in_trash)| *in_trash == 1));
    assert_eq!(
        require_trash(&pool, &page, false).await,
        Err(NOT_PERMITTED.to_string()),
        "restoring the personal page would restore the shared page"
    );
    assert_eq!(
        require_permanent_delete(&pool, MINE).await,
        Err(NOT_PERMITTED.to_string()),
        "deleting the personal page would delete the shared page"
    );
    assert_eq!(trash_states(&pool).await, trashed);

    let manager = shared_page_nested_in_a_personal_one(4).await;
    writes::trash_page(&manager, MINE, true).await.unwrap();
    require_trash(&manager, &page, false).await.unwrap();
    require_permanent_delete(&manager, MINE).await.unwrap();
}
