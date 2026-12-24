use super::*;
use crate::lifecycle::{Lifecycle, ProjectLifecycleChange, set_project_lifecycle};
use crate::placement::{PROJECT_ROW_ORDER, PROJECT_ROW_SELECT, materialize_missing};
use crate::shells::{
    Shell, ShellContext, ShellContextKind, ShellRootKind, fill_shell_from_scope_context,
    list_shells, remove_shell, shell_of, upsert_shell,
};
use sqlx::AssertSqlSafe;

/// The composed `(id, group, order key, status)` of every project, in sidebar order.
async fn composed(pool: &SqlitePool) -> Vec<(String, Option<String>, String, String)> {
    sqlx::query_as(AssertSqlSafe(format!(
        "SELECT id, group_id, order_key, status FROM ({PROJECT_ROW_SELECT} {PROJECT_ROW_ORDER})"
    )))
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn insert_project(pool: &SqlitePool, id: &str) {
    sqlx::query("INSERT INTO projects (id, name) VALUES (?, ?)")
        .bind(id)
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
}

async fn lifecycle(pool: &SqlitePool, id: &str, expected: Lifecycle, next: Lifecycle) -> String {
    set_project_lifecycle(
        pool,
        ProjectLifecycleChange {
            project_id: id.to_string(),
            expected,
            next,
        },
    )
    .await
    .unwrap();
    composed(pool)
        .await
        .into_iter()
        .find(|row| row.0 == id)
        .unwrap()
        .3
}

#[test]
fn a_project_without_a_placement_reads_ungrouped_visible_and_after_placed_ones() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project(&pool, "placed").await;
        insert_project(&pool, "loose").await;
        sqlx::query("INSERT INTO collaboration_placements (id, order_key) VALUES ('placed', 'a1')")
            .execute(&pool)
            .await
            .unwrap();

        let rows = composed(&pool).await;
        let ids: Vec<&str> = rows.iter().map(|row| row.0.as_str()).collect();
        let loose = rows.iter().find(|row| row.0 == "loose").unwrap();
        assert_eq!(loose.1, None);
        assert_eq!(loose.3, "active");
        let placed_at = ids.iter().position(|id| *id == "placed").unwrap();
        let loose_at = ids.iter().position(|id| *id == "loose").unwrap();
        assert!(placed_at < loose_at);
    });
}

#[test]
fn materializing_gives_each_unplaced_project_a_distinct_last_key() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project(&pool, "a").await;
        insert_project(&pool, "b").await;
        let mut conn = pool.acquire().await.unwrap();
        materialize_missing(&mut conn).await.unwrap();
        materialize_missing(&mut conn).await.unwrap();
        drop(conn);

        let keys: Vec<String> = sqlx::query_scalar(
            "SELECT order_key FROM collaboration_placements WHERE id IN ('a', 'b') ORDER BY order_key",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(keys.len(), 2);
        assert_ne!(keys[0], keys[1]);
    });
}

#[test]
fn hidden_is_personal_and_archived_is_shared_with_archived_winning() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project(&pool, "p").await;

        assert_eq!(
            lifecycle(&pool, "p", Lifecycle::Active, Lifecycle::Hidden).await,
            "hidden"
        );
        let shared: String = sqlx::query_scalar("SELECT status FROM projects WHERE id = 'p'")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(shared, "active", "hiding must not change the shared row");

        assert_eq!(
            lifecycle(&pool, "p", Lifecycle::Hidden, Lifecycle::Archived).await,
            "archived"
        );
        let shared: String = sqlx::query_scalar("SELECT status FROM projects WHERE id = 'p'")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(shared, "archived");

        assert_eq!(
            lifecycle(&pool, "p", Lifecycle::Archived, Lifecycle::Active).await,
            "active"
        );
    });
}

#[test]
fn a_stale_expected_lifecycle_is_refused() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project(&pool, "p").await;
        lifecycle(&pool, "p", Lifecycle::Active, Lifecycle::Hidden).await;

        let refused = set_project_lifecycle(
            &pool,
            ProjectLifecycleChange {
                project_id: "p".to_string(),
                expected: Lifecycle::Active,
                next: Lifecycle::Archived,
            },
        )
        .await;
        assert!(refused.is_err());
    });
}

#[test]
fn a_placement_row_with_no_project_does_not_appear_in_reads() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project(&pool, "p").await;
        sqlx::query("INSERT INTO collaboration_placements (id, order_key) VALUES ('ghost', 'a0')")
            .execute(&pool)
            .await
            .unwrap();

        let ids: Vec<String> = composed(&pool).await.into_iter().map(|row| row.0).collect();
        assert!(ids.contains(&"p".to_string()));
        assert!(!ids.contains(&"ghost".to_string()));
    });
}

#[test]
fn deleting_a_group_ungroups_the_placements_that_named_it() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        sqlx::query("DELETE FROM project_groups WHERE id = 'group-a'")
            .execute(&pool)
            .await
            .unwrap();

        let row = composed(&pool)
            .await
            .into_iter()
            .find(|row| row.0 == "project-a")
            .unwrap();
        assert_eq!(row.1, None);
    });
}

fn shell(root: &str, kind: ShellRootKind, title: Option<&str>) -> Shell {
    Shell {
        root_id: root.to_string(),
        root_kind: kind,
        context: title.map(|title| ShellContext {
            kind: ShellContextKind::Project,
            title: title.to_string(),
            icon: Some("lucide:folder".to_string()),
            color: Some(3),
        }),
    }
}

#[test]
fn shells_round_trip_update_in_place_and_list_by_context_title() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        let mut conn = pool.acquire().await.unwrap();
        upsert_shell(&mut conn, &shell("z-page", ShellRootKind::NotesPage, None))
            .await
            .unwrap();
        upsert_shell(
            &mut conn,
            &shell("channel", ShellRootKind::ChatChannel, Some("Beta")),
        )
        .await
        .unwrap();
        upsert_shell(
            &mut conn,
            &shell("page", ShellRootKind::NotesPage, Some("Alpha")),
        )
        .await
        .unwrap();

        let listed: Vec<String> = list_shells(&mut conn)
            .await
            .unwrap()
            .into_iter()
            .map(|shell| shell.root_id)
            .collect();
        assert_eq!(listed, ["page", "channel", "z-page"]);

        let renamed = shell("page", ShellRootKind::NotesPage, Some("Gamma"));
        upsert_shell(&mut conn, &renamed).await.unwrap();
        assert_eq!(shell_of(&mut conn, "page").await.unwrap(), Some(renamed));

        remove_shell(&mut conn, "page").await.unwrap();
        assert_eq!(shell_of(&mut conn, "page").await.unwrap(), None);
    });
}

#[test]
fn a_shell_fills_from_the_nearest_published_ancestor_of_its_space() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        let space = ganbaru_sync_contracts::SpaceId::from_slice(&[7; 16]).unwrap();
        let mut conn = pool.acquire().await.unwrap();
        let bare =
            fill_shell_from_scope_context(&mut conn, "page", ShellRootKind::NotesPage, &space)
                .await
                .unwrap();
        assert_eq!(
            bare.context, None,
            "no published context shows nothing above the root"
        );

        for (position, title) in [(0, "Research"), (1, "Launch")] {
            let key = ganbaru_sync_contracts::derived_key(
                ganbaru_sync_contracts::SCOPE_CONTEXT_KEY_PREFIX,
                &[&space.to_hex(), &position.to_string()],
            )
            .unwrap();
            sqlx::query(
                "INSERT INTO collaboration_scope_context
                    (space_id, position, kind, title, icon, color, sync_key)
                 VALUES (?, ?, 'notes_folder', ?, 'lucide:folder', 5, ?)",
            )
            .bind(space.to_hex())
            .bind(position)
            .bind(title)
            .bind(key.as_str())
            .execute(&mut *conn)
            .await
            .unwrap();
        }
        let filled =
            fill_shell_from_scope_context(&mut conn, "page", ShellRootKind::NotesPage, &space)
                .await
                .unwrap();
        let expected = Some(ShellContext {
            kind: ShellContextKind::NotesFolder,
            title: "Research".to_string(),
            icon: Some("lucide:folder".to_string()),
            color: Some(5),
        });
        assert_eq!(filled.context, expected);
        assert_eq!(shell_of(&mut conn, "page").await.unwrap(), Some(filled));
    });
}

#[test]
fn shells_are_never_captured_for_sync() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        let before: i64 = sqlx::query_scalar("SELECT count(*) FROM sync_capture")
            .fetch_one(&pool)
            .await
            .unwrap();
        let mut conn = pool.acquire().await.unwrap();
        upsert_shell(
            &mut conn,
            &shell("channel", ShellRootKind::ChatChannel, Some("Beta")),
        )
        .await
        .unwrap();
        remove_shell(&mut conn, "channel").await.unwrap();
        drop(conn);
        let after: i64 = sqlx::query_scalar("SELECT count(*) FROM sync_capture")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(before, after);
    });
}

#[test]
fn a_shell_refuses_an_unknown_root_kind_and_a_blank_context_title() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        let unknown = sqlx::query(
            "INSERT INTO collaboration_shells (root_id, root_kind) VALUES ('r', 'calendar_event')",
        )
        .execute(&pool)
        .await;
        assert!(unknown.is_err());
        let blank = sqlx::query(
            "INSERT INTO collaboration_shells (root_id, root_kind, context_title) VALUES ('r', 'notes_page', ' ')",
        )
        .execute(&pool)
        .await;
        assert!(blank.is_err());
    });
}

#[test]
fn a_shell_bounds_its_text_and_sets_the_context_kind_and_title_together() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        let long = "x".repeat(300);
        for (column, value) in [
            ("root_id", long.as_str()),
            ("context_title", long.as_str()),
            ("context_icon", long.as_str()),
        ] {
            let mut columns = vec!["root_id", "root_kind", "context_kind", "context_title"];
            let mut values = vec!["r", "notes_page", "project", "T"];
            if let Some(index) = columns.iter().position(|name| *name == column) {
                values[index] = value;
            } else {
                columns.push(column);
                values.push(value);
            }
            let sql = format!(
                "INSERT INTO collaboration_shells ({}) VALUES ({})",
                columns.join(", "),
                vec!["?"; columns.len()].join(", ")
            );
            let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
            for value in values {
                query = query.bind(value);
            }
            assert!(query.execute(&pool).await.is_err(), "{column} is capped");
        }
        let kind_only = sqlx::query(
            "INSERT INTO collaboration_shells (root_id, root_kind, context_kind) VALUES ('r', 'notes_page', 'project')",
        )
        .execute(&pool)
        .await;
        assert!(kind_only.is_err());
        let title_only = sqlx::query(
            "INSERT INTO collaboration_shells (root_id, root_kind, context_title) VALUES ('r', 'notes_page', 'T')",
        )
        .execute(&pool)
        .await;
        assert!(title_only.is_err());
    });
}

#[test]
fn hiding_an_archived_project_keeps_it_archived_for_everyone() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project(&pool, "p").await;
        assert_eq!(
            lifecycle(&pool, "p", Lifecycle::Active, Lifecycle::Archived).await,
            "archived"
        );
        assert_eq!(
            lifecycle(&pool, "p", Lifecycle::Archived, Lifecycle::Hidden).await,
            "archived"
        );
        let shared: String = sqlx::query_scalar("SELECT status FROM projects WHERE id = 'p'")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(shared, "archived");
        let hidden: i64 =
            sqlx::query_scalar("SELECT hidden FROM collaboration_placements WHERE id = 'p'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(hidden, 1);

        assert_eq!(
            lifecycle(&pool, "p", Lifecycle::Archived, Lifecycle::Active).await,
            "active"
        );
        let hidden: i64 =
            sqlx::query_scalar("SELECT hidden FROM collaboration_placements WHERE id = 'p'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(hidden, 0, "unarchiving clears the personal hidden flag");
    });
}

#[test]
fn an_unplaced_project_is_flagged_and_never_the_default_over_a_placed_one() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project(&pool, "a-loose").await;
        insert_project(&pool, "z-placed").await;
        sqlx::query(
            "INSERT INTO collaboration_placements (id, order_key) VALUES ('z-placed', 'a1')",
        )
        .execute(&pool)
        .await
        .unwrap();
        let flags: Vec<(String, bool)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT id, placed FROM ({PROJECT_ROW_SELECT} {PROJECT_ROW_ORDER})"
        )))
        .fetch_all(&pool)
        .await
        .unwrap();
        let flag = |id: &str| flags.iter().find(|row| row.0 == id).map(|row| row.1);
        assert_eq!(flag("z-placed"), Some(true));
        assert_eq!(flag("a-loose"), Some(false));
        let position = |id: &str| flags.iter().position(|row| row.0 == id).unwrap();
        assert!(position("z-placed") < position("a-loose"));
        let snapshot = crate::workspace::load_workspace(&pool, None).await.unwrap();
        assert_ne!(snapshot.resolved_project_id.as_deref(), Some("a-loose"));
    });
}
