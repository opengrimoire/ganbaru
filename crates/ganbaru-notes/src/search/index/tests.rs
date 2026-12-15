//! Compares the index kept by queued updates with a full build of the same sources.

use super::{build_everything, ensure_current, rebuild_index};
use crate::search::{search, search_window};
use sqlx::{AssertSqlSafe, SqliteConnection, SqlitePool};
use std::collections::BTreeMap;

const PAGES: usize = 14;
const DATA_SOURCES: usize = 3;
const PROPERTIES: usize = 5;
const BLOCKS: usize = 20;
const THREADS: usize = 6;
const COMMENTS: usize = 12;
const ASSETS: usize = 5;
const WORDS: [&str; 8] = [
    "alpha", "bravo", "cedar", "delta", "ember", "fjord", "grove", "haven",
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
        format!("{kind}-{}", self.below(count))
    }

    fn words(&mut self) -> String {
        let (first, second) = (self.below(WORDS.len()), self.below(WORDS.len()));
        format!("{} {}", WORDS[first], WORDS[second])
    }

    fn time(&mut self) -> String {
        format!("2026-12-01T00:{:02}:00.000Z", self.below(60))
    }

    fn flag(&mut self, one_in: usize) -> usize {
        usize::from(self.below(one_in) == 0)
    }
}

/// The real schema with its foreign keys and search triggers. Other Notes triggers and the value
/// checks are off, so a generated row only has to be one the index can meet.
async fn indexed_pool() -> SqlitePool {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    ganbaru_db::test_support::apply_migrated_template(&pool)
        .await
        .unwrap();
    sqlx::raw_sql("PRAGMA foreign_keys=ON; PRAGMA ignore_check_constraints=ON;")
        .execute(&pool)
        .await
        .unwrap();
    let triggers = sqlx::query_scalar::<_, String>(
        "SELECT name FROM sqlite_schema
         WHERE type = 'trigger' AND tbl_name LIKE 'notes_%' AND name NOT LIKE 'notes_search_%'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    for trigger in triggers {
        execute(&pool, &format!("DROP TRIGGER \"{trigger}\"")).await;
    }
    pool
}

async fn execute(pool: &SqlitePool, sql: &str) -> u64 {
    sqlx::raw_sql(AssertSqlSafe(sql.to_string()))
        .execute(pool)
        .await
        .unwrap_or_else(|error| panic!("{sql}: {error}"))
        .rows_affected()
}

fn parent_columns(random: &mut Generator) -> String {
    if random.below(3) == 0 {
        "'workspace', NULL".to_string()
    } else {
        format!("'data_source_id', '{}'", random.id("source", DATA_SOURCES))
    }
}

/// The type and config of a property. Relations point at a random data source and may name a
/// property of it as their other side, in agreement or not.
fn property_shape(random: &mut Generator) -> (String, String) {
    match random.below(6) {
        0 => ("title".to_string(), "{}".to_string()),
        1 => ("rich_text".to_string(), "{}".to_string()),
        2 => (
            "select".to_string(),
            r#"{"select":{"options":[]}}"#.to_string(),
        ),
        3 => ("rollup".to_string(), "{}".to_string()),
        _ => {
            let target = random.id("source", DATA_SOURCES);
            let synced = random.id("property", PROPERTIES);
            (
                "relation".to_string(),
                format!(
                    r#"{{"relation":{{"data_source_id":"{target}","type":"dual_property","dual_property":{{"synced_property_id":"{synced}","synced_property_name":"x"}}}}}}"#
                ),
            )
        }
    }
}

/// One random write to a random source table, and the name of the write.
fn random_write(random: &mut Generator) -> (&'static str, String) {
    let page = random.id("page", PAGES);
    let source = random.id("source", DATA_SOURCES);
    let property = random.id("property", PROPERTIES);
    let block = random.id("block", BLOCKS);
    let thread = random.id("thread", THREADS);
    let comment = random.id("comment", COMMENTS);
    let asset = random.id("asset", ASSETS);
    let words = random.words();
    let time = random.time();
    match random.below(37) {
        0 | 1 => (
            "insert page",
            format!(
                "INSERT OR IGNORE INTO notes_pages
                    (id, title, parent_type, parent_data_source_id, last_edited_time, icon)
                 VALUES ('{page}', '{words}', {}, '{time}', '{{\"type\":\"emoji\",\"emoji\":\"x\"}}')",
                parent_columns(random)
            ),
        ),
        2 => (
            "rename page",
            format!(
                "UPDATE notes_pages SET title = '{words}', last_edited_time = '{time}'
                 WHERE id = '{page}'"
            ),
        ),
        3 => (
            "touch page",
            format!("UPDATE notes_pages SET last_edited_time = '{time}' WHERE id = '{page}'"),
        ),
        4 => (
            "hide page",
            format!(
                "UPDATE notes_pages SET in_trash = {}, archived = {} WHERE id = '{page}'",
                random.flag(4),
                random.flag(4)
            ),
        ),
        5 => (
            "move page",
            format!(
                "UPDATE notes_pages SET (parent_type, parent_data_source_id) = ({})
                 WHERE id = '{page}'",
                parent_columns(random)
            ),
        ),
        6 => (
            "delete page",
            format!("DELETE FROM notes_pages WHERE id = '{page}'"),
        ),
        7 => (
            "insert alias",
            format!(
                "INSERT OR IGNORE INTO notes_page_aliases
                    (id, page_id, alias, normalized_alias, last_edited_time)
                 SELECT 'alias-{}', id, '{words}', '{words}', '{time}'
                 FROM notes_pages WHERE id = '{page}'",
                random.below(8)
            ),
        ),
        8 => (
            "update alias",
            format!(
                "UPDATE notes_page_aliases SET alias = '{words}',
                    page_id = COALESCE((SELECT id FROM notes_pages WHERE id = '{page}'), page_id)
                 WHERE id = 'alias-{}'",
                random.below(8)
            ),
        ),
        9 => (
            "delete alias",
            format!(
                "DELETE FROM notes_page_aliases WHERE id = 'alias-{}'",
                random.below(8)
            ),
        ),
        10 | 11 => {
            let (value_type, value) = if random.below(2) == 0 {
                ("rich_text", format!(r#"[{{"plain_text":"{words}"}}]"#))
            } else {
                ("select", r#"{"id":"option-0","name":"stored"}"#.to_string())
            };
            (
                "set value",
                format!(
                    "INSERT INTO notes_page_property_values
                        (page_id, property_id, sync_key, value_type, value)
                     SELECT id, '{property}', '{page}:{property}', '{value_type}', '{value}'
                     FROM notes_pages WHERE id = '{page}'
                     ON CONFLICT (page_id, property_id) DO UPDATE SET
                        value_type = excluded.value_type, value = excluded.value"
                ),
            )
        }
        12 => (
            "delete value",
            format!("DELETE FROM notes_page_property_values WHERE page_id = '{page}'"),
        ),
        13 | 14 => (
            "cache rollup",
            format!(
                "INSERT INTO notes_data_source_rollup_cache
                    (source_page_id, source_data_source_id, source_property_id,
                     source_property_name, relation_property_id, rollup_property_id,
                     target_data_source_id, value, computed_time)
                 SELECT page.id, page.parent_data_source_id, '{property}', 'x', 'x', 'x',
                        page.parent_data_source_id,
                        '{{\"id\":\"{property}\",\"type\":\"rollup\",\"rollup\":{{\"type\":\"number\",\"number\":{}}}}}',
                        '{time}'
                 FROM notes_pages AS page
                 WHERE page.id = '{page}' AND page.parent_data_source_id IS NOT NULL
                 ON CONFLICT (source_page_id, source_property_id) DO UPDATE SET
                    value = excluded.value, computed_time = excluded.computed_time,
                    source_data_source_id = excluded.source_data_source_id",
                random.below(100)
            ),
        ),
        15 => (
            "clear rollups",
            format!(
                "DELETE FROM notes_data_source_rollup_cache WHERE source_data_source_id = '{source}'"
            ),
        ),
        16..=18 => (
            "relate pages",
            format!(
                "INSERT OR IGNORE INTO notes_relation_edges
                    (source_page_id, source_property_id, target_page_id, sync_key, created_time)
                 SELECT source.id, '{property}', target.id,
                        source.id || ':{property}:' || target.id, '{time}'
                 FROM notes_pages AS source, notes_pages AS target
                 WHERE source.id = '{page}' AND target.id = '{}'",
                random.id("page", PAGES)
            ),
        ),
        19 => (
            "unrelate pages",
            format!("DELETE FROM notes_relation_edges WHERE target_page_id = '{page}'"),
        ),
        20 | 21 => {
            // A third of the blocks stand for a child page, whose id and title they share.
            let (id, block_type) = if random.below(3) == 0 {
                (random.id("page", PAGES), "child_page")
            } else {
                (block, "paragraph")
            };
            (
                "insert block",
                format!(
                    "INSERT OR IGNORE INTO notes_blocks
                        (id, page_id, parent_type, parent_page_id, type, text, plain_text,
                         order_key, last_edited_time)
                     SELECT '{id}', id, 'page_id', id, '{block_type}',
                            '{{\"rich_text\":[{{\"plain_text\":\"{words}\"}}]}}', '{words}', 'a0', '{time}'
                     FROM notes_pages WHERE id = '{page}'"
                ),
            )
        }
        22 => (
            "edit block",
            format!(
                "UPDATE notes_blocks SET plain_text = '{words}', last_edited_time = '{time}',
                    in_trash = {}, type = '{}'
                 WHERE id = '{block}'",
                random.flag(4),
                ["paragraph", "quote", "file"][random.below(3)]
            ),
        ),
        23 => (
            "move block",
            format!(
                "UPDATE notes_blocks SET page_id = '{page}', parent_page_id = '{page}'
                 WHERE id = '{block}' AND EXISTS (SELECT 1 FROM notes_pages WHERE id = '{page}')"
            ),
        ),
        24 => (
            "delete block",
            format!("DELETE FROM notes_blocks WHERE id = '{block}'"),
        ),
        25 => (
            "open block",
            format!(
                "INSERT INTO notes_block_view_state (block_id, open)
                 SELECT id, 1 FROM notes_blocks WHERE id = '{block}'
                 ON CONFLICT (block_id) DO UPDATE SET open = 1 - open"
            ),
        ),
        26 => (
            "insert thread",
            format!(
                "INSERT OR IGNORE INTO notes_comment_threads (id, page_id, parent_type, parent_page_id)
                 SELECT '{thread}', id, 'page_id', id FROM notes_pages WHERE id = '{page}'"
            ),
        ),
        27 => (
            "move thread",
            format!(
                "UPDATE notes_comment_threads SET page_id = '{page}', parent_page_id = '{page}'
                 WHERE id = '{thread}' AND EXISTS (SELECT 1 FROM notes_pages WHERE id = '{page}')"
            ),
        ),
        28 | 29 => {
            let display_name = if random.below(2) == 0 {
                "NULL".to_string()
            } else {
                format!("'{{\"type\":\"custom\",\"resolved_name\":\"{words}\"}}'")
            };
            (
                "write comment",
                format!(
                    "INSERT INTO notes_comments
                        (id, thread_id, rich_text, plain_text, created_by, display_name,
                         last_edited_time)
                     SELECT '{comment}', id, '[]', '{words}', 'me', {display_name}, '{time}'
                     FROM notes_comment_threads WHERE id = '{thread}'
                     ON CONFLICT (id) DO UPDATE SET plain_text = excluded.plain_text"
                ),
            )
        }
        30 => (
            "delete comment",
            format!("DELETE FROM notes_comments WHERE id = '{comment}'"),
        ),
        31 => (
            "write asset",
            format!(
                "INSERT INTO notes_assets
                    (id, asset_path, kind, source_type, original_name, content_type, byte_size,
                     sha256, updated_at)
                 VALUES ('{asset}', 'notes/files/{asset}', 'file', 'local_upload', '{words}',
                         'text/plain', 1, '0', '{time}')
                 ON CONFLICT (id) DO UPDATE SET
                    original_name = excluded.original_name, updated_at = excluded.updated_at"
            ),
        ),
        32 => {
            let (table, owner_type, owner, column, role) = match random.below(3) {
                0 => ("notes_blocks", "block", block, "block_id", "block_file"),
                1 => (
                    "notes_pages",
                    "page",
                    page.clone(),
                    "property_id",
                    "page_icon",
                ),
                _ => (
                    "notes_comments",
                    "comment",
                    comment,
                    "comment_id",
                    "comment_attachment",
                ),
            };
            let page = if table == "notes_comments" {
                format!("(SELECT id FROM notes_pages WHERE id = '{page}')")
            } else if table == "notes_blocks" {
                "owner.page_id".to_string()
            } else {
                "owner.id".to_string()
            };
            (
                "refer to asset",
                format!(
                    "INSERT OR IGNORE INTO notes_asset_references
                        (asset_id, owner_type, owner_id, page_id, {column}, role, updated_at)
                     SELECT asset.id, '{owner_type}', owner.id, {page}, owner.id, '{role}', '{time}'
                     FROM notes_assets AS asset, {table} AS owner
                     WHERE asset.id = '{asset}' AND owner.id = '{owner}'"
                ),
            )
        }
        33 => (
            "drop asset references",
            format!("DELETE FROM notes_asset_references WHERE asset_id = '{asset}'"),
        ),
        34 => {
            let (property_type, config) = property_shape(random);
            (
                "write property",
                format!(
                    "INSERT INTO notes_data_source_properties
                        (data_source_id, property_id, sync_key, name, type, config, order_key)
                     SELECT id, '{property}', '{source}:{property}', '{words}', '{property_type}',
                            '{config}', 'a0'
                     FROM notes_data_sources WHERE id = '{source}'
                     ON CONFLICT (data_source_id, property_id) DO UPDATE SET
                        name = excluded.name, type = excluded.type, config = excluded.config"
                ),
            )
        }
        35 => match random.below(3) {
            0 => (
                "delete property",
                format!(
                    "DELETE FROM notes_data_source_properties
                     WHERE data_source_id = '{source}' AND property_id = '{property}'"
                ),
            ),
            1 => (
                "write option",
                format!(
                    "INSERT INTO notes_data_source_property_options
                        (data_source_id, property_id, option_id, sync_key, property_key, name,
                         position)
                     SELECT data_source_id, property_id, 'option-0', sync_key || ':0', sync_key,
                            '{words}', 'a0'
                     FROM notes_data_source_properties
                     WHERE data_source_id = '{source}' AND property_id = '{property}'
                     ON CONFLICT (data_source_id, property_id, option_id)
                     DO UPDATE SET name = excluded.name"
                ),
            ),
            _ => (
                "rename local author",
                format!(
                    "INSERT INTO vault_preferences (key, value, updated_at)
                     VALUES ('{}', '\"{words}\"', '{time}')
                     ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                    crate::local_user::PROFILE_DISPLAY_NAME_PREFERENCE_KEY
                ),
            ),
        },
        _ => match random.below(3) {
            0 => (
                "hide data source",
                format!(
                    "UPDATE notes_data_sources SET in_trash = {} WHERE id = '{source}'",
                    random.flag(3)
                ),
            ),
            1 => (
                "hide database",
                format!(
                    "UPDATE notes_databases SET in_trash = {} WHERE id = '{}'",
                    random.flag(3),
                    source.replace("source", "database")
                ),
            ),
            _ => (
                "touch data source",
                format!(
                    "UPDATE notes_data_sources SET last_edited_time = '{time}' WHERE id = '{source}'"
                ),
            ),
        },
    }
}

type Entry = (
    (String, String, String, Option<String>, Option<String>),
    (
        Option<String>,
        Option<String>,
        Option<String>,
        String,
        String,
        String,
        String,
    ),
);

/// Every entry with the full text row stored under its rowid, then each word's ranked matches.
async fn index_contents(
    connection: &mut SqliteConnection,
) -> (Vec<Entry>, Vec<Vec<(String, f64)>>) {
    type Core = (String, String, String, Option<String>, Option<String>);
    type Text = (
        Option<String>,
        Option<String>,
        Option<String>,
        String,
        String,
        String,
        String,
    );
    let cores: Vec<Core> = sqlx::query_as(
        "SELECT id, source_type, page_id, block_id, comment_id
         FROM notes_search_index ORDER BY id",
    )
    .fetch_all(&mut *connection)
    .await
    .unwrap();
    let texts: Vec<Text> = sqlx::query_as(
        "SELECT property_id, target_page_id, block_type, title, body, metadata,
                source_last_edited_time
         FROM notes_search_index ORDER BY id",
    )
    .fetch_all(&mut *connection)
    .await
    .unwrap();
    let mismatched: i64 = sqlx::query_scalar(
        "SELECT (SELECT COUNT(*) FROM notes_search_index) + (SELECT COUNT(*) FROM notes_search_fts)
              - 2 * (SELECT COUNT(*)
                     FROM notes_search_index AS entry
                     JOIN notes_search_fts AS text ON text.rowid = entry.search_rowid
                     WHERE text.index_id = entry.id AND text.title = entry.title
                       AND text.body = entry.body AND text.metadata = entry.metadata)",
    )
    .fetch_one(&mut *connection)
    .await
    .unwrap();
    assert_eq!(mismatched, 0, "every entry has exactly its full text row");
    let mut ranked = Vec::new();
    for word in WORDS {
        ranked.push(
            sqlx::query_as(
                "SELECT index_id, bm25(notes_search_fts, 3.0, 1.5, 0.7) AS rank
                 FROM notes_search_fts WHERE notes_search_fts MATCH ? ORDER BY rank, index_id",
            )
            .bind(word)
            .fetch_all(&mut *connection)
            .await
            .unwrap(),
        );
    }
    (cores.into_iter().zip(texts).collect(), ranked)
}

/// Every page of results for one word, as the search command returns them.
async fn all_results(pool: &SqlitePool, word: &str) -> Vec<String> {
    let mut pages = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let window = search_window(pool, word, Some(5), true, cursor.as_deref())
            .await
            .unwrap();
        let window = serde_json::to_value(window).unwrap();
        cursor = window["next_cursor"].as_str().map(str::to_string);
        pages.push(window["results"].to_string());
        if cursor.is_none() {
            return pages;
        }
    }
}

#[test]
fn queued_updates_equal_a_full_build_after_random_edits() {
    crate::test_block_on(async {
        let mut writes = BTreeMap::<&str, u64>::new();
        for seed in 1..=8 {
            let mut random = Generator(0x9e37_79b9_7f4a_7c15 ^ (seed * 7919));
            let pool = indexed_pool().await;
            execute(
                &pool,
                "INSERT INTO notes_pages (id, title) VALUES ('host', 'host')",
            )
            .await;
            for index in 0..DATA_SOURCES {
                execute(
                    &pool,
                    &format!(
                        "INSERT INTO notes_blocks (id, page_id, parent_type, parent_page_id, type, order_key)
                         VALUES ('anchor-{index}', 'host', 'page_id', 'host', 'child_database', 'a{index}');
                         INSERT INTO notes_databases (id, block_id, parent_page_id)
                         VALUES ('database-{index}', 'anchor-{index}', 'host');
                         INSERT INTO notes_data_sources (id, database_id) VALUES ('source-{index}', 'database-{index}')"
                    ),
                )
                .await;
                for property in 0..PROPERTIES {
                    let (property_type, config) = property_shape(&mut random);
                    execute(
                        &pool,
                        &format!(
                            "INSERT INTO notes_data_source_properties
                                (data_source_id, property_id, sync_key, name, type, config, order_key)
                             VALUES ('source-{index}', 'property-{property}',
                                     'source-{index}:property-{property}', 'Name {property}',
                                     '{property_type}', '{config}', 'a0')"
                        ),
                    )
                    .await;
                }
            }
            for round in 0..120 {
                for _ in 0..1 + random.below(8) {
                    // Sync writes rows while the engine applies, and those count as edits too.
                    execute(
                        &pool,
                        &format!("UPDATE sync_apply_state SET applying = {}", random.below(2)),
                    )
                    .await;
                    let (name, sql) = random_write(&mut random);
                    *writes.entry(name).or_default() += execute(&pool, &sql).await;
                }
                ensure_current(&pool).await.unwrap();
                let mut tx = pool.begin().await.unwrap();
                let kept = index_contents(&mut tx).await;
                let author = crate::local_user::local_author_name(&mut tx).await.unwrap();
                build_everything(&mut tx, &author).await.unwrap();
                let built = index_contents(&mut tx).await;
                tx.rollback().await.unwrap();
                assert_eq!(kept, built, "seed {seed}, round {round}");
            }
            let mut kept = Vec::new();
            for word in WORDS {
                kept.push(all_results(&pool, word).await);
            }
            rebuild_index(&pool).await.unwrap();
            for (word, kept) in WORDS.into_iter().zip(kept) {
                assert_eq!(kept, all_results(&pool, word).await, "seed {seed}, {word}");
            }
        }
        for (name, rows) in &writes {
            assert!(*rows >= 5, "{name} changed only {rows} rows");
        }
        assert_eq!(writes.len(), 34, "every kind of write ran: {writes:?}");
    });
}

#[test]
fn a_search_writes_only_the_entries_an_edit_changed() {
    crate::test_block_on(async {
        let pool = indexed_pool().await;
        execute(
            &pool,
            "INSERT INTO notes_pages (id, title) VALUES ('page-0', 'alpha'), ('page-1', 'bravo');
             INSERT INTO notes_blocks (id, page_id, parent_type, parent_page_id, plain_text, order_key)
             WITH RECURSIVE ids(n) AS (SELECT 0 UNION ALL SELECT n + 1 FROM ids WHERE n < 40)
             SELECT 'block-' || n, 'page-0', 'page_id', 'page-0', 'cedar', 'a0' FROM ids",
        )
        .await;
        assert_eq!(search(&pool, "alpha", None, false).await.unwrap().len(), 1);
        execute(
            &pool,
            "CREATE TEMP TABLE written (id TEXT);
             CREATE TEMP TRIGGER t_insert AFTER INSERT ON notes_search_index
                BEGIN INSERT INTO written VALUES (NEW.id); END;
             CREATE TEMP TRIGGER t_update AFTER UPDATE ON notes_search_index
                BEGIN INSERT INTO written VALUES (NEW.id); END;",
        )
        .await;

        assert_eq!(search(&pool, "alpha", None, false).await.unwrap().len(), 1);
        execute(
            &pool,
            "UPDATE notes_blocks SET plain_text = 'delta' WHERE id = 'block-7'",
        )
        .await;
        assert_eq!(search(&pool, "delta", None, false).await.unwrap().len(), 1);

        let written: Vec<String> = sqlx::query_scalar("SELECT id FROM written")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert_eq!(written, ["block:block-7"]);
    });
}
