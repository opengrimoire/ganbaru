//! Spaces, the home space of every replicated row, and the scope roots of shared spaces.

use super::helpers::migrated_memory_pool;
use sqlx::SqlitePool;

/// A 16-byte blob literal of `byte`.
fn id(byte: u8) -> String {
    format!("X'{}'", format!("{byte:02x}").repeat(16))
}

async fn ok(pool: &SqlitePool, sql: &str) {
    sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
        .execute(pool)
        .await
        .unwrap_or_else(|error| panic!("{sql}: {error}"));
}

async fn refused(pool: &SqlitePool, sql: &str) -> bool {
    sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
        .execute(pool)
        .await
        .is_err()
}

async fn count(pool: &SqlitePool, sql: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .fetch_one(pool)
        .await
        .unwrap()
}

/// Inserts a shared space carved out of space `parent`.
fn shared(space: u8, parent: u8, membership: &str, state: &str) -> String {
    format!(
        "INSERT INTO sync_spaces
             (space_id, vault_id, kind, parent_space_id, membership, state, created_at_ms)
         VALUES ({}, 'vault', 'shared', {}, '{membership}', '{state}', 1)",
        id(space),
        id(parent)
    )
}

#[test]
fn a_database_holds_one_personal_space_and_shared_spaces_name_another_parent() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        ok(
            &pool,
            &format!(
                "INSERT INTO sync_spaces (space_id, vault_id, created_at_ms)
                 VALUES ({}, 'vault', 1)",
                id(1)
            ),
        )
        .await;
        assert!(
            refused(
                &pool,
                &format!(
                    "INSERT INTO sync_spaces (space_id, vault_id, created_at_ms)
                     VALUES ({}, 'vault', 1)",
                    id(2)
                )
            )
            .await,
            "a second personal space"
        );
        assert!(
            refused(
                &pool,
                &format!(
                    "INSERT INTO sync_spaces (space_id, vault_id, kind, created_at_ms)
                     VALUES ({}, 'vault', 'shared', 1)",
                    id(2)
                )
            )
            .await,
            "a shared space without a parent"
        );
        assert!(
            refused(
                &pool,
                &format!(
                    "INSERT INTO sync_spaces (space_id, vault_id, kind, parent_space_id, created_at_ms)
                     VALUES ({}, 'vault', 'team', {}, 1)",
                    id(2),
                    id(1)
                )
            )
            .await,
            "an unknown kind"
        );
        assert!(
            refused(&pool, &shared(2, 2, "explicit", "active")).await,
            "a space that is its own parent"
        );
        assert!(
            refused(
                &pool,
                &format!(
                    "INSERT INTO sync_spaces (space_id, vault_id, kind, parent_space_id, created_at_ms)
                     VALUES ({}, 'vault', 'shared', X'01', 1)",
                    id(2)
                )
            )
            .await,
            "a short parent id"
        );
        assert!(
            refused(&pool, &shared(2, 1, "copied", "active")).await,
            "an unknown membership"
        );
        assert!(
            refused(&pool, &shared(2, 1, "explicit", "archived")).await,
            "an unknown state"
        );

        ok(&pool, &shared(2, 1, "inherit", "active")).await;
        // A guest holds a child space without the space it was carved out of.
        ok(&pool, &shared(3, 9, "explicit", "closed")).await;
        for (field, value) in [
            ("parent_space_id", id(2)),
            ("membership", "'inherit'".to_string()),
            ("state", "'closed'".to_string()),
        ] {
            assert!(
                refused(
                    &pool,
                    &format!("UPDATE sync_spaces SET {field} = {value} WHERE kind = 'personal'")
                )
                .await,
                "a personal space with {field} {value}"
            );
        }
        assert!(
            refused(
                &pool,
                "UPDATE sync_spaces SET parent_space_id = NULL WHERE kind = 'shared'"
            )
            .await,
            "a shared space that loses its parent"
        );
    });
}

#[test]
fn every_row_has_one_home_space_that_takes_it_along() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        assert!(
            refused(
                &pool,
                "INSERT INTO sync_rows (table_id, row_key, state) VALUES (1, 'row-a', 'live')"
            )
            .await,
            "a row without a home space"
        );
        assert!(
            refused(
                &pool,
                &format!(
                    "INSERT INTO sync_rows (table_id, row_key, space_id, state)
                     VALUES (1, 'row-a', {}, 'live')",
                    id(1)
                )
            )
            .await,
            "a row of a space the database does not hold"
        );
        ok(
            &pool,
            &format!(
                "INSERT INTO sync_spaces (space_id, vault_id, created_at_ms)
                 VALUES ({personal}, 'vault', 1);
                 {shared};
                 INSERT INTO sync_rows (table_id, row_key, space_id, state)
                 VALUES (1, 'row-a', {personal}, 'live'), (1, 'row-b', {child}, 'live');",
                personal = id(1),
                child = id(2),
                shared = shared(2, 1, "explicit", "active"),
            ),
        )
        .await;
        assert!(
            refused(
                &pool,
                "UPDATE sync_rows SET space_id = X'01' WHERE row_key = 'row-a'"
            )
            .await,
            "a short space id"
        );

        ok(
            &pool,
            &format!("DELETE FROM sync_spaces WHERE space_id = {}", id(2)),
        )
        .await;
        assert_eq!(
            count(
                &pool,
                "SELECT COUNT(*) FROM sync_rows WHERE row_key = 'row-b'"
            )
            .await,
            0
        );
        assert_eq!(
            count(
                &pool,
                "SELECT COUNT(*) FROM sync_rows WHERE row_key = 'row-a'"
            )
            .await,
            1
        );
    });
}

#[test]
fn a_scope_root_belongs_to_one_space_and_binds_at_a_revision() {
    super::block_on(async {
        let pool = migrated_memory_pool().await;
        ok(
            &pool,
            &format!(
                "INSERT INTO sync_spaces (space_id, vault_id, created_at_ms)
                 VALUES ({}, 'vault', 1);
                 {};
                 {};",
                id(1),
                shared(2, 1, "explicit", "active"),
                shared(3, 1, "explicit", "active"),
            ),
        )
        .await;
        let scope = |kind: &str, key: &str, space: u8, state: &str, revision: &str| {
            format!(
                "INSERT INTO sync_scopes (scope_kind, root_key, space_id, state, bound_revision)
                 VALUES ('{kind}', '{key}', {}, '{state}', {revision})",
                id(space)
            )
        };
        for kind in [
            "project",
            "notes_folder",
            "notes_page",
            "chat_channel",
            "chat_conversation",
        ] {
            ok(&pool, &scope(kind, "root", 2, "pending", "NULL")).await;
            ok(
                &pool,
                &format!("DELETE FROM sync_scopes WHERE scope_kind = '{kind}'"),
            )
            .await;
        }

        for (sql, reason) in [
            (
                scope("space", "root", 2, "pending", "NULL"),
                "an unknown scope kind",
            ),
            (
                scope("project", "", 2, "pending", "NULL"),
                "an empty root key",
            ),
            (
                scope("project", &"k".repeat(129), 2, "pending", "NULL"),
                "a root key over 128 bytes",
            ),
            (
                scope("project", "root", 2, "active", "NULL"),
                "an active root without a revision",
            ),
            (
                scope("project", "root", 2, "pending", "1"),
                "a pending root with a revision",
            ),
            (
                scope("project", "root", 2, "active", "0"),
                "a binding before revision 1",
            ),
            (
                scope("project", "root", 2, "bound", "1"),
                "an unknown state",
            ),
            (
                scope("project", "root", 9, "pending", "NULL"),
                "a space the database does not hold",
            ),
        ] {
            assert!(refused(&pool, &sql).await, "{reason}");
        }

        ok(&pool, &scope("project", "root", 2, "active", "1")).await;
        assert!(
            refused(&pool, &scope("project", "root", 3, "pending", "NULL")).await,
            "a root in two spaces"
        );
        assert!(
            refused(&pool, &scope("notes_page", "other", 2, "pending", "NULL")).await,
            "a space with two roots"
        );
        ok(&pool, &scope("notes_page", "root", 3, "pending", "NULL")).await;

        ok(
            &pool,
            &format!("DELETE FROM sync_spaces WHERE space_id = {}", id(2)),
        )
        .await;
        assert_eq!(
            count(&pool, "SELECT COUNT(*) FROM sync_scopes").await,
            1,
            "a scope root goes with its space"
        );
    });
}
