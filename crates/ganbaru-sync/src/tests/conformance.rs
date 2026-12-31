//! Manifests against their freshly migrated databases.

use std::collections::{BTreeMap, BTreeSet};

use ganbaru_sync_contracts::bounds::{MAX_BLOB_FIELD_BYTES, MAX_TEXT_FIELD_BYTES};
use ganbaru_sync_contracts::{
    Change, ChangeAction, Field, GroupValue, OrderKey, RowKey, ScopeKind, TableId, Value,
};
use sqlx::SqlitePool;

use super::fixture::{
    CYCLE_A, CYCLE_A_TABLE, CYCLE_B, CYCLE_B_TABLE, FIXTURE_DOMAIN, FIXTURE_TABLE_IDS, FixtureHook,
    ITEMS, ITEMS_TABLE, LINKS, LINKS_TABLE, LISTS_TABLE, MEMBERSHIP_DETAILS, MEMBERSHIP_IDENTITY,
    MEMBERSHIP_KEY_PREFIX, MEMBERSHIPS, MEMBERSHIPS_TABLE, NODES, TEST_MANIFEST, fixture_pool,
    membership_group, membership_key, node_group, test_engine,
};
use super::{block_on, migrated_pool};
use crate::assets::{AssetClass, MAX_ASSET_BYTES};
use crate::codec::{OwnedRow, decode_table, encode, encode_table};
use crate::domains::themes::MAX_THEME_ID_CHARS;
use crate::domains::vault_adapters;
use crate::edges::WALK_BUDGET;
use crate::manifest::order::{Dependency, DependencyKind};
use crate::manifest::scopes::{
    Capability, Decision, Parent, ScopeRule, TableScope, VAULT_SCOPES, WriteRule, nested, personal,
    root, under,
};
use crate::manifest::vault::themes::BUILT_IN_THEMES;
use crate::manifest::vault::{VAULT_DOMAINS, VAULT_MANIFEST};
use crate::manifest::vault::{calendar, chat, notes, projects, quick_notes};
use crate::manifest::{
    Classification, Collation, ColumnSpec, ColumnType, DefaultField, Deletion, DerivedKey,
    DomainManifest, GroupSpec, GroupStorage, KeyDerivedColumn, LocalColumn, MAX_TIMESTAMP_BYTES,
    Manifest, MergeKind, OnDelete, OwnedBound, OwnedCodec, OwnedOrder, OwnedTable, ReferenceColumn,
    Resolution, RowKeyRule, RowRetention, SYNC_KEY_COLUMN, SYNC_LOCAL_TABLES, SYNC_TABLES,
    TableIdRange, TableSpec, TreeSpec, group_id, is_sql_literal,
};
use crate::sql::{read_owned, replace_owned};
use crate::{Adapters, Engine, Hooks, SyncError, triggers, validate};

/// Every manifest under test with a freshly migrated database that holds its schema.
pub(super) async fn cases() -> Vec<(&'static Manifest, SqlitePool)> {
    vec![
        (&VAULT_MANIFEST, migrated_pool().await),
        (&TEST_MANIFEST, fixture_pool().await),
    ]
}

pub(super) async fn schema_tables(pool: &SqlitePool) -> Vec<(String, String)> {
    sqlx::query_as(
        "SELECT name, type FROM pragma_table_list
         WHERE schema = 'main' AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\'
             AND name <> '_sqlx_migrations'
         ORDER BY name",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn table_columns(pool: &SqlitePool, table: &str) -> Vec<(String, String, i64)> {
    sqlx::query_as("SELECT name, type, pk FROM pragma_table_info(?) ORDER BY cid")
        .bind(table)
        .fetch_all(pool)
        .await
        .unwrap()
}

/// `(from, table, to, on_delete)` for every foreign key column of a table.
async fn foreign_keys(pool: &SqlitePool, table: &str) -> Vec<(String, String, String, String)> {
    sqlx::query_as(
        "SELECT \"from\", \"table\", coalesce(\"to\", ''), on_delete
         FROM pragma_foreign_key_list(?)",
    )
    .bind(table)
    .fetch_all(pool)
    .await
    .unwrap()
}

#[test]
fn every_schema_table_is_classified() {
    block_on(async {
        for (manifest, pool) in cases().await {
            assert_classified(manifest, &pool).await;
        }
    });
}

async fn assert_classified(manifest: &Manifest, pool: &SqlitePool) {
    let tables = schema_tables(pool).await;
    let types = tables.iter().cloned().collect::<BTreeMap<_, _>>();

    for table in manifest.tables {
        assert_eq!(types.get(table.name).map(String::as_str), Some("table"));
        for (_, owned) in table.owned_children() {
            let child = owned.table;
            assert_eq!(types.get(child).map(String::as_str), Some("table"));
            assert_eq!(manifest.classify(child), Classification::OwnedChildren);
        }
        assert_eq!(manifest.classify(table.name), Classification::Replicated);
    }
    for derived in manifest.derived {
        assert!(
            matches!(
                types.get(*derived).map(String::as_str),
                Some("table" | "virtual")
            ),
            "derived table {derived} is missing"
        );
    }

    for local in manifest.local {
        assert_eq!(
            types.get(*local).map(String::as_str),
            Some("table"),
            "local table {local} is missing"
        );
        assert_eq!(manifest.classify(local), Classification::Local);
    }
    for engine in manifest.engine {
        assert_eq!(
            types.get(*engine).map(String::as_str),
            Some("table"),
            "engine table {engine} is missing"
        );
        assert_eq!(manifest.classify(engine), Classification::Engine);
    }

    let sync_tables = tables
        .iter()
        .filter(|(name, _)| name.starts_with("sync_"))
        .map(|(name, _)| name.as_str())
        .collect::<BTreeSet<_>>();
    assert_eq!(
        sync_tables,
        SYNC_TABLES
            .iter()
            .chain(SYNC_LOCAL_TABLES)
            .copied()
            .collect::<BTreeSet<_>>(),
        "sync_* tables must match the engine tables every manifest declares"
    );
    for table in SYNC_LOCAL_TABLES {
        assert_eq!(manifest.classify(table), Classification::Local, "{table}");
    }
    for domain in manifest.domains {
        for table in domain.engine {
            assert!(
                !table.name.starts_with("sync_"),
                "{}: domain engine table {} uses the engine prefix",
                domain.name,
                table.name
            );
        }
    }

    // Shadow tables follow their virtual table's classification.
    let virtual_tables = tables
        .iter()
        .filter(|(_, kind)| kind == "virtual")
        .map(|(name, _)| name.as_str())
        .collect::<Vec<_>>();
    for (name, kind) in &tables {
        if kind == "shadow" {
            assert!(
                virtual_tables
                    .iter()
                    .any(|parent| name.starts_with(&format!("{parent}_"))),
                "shadow table {name} belongs to no virtual table"
            );
        }
    }
}

#[test]
fn replicated_columns_are_partitioned() {
    block_on(async {
        for (manifest, pool) in cases().await {
            assert_columns_partitioned(manifest, &pool).await;
        }
    });
}

/// Replicated columns never hold floating point values, whose text and binary forms do not
/// round-trip exactly through every replica.
fn assert_no_real(table: &str, columns: &[(String, String, i64)], replicated: &[&str]) {
    for (name, kind, _) in columns {
        let affinity = kind.to_uppercase();
        let real = ["REAL", "FLOA", "DOUB"]
            .iter()
            .any(|marker| affinity.contains(marker));
        assert!(
            !real || !replicated.contains(&name.as_str()),
            "{table}.{name}: a replicated column has floating point type {kind}"
        );
    }
}

async fn assert_columns_partitioned(manifest: &Manifest, pool: &SqlitePool) {
    let pool = pool.clone();
    for table in manifest.tables {
        let columns = table_columns(&pool, table.name).await;
        let mut declared = vec![table.key_column];
        declared.extend(
            table
                .groups
                .iter()
                .flat_map(|group| group.columns())
                .map(|column| column.name),
        );
        declared.extend(table.local_columns.iter().map(|column| column.name));
        declared.extend(table.derived_columns);
        declared.extend(table.hook_columns);
        declared.extend(table.key_derived_columns.iter().map(|column| column.name));
        let not_null: Vec<String> =
            sqlx::query_scalar("SELECT name FROM pragma_table_info(?) WHERE \"notnull\" = 1")
                .bind(table.name)
                .fetch_all(&pool)
                .await
                .unwrap();
        for column in table.local_columns {
            assert!(
                column.materialize != "NULL" || !not_null.iter().any(|name| name == column.name),
                "{}.{}: a NOT NULL local column needs a non-NULL materialization value",
                table.name,
                column.name
            );
        }
        let defaults: Vec<(String, Option<String>)> =
            sqlx::query_as("SELECT name, dflt_value FROM pragma_table_info(?)")
                .bind(table.name)
                .fetch_all(&pool)
                .await
                .unwrap();
        for column in table.hook_columns {
            let nullable = !not_null.iter().any(|name| name == column);
            let defaulted = defaults
                .iter()
                .any(|(name, default)| name == column && default.is_some());
            assert!(
                nullable || defaulted,
                "{}.{column}: materialize inserts rows without hook columns, so they need a \
                 default or NULL",
                table.name
            );
        }
        let replicated = table
            .groups
            .iter()
            .flat_map(|group| group.columns())
            .map(|column| column.name)
            .collect::<Vec<_>>();
        assert_no_real(table.name, &columns, &replicated);
        let unique = declared.iter().copied().collect::<BTreeSet<_>>();
        assert_eq!(
            unique.len(),
            declared.len(),
            "{} repeats a column",
            table.name
        );
        let actual = columns
            .iter()
            .map(|(name, _, _)| name.as_str())
            .collect::<BTreeSet<_>>();
        assert_eq!(actual, unique, "{} columns", table.name);

        let primary_key = columns
            .iter()
            .filter(|(_, _, pk)| *pk > 0)
            .map(|(name, kind, _)| (name.as_str(), kind.as_str()))
            .collect::<Vec<_>>();
        if table.has_composite_key() {
            assert_composite_key(table, &columns, &not_null);
        } else {
            assert_eq!(
                primary_key,
                [(table.key_column, "TEXT")],
                "{} key",
                table.name
            );
        }

        for (group, owned) in table.owned_children() {
            let child_columns = table_columns(&pool, owned.table).await;
            let data = owned
                .columns
                .iter()
                .map(|column| column.name)
                .collect::<Vec<_>>();
            assert_no_real(owned.table, &child_columns, &data);
            let declared = owned.written_columns();
            let unique = declared.iter().copied().collect::<BTreeSet<_>>();
            assert_eq!(
                unique.len(),
                declared.len(),
                "{} repeats a column",
                owned.table
            );
            let actual = child_columns
                .iter()
                .map(|(name, _, _)| name.as_str())
                .collect::<BTreeSet<_>>();
            assert_eq!(
                actual, unique,
                "{}.{} child columns",
                table.name, group.name
            );
            let child_key = child_columns
                .iter()
                .filter(|(_, _, pk)| *pk > 0)
                .map(|(name, _, _)| name.as_str())
                .collect::<BTreeSet<_>>();
            assert_eq!(
                child_key,
                std::iter::once(owned.parent_column)
                    .chain(owned.order.order_columns())
                    .collect::<BTreeSet<_>>(),
                "{} key",
                owned.table
            );
        }
    }
}

/// A composite primary key is keyed by a `sync_key TEXT NOT NULL UNIQUE` column outside it,
/// and its columns form one required `Immutable` identity group.
fn assert_composite_key(table: &TableSpec, columns: &[(String, String, i64)], not_null: &[String]) {
    let primary_key = columns
        .iter()
        .filter(|(_, _, pk)| *pk > 0)
        .map(|(name, _, _)| name.as_str())
        .collect::<BTreeSet<_>>();
    assert!(
        primary_key.len() > 1,
        "{}: a sync_key table has a composite primary key",
        table.name
    );
    assert!(
        columns
            .iter()
            .any(|(name, kind, pk)| name == SYNC_KEY_COLUMN && kind == "TEXT" && *pk == 0),
        "{}: sync_key is a text column outside the primary key",
        table.name
    );
    assert!(
        not_null.iter().any(|name| name == SYNC_KEY_COLUMN),
        "{}: sync_key is NOT NULL",
        table.name
    );
    let identity = table
        .groups
        .iter()
        .filter(|group| group.kind == MergeKind::Immutable)
        .find(|group| {
            group
                .columns()
                .iter()
                .any(|column| primary_key.contains(column.name))
        })
        .unwrap_or_else(|| panic!("{}: no identity group", table.name));
    assert_eq!(
        identity
            .columns()
            .iter()
            .map(|column| column.name)
            .collect::<BTreeSet<_>>(),
        primary_key,
        "{}: the identity group holds exactly the primary key",
        table.name
    );
}

/// Problems with the `Immutable` groups of a derived-key table: they hold only primary key
/// columns and declared key inputs, because adding a removed row again writes every group.
async fn derived_key_problems(table: &TableSpec, pool: &SqlitePool) -> Vec<String> {
    let Some(derived) = table.derived_key else {
        return Vec::new();
    };
    let primary_key = table_columns(pool, table.name)
        .await
        .into_iter()
        .filter(|(_, _, pk)| *pk > 0)
        .map(|(name, _, _)| name)
        .collect::<BTreeSet<_>>();
    table
        .immutable_columns()
        .filter(|column| {
            !primary_key.contains(column.name) && !derived.key_inputs.contains(&column.name)
        })
        .map(|column| {
            format!(
                "{}.{} is in an immutable group but is not a key column",
                table.name, column.name
            )
        })
        .collect()
}

#[test]
fn derived_key_immutable_groups_hold_only_key_columns() {
    block_on(async {
        for (manifest, pool) in cases().await {
            for table in manifest.tables {
                assert_eq!(
                    derived_key_problems(table, &pool).await,
                    Vec::<String>::new()
                );
            }
        }
    });
}

#[test]
fn derived_key_refuses_a_non_key_column_in_an_immutable_group() {
    const IDENTITY_WITH_TIME: GroupSpec = GroupSpec {
        storage: GroupStorage::Columns(&[
            ColumnSpec {
                name: "item_id",
                ty: ColumnType::OptionalRowKey,
            },
            ColumnSpec {
                name: "end_id",
                ty: ColumnType::OptionalRowKey,
            },
            ColumnSpec {
                name: "created_at",
                ty: ColumnType::Timestamp,
            },
        ]),
        ..MEMBERSHIP_IDENTITY
    };
    const ROLE_ONLY: GroupSpec = GroupSpec {
        storage: GroupStorage::Columns(&[ColumnSpec {
            name: "role",
            ty: ColumnType::Text { max_chars: 20 },
        }]),
        ..MEMBERSHIP_DETAILS
    };
    const TIME_IN_IDENTITY: TableSpec = TableSpec {
        groups: &[IDENTITY_WITH_TIME, ROLE_ONLY, MEMBERSHIPS.groups[2]],
        ..MEMBERSHIPS
    };
    const TIME_IN_IDENTITY_DOMAIN: DomainManifest = DomainManifest {
        tables: &[ITEMS, CYCLE_A, CYCLE_B, LINKS, TIME_IN_IDENTITY],
        ..FIXTURE_DOMAIN
    };
    // A re-add or a Create on a known row rewrites every group of a derived-key row, so an
    // immutable value that is not derived from the key would let a later Create replace it.
    let refused = validation_error(&[&quick_notes::DOMAIN, &TIME_IN_IDENTITY_DOMAIN]);
    assert!(
        refused.contains("immutable column created_at is neither the key column nor a key input"),
        "{refused}"
    );
    block_on(async {
        let pool = fixture_pool().await;
        assert_eq!(
            derived_key_problems(&TIME_IN_IDENTITY, &pool).await,
            ["fixture_memberships.created_at is in an immutable group but is not a key column"]
        );
        // Declaring the column a key input admits it.
        const TIME_AS_INPUT: TableSpec = TableSpec {
            derived_key: Some(DerivedKey {
                exists_group: membership_group::EXISTS,
                prefix: Some(MEMBERSHIP_KEY_PREFIX),
                key_inputs: &["item_id", "end_id", "created_at"],
            }),
            ..TIME_IN_IDENTITY
        };
        assert_eq!(
            derived_key_problems(&TIME_AS_INPUT, &pool).await,
            Vec::<String>::new()
        );
    });
}

#[test]
fn validation_refuses_malformed_derived_keys() {
    const IMMUTABLE_EXISTS: GroupSpec = GroupSpec {
        kind: MergeKind::Immutable,
        ..MEMBERSHIPS.groups[2]
    };
    const BAD_EXISTS: TableSpec = TableSpec {
        groups: &[MEMBERSHIP_IDENTITY, MEMBERSHIP_DETAILS, IMMUTABLE_EXISTS],
        redirects: true,
        derived_key: Some(DerivedKey {
            exists_group: membership_group::EXISTS,
            prefix: Some("Not Valid"),
            key_inputs: &["role"],
        }),
        ..MEMBERSHIPS
    };
    const NO_EXISTS: TableSpec = TableSpec {
        derived_key: None,
        ..MEMBERSHIPS
    };
    const NO_PREFIX: TableSpec = TableSpec {
        derived_key: Some(DerivedKey {
            exists_group: membership_group::EXISTS,
            prefix: None,
            key_inputs: &["item_id", "end_id"],
        }),
        ..MEMBERSHIPS
    };
    const PREFIX_WITHOUT_INPUTS: TableSpec = TableSpec {
        derived_key: Some(DerivedKey {
            exists_group: membership_group::EXISTS,
            prefix: Some(MEMBERSHIP_KEY_PREFIX),
            key_inputs: &[],
        }),
        ..MEMBERSHIPS
    };
    const UNPREFIXED: DomainManifest = DomainManifest {
        tables: &[ITEMS, CYCLE_A, CYCLE_B, LINKS, NO_PREFIX],
        ..FIXTURE_DOMAIN
    };
    const INPUTLESS: DomainManifest = DomainManifest {
        tables: &[ITEMS, CYCLE_A, CYCLE_B, LINKS, PREFIX_WITHOUT_INPUTS],
        ..FIXTURE_DOMAIN
    };
    const BAD_DERIVED: DomainManifest = DomainManifest {
        tables: &[ITEMS, CYCLE_A, CYCLE_B, LINKS, BAD_EXISTS],
        ..FIXTURE_DOMAIN
    };
    const COLUMNLESS: DomainManifest = DomainManifest {
        tables: &[ITEMS, CYCLE_A, CYCLE_B, LINKS, NO_EXISTS],
        ..FIXTURE_DOMAIN
    };
    let bad = validation_error(&[&quick_notes::DOMAIN, &BAD_DERIVED]);
    for problem in [
        "existence group exists is not a hidden register without columns",
        "a derived-key table never redirects",
        "key input role is not an immutable column",
        "key prefix Not Valid is not a valid derived key prefix",
    ] {
        assert!(bad.contains(problem), "{problem}: {bad}");
    }
    let unprefixed = validation_error(&[&quick_notes::DOMAIN, &UNPREFIXED]);
    for problem in [
        "key inputs need a key prefix",
        "a composite-key table derives its key with a prefix",
    ] {
        assert!(unprefixed.contains(problem), "{problem}: {unprefixed}");
    }
    let inputless = validation_error(&[&quick_notes::DOMAIN, &INPUTLESS]);
    assert!(
        inputless.contains("a key prefix needs key inputs"),
        "{inputless}"
    );
    let columnless = validation_error(&[&quick_notes::DOMAIN, &COLUMNLESS]);
    assert!(
        columnless.contains("exists has no columns and is not the existence group"),
        "{columnless}"
    );
}

#[test]
fn foreign_keys_follow_references_and_ownership() {
    block_on(async {
        for (manifest, pool) in cases().await {
            assert_foreign_keys(manifest, &pool).await;
        }
    });
}

/// Adapter-derived columns are written beside settled values, where foreign keys are deferred
/// to the commit of the whole apply, so none of them may hold one.
#[test]
fn derived_columns_hold_no_foreign_keys() {
    block_on(async {
        for (manifest, pool) in cases().await {
            for table in manifest.tables {
                for (column, target, _, _) in foreign_keys(&pool, table.name).await {
                    assert!(
                        !table.derived_columns.contains(&column.as_str()),
                        "{}.{column} is derived and references {target}",
                        table.name
                    );
                }
            }
        }
    });
}

/// A `published_with` column is nullable exactly when null publishes, and its foreign key
/// cascades: a nullable column that never publishes when null would keep such rows local
/// forever, and a key that clears would publish a parent's pending children at its delete.
#[test]
fn published_with_columns_are_nullable_only_when_null_publishes() {
    block_on(async {
        for (manifest, pool) in cases().await {
            for table in manifest.tables {
                let Some(with) = table.published_with else {
                    continue;
                };
                let not_null: Vec<String> = sqlx::query_scalar(
                    "SELECT name FROM pragma_table_info(?) WHERE \"notnull\" = 1",
                )
                .bind(table.name)
                .fetch_all(&pool)
                .await
                .unwrap();
                let nullable = !not_null.iter().any(|name| name == with.column);
                assert_eq!(
                    nullable, with.null_publishes,
                    "{}.{}: the column is nullable exactly when null publishes",
                    table.name, with.column
                );
                let cascades = foreign_keys(&pool, table.name).await.into_iter().any(
                    |(column, _, _, on_delete)| column == with.column && on_delete == "CASCADE",
                );
                assert!(
                    cascades,
                    "{}.{}: the foreign key into the publishing parent cascades",
                    table.name, with.column
                );
            }
        }
    });
}

/// Replicated rows are deleted by apply, so every foreign key into a replicated or owned child
/// table must clear or cascade instead of blocking the delete.
#[test]
fn foreign_keys_into_replicated_tables_cascade_or_clear() {
    block_on(async {
        for (manifest, pool) in cases().await {
            for (table, kind) in schema_tables(&pool).await {
                if kind != "table" {
                    continue;
                }
                for (column, target, _, on_delete) in foreign_keys(&pool, &table).await {
                    let synced = matches!(
                        manifest.classify(&target),
                        Classification::Replicated | Classification::OwnedChildren
                    );
                    assert!(
                        !synced || on_delete == "CASCADE" || on_delete == "SET NULL",
                        "{table}.{column} references {target} with ON DELETE {on_delete}"
                    );
                }
            }
        }
    });
}

async fn assert_foreign_keys(manifest: &Manifest, pool: &SqlitePool) {
    let pool = pool.clone();
    for table in manifest.tables {
        let mut expected = BTreeSet::new();
        for (_, _, reference) in table.references() {
            let target = manifest.table(reference.table).unwrap();
            expected.insert((
                reference.column.to_string(),
                target.name.to_string(),
                target.key_column.to_string(),
                reference.on_delete.sql_name().to_string(),
            ));
        }
        if let Some(parent) = table.key_parent {
            let parent = manifest.table(parent).unwrap();
            expected.insert((
                table.key_column.to_string(),
                parent.name.to_string(),
                parent.key_column.to_string(),
                OnDelete::Cascade.sql_name().to_string(),
            ));
        }
        let actual = foreign_keys(&pool, table.name)
            .await
            .into_iter()
            .collect::<BTreeSet<_>>();
        assert_eq!(actual, expected, "{} foreign keys", table.name);

        for group in table.groups {
            for owned in group.owned_tables() {
                assert_owned_foreign_keys(manifest, &pool, table, owned, None).await;
                for nested in owned.nested {
                    assert_owned_foreign_keys(manifest, &pool, table, nested, Some(owned)).await;
                }
            }
        }
    }
}

/// An owned table cascades from its owner row, or from its parent owned row through the parent
/// ordinal, and from each reference target. Only its own nested tables reference it.
async fn assert_owned_foreign_keys(
    manifest: &Manifest,
    pool: &SqlitePool,
    table: &TableSpec,
    owned: &OwnedTable,
    parent: Option<&OwnedTable>,
) {
    let cascade = |column: &str, target: &str, to: &str| {
        (
            column.to_string(),
            target.to_string(),
            to.to_string(),
            "CASCADE".to_string(),
        )
    };
    let mut expected = BTreeSet::new();
    match (parent, owned.order) {
        (Some(parent), OwnedOrder::Nested { parent_ordinal, .. }) => {
            let OwnedOrder::Ordinal(ordinal) = parent.order else {
                panic!("{}: the parent of a nested table is ordinal", owned.table);
            };
            expected.insert(cascade(
                owned.parent_column,
                parent.table,
                parent.parent_column,
            ));
            expected.insert(cascade(parent_ordinal, parent.table, ordinal));
        }
        (None, _) => {
            expected.insert(cascade(owned.parent_column, table.name, table.key_column));
        }
        (Some(_), _) => panic!("{}: a nested table orders by Nested", owned.table),
    }
    for reference in owned.references {
        let target = manifest.table(reference.table).unwrap();
        expected.insert(cascade(reference.column, target.name, target.key_column));
    }
    // A foreign key between rows of one owned table is replaced with them.
    let actual = foreign_keys(pool, owned.table)
        .await
        .into_iter()
        .filter(|(_, target, _, _)| target != owned.table)
        .collect::<BTreeSet<_>>();
    assert_eq!(actual, expected, "{} foreign keys", owned.table);

    for (other, kind) in schema_tables(pool).await {
        if kind != "table" || other == owned.table {
            continue;
        }
        let nested_here = owned.nested.iter().any(|nested| nested.table == other);
        let referenced = foreign_keys(pool, &other)
            .await
            .into_iter()
            .any(|(_, target, _, _)| target == owned.table);
        assert!(
            nested_here || !referenced,
            "{other} references owned table {}",
            owned.table
        );
    }
}

#[test]
fn installed_triggers_match_rendering() {
    block_on(async {
        for (manifest, pool) in cases().await {
            assert_triggers_rendered(manifest, &pool).await;
        }
    });
}

async fn assert_triggers_rendered(manifest: &Manifest, pool: &SqlitePool) {
    let pool = pool.clone();
    let installed: BTreeMap<String, String> = sqlx::query_as(
        "SELECT name, sql FROM sqlite_schema
             WHERE type = 'trigger' AND name LIKE 'sync\\_%' ESCAPE '\\'",
    )
    .fetch_all(&pool)
    .await
    .unwrap()
    .into_iter()
    .map(|(name, sql): (String, String)| (name, triggers::normalize(&sql)))
    .collect();
    let rendered = triggers::render(manifest);
    let expected = rendered
        .iter()
        .map(|trigger| (trigger.name.clone(), triggers::normalize(&trigger.sql)))
        .collect::<BTreeMap<_, _>>();
    if installed != expected {
        let sql = rendered
            .iter()
            .map(|trigger| format!("{};\n", trigger.sql))
            .collect::<Vec<_>>()
            .join("\n");
        panic!("installed sync triggers differ from the manifest; expected:\n\n{sql}");
    }
}

/// A token of SQL text outside string literals and comments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Token {
    Word(String),
    Symbol(char),
}

/// Splits SQL into lowercase words and symbols, dropping string literals and comments.
pub(super) fn tokenize(sql: &str) -> Vec<Token> {
    let chars = sql.chars().collect::<Vec<_>>();
    let mut tokens = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        let current = chars[index];
        let next = chars.get(index + 1).copied();
        match current {
            c if c.is_whitespace() => index += 1,
            '-' if next == Some('-') => {
                while index < chars.len() && chars[index] != '\n' {
                    index += 1;
                }
            }
            '/' if next == Some('*') => {
                index += 2;
                while index + 1 < chars.len() && !(chars[index] == '*' && chars[index + 1] == '/') {
                    index += 1;
                }
                index += 2;
            }
            '\'' | '"' | '`' | '[' => {
                let close = if current == '[' { ']' } else { current };
                let mut text = String::new();
                index += 1;
                while index < chars.len() {
                    if chars[index] == close {
                        if close != ']' && chars.get(index + 1) == Some(&close) {
                            text.push(close);
                            index += 2;
                            continue;
                        }
                        break;
                    }
                    text.push(chars[index]);
                    index += 1;
                }
                index += 1;
                if current != '\'' {
                    tokens.push(Token::Word(text.to_lowercase()));
                }
            }
            c if c.is_alphanumeric() || c == '_' => {
                let start = index;
                while index < chars.len() && (chars[index].is_alphanumeric() || chars[index] == '_')
                {
                    index += 1;
                }
                let word = chars[start..index].iter().collect::<String>();
                tokens.push(Token::Word(word.to_lowercase()));
            }
            c => {
                tokens.push(Token::Symbol(c));
                index += 1;
            }
        }
    }
    tokens
}

/// The tokens inside every `CHECK (...)` of a `CREATE TABLE` statement.
fn check_expressions(sql: &str) -> Vec<Vec<Token>> {
    let tokens = tokenize(sql);
    let mut checks = Vec::new();
    let mut index = 0;
    while index < tokens.len() {
        let opens_check = tokens[index] == Token::Word("check".to_string())
            && tokens.get(index + 1) == Some(&Token::Symbol('('));
        if !opens_check {
            index += 1;
            continue;
        }
        let open = index + 1;
        let mut depth = 0_usize;
        let mut close = tokens.len();
        for (position, token) in tokens.iter().enumerate().skip(open) {
            match token {
                Token::Symbol('(') => depth += 1,
                Token::Symbol(')') => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                close = position;
                break;
            }
        }
        checks.push(tokens[open + 1..close].to_vec());
        index = close;
    }
    checks
}

fn referenced_columns(expression: &[Token], columns: &BTreeSet<String>) -> BTreeSet<String> {
    expression
        .iter()
        .filter_map(|token| match token {
            Token::Word(word) if columns.contains(word) => Some(word.clone()),
            _ => None,
        })
        .collect()
}

/// Key columns of each non-primary unique index with their collations.
async fn unique_indexes(pool: &SqlitePool, table: &str) -> Vec<BTreeSet<(String, String)>> {
    let indexes: Vec<(String, String, i64)> = sqlx::query_as(
        "SELECT name, origin, partial FROM pragma_index_list(?) WHERE \"unique\" = 1",
    )
    .bind(table)
    .fetch_all(pool)
    .await
    .unwrap();
    let mut sets = Vec::new();
    for (name, origin, partial) in indexes {
        if origin == "pk" {
            continue;
        }
        assert_eq!(
            partial, 0,
            "{table}: partial unique index {name} has no resolution kind"
        );
        let columns: Vec<(Option<String>, String)> = sqlx::query_as(
            "SELECT name, coll FROM pragma_index_xinfo(?) WHERE key = 1 ORDER BY seqno",
        )
        .bind(&name)
        .fetch_all(pool)
        .await
        .unwrap();
        sets.push(
            columns
                .into_iter()
                .map(|(column, collation)| {
                    let column =
                        column.unwrap_or_else(|| panic!("{table}: expression index {name}"));
                    (column.to_lowercase(), collation.to_uppercase())
                })
                .collect(),
        );
    }
    sets
}

/// Declared unique column sets with the collation each column compares by.
fn declared_unique(table: &TableSpec) -> Vec<BTreeSet<(String, String)>> {
    table
        .resolutions
        .iter()
        .filter_map(|resolution| match resolution {
            Resolution::DuplicateRepair { columns, collation } => Some(
                columns
                    .iter()
                    .map(|column| {
                        let text = table
                            .groups
                            .iter()
                            .flat_map(|group| group.columns())
                            .find(|spec| spec.name == *column)
                            .is_some_and(|spec| spec.ty.is_text());
                        let collation = if text {
                            collation.sql_name()
                        } else {
                            Collation::Binary.sql_name()
                        };
                        (column.to_lowercase(), collation.to_string())
                    })
                    .collect(),
            ),
            Resolution::WithinGroup { .. } | Resolution::SpaceUnique { .. } => None,
        })
        .collect()
}

fn declared_checks(table: &TableSpec) -> Vec<BTreeSet<String>> {
    table
        .resolutions
        .iter()
        .filter_map(|resolution| match resolution {
            Resolution::WithinGroup { columns, .. } => {
                Some(columns.iter().map(|column| column.to_lowercase()).collect())
            }
            Resolution::DuplicateRepair { .. } | Resolution::SpaceUnique { .. } => None,
        })
        .collect()
}

#[test]
fn unique_and_multi_column_checks_have_resolutions() {
    block_on(async {
        for (manifest, pool) in cases().await {
            for table in manifest.tables {
                assert_resolutions(table, &pool).await;
                for owned in owned_tables(table) {
                    assert_owned_constraints(owned, &pool).await;
                }
            }
        }
    });
}

/// Every owned table of `table`, nested ones included.
fn owned_tables(table: &TableSpec) -> Vec<&'static OwnedTable> {
    let mut pending = table
        .groups
        .iter()
        .flat_map(|group| group.owned_tables())
        .collect::<Vec<_>>();
    let mut all = Vec::new();
    while let Some(owned) = pending.pop() {
        pending.extend(owned.nested);
        all.push(owned);
    }
    all
}

/// An owned table's unique indexes are its declared unique id columns, compared exactly, and
/// none of its checks spans several columns, because materialize writes a whole blob at once
/// and has no repair for owned rows.
async fn assert_owned_constraints(owned: &OwnedTable, pool: &SqlitePool) {
    let mut unique = unique_indexes(pool, owned.table).await;
    unique.sort();
    let mut declared = owned
        .unique
        .iter()
        .map(|column| {
            BTreeSet::from([(
                column.to_lowercase(),
                Collation::Binary.sql_name().to_string(),
            )])
        })
        .collect::<Vec<_>>();
    declared.sort();
    assert_eq!(unique, declared, "{} unique columns", owned.table);

    let sql: String =
        sqlx::query_scalar("SELECT sql FROM sqlite_schema WHERE type = 'table' AND name = ?")
            .bind(owned.table)
            .fetch_one(pool)
            .await
            .unwrap();
    let columns = table_columns(pool, owned.table)
        .await
        .into_iter()
        .map(|(name, _, _)| name.to_lowercase())
        .collect::<BTreeSet<_>>();
    let multi_column = check_expressions(&sql)
        .iter()
        .map(|expression| referenced_columns(expression, &columns))
        .filter(|referenced| referenced.len() > 1)
        .collect::<Vec<_>>();
    assert_eq!(
        multi_column,
        Vec::<BTreeSet<String>>::new(),
        "{} multi-column checks",
        owned.table
    );
}

/// The unique column set a derived key implies: the row key is a function of its non-empty key
/// inputs, so two rows with equal inputs are one row and never need duplicate repair. A
/// composite-key table derives its key from its primary key, which is unique already.
fn implied_unique(table: &TableSpec) -> Option<BTreeSet<(String, String)>> {
    let derived = table.derived_key?;
    (!derived.key_inputs.is_empty() && !table.has_composite_key()).then(|| {
        derived
            .key_inputs
            .iter()
            .map(|column| {
                (
                    column.to_lowercase(),
                    Collation::Binary.sql_name().to_string(),
                )
            })
            .collect()
    })
}

/// Columns of a unique index, each with its collation.
type UniqueSet = BTreeSet<(String, String)>;

/// The unique column sets and multi-column CHECKs key-derived columns imply: a column holding
/// a prefix followed by the row key collides only when the key does, and its CHECK reads the
/// column and the key.
fn key_derived_implications(table: &TableSpec) -> (Vec<UniqueSet>, Vec<BTreeSet<String>>) {
    table
        .key_derived_columns
        .iter()
        .map(|column| {
            let name = column.name.to_lowercase();
            (
                BTreeSet::from([(name.clone(), Collation::Binary.sql_name().to_string())]),
                BTreeSet::from([name, table.key_column.to_lowercase()]),
            )
        })
        .unzip()
}

/// Whether a unique set holds the row key of a table keyed by one column. The key is unique on
/// its own, so a set holding it collides only when the key does, and an index on it exists only
/// for foreign keys that target the set.
fn contains_key(table: &TableSpec, columns: &UniqueSet) -> bool {
    !table.has_composite_key()
        && columns.len() > 1
        && columns
            .iter()
            .any(|(column, _)| *column == table.key_column.to_lowercase())
}

/// The multi-column CHECK a tree implies: a parent that differs from the row's key. A row naming
/// itself is a cycle of length 1, which tree repair breaks before the row materializes.
fn tree_implication(table: &TableSpec) -> Option<BTreeSet<String>> {
    let tree = table.tree?;
    let [parent] = table.group(tree.parent_group)?.columns() else {
        return None;
    };
    Some(BTreeSet::from([
        parent.name.to_lowercase(),
        table.key_column.to_lowercase(),
    ]))
}

async fn assert_resolutions(table: &TableSpec, pool: &SqlitePool) {
    let pool = pool.clone();
    let implied = implied_unique(table);
    let (key_unique, key_checks) = key_derived_implications(table);
    let mut unique = unique_indexes(&pool, table.name)
        .await
        .into_iter()
        .filter(|columns| {
            implied.as_ref() != Some(columns)
                && !key_unique.contains(columns)
                && !contains_key(table, columns)
        })
        .collect::<Vec<_>>();
    unique.sort();
    let mut declared = declared_unique(table);
    // A sync_key is derived from the primary key, so it collides only when the key does.
    if table.has_composite_key() {
        declared.push(BTreeSet::from([(
            SYNC_KEY_COLUMN.to_string(),
            Collation::Binary.sql_name().to_string(),
        )]));
    }
    declared.sort();
    assert_eq!(unique, declared, "{} unique resolutions", table.name);

    let sql: String =
        sqlx::query_scalar("SELECT sql FROM sqlite_schema WHERE type = 'table' AND name = ?")
            .bind(table.name)
            .fetch_one(&pool)
            .await
            .unwrap();
    let columns = table_columns(&pool, table.name)
        .await
        .into_iter()
        .map(|(name, _, _)| name.to_lowercase())
        .collect::<BTreeSet<_>>();
    let mut multi_column = check_expressions(&sql)
        .iter()
        .map(|expression| referenced_columns(expression, &columns))
        .filter(|referenced| referenced.len() > 1)
        .collect::<Vec<_>>();
    // Every key-derived column is pinned to the key, so no local write can change it.
    for check in &key_checks {
        let position = multi_column.iter().position(|columns| columns == check);
        let position = position.unwrap_or_else(|| {
            panic!(
                "{}: key-derived column {check:?} needs a CHECK against the key",
                table.name
            )
        });
        multi_column.remove(position);
    }
    if let Some(implied) = tree_implication(table) {
        multi_column.retain(|columns| *columns != implied);
    }
    multi_column.sort();
    let mut declared = declared_checks(table);
    declared.sort();
    assert_eq!(multi_column, declared, "{} check resolutions", table.name);

    // A rule kept per space has a plain index over its columns, so lookups stay indexed while
    // the same value may stand in two spaces.
    for resolution in table.resolutions {
        let Resolution::SpaceUnique { columns, .. } = resolution else {
            continue;
        };
        let wanted: BTreeSet<String> = columns.iter().map(|column| column.to_lowercase()).collect();
        assert!(
            plain_indexes(&pool, table.name).await.contains(&wanted),
            "{}: per-space rule {columns:?} needs a plain index",
            table.name
        );
    }
}

/// Key column sets of the non-unique indexes of `table`.
async fn plain_indexes(pool: &SqlitePool, table: &str) -> Vec<BTreeSet<String>> {
    let names: Vec<String> =
        sqlx::query_scalar("SELECT name FROM pragma_index_list(?) WHERE \"unique\" = 0")
            .bind(table)
            .fetch_all(pool)
            .await
            .unwrap();
    let mut sets = Vec::new();
    for name in names {
        let columns: Vec<Option<String>> =
            sqlx::query_scalar("SELECT name FROM pragma_index_xinfo(?) WHERE key = 1")
                .bind(&name)
                .fetch_all(pool)
                .await
                .unwrap();
        sets.push(
            columns
                .into_iter()
                .flatten()
                .map(|column| column.to_lowercase())
                .collect(),
        );
    }
    sets
}

/// Every owned table codec round-trips through its schema: rows encoded, written by
/// materialize, read back by capture, and encoded again give the same bytes, so a replica never
/// seals a value that differs from the one it applied.
#[test]
fn owned_codecs_round_trip_through_the_schema() {
    block_on(async {
        for ((manifest, pool), engine) in cases()
            .await
            .into_iter()
            .zip([Engine::vault(), test_engine()])
        {
            for table in manifest.tables {
                for owned in table.groups.iter().flat_map(|group| group.owned_tables()) {
                    let required = required_columns(&pool, owned).await;
                    for rows in owned_samples(&engine, table, owned, &required) {
                        assert_owned_round_trip(&engine, &pool, table, owned, rows).await;
                    }
                }
            }
        }
    });
}

/// The row key `columns` of `table` that are required where the schema allows null, or the
/// other way around, each as `table.column`.
async fn row_key_mismatches(pool: &SqlitePool, table: &str, columns: &[ColumnSpec]) -> Vec<String> {
    let not_null: Vec<String> =
        sqlx::query_scalar("SELECT name FROM pragma_table_info(?) WHERE \"notnull\" = 1")
            .bind(table)
            .fetch_all(pool)
            .await
            .unwrap();
    columns
        .iter()
        .filter(|column| column.ty.is_row_key())
        .filter(|column| {
            let required = not_null.iter().any(|name| name == column.name);
            (column.ty == ColumnType::RowKey) != required
        })
        .map(|column| format!("{table}.{}", column.name))
        .collect()
}

/// The owned tables under `owned`, itself included.
fn owned_tree(owned: &'static OwnedTable) -> Vec<&'static OwnedTable> {
    let mut tree = vec![owned];
    let mut next = 0;
    while let Some(table) = tree.get(next).copied() {
        tree.extend(table.nested);
        next += 1;
    }
    tree
}

/// A required reference column that holds null would stop the domain write, so the manifest
/// states what the schema states.
#[test]
fn row_key_columns_match_their_not_null_constraint() {
    block_on(async {
        let (manifest, pool) = cases().await.into_iter().next().unwrap();
        let mut mismatches = Vec::new();
        for table in manifest.tables {
            for group in table.groups {
                mismatches.extend(row_key_mismatches(&pool, table.name, group.columns()).await);
                for root in group.owned_tables() {
                    for owned in owned_tree(root) {
                        mismatches
                            .extend(row_key_mismatches(&pool, owned.table, owned.columns).await);
                    }
                }
            }
        }
        assert!(
            mismatches.is_empty(),
            "a row key column is required exactly when the schema says NOT NULL: {mismatches:#?}"
        );
    });
}

/// `text` without SQL comments, with runs of white space as one space.
fn normalized_sql(text: &str) -> String {
    text.lines()
        .map(|line| line.split_once("--").map_or(line, |(code, _)| code))
        .collect::<Vec<_>>()
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The parts of `text` between `separator`s outside parentheses and strings. The `AND` of a
/// `BETWEEN` does not separate.
fn split_top_level<'a>(text: &'a str, separator: &str) -> Vec<&'a str> {
    let mut parts = Vec::new();
    let (mut start, mut depth, mut in_string, mut between) = (0, 0, false, false);
    for (index, character) in text.char_indices() {
        match character {
            '\'' => in_string = !in_string,
            '(' if !in_string => depth += 1,
            ')' if !in_string => depth -= 1,
            _ => {}
        }
        if in_string || depth > 0 {
            continue;
        }
        let rest = &text[index..];
        if rest.starts_with(" BETWEEN ") {
            between = true;
        } else if rest.starts_with(separator) {
            if between && separator == " AND " {
                between = false;
            } else {
                parts.push(text[start..index].trim());
                start = index + separator.len();
            }
        }
    }
    parts.push(text[start..].trim());
    parts
}

/// What follows an opening parenthesis in `text`, up to the parenthesis that closes it.
fn inside_parentheses(text: &str) -> &str {
    let (mut depth, mut in_string) = (1, false);
    for (index, character) in text.char_indices() {
        match character {
            '\'' => in_string = !in_string,
            '(' if !in_string => depth += 1,
            ')' if !in_string => {
                depth -= 1;
                if depth == 0 {
                    return &text[..index];
                }
            }
            _ => {}
        }
    }
    panic!("unbalanced SQL: {text}");
}

/// `atom` without the parentheses that enclose all of it.
fn without_outer_parentheses(mut atom: &str) -> &str {
    while let Some(rest) = atom.strip_prefix('(')
        && inside_parentheses(rest).len() + 1 == rest.len()
    {
        atom = inside_parentheses(rest).trim();
    }
    atom
}

/// The body of every `CHECK` in `definition`.
fn check_bodies(definition: &str) -> Vec<&str> {
    let mut bodies = Vec::new();
    let mut rest = definition;
    while let Some((_, after)) = rest.split_once("CHECK") {
        rest = after;
        if let Some(open) = after.trim_start().strip_prefix('(') {
            bodies.push(inside_parentheses(open));
        }
    }
    bodies
}

/// The identifiers of `sql`, outside its strings.
fn sql_words(sql: &str) -> BTreeSet<&str> {
    sql.split('\'')
        .step_by(2)
        .flat_map(|code| {
            code.split(|character: char| !character.is_alphanumeric() && character != '_')
        })
        .filter(|word| !word.is_empty())
        .collect()
}

/// `sql` with every identifier `from` outside its strings written as `to`.
fn renamed_identifier(sql: &str, from: &str, to: &str) -> String {
    let rename = |code: &str| {
        let mut renamed = String::new();
        let mut word = String::new();
        for character in code.chars().map(Some).chain([None]) {
            match character {
                Some(character) if character.is_alphanumeric() || character == '_' => {
                    word.push(character);
                }
                _ => {
                    renamed.push_str(if word == from { to } else { &word });
                    word.clear();
                    renamed.extend(character);
                }
            }
        }
        renamed
    };
    sql.split('\'')
        .enumerate()
        .map(|(index, part)| {
            if index % 2 == 0 {
                rename(part)
            } else {
                part.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("'")
}

/// The name and expression of a generated column `definition`.
fn generated_column(definition: &str) -> Option<(&str, &str)> {
    let (head, after) = definition.split_once(" AS (")?;
    let name = head.split_whitespace().next()?.trim_matches('"');
    (!name.eq_ignore_ascii_case("CHECK") && !name.eq_ignore_ascii_case("CONSTRAINT"))
        .then(|| (name, inside_parentheses(after)))
}

/// What the manifest of one table says about the CHECK terms that read its row key with another
/// column. These are the only cross-column key terms the schema may hold, because the engine
/// never writes a row they refuse.
#[derive(Debug, Clone, Copy, Default)]
struct KnownKeyTerms {
    /// Columns that hold a prefix followed by the row key. Materialize writes them from the key,
    /// so their pinning term `column = 'prefix' || key` never refuses. A column with no prefix
    /// equals the key, so its other terms read as terms on the key; any other term on a prefixed
    /// column is unknown.
    key_derived: &'static [KeyDerivedColumn],
    /// The parent column of a tree table. Tree repair detaches a row that names itself as its
    /// parent, so `parent IS NULL OR parent <> key` never refuses.
    tree_parent: Option<&'static str>,
}

impl KnownKeyTerms {
    /// The known cross-column key terms of `table`.
    fn of(table: &TableSpec) -> Self {
        let tree_parent = table
            .tree
            .and_then(|tree| table.group(tree.parent_group))
            .and_then(|group| match group.columns() {
                [column] => Some(column.name),
                _ => None,
            });
        Self {
            key_derived: table.key_derived_columns,
            tree_parent,
        }
    }

    /// Whether `term` is a cross-column term on `key` the manifest makes safe.
    fn admits(&self, term: &str, key: &str) -> bool {
        let pins = self.key_derived.iter().any(|column| {
            let name = column.name;
            let pin = if column.prefix.is_empty() {
                format!("{name} = {key}")
            } else {
                format!("{name} = '{}' || {key}", column.prefix.replace('\'', "''"))
            };
            term == pin
        });
        let no_self_parent = self
            .tree_parent
            .is_some_and(|parent| term == format!("{parent} IS NULL OR {parent} <> {key}"));
        pins || no_self_parent
    }

    /// Columns equal to the key.
    fn aliases(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.key_derived
            .iter()
            .filter(|column| column.prefix.is_empty())
            .map(|column| column.name)
    }
}

/// What the CHECK constraints of a table say about its row key.
#[derive(Debug, Default, PartialEq, Eq)]
struct KeyChecks {
    /// Terms that read only the key, written over the key column.
    terms: Vec<String>,
    /// Terms or columns that read the key in a way no known shape or entry covers.
    unknown: Vec<String>,
}

/// The CHECK terms of a `CREATE TABLE` that reach its row key `key`. A term reaches the key when
/// it reads the key, a key-derived column, or a column generated from any of them. A term that
/// reads the key or a column equal to it and no other column is known in a shape
/// [`check_term_probes`] states; a term reading other columns is known only when `known` admits
/// it. Every other term reaching the key is unknown.
fn key_checks(create: &str, key: &str, columns: &[String], known: KnownKeyTerms) -> KeyChecks {
    let create = normalized_sql(create);
    let (_, after) = create.split_once('(').unwrap();
    let definitions = split_top_level(inside_parentheses(after), ",");
    let reads_key = |words: &BTreeSet<&str>| {
        words.contains(key)
            || known
                .key_derived
                .iter()
                .any(|column| words.contains(column.name))
    };
    let generated = definitions
        .iter()
        .filter_map(|definition| generated_column(definition))
        .filter(|(_, expression)| reads_key(&sql_words(expression)))
        .map(|(name, _)| name)
        .collect::<BTreeSet<_>>();
    let mut checks = KeyChecks::default();
    for definition in definitions {
        for body in check_bodies(definition) {
            for term in split_top_level(body, " AND ") {
                let term = without_outer_parentheses(term);
                let words = sql_words(term);
                let reaches_key =
                    reads_key(&words) || generated.iter().any(|name| words.contains(name));
                if !reaches_key || known.admits(term, key) {
                    continue;
                }
                let reads_other = columns.iter().any(|column| {
                    column != key
                        && !known.aliases().any(|alias| alias == column)
                        && words.contains(column.as_str())
                });
                let on_key = known.aliases().fold(term.to_owned(), |term, alias| {
                    renamed_identifier(&term, alias, key)
                });
                if reads_other || check_term_probes(&on_key, key).is_none() {
                    checks.unknown.push(term.to_owned());
                } else {
                    checks.terms.push(on_key);
                }
            }
        }
    }
    checks
}

/// A CHECK that reads the row key with another column, or reads a column derived from the key,
/// can refuse keys that no row key rule states, so it fails conformance unless the manifest
/// makes it safe.
#[test]
fn key_checks_refuse_unreviewed_terms_that_reach_the_key() {
    let columns = ["id", "other", "sync_key", "slug"].map(str::to_owned);
    let mixed = "CREATE TABLE t (id TEXT PRIMARY KEY CHECK (id = 'x-' || other), other TEXT)";
    assert_eq!(
        key_checks(mixed, "id", &columns, KnownKeyTerms::default()).unknown,
        ["id = 'x-' || other"],
        "a term mixing the key with another column is unknown"
    );

    let pinned = "CREATE TABLE t (id TEXT PRIMARY KEY, \
                  other TEXT NOT NULL CHECK (other = 'x-' || id AND length(other) <= 8))";
    let prefixed = KnownKeyTerms {
        key_derived: &[KeyDerivedColumn {
            name: "other",
            prefix: "x-",
        }],
        ..KnownKeyTerms::default()
    };
    assert_eq!(
        key_checks(pinned, "id", &columns, prefixed).unknown,
        ["length(other) <= 8"],
        "a key-derived column's pin passes, and another term on it is unknown"
    );

    let tree = "CREATE TABLE t (id TEXT PRIMARY KEY, \
                other TEXT CHECK (other IS NULL OR other <> id))";
    assert_eq!(
        key_checks(tree, "id", &columns, KnownKeyTerms::default()).unknown,
        ["other IS NULL OR other <> id"],
        "a self-parent term on a column that is not the tree parent is unknown"
    );
    let parent = KnownKeyTerms {
        tree_parent: Some("other"),
        ..KnownKeyTerms::default()
    };
    assert_eq!(
        key_checks(tree, "id", &columns, parent),
        KeyChecks::default(),
        "tree repair keeps a row from naming itself as its parent"
    );

    let aliased = "CREATE TABLE t (id TEXT PRIMARY KEY, \
                   sync_key TEXT NOT NULL CHECK (sync_key = id AND length(sync_key) <= 64))";
    assert_eq!(
        key_checks(aliased, "id", &columns, KnownKeyTerms::default()).unknown,
        ["sync_key = id"],
        "an undeclared alias of the key is unknown"
    );
    let alias = KnownKeyTerms {
        key_derived: &[KeyDerivedColumn {
            name: "sync_key",
            prefix: "",
        }],
        ..KnownKeyTerms::default()
    };
    assert_eq!(
        key_checks(aliased, "id", &columns, alias),
        KeyChecks {
            terms: vec!["length(id) <= 64".to_owned()],
            unknown: Vec::new(),
        },
        "a term on an alias of the key reads as a term on the key"
    );

    let generated = "CREATE TABLE t (id TEXT PRIMARY KEY, \
                     slug TEXT GENERATED ALWAYS AS (lower(id)) STORED CHECK (length(slug) <= 8))";
    assert_eq!(
        key_checks(generated, "id", &columns, KnownKeyTerms::default()).unknown,
        ["length(slug) <= 8"],
        "a CHECK on a column generated from the key is unknown"
    );
}

/// Keys on both sides of a limit of `chars` characters, in one-byte and two-byte characters.
fn keys_around(chars: usize) -> Vec<String> {
    (chars.saturating_sub(1)..=chars + 1)
        .flat_map(|count| ["a".repeat(count), "é".repeat(count)])
        .collect()
}

/// Keys that tell a CHECK term from its neighbors, or `None` for a term of an unknown shape.
fn check_term_probes(term: &str, key: &str) -> Option<Vec<String>> {
    if term == format!("trim({key}) <> ''") || term == format!("{key} <> ''") {
        return Some(Vec::new());
    }
    if let Some(literal) = term.strip_prefix(&format!("{key} = '")) {
        return Some(vec![literal.strip_suffix('\'')?.to_owned()]);
    }
    if let Some(list) = term.strip_prefix(&format!("{key} NOT IN (")) {
        let list = list.strip_suffix(')')?;
        return split_top_level(list, ",")
            .into_iter()
            .map(|literal| {
                let quoted = literal.strip_prefix('\'')?.strip_suffix('\'')?;
                Some(quoted.to_owned())
            })
            .collect();
    }
    let characters = format!("length({key})");
    let bytes = format!("length(CAST({key} AS BLOB))");
    let bound = term
        .strip_prefix(&characters)
        .or_else(|| term.strip_prefix(&bytes))?;
    let limit = [" = ", " <= ", " BETWEEN 1 AND "]
        .into_iter()
        .find_map(|comparison| bound.strip_prefix(comparison))?;
    Some(keys_around(limit.parse().ok()?))
}

/// Keys on which `rule` differs from a schema that lacks it.
fn key_rule_probes(rule: RowKeyRule) -> Vec<String> {
    match rule {
        RowKeyRule::Any => Vec::new(),
        RowKeyRule::Fixed(key) => vec![key.to_owned()],
        RowKeyRule::ExactChars(chars) | RowKeyRule::MaxChars(chars) => keys_around(chars),
        RowKeyRule::ThemeSlug => {
            let mut keys = keys_around(MAX_THEME_ID_CHARS);
            keys.extend(
                BUILT_IN_THEMES
                    .into_iter()
                    .chain([
                        "0f8fad5b-d9cb-469f-a165-70867728950e",
                        "a-",
                        "-a",
                        "A",
                        "a_b",
                        "a b",
                        "a\n",
                        "é",
                        "a:b",
                    ])
                    .map(str::to_owned),
            );
            keys
        }
    }
}

/// Whether the insert guard clause of `rule` admits `value`, for a rule that has one.
async fn insert_clause_admits(pool: &SqlitePool, rule: RowKeyRule, value: &str) -> Option<bool> {
    let clause = rule.insert_sql("?1")?;
    let admits: Option<i64> =
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT ({clause}) IS 1")))
            .bind(value)
            .fetch_one(pool)
            .await
            .unwrap_or_else(|error| panic!("{clause}: {error}"));
    Some(admits == Some(1))
}

/// Whether the CHECK `terms` on the column `key` admit `value`. A null term passes, as it does
/// in a CHECK.
async fn check_terms_admit(pool: &SqlitePool, terms: &[String], key: &str, value: &str) -> bool {
    let predicate = terms
        .iter()
        .map(|term| format!("coalesce(({term}), 1) <> 0"))
        .chain(std::iter::once("1".to_owned()))
        .collect::<Vec<_>>()
        .join(" AND ");
    let sql = format!("SELECT {predicate} FROM (SELECT ? AS \"{key}\")");
    let admits: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(value)
        .fetch_one(pool)
        .await
        .unwrap_or_else(|error| panic!("{terms:?}: {error}"));
    admits != 0
}

/// A key the domain table refuses could never apply on any replica, so every table states what
/// its key CHECK accepts. Every CHECK term that reaches the key must be recognized (see
/// [`key_checks`]), then the rule and the schema must agree on every valid row key around their
/// limits. A rule with an insert guard clause declares itself stricter than the CHECK, so every
/// key it admits must pass the CHECK, and the clause must agree with the rule both ways. Aborting
/// triggers that read the key are covered by `every_applier_visible_trigger_is_classified`.
#[test]
fn row_key_rules_match_the_key_checks() {
    block_on(async {
        let mut problems = Vec::new();
        for (manifest, pool) in cases().await {
            for table in manifest.tables {
                let create: String = sqlx::query_scalar(
                    "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = ?",
                )
                .bind(table.name)
                .fetch_one(&pool)
                .await
                .unwrap();
                let columns: Vec<String> =
                    sqlx::query_scalar("SELECT name FROM pragma_table_info(?)")
                        .bind(table.name)
                        .fetch_all(&pool)
                        .await
                        .unwrap();
                let key = table.key_column;
                let KeyChecks { terms, unknown } =
                    key_checks(&create, key, &columns, KnownKeyTerms::of(table));
                for term in unknown {
                    problems.push(format!("{}: unknown key CHECK {term}", table.name));
                }
                let mut probes = key_rule_probes(table.key_rule);
                probes.extend(["x", "other"].map(str::to_owned));
                for term in &terms {
                    probes.extend(check_term_probes(term, key).unwrap_or_default());
                }
                probes.retain(|probe| RowKey::new(probe.as_str()).is_ok());
                probes.sort();
                probes.dedup();
                for probe in probes {
                    let schema = check_terms_admit(&pool, &terms, key, &probe).await;
                    let rule = table.key_rule.admits(&probe);
                    let clause = insert_clause_admits(&pool, table.key_rule, &probe).await;
                    let agrees = match clause {
                        Some(clause) => clause == rule && (schema || !rule),
                        None => schema == rule,
                    };
                    if !agrees {
                        problems.push(format!(
                            "{}: {probe:?}: the rule admits {rule}, the CHECK {schema}, \
                             the insert clause {clause:?}",
                            table.name
                        ));
                    }
                }
            }
        }
        assert!(
            problems.is_empty(),
            "a row key rule differs from its key CHECK: {problems:#?}"
        );
    });
}

/// `(table, column)` of every `NOT NULL` column of an owned table and its nested tables.
type RequiredColumns = BTreeSet<(&'static str, String)>;

/// The `NOT NULL` columns of `owned` and its nested tables, which samples never leave null:
/// the adapter refuses a null there before it reaches the schema.
async fn required_columns(pool: &SqlitePool, owned: &OwnedTable) -> RequiredColumns {
    let mut required = RequiredColumns::new();
    let mut pending = vec![owned];
    while let Some(table) = pending.pop() {
        let columns: Vec<String> =
            sqlx::query_scalar("SELECT name FROM pragma_table_info(?) WHERE \"notnull\" = 1")
                .bind(table.table)
                .fetch_all(pool)
                .await
                .unwrap();
        required.extend(columns.into_iter().map(|column| (table.table, column)));
        pending.extend(table.nested);
    }
    required
}

/// Row lists that reach an owned table's bounds: generated for the generic codec, from the
/// domain adapter for a custom one.
fn owned_samples(
    engine: &Engine,
    table: &TableSpec,
    owned: &OwnedTable,
    required: &RequiredColumns,
) -> Vec<Vec<OwnedRow>> {
    match owned.codec {
        OwnedCodec::Generic => {
            let generate = |max_text_chars: usize| -> Vec<Vec<OwnedRow>> {
                let mut next = 0;
                [0, 1, owned.max_rows]
                    .into_iter()
                    .map(|count| generated_rows(owned, count, &mut next, required, max_text_chars))
                    .collect()
            };
            if owned.bound == OwnedBound::Static {
                return generate(usize::MAX);
            }
            // A domain-bounded table reaches its row limits with the longest texts whose
            // encoding still fits one blob field, as the domain's write validation keeps it.
            let mut max_text_chars = MAX_TEXT_FIELD_BYTES;
            loop {
                let samples = generate(max_text_chars);
                let fits = samples.iter().all(|rows| {
                    encode(owned, rows).is_ok_and(|bytes| bytes.len() <= MAX_BLOB_FIELD_BYTES)
                });
                if fits {
                    return samples;
                }
                assert!(max_text_chars > 1, "{}: no sample fits", owned.table);
                max_text_chars /= 2;
            }
        }
        OwnedCodec::Custom => {
            let adapter = engine
                .adapter(table)
                .expect("a custom codec has an adapter");
            let samples = adapter.owned_samples(table.id, owned.table);
            assert!(!samples.is_empty(), "{}: no codec samples", owned.table);
            samples
                .into_iter()
                .map(|rows| rows.into_iter().map(OwnedRow::flat).collect())
                .collect()
        }
    }
}

/// `count` rows with fields at their column bounds, texts at most `max_text_chars` long, unique
/// values numbered from `next`, and nested tables filled the same way.
fn generated_rows(
    owned: &OwnedTable,
    count: usize,
    next: &mut usize,
    required: &RequiredColumns,
    max_text_chars: usize,
) -> Vec<OwnedRow> {
    (0..count)
        .map(|position| {
            let serial = *next;
            *next += 1;
            let fields = owned
                .columns
                .iter()
                .map(|column| {
                    let unique = owned.unique.contains(&column.name);
                    let nullable = !required.contains(&(owned.table, column.name.to_string()));
                    generated_field(column.ty, serial, unique, nullable, max_text_chars)
                })
                .collect();
            let nested = owned
                .nested
                .iter()
                .map(|nested| {
                    generated_rows(
                        nested,
                        (position % 2) * nested.max_rows,
                        next,
                        required,
                        max_text_chars,
                    )
                })
                .collect();
            OwnedRow { fields, nested }
        })
        .collect()
}

/// A field of `ty` at its upper bound for even serials and its lower bound for odd ones,
/// starting with the serial when it must be unique, and null at the lower bound only when
/// `nullable`.
fn generated_field(
    ty: ColumnType,
    serial: usize,
    unique: bool,
    nullable: bool,
    max_text_chars: usize,
) -> Field {
    let low = serial % 2 == 1 && !unique;
    let text = |min_chars: usize, max_chars: usize, fill: char| {
        let prefix = if unique {
            serial.to_string()
        } else {
            String::new()
        };
        let length = if low {
            min_chars
        } else {
            max_chars.min(max_text_chars)
        };
        let fill_chars = length.saturating_sub(prefix.chars().count());
        Field::Text(format!("{prefix}{}", fill.to_string().repeat(fill_chars)))
    };
    match ty {
        ColumnType::Text { max_chars } => text(0, max_chars, 'é'),
        ColumnType::OptionalText { .. } if low && nullable => Field::Null,
        ColumnType::OptionalText { max_chars } => text(0, max_chars, 'é'),
        ColumnType::TrimmedText {
            min_chars,
            max_chars,
        } => text(min_chars.max(1), max_chars, 'w'),
        ColumnType::Integer { min, max } => Field::Integer(if low { min } else { max }),
        ColumnType::OptionalInteger { .. } if low && nullable && serial % 4 == 1 => Field::Null,
        ColumnType::OptionalInteger { min, max } => Field::Integer(if low { min } else { max }),
        ColumnType::Flag => Field::Integer(i64::from(!low)),
        ColumnType::Timestamp => Field::Text("9".repeat(MAX_TIMESTAMP_BYTES)),
        ColumnType::OptionalTimestamp if low && nullable => Field::Null,
        ColumnType::OptionalTimestamp => Field::Text("9".repeat(MAX_TIMESTAMP_BYTES)),
        ColumnType::OrderKey => Field::Text(
            OrderKey::rank(u32::try_from(serial).unwrap())
                .unwrap()
                .into_string(),
        ),
        ColumnType::OptionalRowKey if low && nullable => Field::Null,
        ColumnType::OptionalRowKey | ColumnType::RowKey => Field::Text(format!("key-{serial}")),
    }
}

/// Writes `rows` under a placeholder owner inside a rolled back transaction whose foreign keys
/// are deferred, reads them back, and compares the encodings.
async fn assert_owned_round_trip(
    engine: &Engine,
    pool: &SqlitePool,
    table: &TableSpec,
    owned: &OwnedTable,
    rows: Vec<OwnedRow>,
) {
    const OWNER: &str = "round-trip-owner";
    let encoded = encode_table(engine, table, owned, rows.clone())
        .unwrap_or_else(|error| panic!("{}: sample refused: {error}", owned.table));
    assert_eq!(
        decode_table(engine, table, owned, &encoded).unwrap(),
        rows,
        "{} decode",
        owned.table
    );
    let mut transaction = pool.begin().await.unwrap();
    sqlx::raw_sql(
        "PRAGMA defer_foreign_keys = ON;
         UPDATE sync_apply_state SET applying = 1;",
    )
    .execute(&mut *transaction)
    .await
    .unwrap();
    replace_owned(&mut transaction, owned, OWNER, &rows)
        .await
        .unwrap_or_else(|error| panic!("{}: schema refused a sample: {error}", owned.table));
    let read = read_owned(&mut transaction, owned, OWNER)
        .await
        .unwrap()
        .unwrap_or_else(|| panic!("{}: rows did not read back", owned.table));
    transaction.rollback().await.unwrap();
    assert_eq!(
        encode_table(engine, table, owned, read).unwrap(),
        encoded,
        "{} round trip",
        owned.table
    );
}

#[test]
fn a_unique_set_of_derived_key_inputs_needs_no_repair() {
    const KEYED_BY_INPUTS: TableSpec = TableSpec {
        name: "fixture_keyed_pairs",
        key_column: "id",
        derived_key: Some(DerivedKey {
            exists_group: membership_group::EXISTS,
            prefix: Some(MEMBERSHIP_KEY_PREFIX),
            key_inputs: &["item_id", "end_id"],
        }),
        ..MEMBERSHIPS
    };
    const ONE_INPUT: TableSpec = TableSpec {
        derived_key: Some(DerivedKey {
            exists_group: membership_group::EXISTS,
            prefix: Some(MEMBERSHIP_KEY_PREFIX),
            key_inputs: &["item_id"],
        }),
        ..KEYED_BY_INPUTS
    };
    block_on(async {
        let pool = fixture_pool().await;
        sqlx::raw_sql(
            "CREATE TABLE fixture_keyed_pairs (
                 id TEXT PRIMARY KEY,
                 item_id TEXT NOT NULL,
                 end_id TEXT NOT NULL,
                 created_at TEXT NOT NULL,
                 role TEXT NOT NULL CHECK (length(role) <= 20),
                 UNIQUE (item_id, end_id)
             )",
        )
        .execute(&pool)
        .await
        .unwrap();
        assert_resolutions(&KEYED_BY_INPUTS, &pool).await;

        let unique = unique_indexes(&pool, KEYED_BY_INPUTS.name).await;
        assert_eq!(unique.first(), implied_unique(&KEYED_BY_INPUTS).as_ref());
        // A unique set that differs from the key inputs still needs a resolution.
        assert_ne!(unique.first(), implied_unique(&ONE_INPUT).as_ref());
        assert_eq!(implied_unique(&MEMBERSHIPS), None);
    });
}

#[test]
fn a_row_keyed_by_its_parent_cascades_and_unique_sets_holding_the_key_need_no_repair() {
    const ITEM_NOTES: TableSpec = TableSpec {
        id: TableId(FIXTURE_TABLE_IDS + 15),
        name: "fixture_item_notes",
        key_column: "item_id",
        groups: &[GroupSpec {
            id: group_id(0),
            name: "note",
            kind: MergeKind::Register,
            storage: GroupStorage::Columns(&[ColumnSpec {
                name: "note",
                ty: ColumnType::Text { max_chars: 40 },
            }]),
            references: &[],
            surfaced: false,
            recoverable: false,
            bumps_revision: false,
        }],
        local_columns: &[],
        triggers: &[],
        key_parent: Some(ITEMS_TABLE),
        ..ITEMS
    };
    const PARENT_FIRST: DomainManifest = DomainManifest {
        tables: &[ITEMS, ITEM_NOTES],
        ..FIXTURE_DOMAIN
    };
    const CHILD_FIRST: DomainManifest = DomainManifest {
        tables: &[ITEM_NOTES, ITEMS],
        ..FIXTURE_DOMAIN
    };
    block_on(async {
        let pool = fixture_pool().await;
        sqlx::raw_sql(
            "CREATE TABLE fixture_item_notes (
                 item_id TEXT PRIMARY KEY REFERENCES fixture_items(id) ON DELETE CASCADE,
                 note TEXT NOT NULL CHECK (length(note) <= 40),
                 UNIQUE (item_id, note)
             )",
        )
        .execute(&pool)
        .await
        .unwrap();
        let parent_first = leaked(&[&PARENT_FIRST]);
        parent_first.validate().unwrap();
        assert_foreign_keys(parent_first, &pool).await;
        assert_resolutions(&ITEM_NOTES, &pool).await;
        // The parent must materialize first.
        assert!(validation_error(&[&CHILD_FIRST]).contains("fixture_item_notes"));

        let binary = || Collation::Binary.sql_name().to_string();
        let with_key = BTreeSet::from([
            ("item_id".to_string(), binary()),
            ("note".to_string(), binary()),
        ]);
        assert!(contains_key(&ITEM_NOTES, &with_key));
        // A unique set without the key can collide between distinct rows.
        assert!(!contains_key(
            &ITEM_NOTES,
            &BTreeSet::from([("note".to_string(), binary())])
        ));
        assert!(!contains_key(&MEMBERSHIPS, &with_key));
    });
}

#[test]
fn check_scanner_ignores_strings_and_comments() {
    let sql = "CREATE TABLE t (a TEXT CHECK (a <> 'b AND c'), -- CHECK (b = c)\n\
               b INTEGER, \"c d\" TEXT, CHECK (b > 0 OR [c d] IS NULL) /* CHECK (a) */)";
    let columns = ["a", "b", "c d"].map(String::from).into_iter().collect();
    let referenced = check_expressions(sql)
        .iter()
        .map(|expression| referenced_columns(expression, &columns))
        .collect::<Vec<_>>();
    assert_eq!(
        referenced,
        [
            BTreeSet::from(["a".to_string()]),
            BTreeSet::from(["b".to_string(), "c d".to_string()]),
        ]
    );
}

fn assert_well_formed(manifest: &Manifest) {
    let mut table_ids = BTreeSet::new();
    for table in manifest.tables {
        assert_ne!(table.id.0, 0, "{}: table id 0 is reserved", table.name);
        assert!(
            table_ids.insert(table.id),
            "{}: duplicate table id",
            table.name
        );
        assert!(!table.groups.is_empty(), "{}: no groups", table.name);

        let mut previous = None;
        for group in table.groups {
            assert!(
                previous.is_none_or(|id| id < group.id),
                "{}: groups out of id order",
                table.name
            );
            previous = Some(group.id);
            match group.storage {
                GroupStorage::Columns(columns) => {
                    assert!(
                        !columns.is_empty() || table.is_exists_group(group.id),
                        "{}.{}: no columns",
                        table.name,
                        group.name
                    );
                }
                GroupStorage::Owned { tables, .. } => {
                    assert!(
                        table.adapter.is_some()
                            || tables
                                .iter()
                                .all(|owned| owned.codec == OwnedCodec::Generic),
                        "{}: a custom owned codec needs an adapter",
                        table.name
                    );
                }
            }
            match group.kind {
                MergeKind::Immutable => {
                    assert!(
                        !group.surfaced && !group.bumps_revision,
                        "{}.{}: immutable groups never change",
                        table.name,
                        group.name
                    );
                }
                MergeKind::Coupled => {
                    assert!(
                        table.adapter.is_some(),
                        "{}: coupled groups need an adapter",
                        table.name
                    );
                }
                MergeKind::Reference { .. }
                | MergeKind::Register
                | MergeKind::Max
                | MergeKind::Position => {}
            }
        }

        if let Some(revision) = table.revision_column {
            assert!(
                table.local_column(revision).is_some(),
                "{}: revision is local",
                table.name
            );
            assert!(table.groups.iter().any(|group| group.bumps_revision));
        } else {
            assert!(table.groups.iter().all(|group| !group.bumps_revision));
        }
        for resolution in table.resolutions {
            match resolution {
                Resolution::DuplicateRepair { columns, .. } => {
                    assert!(table.redirects, "{}: repairs redirect", table.name);
                    // Materialization moves colliding values aside through temporary text.
                    assert!(
                        table
                            .groups
                            .iter()
                            .flat_map(|group| group.columns())
                            .any(|spec| {
                                columns.contains(&spec.name) && spec.ty.placeholder(0).is_some()
                            }),
                        "{}: a repair rule needs a text column",
                        table.name
                    );
                    for column in *columns {
                        assert!(
                            table
                                .groups
                                .iter()
                                .flat_map(|group| group.columns())
                                .any(|spec| spec.name == *column),
                            "{}: repair column {column} is not replicated",
                            table.name
                        );
                    }
                }
                Resolution::SpaceUnique { columns, .. } => {
                    assert!(table.redirects, "{}: repairs redirect", table.name);
                    for column in *columns {
                        assert!(
                            table
                                .groups
                                .iter()
                                .flat_map(|group| group.columns())
                                .any(|spec| spec.name == *column),
                            "{}: repair column {column} is not replicated",
                            table.name
                        );
                    }
                }
                Resolution::WithinGroup { columns, group } => {
                    let group = table.group(*group).unwrap();
                    for column in *columns {
                        assert!(
                            group.columns().iter().any(|spec| spec.name == *column),
                            "{}: {column} is outside group {}",
                            table.name,
                            group.name
                        );
                    }
                }
            }
        }
    }
    for table in SYNC_TABLES {
        assert!(manifest.engine.contains(table), "engine table {table}");
    }
    manifest.validate().unwrap();
}

#[test]
fn manifests_are_well_formed() {
    block_on(async {
        for (manifest, _) in cases().await {
            assert_well_formed(manifest);
        }
    });
    assert_eq!(
        VAULT_MANIFEST
            .tables
            .iter()
            .map(|table| table.full_mask().0)
            .collect::<Vec<_>>(),
        [
            63, 2047, 15, 1, 7, 127, 31, 7, 3, 7, 8191, 7, 127, 31, 127, 15, 127, 1791, 15, 31, 31,
            63, 255, 3, 251, 262101, 31, 7, 31, 127, 127, 31, 8191, 31, 15, 7, 31, 15, 15, 1, 15,
            15, 31, 7, 63, 7, 31, 31, 15, 63, 536870911, 262143, 3, 15, 63, 15, 7, 7, 1, 63, 3, 7,
            31, 31, 31, 7, 15, 1, 3, 31, 15, 15, 1023, 127, 255, 255, 31, 7, 31, 127, 7, 7, 63, 31,
            15, 15, 31, 7, 7, 3, 15, 7, 1, 7, 15, 31, 31, 63, 7, 7, 127, 31, 3, 31, 15, 3, 1, 1, 1,
            1, 1, 1, 1, 1, 7, 15, 15, 15, 63, 63, 127, 1, 15, 15, 7, 3, 7, 7, 7, 7
        ]
    );
}

#[test]
fn vault_domains_reserve_ids_below_the_fixture_range() {
    assert_eq!(VAULT_MANIFEST.domains, VAULT_DOMAINS);
    for domain in VAULT_DOMAINS {
        assert!(
            domain.table_ids.last < FIXTURE_TABLE_IDS,
            "{}: table ids from {FIXTURE_TABLE_IDS} are reserved for test fixtures",
            domain.name
        );
    }
}

fn leaked(domains: &'static [&'static DomainManifest]) -> &'static Manifest {
    Box::leak(Box::new(Manifest::from_domains(1, domains)))
}

fn validation_error(domains: &'static [&'static DomainManifest]) -> String {
    leaked(domains)
        .validate()
        .expect_err("the manifest should be refused")
}

#[test]
fn validation_refuses_overlapping_ranges_misplaced_ids_and_bad_literals() {
    const OVERLAPPING: DomainManifest = DomainManifest {
        name: "overlapping",
        table_ids: TableIdRange {
            first: 10,
            last: 20,
        },
        tables: &[],
        derived: &[],
        local: &[],
        engine: &[],
        assets: &[],
    };
    const MISPLACED: DomainManifest = DomainManifest {
        table_ids: TableIdRange {
            first: 100,
            last: 115,
        },
        ..quick_notes::DOMAIN
    };
    const EMPTY_RANGE: DomainManifest = DomainManifest {
        name: "empty_range",
        table_ids: TableIdRange {
            first: 200,
            last: 199,
        },
        ..OVERLAPPING
    };
    const BAD_NOTES: TableSpec = TableSpec {
        local_columns: &[LocalColumn {
            name: "revision",
            materialize: "revision + 1",
        }],
        ..quick_notes::NOTES
    };
    const BAD_LITERAL: DomainManifest = DomainManifest {
        tables: &[quick_notes::TAGS, BAD_NOTES],
        ..quick_notes::DOMAIN
    };

    let overlap = validation_error(&[&quick_notes::DOMAIN, &OVERLAPPING]);
    assert!(overlap.contains("ranges overlap"), "{overlap}");
    let twice = validation_error(&[&quick_notes::DOMAIN, &quick_notes::DOMAIN]);
    assert!(twice.contains("domain named twice"), "{twice}");
    assert!(twice.contains("duplicate table id"), "{twice}");
    let misplaced = validation_error(&[&MISPLACED]);
    assert!(
        misplaced.contains("outside the quick_notes range"),
        "{misplaced}"
    );
    let empty = validation_error(&[&EMPTY_RANGE]);
    assert!(empty.contains("invalid table id range"), "{empty}");
    let literal = validation_error(&[&BAD_LITERAL]);
    assert!(literal.contains("not a SQL literal"), "{literal}");
}

#[test]
fn validation_refuses_an_owner_column_that_can_change() {
    const MUTABLE_OWNER: TableSpec = TableSpec {
        owner: Some(crate::manifest::RowOwner::KeyTag {
            prefix: "tag:",
            device_column: "missing",
        }),
        ..quick_notes::TAGS
    };
    const BAD_OWNER: DomainManifest = DomainManifest {
        tables: &[MUTABLE_OWNER],
        ..quick_notes::DOMAIN
    };
    let problems = validation_error(&[&BAD_OWNER]);
    assert!(
        problems.contains("owner column missing is neither the key nor an immutable column"),
        "{problems}"
    );
}

#[test]
fn validation_refuses_key_derived_columns_naming_the_key_or_on_composite_keys() {
    const KEY_NAMED: TableSpec = TableSpec {
        key_derived_columns: &[KeyDerivedColumn {
            name: "id",
            prefix: "tag-",
        }],
        ..quick_notes::TAGS
    };
    const COMPOSITE: TableSpec = TableSpec {
        key_column: SYNC_KEY_COLUMN,
        key_derived_columns: &[KeyDerivedColumn {
            name: "handle",
            prefix: "note-",
        }],
        ..quick_notes::NOTES
    };
    const BAD_KEY_DERIVED: DomainManifest = DomainManifest {
        tables: &[KEY_NAMED, COMPOSITE],
        ..quick_notes::DOMAIN
    };
    let problems = validation_error(&[&BAD_KEY_DERIVED]);
    for problem in [
        "quick_note_tags: a key-derived column needs its own name",
        "quick_notes.handle: a composite-key table has no key-derived columns",
    ] {
        assert!(problems.contains(problem), "{problems}");
    }
}

/// The tables of the vault marked as never deleted.
fn never_deleted() -> BTreeSet<&'static str> {
    VAULT_MANIFEST
        .tables
        .iter()
        .filter(|table| table.deletion == Deletion::Never)
        .map(|table| table.name)
        .collect()
}

/// Ungated delete refusals that hold only while a parent row exists, so the parent's cascade still
/// deletes the row on every replica.
const CONDITIONAL_DELETE_REFUSALS: &[(&str, &str)] = &[(
    "chat_agent_policy_immutable_delete",
    "a policy revision leaves only with its agent",
)];

/// A delete the schema refuses for every writer could only ever stop on a replica, so the table
/// must be marked and no replicated operation may delete from it, directly or through a cascade
/// from a table a tombstone can reach.
#[test]
fn never_deleted_tables_cover_every_ungated_delete_refusal() {
    block_on(async {
        let pool = migrated_pool().await;
        let triggers: Vec<(String, String, String)> = sqlx::query_as(
            "SELECT name, tbl_name, sql FROM sqlite_schema
             WHERE type = 'trigger' AND sql LIKE '%BEFORE DELETE%' ORDER BY name",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        let marked = never_deleted();
        let mut refusing = 0;
        for (name, table, sql) in triggers {
            let replicated = VAULT_MANIFEST.tables.iter().any(|spec| spec.name == table);
            if !replicated
                || sql.contains("applying")
                || !sql.contains("RAISE(ABORT")
                || CONDITIONAL_DELETE_REFUSALS
                    .iter()
                    .any(|(conditional, _)| *conditional == name)
            {
                continue;
            }
            refusing += 1;
            assert!(
                marked.contains(table.as_str()),
                "{name} refuses every delete of {table}, which is not marked as never deleted"
            );
        }
        assert!(refusing > 0, "the schema has an ungated delete refusal");
        for table in &marked {
            for (column, target, _, on_delete) in foreign_keys(&pool, table).await {
                let deletable = VAULT_MANIFEST
                    .tables
                    .iter()
                    .any(|spec| spec.name == target && spec.deletion == Deletion::Ordinary);
                assert!(
                    on_delete != "CASCADE" || !deletable,
                    "{table}.{column} cascades from {target}, which can be deleted"
                );
            }
        }
    });
}

#[test]
fn manifest_refuses_a_never_table_under_a_deletable_cascade_parent() {
    const PARENT: TableSpec = TableSpec {
        deletion: Deletion::Ordinary,
        ..chat::PARTICIPANTS
    };
    const KEY_CHILD: TableSpec = TableSpec {
        deletion: Deletion::Never,
        ..chat::AGENTS
    };
    const KEY_PARENT_REFUSED: DomainManifest = DomainManifest {
        tables: &[PARENT, KEY_CHILD],
        ..chat::DOMAIN
    };
    let problems = validation_error(&[&KEY_PARENT_REFUSED]);
    assert!(
        problems.contains("chat_agents: the key parent of a never-deleted table is never deleted"),
        "{problems}"
    );

    const POLICY: TableSpec = TableSpec {
        deletion: Deletion::Never,
        ..chat::POLICY_REVISIONS
    };
    const REFERENCE_REFUSED: DomainManifest = DomainManifest {
        tables: &[chat::PARTICIPANTS, chat::AGENTS, POLICY],
        ..chat::DOMAIN
    };
    let problems = validation_error(&[&REFERENCE_REFUSED]);
    assert!(
        problems.contains(
            "chat_agent_policy_revisions: agent_id cascades from a table that is not never deleted"
        ),
        "{problems}"
    );
}

#[test]
fn manifest_refuses_a_creator_bound_derived_key_or_a_bound_child_of_an_unbound_parent() {
    const DERIVED: TableSpec = TableSpec {
        creator_bound: true,
        ..notes::REACTIONS
    };
    const DERIVED_REFUSED: DomainManifest = DomainManifest {
        tables: &[notes::THREADS, notes::COMMENTS, DERIVED],
        ..notes::DOMAIN
    };
    let problems = validation_error(&[&DERIVED_REFUSED]);
    assert!(
        problems.contains("notes_comment_reactions: a creator-bound key is a plain row key"),
        "{problems}"
    );

    const UNBOUND_PARENT: TableSpec = TableSpec {
        creator_bound: false,
        ..chat::ITEMS
    };
    const CHILD_REFUSED: DomainManifest = DomainManifest {
        tables: &[UNBOUND_PARENT, chat::MESSAGES],
        ..chat::DOMAIN
    };
    let problems = validation_error(&[&CHILD_REFUSED]);
    assert!(
        problems.contains(
            "chat_communication_messages: a creator-bound key-parent child has a creator-bound \
             parent"
        ),
        "{problems}"
    );
}

#[test]
fn a_tree_orders_siblings_by_a_position_group_or_by_none() {
    const UNORDERED: TableSpec = TableSpec {
        tree: Some(TreeSpec {
            position_group: None,
            ..NODES_TREE
        }),
        ..NODES
    };
    const MISORDERED: TableSpec = TableSpec {
        tree: Some(TreeSpec {
            position_group: Some(node_group::LABEL),
            ..NODES_TREE
        }),
        ..NODES
    };
    const UNORDERED_DOMAIN: DomainManifest = DomainManifest {
        tables: &[UNORDERED],
        ..FIXTURE_DOMAIN
    };
    const MISORDERED_DOMAIN: DomainManifest = DomainManifest {
        tables: &[MISORDERED],
        ..FIXTURE_DOMAIN
    };
    const NODES_TREE: TreeSpec = match NODES.tree {
        Some(tree) => tree,
        None => panic!("the node fixture is a tree"),
    };

    leaked(&[&UNORDERED_DOMAIN]).validate().unwrap();
    let misordered = validation_error(&[&MISORDERED_DOMAIN]);
    assert!(
        misordered.contains("the tree position is not a position group"),
        "{misordered}"
    );

    let summary = leaked(&[&UNORDERED_DOMAIN]).summary();
    assert!(
        summary.contains("tree parent 0 position none depth 2"),
        "{summary}"
    );
    let summary = leaked(&[&FIXTURE_DOMAIN]).summary();
    assert!(
        summary.contains("tree parent 0 position 1 depth 2"),
        "{summary}"
    );

    // The node schema refuses a self parent, a CHECK over the parent and the key that the tree
    // implies, so it needs no declared resolution.
    assert_eq!(
        tree_implication(&NODES),
        Some(BTreeSet::from(["parent_id".to_string(), "id".to_string()]))
    );
    assert_eq!(tree_implication(&quick_notes::NOTES), None);
}

#[test]
fn validation_refuses_repeated_unsafe_and_oversized_asset_classes() {
    const REPEATED: DomainManifest = DomainManifest {
        assets: &[quick_notes::IMAGES_CLASS],
        ..FIXTURE_DOMAIN
    };
    let repeated = validation_error(&[&quick_notes::DOMAIN, &REPEATED]);
    assert!(
        repeated.contains("quick-notes/images: asset class named twice"),
        "{repeated}"
    );
    const UNSAFE: DomainManifest = DomainManifest {
        assets: &[
            AssetClass {
                name: "../outside",
                max_bytes: 1,
                bulk: false,
            },
            AssetClass {
                name: "huge",
                max_bytes: MAX_ASSET_BYTES + 1,
                bulk: false,
            },
        ],
        ..FIXTURE_DOMAIN
    };
    let unsafe_classes = validation_error(&[&UNSAFE]);
    for problem in [
        "asset class ../outside: class name is not a relative path",
        "asset class huge: class byte bound is outside",
    ] {
        assert!(unsafe_classes.contains(problem), "{unsafe_classes}");
    }
}

#[test]
fn validation_refuses_malformed_references() {
    const MALFORMED: [GroupSpec; 3] = {
        let mut groups = [LINKS.groups[0], LINKS.groups[1], LINKS.groups[2]];
        groups[0].references = &[ReferenceColumn {
            column: "owner_id",
            table: ITEMS_TABLE,
            on_delete: OnDelete::SetNull,
        }];
        groups[1].references = &[
            ReferenceColumn {
                column: "missing_id",
                table: CYCLE_A_TABLE,
                on_delete: OnDelete::SetNull,
            },
            ReferenceColumn {
                column: "note",
                table: CYCLE_A_TABLE,
                on_delete: OnDelete::SetNull,
            },
        ];
        groups[2].references = &[ReferenceColumn {
            column: "parent_id",
            table: LINKS_TABLE,
            on_delete: OnDelete::SetNull,
        }];
        groups
    };
    const BAD_LINKS: TableSpec = TableSpec {
        groups: &MALFORMED,
        ..LINKS
    };
    const BAD_REFERENCES: DomainManifest = DomainManifest {
        tables: &[ITEMS, CYCLE_A, CYCLE_B, BAD_LINKS],
        ..FIXTURE_DOMAIN
    };
    let malformed = validation_error(&[&BAD_REFERENCES]);
    for problem in [
        "owner_id is an immutable reference that does not cascade",
        "missing_id is not a column of the group",
        "note holds a reference but is not a row key",
        "a reference group declares no reference columns",
    ] {
        assert!(malformed.contains(problem), "{problem}: {malformed}");
    }
}

#[test]
fn validation_refuses_a_retention_rule_that_cannot_hold() {
    const RULE: RowRetention = RowRetention {
        group: group_id(0),
        column: "owner_id",
        value: "selected",
        parent: ITEMS_TABLE,
    };
    const RETAINED: TableSpec = TableSpec {
        retained: Some(RULE),
        ..LINKS
    };
    const WELL_FORMED: DomainManifest = DomainManifest {
        tables: &[ITEMS, CYCLE_A, CYCLE_B, RETAINED],
        ..FIXTURE_DOMAIN
    };
    leaked(&[&WELL_FORMED]).validate().unwrap();

    const MUTABLE: TableSpec = TableSpec {
        retained: Some(RowRetention {
            group: group_id(1),
            ..RULE
        }),
        ..LINKS
    };
    const MUTABLE_DOMAIN: DomainManifest = DomainManifest {
        tables: &[ITEMS, CYCLE_A, CYCLE_B, MUTABLE],
        ..FIXTURE_DOMAIN
    };
    let mutable = validation_error(&[&MUTABLE_DOMAIN]);
    assert!(
        mutable.contains("the retention group is not immutable"),
        "{mutable}"
    );

    const UNRELATED: TableSpec = TableSpec {
        retained: Some(RowRetention {
            column: "missing",
            parent: CYCLE_A_TABLE,
            ..RULE
        }),
        resolutions: &[Resolution::DuplicateRepair {
            columns: &["note"],
            collation: Collation::Binary,
        }],
        ..LINKS
    };
    const UNRELATED_DOMAIN: DomainManifest = DomainManifest {
        tables: &[ITEMS, CYCLE_A, CYCLE_B, UNRELATED],
        ..FIXTURE_DOMAIN
    };
    let unrelated = validation_error(&[&UNRELATED_DOMAIN]);
    for problem in [
        "a retained table repairs duplicates, a tree, or edges",
        "retention column missing is not text of the group",
        "the retention group does not cascade from the parent",
    ] {
        assert!(unrelated.contains(problem), "{problem}: {unrelated}");
    }

    const CHAINED_PARENT: TableSpec = TableSpec {
        retained: Some(RowRetention {
            group: group_id(0),
            column: "peer",
            value: "selected",
            parent: LINKS_TABLE,
        }),
        ..CYCLE_A
    };
    const CHAINED: DomainManifest = DomainManifest {
        tables: &[ITEMS, CHAINED_PARENT, CYCLE_B, RETAINED],
        ..FIXTURE_DOMAIN
    };
    let chained = validation_error(&[&CHAINED]);
    assert!(
        chained.contains("the retention parent reaches retention, a tree, or edges"),
        "{chained}"
    );
}

/// A retained row can be tombstoned, and the schema keeps conflict masks on rows whose merge
/// state is live, so a retained table surfacing a group would hide its conflicts.
#[test]
fn manifest_validation_refuses_a_retained_table_with_a_surfaced_group() {
    const SURFACED: TableSpec = TableSpec {
        groups: &[
            LINKS.groups[0],
            GroupSpec {
                surfaced: true,
                ..LINKS.groups[1]
            },
            LINKS.groups[2],
        ],
        retained: Some(RowRetention {
            group: group_id(0),
            column: "owner_id",
            value: "selected",
            parent: ITEMS_TABLE,
        }),
        ..LINKS
    };
    const SURFACED_DOMAIN: DomainManifest = DomainManifest {
        tables: &[ITEMS, CYCLE_A, CYCLE_B, SURFACED],
        ..FIXTURE_DOMAIN
    };
    let result = leaked(&[&SURFACED_DOMAIN]).validate();
    assert!(
        result
            .as_ref()
            .is_err_and(|problems| problems.contains("a retained table surfaces a group")),
        "{result:?}"
    );
}

#[test]
fn validation_refuses_tables_out_of_dependency_order() {
    const SPLIT_CYCLE: DomainManifest = DomainManifest {
        tables: &[ITEMS, CYCLE_A, LINKS, CYCLE_B],
        ..FIXTURE_DOMAIN
    };
    let split = validation_error(&[&quick_notes::DOMAIN, &SPLIT_CYCLE]);
    assert!(
        split.contains("fixture_cycle_b: its dependency component is not contiguous"),
        "{split}"
    );
    assert!(
        split.contains("fixture_links: depends on fixture_cycle_b, which is listed later"),
        "{split}"
    );
    const TARGET_LAST: DomainManifest = DomainManifest {
        tables: &[CYCLE_A, CYCLE_B, LINKS, ITEMS],
        ..FIXTURE_DOMAIN
    };
    let late = validation_error(&[&quick_notes::DOMAIN, &TARGET_LAST]);
    assert!(
        late.contains("fixture_links: depends on fixture_items, which is listed later"),
        "{late}"
    );
    // A reference cycle in either order, and a reference to the row's own table, are allowed.
    const CYCLE_REVERSED: DomainManifest = DomainManifest {
        tables: &[ITEMS, CYCLE_B, CYCLE_A, LINKS],
        ..FIXTURE_DOMAIN
    };
    leaked(&[&quick_notes::DOMAIN, &CYCLE_REVERSED])
        .validate()
        .unwrap();
}

#[test]
fn owned_and_trigger_dependencies_never_lie_on_a_cycle() {
    let manifest = &*TEST_MANIFEST;
    let components = manifest.components(&manifest.reference_dependencies());
    let position = |id| {
        manifest
            .tables
            .iter()
            .position(|table| table.id == id)
            .unwrap()
    };
    assert_eq!(
        components[position(CYCLE_A_TABLE)],
        components[position(CYCLE_B_TABLE)]
    );
    assert_ne!(
        components[position(LINKS_TABLE)],
        components[position(CYCLE_A_TABLE)]
    );
    assert_eq!(components[position(LINKS_TABLE)], position(LINKS_TABLE));

    for kind in [DependencyKind::Owned, DependencyKind::ApplierVisible] {
        for (from, to) in [(CYCLE_A_TABLE, CYCLE_B_TABLE), (LINKS_TABLE, LINKS_TABLE)] {
            let mut dependencies = manifest.reference_dependencies();
            dependencies.push(Dependency { from, to, kind });
            let problems = manifest.order_problems(&dependencies);
            assert!(
                problems
                    .iter()
                    .any(|problem| problem.contains("lies on a cycle")),
                "{kind:?} {from:?} {to:?}: {problems:?}"
            );
        }
        let mut dependencies = manifest.reference_dependencies();
        dependencies.push(Dependency {
            from: LINKS_TABLE,
            to: CYCLE_B_TABLE,
            kind,
        });
        assert_eq!(manifest.order_problems(&dependencies), Vec::<String>::new());
    }
}

#[test]
fn local_materialization_values_are_single_literals() {
    for literal in ["0", "1", "-3", "NULL", "''", "'device'", "'it''s'"] {
        assert!(is_sql_literal(literal), "{literal}");
    }
    for expression in [
        "",
        "-",
        "null",
        "1 + 1",
        "now()",
        "'a' || 'b'",
        "'open",
        "'a'b'",
        "1;",
        "revision",
    ] {
        assert!(!is_sql_literal(expression), "{expression}");
    }
}

#[test]
fn engine_construction_checks_adapters_both_ways() {
    const TAGS_ONLY: DomainManifest = DomainManifest {
        tables: &[quick_notes::TAGS],
        derived: &[],
        ..quick_notes::DOMAIN
    };
    Engine::vault();
    let named = VAULT_MANIFEST
        .tables
        .iter()
        .filter_map(|table| table.adapter)
        .collect::<BTreeSet<_>>();
    assert_eq!(vault_adapters().names().collect::<BTreeSet<_>>(), named);

    let unregistered = Engine::with(&VAULT_MANIFEST, Adapters::new(), Hooks::default());
    assert!(
        matches!(&unregistered, Err(SyncError::InvalidManifest(detail)) if detail.contains("is not registered")),
        "{unregistered:?}"
    );
    let unnamed = Engine::with(leaked(&[&TAGS_ONLY]), vault_adapters(), Hooks::default());
    assert!(
        matches!(&unnamed, Err(SyncError::InvalidManifest(detail)) if detail.contains("no table names it")),
        "{unnamed:?}"
    );
    let invalid = Engine::with(
        leaked(&[&quick_notes::DOMAIN, &quick_notes::DOMAIN]),
        vault_adapters(),
        Hooks::default(),
    );
    assert!(
        matches!(&invalid, Err(SyncError::InvalidManifest(_))),
        "{invalid:?}"
    );
    let unknown_hook = Engine::with(
        &VAULT_MANIFEST,
        vault_adapters(),
        Hooks::new().with(LISTS_TABLE, Box::new(FixtureHook)),
    );
    assert!(
        matches!(&unknown_hook, Err(SyncError::InvalidManifest(detail)) if detail.contains("unknown table")),
        "{unknown_hook:?}"
    );
}

/// Recorded manifests by version, from the vault manifest's minimum on. A recorded snapshot never
/// changes: every manifest change bumps the version and records its own snapshot here, even
/// between releases, since development devices already sync. A later version may only add tables
/// and groups, retire them, loosen rules, or refuse values the schema could never store; a group
/// added to an existing table is declared in its history with its default, and a table or group
/// that goes away is declared as a retirement with its recorded shape. Operations of every
/// recorded version validate against the current manifest.
const RECORDED_MANIFESTS: &[(u16, &str)] = &[
    (1, include_str!("fixtures/vault_manifest_v1.txt")),
    (2, include_str!("fixtures/vault_manifest_v2.txt")),
    (3, include_str!("fixtures/vault_manifest_v3.txt")),
    (4, include_str!("fixtures/vault_manifest_v4.txt")),
    (5, include_str!("fixtures/vault_manifest_v5.txt")),
    (6, include_str!("fixtures/vault_manifest_v6.txt")),
    (7, include_str!("fixtures/vault_manifest_v7.txt")),
    (8, include_str!("fixtures/vault_manifest_v8.txt")),
    (9, include_str!("fixtures/vault_manifest_v9.txt")),
    (10, include_str!("fixtures/vault_manifest_v10.txt")),
    (11, include_str!("fixtures/vault_manifest_v11.txt")),
    (12, include_str!("fixtures/vault_manifest_v12.txt")),
];

/// Where `recorded` breaks the snapshot rule for `manifest`: it must hold every version from the
/// manifest's minimum to its own, in order, and the last snapshot must equal the manifest's
/// summary.
pub(super) fn snapshot_problems(manifest: &Manifest, recorded: &[(u16, &str)]) -> Vec<String> {
    let mut problems = Vec::new();
    let versions: Vec<u16> = recorded.iter().map(|(version, _)| *version).collect();
    if versions != (manifest.minimum..=manifest.version).collect::<Vec<_>>() {
        problems.push(format!(
            "record every manifest version from {} to {}, not {versions:?}",
            manifest.minimum, manifest.version
        ));
    }
    match recorded.last() {
        Some((version, summary)) if *version == manifest.version => {
            if manifest.summary() != summary.replace("\r\n", "\n") {
                problems.push(format!(
                    "manifest version {version} changed: bump the version and record its snapshot"
                ));
            }
        }
        _ => problems.push(format!(
            "record the snapshot of manifest version {}",
            manifest.version
        )),
    }
    problems
}

#[test]
fn vault_manifest_changes_only_with_a_version_bump() {
    let problems = snapshot_problems(&VAULT_MANIFEST, RECORDED_MANIFESTS);
    assert!(problems.is_empty(), "{problems:#?}");
}

/// The groups each table carries in a recorded snapshot, by table id.
fn recorded_groups(recorded: &str) -> BTreeMap<u16, BTreeSet<u8>> {
    let mut groups: BTreeMap<u16, BTreeSet<u8>> = BTreeMap::new();
    let mut table = None;
    for line in recorded.lines() {
        let first = |rest: &str| rest.split(' ').next().map(str::to_owned);
        if let Some(rest) = line.strip_prefix("table ") {
            let id = first(rest)
                .and_then(|id| id.parse().ok())
                .expect("a table id");
            groups.entry(id).or_default();
            table = Some(id);
        } else if let Some(rest) = line.strip_prefix("  group ") {
            let id = first(rest)
                .and_then(|id| id.parse().ok())
                .expect("a group id");
            let table = table.expect("a group follows its table");
            groups.entry(table).or_default().insert(id);
        }
    }
    groups
}

/// Where `recorded` breaks the addition rule for `manifest`: a current group that a recorded
/// table lacks is declared as an addition after that version.
pub(super) fn addition_problems(manifest: &Manifest, recorded: &[(u16, &str)]) -> Vec<String> {
    let mut problems = Vec::new();
    for (version, recorded) in recorded {
        let carried = recorded_groups(&recorded.replace("\r\n", "\n"));
        for table in manifest.tables {
            // A table a version lacks is created only by later operations.
            let Some(groups) = carried.get(&table.id.0) else {
                continue;
            };
            for group in table.groups {
                if groups.contains(&group.id.get())
                    || manifest
                        .added_since(table.id, group.id)
                        .is_some_and(|since| since > *version)
                {
                    continue;
                }
                problems.push(format!(
                    "{} group {} is missing from version {version}: declare it as an addition",
                    table.name,
                    group.id.get()
                ));
            }
        }
    }
    problems
}

#[test]
fn groups_a_recorded_version_lacks_are_declared_additions() {
    let problems = addition_problems(&VAULT_MANIFEST, RECORDED_MANIFESTS);
    assert!(problems.is_empty(), "{problems:#?}");
}

/// A table of a recorded snapshot: its row key rule and the field types of each group, with
/// `owned` for an owned table and `existence` for a group without columns or owned tables.
#[derive(Debug, Default)]
struct RecordedTable {
    rule: String,
    groups: BTreeMap<u8, Vec<String>>,
}

/// The tables of a recorded snapshot, by table id.
fn recorded_tables(recorded: &str) -> BTreeMap<u16, RecordedTable> {
    let mut tables: BTreeMap<u16, RecordedTable> = BTreeMap::new();
    let mut current: Option<(u16, Option<u8>)> = None;
    for line in recorded.lines() {
        if let Some(rest) = line.strip_prefix("table ") {
            let mut tokens = rest.split(' ');
            let id = tokens
                .next()
                .and_then(|id| id.parse().ok())
                .expect("a table id");
            let rule = tokens
                .skip_while(|token| *token != "rule")
                .nth(1)
                .expect("a table row key rule");
            tables.insert(
                id,
                RecordedTable {
                    rule: rule.to_owned(),
                    groups: BTreeMap::new(),
                },
            );
            current = Some((id, None));
        } else if let Some(rest) = line.strip_prefix("  group ") {
            let (table, _) = current.expect("a group follows its table");
            let group = rest
                .split(' ')
                .next()
                .and_then(|id| id.parse().ok())
                .expect("a group id");
            let fields = rest
                .split(' ')
                .filter_map(|token| token.split_once(':'))
                .map(|(_, ty)| ty.split("->").next().unwrap_or(ty).to_owned())
                .collect();
            tables
                .get_mut(&table)
                .expect("a recorded table")
                .groups
                .insert(group, fields);
            current = Some((table, Some(group)));
        } else if line.starts_with("    owned ") {
            if let Some((table, Some(group))) = current {
                tables
                    .get_mut(&table)
                    .and_then(|table| table.groups.get_mut(&group))
                    .expect("an owned table follows its group")
                    .push("owned".to_owned());
            }
        } else if !line.starts_with("    ") {
            current = current
                .filter(|_| line.starts_with("  "))
                .map(|(table, _)| (table, None));
        }
    }
    for table in tables.values_mut() {
        for fields in table.groups.values_mut() {
            if fields.is_empty() {
                fields.push("existence".to_owned());
            }
        }
    }
    tables
}

/// Where `recorded` breaks the retirement rule for `manifest`: a recorded table or group the
/// manifest lacks is retired after that version in its recorded shape, and no recorded version
/// carries what was retired at or before it.
pub(super) fn retirement_problems(manifest: &Manifest, recorded: &[(u16, &str)]) -> Vec<String> {
    use crate::manifest::summary::{retired_fields, row_key_rule};
    use crate::manifest::{Retired, RetiredGroup};

    let fields = |group: &RetiredGroup| -> Vec<String> {
        retired_fields(group)
            .split(',')
            .map(str::to_owned)
            .collect()
    };
    let mut problems = Vec::new();
    for (version, recorded) in recorded {
        let tables = recorded_tables(&recorded.replace("\r\n", "\n"));
        for (id, recorded_table) in &tables {
            let Some(table) = manifest.table(TableId(*id)) else {
                let Some((since, rule, groups)) = manifest.retired_table(TableId(*id)) else {
                    problems.push(format!(
                        "table {id} of version {version} is missing: declare a retirement"
                    ));
                    continue;
                };
                if since <= *version {
                    problems.push(format!(
                        "table {id} is retired before version {version} lost it"
                    ));
                }
                if row_key_rule(rule) != recorded_table.rule {
                    problems.push(format!(
                        "table {id} row key rule differs from version {version}"
                    ));
                }
                let retired: BTreeMap<u8, Vec<String>> = groups
                    .iter()
                    .map(|group| (group.id.get(), fields(group)))
                    .collect();
                if retired != recorded_table.groups {
                    problems.push(format!(
                        "table {id} retired groups differ from version {version}"
                    ));
                }
                continue;
            };
            for (group, recorded_fields) in &recorded_table.groups {
                if table.group(group_id(*group)).is_some() {
                    continue;
                }
                let Some((since, retired)) = manifest.retired_group(table.id, group_id(*group))
                else {
                    problems.push(format!(
                        "{} group {group} of version {version} is missing: declare a retirement",
                        table.name
                    ));
                    continue;
                };
                if since <= *version {
                    problems.push(format!(
                        "{} group {group} is retired before version {version} lost it",
                        table.name
                    ));
                }
                if &fields(retired) != recorded_fields {
                    problems.push(format!(
                        "{} group {group} retired fields differ from version {version}",
                        table.name
                    ));
                }
            }
        }
        for retirement in manifest.retirements {
            if *version < retirement.since {
                continue;
            }
            let recorded_table = tables.get(&retirement.table.0);
            match retirement.retired {
                Retired::Table { .. } if recorded_table.is_some() => problems.push(format!(
                    "table {} is retired in version {} yet version {version} carries it",
                    retirement.table.0, retirement.since
                )),
                Retired::Group(group)
                    if recorded_table
                        .is_some_and(|table| table.groups.contains_key(&group.id.get())) =>
                {
                    problems.push(format!(
                        "table {} group {} is retired in version {} yet version {version} carries it",
                        retirement.table.0,
                        group.id.get(),
                        retirement.since
                    ));
                }
                Retired::Table { .. } | Retired::Group(_) => {}
            }
        }
    }
    problems
}

#[test]
fn tables_and_groups_a_later_version_lacks_are_retired_in_their_recorded_shape() {
    let problems = retirement_problems(&VAULT_MANIFEST, RECORDED_MANIFESTS);
    assert!(problems.is_empty(), "{problems:#?}");
}

/// Checks that the default of every group `manifest` adds equals its column's SQL default, the
/// value rows created before the group existed hold on the device that created them.
pub(super) async fn assert_additions_match_sql_defaults(pool: &SqlitePool, manifest: &Manifest) {
    for addition in manifest.additions {
        let table = manifest
            .table(addition.table)
            .expect("an added group's table");
        let group = table.group(addition.group).expect("an added group");
        let columns: Vec<(String, Option<String>)> =
            sqlx::query_as("SELECT name, dflt_value FROM pragma_table_info(?)")
                .bind(table.name)
                .fetch_all(pool)
                .await
                .unwrap();
        for (column, default) in group.columns().iter().zip(addition.defaults) {
            let declared = columns
                .iter()
                .find(|(name, _)| name == column.name)
                .map(|(_, declared)| declared.clone())
                .unwrap_or_else(|| panic!("{}.{} is in the schema", table.name, column.name));
            let expected = match default {
                DefaultField::Null => None,
                DefaultField::Integer(value) => Some(value.to_string()),
                DefaultField::Text(text) => Some(format!("'{}'", text.replace('\'', "''"))),
            };
            assert_eq!(
                declared, expected,
                "{}.{} default differs from its SQL default",
                table.name, column.name
            );
        }
    }
}

#[test]
fn vault_group_additions_match_their_sql_defaults() {
    block_on(async {
        assert_additions_match_sql_defaults(&migrated_pool().await, &VAULT_MANIFEST).await;
    });
}

#[test]
fn the_summary_carries_the_sever_walk_budget() {
    let line = format!("  acyclic blocking_task_id->blocked_task_id walk budget {WALK_BUDGET}\n");
    assert!(
        VAULT_MANIFEST.summary().contains(&line),
        "a changed budget must fail the recorded manifest"
    );
}

/// A full membership value under `row`, whose identity names `item` in `end`.
fn membership_change(row: &str, action: ChangeAction, item: &str, end: &str) -> Change {
    let text = |value: &str| Field::Text(value.to_string());
    let group = |group, fields| {
        GroupValue::new(
            MEMBERSHIPS_TABLE,
            group,
            Value::new(fields).expect("fixture values are in bounds"),
        )
    };
    Change {
        table: MEMBERSHIPS_TABLE,
        row: RowKey::new(row).expect("fixture keys are valid"),
        action,
        groups: vec![
            group(membership_group::IDENTITY, vec![text(item), text(end)]),
            group(
                membership_group::DETAILS,
                vec![text("2026-01-01T00:00:00Z"), text("member")],
            ),
            group(membership_group::EXISTS, vec![Field::Integer(1)]),
        ],
        replaced_by: None,
        cause: None,
    }
}

#[test]
fn a_derived_key_row_is_valid_only_under_the_key_its_inputs_derive() {
    let engine = test_engine();
    let derived = membership_key("i-1", "a-1");
    let other = membership_key("i-2", "a-1");
    for action in [ChangeAction::Create, ChangeAction::Write] {
        let change = membership_change(&derived, action, "i-1", "a-1");
        assert_eq!(validate::change(&engine, &change), Ok(()));
        for row in [other.as_str(), "m-1"] {
            let forged = membership_change(row, action, "i-1", "a-1");
            assert_eq!(
                validate::change(&engine, &forged),
                Err(validate::DERIVED_KEY_MISMATCH)
            );
        }
    }
}

#[test]
fn scope_rules_are_declared_by_the_vault_and_test_manifests() {
    for manifest in [&*VAULT_MANIFEST, &*TEST_MANIFEST] {
        assert_eq!(manifest.scopes.len(), manifest.tables.len());
        assert_eq!(manifest.validate(), Ok(()));
    }
    let summary = VAULT_MANIFEST.summary();
    for line in [
        "  scope root project\n",
        "  scope under parent_block_id,parent_page_id nesting 64\n",
        "  write edit_notes root manage_space root open title,appearance,updated anchored project_id->97\n",
        "  write comment decision edit_notes groups status,updated by accepted_by,rejected_by author created_by\n",
        "  write comment author created_by\n",
        "  write edit_tasks author actor_person_id append only\n",
    ] {
        assert!(summary.contains(line), "{line}");
    }
}

/// The scope problems of the vault manifest with its rules changed by `edit`.
fn scope_problems_with(edit: impl FnOnce(&mut Vec<TableScope>)) -> Vec<String> {
    let mut scopes: Vec<TableScope> = VAULT_SCOPES
        .iter()
        .flat_map(|list| list.iter().copied())
        .collect();
    edit(&mut scopes);
    let scopes: &'static [TableScope] = Box::leak(scopes.into_boxed_slice());
    Manifest::from_domains(VAULT_MANIFEST.version, VAULT_DOMAINS)
        .with_scopes(&[scopes])
        .scope_problems()
}

/// The scope problems of the vault manifest with the rule of `scope.table` replaced by `scope`.
fn scope_problems_replacing(scope: TableScope) -> Vec<String> {
    scope_problems_with(|scopes| {
        for entry in scopes.iter_mut().filter(|entry| entry.table == scope.table) {
            *entry = scope;
        }
    })
}

#[track_caller]
fn assert_scope_problem(problems: &[String], expected: &str) {
    assert!(
        problems.iter().any(|problem| problem.contains(expected)),
        "expected {expected:?} among {problems:?}"
    );
}

#[test]
fn scope_rules_without_any_rule_declare_none() {
    let manifest = Manifest::from_domains(VAULT_MANIFEST.version, VAULT_DOMAINS);
    assert!(manifest.scopes.is_empty());
    assert_eq!(manifest.scope_problems(), Vec::<String>::new());
    assert!(!manifest.summary().contains("  scope "));
}

#[test]
fn scope_rules_cover_each_replicated_table_once() {
    let problems = scope_problems_with(|scopes| {
        scopes.retain(|scope| scope.table != projects::TASKS_TABLE);
    });
    assert_scope_problem(&problems, "project_tasks: no scope rule");

    let problems = scope_problems_with(|scopes| scopes.push(personal(quick_notes::NOTES_TABLE)));
    assert_scope_problem(&problems, "scope rule declared twice");

    let problems = scope_problems_with(|scopes| scopes.push(personal(TableId(9999))));
    assert_scope_problem(&problems, "table id 9999 that is not replicated");
}

#[test]
fn scope_write_rules_match_whether_a_table_can_be_shared() {
    let problems = scope_problems_replacing(TableScope {
        write: Some(WriteRule::needs(Capability::Comment)),
        ..personal(calendar::EVENTS_TABLE)
    });
    assert_scope_problem(&problems, "a personal table has no write rule");

    let problems = scope_problems_replacing(TableScope {
        write: None,
        ..under(
            projects::TASKS_TABLE,
            &[Parent::Column("project_id")],
            WriteRule::needs(Capability::EditTasks),
        )
    });
    assert_scope_problem(&problems, "a table that can be shared needs a write rule");

    let problems = scope_problems_replacing(under(
        chat::PROVIDER_STATUS_TABLE,
        &[Parent::Column("project_id")],
        WriteRule::needs(Capability::Comment),
    ));
    assert_scope_problem(&problems, "a device-owned table stays personal");
}

#[test]
fn a_commented_row_other_people_hang_from_needs_a_deletion_capability() {
    let comment = WriteRule::needs(Capability::Comment);
    let threads = &[
        Parent::Column("parent_block_id"),
        Parent::Column("parent_page_id"),
    ];
    let problems = scope_problems_replacing(under(notes::THREADS_TABLE, threads, comment));
    assert_scope_problem(
        &problems,
        "notes_comment_threads: other people's rows cascade",
    );
    // Through a table that binds no author: messages hang from items, items from threads.
    let problems = scope_problems_replacing(under(
        chat::REPLY_THREADS_TABLE,
        &[Parent::Column("conversation_id")],
        comment,
    ));
    assert_scope_problem(&problems, "chat_reply_threads: other people's rows cascade");
}

#[test]
fn scope_parents_are_declared_references_into_shareable_tables() {
    let edit = WriteRule::needs(Capability::EditTasks);
    for (parents, expected) in [
        (&[][..], "a table under a parent declares one"),
        (
            &[Parent::Column("title")][..],
            "parent title is not a declared reference",
        ),
        (&[Parent::Key][..], "parent key is not a declared reference"),
        (
            &[Parent::ReferencedBy {
                table: projects::CHECKLIST_TABLE,
                column: "id",
            }][..],
            "is not a declared reference",
        ),
    ] {
        let problems = scope_problems_replacing(under(projects::TASKS_TABLE, parents, edit));
        assert_scope_problem(&problems, expected);
    }

    let problems = scope_problems_replacing(root(
        projects::PLACEMENTS_TABLE,
        ScopeKind::Project,
        &[Parent::Column("group_id")],
        WriteRule::needs(Capability::ManageSpace),
    ));
    assert_scope_problem(&problems, "parent group_id crosses a personal table");

    let problems = scope_problems_replacing(root(
        projects::TASKS_TABLE,
        ScopeKind::Project,
        &[Parent::Column("project_id")],
        edit,
    ));
    assert_scope_problem(&problems, "scope kind project roots more than one table");
}

#[test]
fn scope_parent_loops_need_a_root_or_a_nesting_bound() {
    let edit_notes = WriteRule::needs(Capability::EditNotes);
    let problems = scope_problems_replacing(under(
        notes::BLOCKS_TABLE,
        &[
            Parent::Column("parent_block_id"),
            Parent::Column("parent_page_id"),
        ],
        edit_notes,
    ));
    assert_scope_problem(
        &problems,
        "parents loop without a bound: notes_blocks -> notes_blocks",
    );

    let problems = scope_problems_replacing(under(
        notes::PAGES_TABLE,
        &[Parent::Column("child_block_id")],
        edit_notes,
    ));
    assert_scope_problem(&problems, "parents loop without a bound");

    let problems = scope_problems_replacing(nested(
        projects::TASKS_TABLE,
        &[Parent::Column("project_id")],
        4,
        WriteRule::needs(Capability::EditTasks),
    ));
    assert_scope_problem(
        &problems,
        "a nesting bound needs the table as its own parent",
    );

    let problems = scope_problems_replacing(nested(
        notes::BLOCKS_TABLE,
        &[
            Parent::Column("parent_block_id"),
            Parent::Column("parent_page_id"),
        ],
        0,
        edit_notes,
    ));
    assert_scope_problem(&problems, "a nesting bound is at least one");
}

#[test]
fn scope_write_columns_exist_and_authors_are_fixed() {
    let tasks = |write| {
        under(
            projects::TASKS_TABLE,
            &[Parent::Column("project_id")],
            write,
        )
    };
    let edit = WriteRule::needs(Capability::EditTasks);
    for (write, expected) in [
        (
            edit.author("nowhere"),
            "author column nowhere is not a column",
        ),
        (
            edit.editor("nowhere"),
            "editor column nowhere is not a column",
        ),
        (
            edit.at_root(Capability::ManageSpace),
            "a root capability needs a table that may root a space",
        ),
    ] {
        assert_scope_problem(&scope_problems_replacing(tasks(write)), expected);
    }

    // Blocks have no group fixed at creation, so nothing names who created a block.
    let problems = scope_problems_replacing(nested(
        notes::BLOCKS_TABLE,
        &[
            Parent::Column("parent_block_id"),
            Parent::Column("parent_page_id"),
        ],
        4,
        WriteRule::needs(Capability::EditNotes).author("source_provider"),
    ));
    assert_scope_problem(
        &problems,
        "author column source_provider is not fixed at creation",
    );

    let problems = scope_problems_replacing(TableScope {
        rule: ScopeRule::InSpace("title"),
        ..tasks(edit)
    });
    assert_scope_problem(&problems, "space column title is not immutable");
}

/// The write rule of `table` in the vault manifest, changed by `edit`, and the scope problems
/// that leaves.
fn write_problems_editing(table: TableId, edit: impl Fn(WriteRule) -> WriteRule) -> Vec<String> {
    scope_problems_with(|scopes| {
        for entry in scopes.iter_mut().filter(|entry| entry.table == table) {
            entry.write = entry.write.map(&edit);
        }
    })
}

#[test]
fn open_root_groups_and_decisions_name_real_groups_of_an_authored_row() {
    let decision = Decision {
        capability: Capability::EditNotes,
        groups: &["status", "updated"],
        columns: &["accepted_by"],
    };
    for (table, edit, expected) in [
        (
            notes::PAGES_TABLE,
            (|write: WriteRule| WriteRule {
                at_root: None,
                ..write
            }) as fn(WriteRule) -> WriteRule,
            "open root groups need a root capability",
        ),
        (
            notes::PAGES_TABLE,
            |write| write.open_at_root(&["nowhere"]),
            "open root group nowhere is not a group",
        ),
        (
            notes::SUGGESTIONS_TABLE,
            |write| WriteRule {
                author: None,
                ..write
            },
            "a decision needs an author column",
        ),
        (
            notes::SUGGESTIONS_TABLE,
            |write| {
                write.decided(Decision {
                    groups: &[],
                    columns: &[],
                    ..write.decision.unwrap()
                })
            },
            "a decision writes no group",
        ),
        (
            notes::SUGGESTIONS_TABLE,
            |write| {
                write.decided(Decision {
                    groups: &["nowhere"],
                    ..write.decision.unwrap()
                })
            },
            "decision group nowhere is not a group",
        ),
        (
            notes::SUGGESTIONS_TABLE,
            |write| {
                write.decided(Decision {
                    groups: &["updated", "status"],
                    ..write.decision.unwrap()
                })
            },
            "decision column accepted_by is not in the decided group",
        ),
    ] {
        assert_scope_problem(&write_problems_editing(table, edit), expected);
    }
    let problems =
        write_problems_editing(notes::SUGGESTIONS_TABLE, |write| write.decided(decision));
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn receipts_pruned_by_age_are_local_to_their_device() {
    let manifest = &*VAULT_MANIFEST;
    for table in ganbaru_db::retention::receipt_tables() {
        assert_eq!(
            manifest.classify(table),
            Classification::Local,
            "pruning {table} would lose rows that replicate"
        );
    }
}
