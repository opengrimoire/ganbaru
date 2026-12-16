//! Compares the scoped loader with the whole table reference on generated graphs.

use super::{full_scan::load_by_full_scan, load_project_graph};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Row, SqlitePool};
use std::collections::BTreeSet;

const PROJECTS: [&str; 4] = ["project-0", "project-1", "project-2", "project-3"];
/// Every table the scope can select. A fixture must fill all of them in one project.
const SELECTABLE_TABLES: [&str; 24] = [
    "notes_asset_references",
    "notes_assets",
    "notes_blocks",
    "notes_comment_reactions",
    "notes_comment_thread_anchors",
    "notes_comment_thread_mutes",
    "notes_comment_thread_reads",
    "notes_comment_threads",
    "notes_comments",
    "notes_data_source_properties",
    "notes_data_source_property_options",
    "notes_data_source_template_blocks",
    "notes_data_source_templates",
    "notes_data_sources",
    "notes_database_views",
    "notes_databases",
    "notes_folders",
    "notes_mention_notifications",
    "notes_page_aliases",
    "notes_page_notification_settings",
    "notes_page_property_values",
    "notes_pages",
    "notes_relation_edges",
    "notes_suggestions",
];

/// Small deterministic generator, so a failure names a seed that reproduces it.
struct Generator(u64);

impl Generator {
    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % bound as u64) as usize
    }

    fn id(&mut self, kind: &str, count: usize) -> String {
        format!("{kind}-{:03}", self.below(count))
    }

    /// Few distinct times, so many rows tie on their export order.
    fn time(&mut self) -> String {
        format!("2026-12-01T00:00:0{}.000Z", self.below(2))
    }
}

/// A vault schema that accepts any row shape: the loader must agree with the reference on rows
/// whose keys disagree as well.
async fn permissive_pool() -> SqlitePool {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    ganbaru_db::test_support::apply_migrated_template(&pool)
        .await
        .unwrap();
    sqlx::raw_sql("PRAGMA foreign_keys=OFF; PRAGMA ignore_check_constraints=ON;")
        .execute(&pool)
        .await
        .unwrap();
    let triggers = sqlx::query_scalar::<_, String>(
        "SELECT name FROM sqlite_schema
         WHERE type = 'trigger' AND (tbl_name LIKE 'notes_%' OR tbl_name = 'projects')",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    for trigger in triggers {
        sqlx::raw_sql(AssertSqlSafe(format!("DROP TRIGGER \"{trigger}\"")))
            .execute(&pool)
            .await
            .unwrap();
    }
    for project in PROJECTS {
        sqlx::query("INSERT INTO projects (id, name) VALUES (?1, ?1)")
            .bind(project)
            .execute(&pool)
            .await
            .unwrap();
    }
    pool
}

/// Inserts a row from its known columns. Other required columns receive a filler, and a row that
/// repeats a unique key is skipped.
async fn insert(pool: &SqlitePool, table: &str, values: Value) {
    let mut values = values.as_object().unwrap().clone();
    let columns = sqlx::query(AssertSqlSafe(format!("PRAGMA table_info({table})")))
        .fetch_all(pool)
        .await
        .unwrap();
    for column in &columns {
        let name: String = column.get("name");
        let required = column.get::<i64, _>("notnull") == 1
            && column.get::<Option<String>, _>("dflt_value").is_none();
        if required && !values.contains_key(&name) {
            values.insert(name, json!("0"));
        }
    }
    let names = values.keys().cloned().collect::<Vec<_>>().join(", ");
    let marks = vec!["?"; values.len()].join(", ");
    let sql = format!("INSERT OR IGNORE INTO {table} ({names}) VALUES ({marks})");
    let mut query = sqlx::query(AssertSqlSafe(sql));
    for value in values.values() {
        query = match value {
            Value::Null => query.bind(None::<String>),
            Value::Number(number) => query.bind(number.as_i64()),
            Value::String(text) => query.bind(text.clone()),
            other => query.bind(other.to_string()),
        };
    }
    query.execute(pool).await.unwrap();
}

/// Fills every Notes table with rows linked at random across the projects: nested databases, rows
/// and pages whose parent type disagrees with their parent, templates, comments, and shared assets.
async fn seed_random_graph(pool: &SqlitePool, random: &mut Generator) {
    const PAGES: usize = 70;
    const BLOCKS: usize = 160;
    const DATABASES: usize = 24;
    const SOURCES: usize = 24;
    const FEW: usize = 40;
    let parent_types = ["workspace", "page_id", "block_id", "data_source_id"];
    for index in 0..12 {
        insert(
            pool,
            "notes_folders",
            json!({
                "id": format!("folder-{index:03}"), "project_id": PROJECTS[random.below(4)],
                "name": "Folder", "created_time": random.time(),
            }),
        )
        .await;
    }
    for index in (0..PAGES).rev() {
        let mut page = json!({
            "id": format!("page-{index:03}"), "title": format!("Page {index}"),
            "parent_type": parent_types[random.below(4)],
            "in_trash": random.below(2), "archived": random.below(2),
            "created_time": random.time(), "icon": json!({"type": "emoji", "emoji": "x"}),
            "parent_row_page_id": random.id("page", PAGES),
        });
        match random.below(12) {
            0 => page["project_id"] = json!(PROJECTS[random.below(4)]),
            1 => page["folder_id"] = json!(random.id("folder", 12)),
            2..=4 => page["parent_page_id"] = json!(random.id("page", PAGES)),
            5..=7 => page["parent_block_id"] = json!(random.id("block", BLOCKS)),
            8..=10 => page["parent_data_source_id"] = json!(random.id("source", SOURCES)),
            _ => {}
        }
        insert(pool, "notes_pages", page).await;
    }
    for index in (0..BLOCKS).rev() {
        let page = random.id("page", PAGES);
        insert(pool, "notes_blocks", json!({
            "id": format!("block-{index:03}"), "page_id": page, "parent_type": "page_id",
            "parent_page_id": page, "in_trash": random.below(2),
            "order_key": format!("a{}", random.below(3)),
            "text": json!({"rich_text": [{"plain_text": "x"}]}), "attrs": json!({"z": 1, "a": 2}),
        }))
        .await;
    }
    for index in (0..DATABASES).rev() {
        // Half of the databases share the id of their block, as the app creates them.
        let id = if random.below(2) == 0 {
            random.id("block", BLOCKS)
        } else {
            format!("database-{index:03}")
        };
        let mut database = json!({
            "id": id, "block_id": random.id("block", BLOCKS),
            "parent_type": parent_types[1 + random.below(2)],
        });
        match random.below(3) {
            0 => database["parent_page_id"] = json!(random.id("page", PAGES)),
            1 => database["parent_block_id"] = json!(random.id("block", BLOCKS)),
            _ => {}
        }
        insert(pool, "notes_databases", database).await;
        insert(
            pool,
            "notes_data_sources",
            json!({
                "id": format!("source-{index:03}"), "database_id": id, "title": "Source",
            }),
        )
        .await;
        let other = random.id("source", SOURCES);
        insert(
            pool,
            "notes_database_views",
            json!({
                "id": format!("view-{index:03}"), "database_id": id, "data_source_id": other,
                "type": "table",
            }),
        )
        .await;
        for key in 0..2 {
            let property = format!("{other}:property-{key}");
            insert(
                pool,
                "notes_data_source_properties",
                json!({
                    "data_source_id": other, "property_id": format!("property-{key}"),
                    "sync_key": property, "type": "select", "order_key": "a0", "name": "P",
                }),
            )
            .await;
            insert(
                pool,
                "notes_data_source_property_options",
                json!({
                    "data_source_id": other, "property_id": format!("property-{key}"),
                    "option_id": "option", "sync_key": format!("{property}:option"),
                    "property_key": property, "position": "0",
                }),
            )
            .await;
        }
        insert(pool, "notes_data_source_templates", json!({
            "id": format!("template-{index:03}"), "data_source_id": random.id("source", SOURCES),
            "created_time": random.time(),
        }))
        .await;
    }
    for index in (0..FEW * 2).rev() {
        let page = random.id("page", PAGES);
        insert(
            pool,
            "notes_data_source_template_blocks",
            json!({
                "template_id": random.id("template", DATABASES), "ordinal": random.below(1000),
                "id": format!("shared-{}", random.below(3)), "payload": json!({"n": index}),
                "created_time": random.time(),
            }),
        )
        .await;
        insert(
            pool,
            "notes_page_aliases",
            json!({
                "id": format!("alias-{index:03}"), "page_id": page,
                "normalized_alias": format!("alias-{index}"),
            }),
        )
        .await;
        insert(
            pool,
            "notes_page_property_values",
            json!({
                "page_id": random.id("page", PAGES), "property_id": format!("p{}", random.below(3)),
                "sync_key": format!("value-{index}"), "value": json!({"n": index}),
            }),
        )
        .await;
        insert(
            pool,
            "notes_page_notification_settings",
            json!({
                "page_id": page, "person_id": format!("person-{}", random.below(9)), "level": "all",
            }),
        )
        .await;
        insert(
            pool,
            "notes_relation_edges",
            json!({
                "source_page_id": random.id("page", PAGES), "source_property_id": "p0",
                "target_page_id": random.id("page", PAGES), "sync_key": format!("edge-{index}"),
            }),
        )
        .await;
        insert(
            pool,
            "notes_suggestions",
            json!({
                "id": format!("suggestion-{index:03}"), "page_id": page,
                "block_id": random.id("block", BLOCKS), "created_time": random.time(),
            }),
        )
        .await;
        insert(
            pool,
            "notes_mention_notifications",
            json!({
                "id": format!("mention-{index:03}"), "page_id": random.id("page", PAGES),
                "source_type": "block", "source_id": format!("block-{index}"),
            }),
        )
        .await;
        insert(
            pool,
            "notes_comment_threads",
            json!({
                "id": format!("thread-{index:03}"), "page_id": random.id("page", PAGES),
                "parent_type": "page_id", "created_time": random.time(),
            }),
        )
        .await;
        insert(
            pool,
            "notes_comment_thread_anchors",
            json!({
                "thread_id": format!("thread-{index:03}"), "page_id": random.id("page", 4),
                "block_id": format!("block-{}", random.below(3)), "created_time": random.time(),
                "start_offset": 0, "end_offset": 1,
            }),
        )
        .await;
        let person = format!("person-{}", random.below(4));
        insert(
            pool,
            "notes_comment_thread_reads",
            json!({
                "thread_id": random.id("thread", FEW * 2), "person_id": person,
            }),
        )
        .await;
        insert(
            pool,
            "notes_comment_thread_mutes",
            json!({
                "thread_id": random.id("thread", FEW * 2), "person_id": person,
            }),
        )
        .await;
        insert(
            pool,
            "notes_comments",
            json!({
                "id": format!("comment-{index:03}"), "thread_id": random.id("thread", FEW * 2),
                "rich_text": json!([]), "created_time": random.time(),
            }),
        )
        .await;
        insert(
            pool,
            "notes_comment_reactions",
            json!({
                "comment_id": random.id("comment", FEW * 2), "created_by": person, "emoji": "x",
                "sync_key": format!("reaction-{index}"), "created_time": random.time(),
            }),
        )
        .await;
        insert(
            pool,
            "notes_assets",
            json!({ "id": format!("asset-{index:03}") }),
        )
        .await;
        let asset = random.id("asset", FEW);
        let (owner_type, key, owner) = match random.below(5) {
            0 => ("page", "page_id", page),
            1 => ("block", "block_id", random.id("block", BLOCKS)),
            2 => (
                "data_source_property",
                "data_source_id",
                random.id("source", SOURCES),
            ),
            3 => ("comment", "comment_id", random.id("comment", FEW * 2)),
            _ => ("import", "property_id", "import".to_string()),
        };
        insert(
            pool,
            "notes_asset_references",
            json!({
                "asset_id": asset, "owner_type": owner_type, "owner_id": owner, key: owner,
                "role": format!("role-{}", random.below(2)),
            }),
        )
        .await;
    }
}

async fn assert_matches_full_scan(pool: &SqlitePool, context: &str) -> BTreeSet<String> {
    let mut complete = BTreeSet::new();
    let projects = sqlx::query_scalar::<_, String>("SELECT id FROM projects ORDER BY id")
        .fetch_all(pool)
        .await
        .unwrap();
    for project in projects {
        let expected = load_by_full_scan(pool, &project).await.unwrap();
        let scoped = load_project_graph(pool, &project).await.unwrap();
        for (table, rows) in &expected.rows_by_table {
            assert!(
                scoped.rows_by_table.get(table) == Some(rows),
                "{context}: {table} of {project} differs"
            );
        }
        assert!(scoped == expected, "{context}: graph of {project} differs");
        if expected.rows_by_table.len() == SELECTABLE_TABLES.len() {
            complete.insert(project);
        }
    }
    complete
}

#[tokio::test]
async fn scoped_graph_equals_the_full_scan_on_random_graphs() {
    let mut complete = 0;
    for seed in 1..=12_u64 {
        let pool = permissive_pool().await;
        seed_random_graph(
            &pool,
            &mut Generator(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15)),
        )
        .await;
        complete += assert_matches_full_scan(&pool, &format!("seed {seed}"))
            .await
            .len();
    }
    assert!(
        complete > 0,
        "no fixture project fills every selectable table"
    );
}

#[tokio::test]
async fn scoped_graph_follows_rows_that_move_between_projects() {
    let pool = permissive_pool().await;
    let mut random = Generator(77);
    seed_random_graph(&pool, &mut random).await;
    for step in 0..20 {
        let sql = match random.below(3) {
            0 => "UPDATE notes_pages SET project_id = ?2, folder_id = NULL WHERE id = ?1",
            1 => {
                "UPDATE notes_pages SET parent_data_source_id = 'source-001' WHERE id = ?1 OR 0 = ?2"
            }
            _ => {
                "UPDATE notes_blocks SET page_id = ?1 WHERE id IN ('block-001', 'block-002') OR 0 = ?2"
            }
        };
        sqlx::query(sql)
            .bind(random.id("page", 70))
            .bind(PROJECTS[random.below(4)])
            .execute(&pool)
            .await
            .unwrap();
        assert_matches_full_scan(&pool, &format!("step {step}")).await;
    }
}

/// Compares every project of a seeded vault copy named by `GANBARU_HISTORY_VAULT`.
#[tokio::test]
#[ignore = "needs a vault database copy"]
async fn scoped_graph_equals_the_full_scan_on_a_vault() {
    let path = std::env::var("GANBARU_HISTORY_VAULT").unwrap();
    let options = sqlx::sqlite::SqliteConnectOptions::new()
        .filename(path)
        .immutable(true)
        .read_only(true);
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .unwrap();
    assert_matches_full_scan(&pool, "vault").await;
}

#[tokio::test]
async fn scope_reads_search_every_notes_table() {
    let pool = permissive_pool().await;
    let mut statements = vec![
        super::ROOT_PAGES.to_string(),
        super::DATABASES_OF_PAGES.to_string(),
        super::DATA_SOURCES_OF_DATABASES.to_string(),
        super::PAGES_OF_PARENTS.to_string(),
        format!(
            "SELECT * FROM notes_database_views WHERE {}",
            super::DATABASE_VIEWS
        ),
        format!(
            "SELECT * FROM notes_asset_references WHERE {}",
            super::ASSET_REFERENCES
        ),
    ];
    statements.extend(super::SCOPED_TABLES.iter().map(|table| {
        let condition = table.predicate.replace("{ids}", super::IN_LIST);
        format!("SELECT * FROM {} WHERE {condition}", table.name)
    }));
    let mut tables = super::SCOPED_TABLES.map(|table| table.name).to_vec();
    tables.extend(["notes_database_views", "notes_asset_references"]);
    tables.sort_unstable();
    assert_eq!(tables, SELECTABLE_TABLES);
    for statement in statements {
        let plan = sqlx::query(AssertSqlSafe(format!("EXPLAIN QUERY PLAN {statement}")))
            .fetch_all(&pool)
            .await
            .unwrap();
        for row in plan {
            let detail: String = row.get("detail");
            assert!(
                !detail.starts_with("SCAN ") || detail.contains("VIRTUAL TABLE"),
                "{detail} in {statement}"
            );
        }
    }
}
