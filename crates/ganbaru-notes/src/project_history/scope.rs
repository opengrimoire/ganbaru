//! Loads the Notes rows that belong to one project.
//!
//! The closure starts at the project's folders and pages and follows blocks, databases, data
//! sources, and the pages nested in any of them. Every step reads through an index, so the cost
//! follows the size of the project and not the size of the vault.

#[cfg(test)]
mod full_scan;
#[cfg(test)]
mod tests;

use crate::transfers::json_graph_export::selected_table_rows;
use serde_json::Value;
use sqlx::{Sqlite, SqlitePool, Transaction};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, PartialEq)]
pub(super) struct ProjectHistoryGraph {
    pub(super) rows_by_table: BTreeMap<String, Vec<Value>>,
    pub(super) asset_ids: Vec<String>,
    pub(super) page_count: i64,
    pub(super) active_page_count: i64,
    pub(super) archived_page_count: i64,
    pub(super) deleted_page_count: i64,
}

impl ProjectHistoryGraph {
    fn new(rows_by_table: BTreeMap<String, Vec<Value>>, asset_ids: Vec<String>) -> Self {
        let pages = rows_by_table
            .get("notes_pages")
            .map(Vec::as_slice)
            .unwrap_or_default();
        let flag = |page: &Value, key: &str| page.get(key).and_then(Value::as_i64);
        let count = |matches: &dyn Fn(&Value) -> bool| {
            pages.iter().filter(|page| matches(page)).count() as i64
        };
        Self {
            page_count: pages.len() as i64,
            active_page_count: count(&|page| {
                flag(page, "in_trash") == Some(0) && flag(page, "archived") == Some(0)
            }),
            archived_page_count: count(&|page| flag(page, "archived") == Some(1)),
            deleted_page_count: count(&|page| flag(page, "in_trash") == Some(1)),
            asset_ids,
            rows_by_table,
        }
    }
}

/// Which id list of the closure a table is selected by.
#[derive(Clone, Copy)]
enum ScopeKey {
    Projects,
    Pages,
    Databases,
    DataSources,
    Assets,
}

/// How the rows of one table belong to the project.
struct ScopedTable {
    name: &'static str,
    /// Condition over the id list bound as `?1`.
    predicate: &'static str,
    key: ScopeKey,
    /// Order of rows that tie on the exported order, matching the order of a whole table export.
    tie_break: &'static str,
}

const fn scoped(name: &'static str, predicate: &'static str, key: ScopeKey) -> ScopedTable {
    ScopedTable {
        name,
        predicate,
        key,
        tie_break: "",
    }
}

const IN_LIST: &str = "SELECT value FROM json_each(?1)";

/// Tables selected by one id list. `{ids}` stands for the bound list.
const SCOPED_TABLES: [ScopedTable; 22] = [
    scoped("notes_folders", "project_id IN ({ids})", ScopeKey::Projects),
    scoped("notes_pages", "id IN ({ids})", ScopeKey::Pages),
    scoped("notes_page_aliases", "page_id IN ({ids})", ScopeKey::Pages),
    scoped(
        "notes_page_property_values",
        "page_id IN ({ids})",
        ScopeKey::Pages,
    ),
    ScopedTable {
        name: "notes_page_notification_settings",
        predicate: "page_id IN ({ids})",
        key: ScopeKey::Pages,
        tie_break: "person_id",
    },
    scoped("notes_blocks", "page_id IN ({ids})", ScopeKey::Pages),
    scoped("notes_suggestions", "page_id IN ({ids})", ScopeKey::Pages),
    scoped(
        "notes_mention_notifications",
        "page_id IN ({ids})",
        ScopeKey::Pages,
    ),
    scoped(
        "notes_relation_edges",
        "rowid IN (
             SELECT edge.rowid FROM notes_relation_edges edge
             WHERE edge.source_page_id IN ({ids})
             UNION
             SELECT edge.rowid FROM notes_relation_edges edge
             WHERE edge.target_page_id IN ({ids})
         )",
        ScopeKey::Pages,
    ),
    scoped(
        "notes_comment_threads",
        "page_id IN ({ids})",
        ScopeKey::Pages,
    ),
    ScopedTable {
        name: "notes_comment_thread_anchors",
        predicate: "thread_id IN (
             SELECT id FROM notes_comment_threads WHERE page_id IN ({ids})
         )",
        key: ScopeKey::Pages,
        tie_break: "block_id, rowid",
    },
    scoped(
        "notes_comment_thread_reads",
        "thread_id IN (
             SELECT id FROM notes_comment_threads WHERE page_id IN ({ids})
         )",
        ScopeKey::Pages,
    ),
    scoped(
        "notes_comment_thread_mutes",
        "thread_id IN (
             SELECT id FROM notes_comment_threads WHERE page_id IN ({ids})
         )",
        ScopeKey::Pages,
    ),
    scoped(
        "notes_comments",
        "thread_id IN (
             SELECT id FROM notes_comment_threads WHERE page_id IN ({ids})
         )",
        ScopeKey::Pages,
    ),
    ScopedTable {
        name: "notes_comment_reactions",
        predicate: "comment_id IN (
             SELECT comment.id
             FROM json_each(?1) page
             CROSS JOIN notes_comment_threads thread ON thread.page_id = page.value
             CROSS JOIN notes_comments comment ON comment.thread_id = thread.id
         )",
        key: ScopeKey::Pages,
        tie_break: "rowid",
    },
    scoped("notes_databases", "id IN ({ids})", ScopeKey::Databases),
    scoped("notes_data_sources", "id IN ({ids})", ScopeKey::DataSources),
    scoped(
        "notes_data_source_properties",
        "data_source_id IN ({ids})",
        ScopeKey::DataSources,
    ),
    scoped(
        "notes_data_source_property_options",
        "data_source_id IN ({ids})",
        ScopeKey::DataSources,
    ),
    scoped(
        "notes_data_source_templates",
        "data_source_id IN ({ids})",
        ScopeKey::DataSources,
    ),
    ScopedTable {
        name: "notes_data_source_template_blocks",
        predicate: "template_id IN (
             SELECT id FROM notes_data_source_templates WHERE data_source_id IN ({ids})
         )",
        key: ScopeKey::DataSources,
        tie_break: "rowid",
    },
    scoped("notes_assets", "id IN ({ids})", ScopeKey::Assets),
];

/// Views belong to the project through their database or through their data source.
const DATABASE_VIEWS: &str = "rowid IN (
     SELECT view.rowid FROM notes_database_views view
     WHERE view.database_id IN (SELECT value FROM json_each(?1))
     UNION
     SELECT view.rowid FROM notes_database_views view
     WHERE view.data_source_id IN (SELECT value FROM json_each(?2))
 )";

/// Asset references owned by a page, block, comment, or data source of the project.
const ASSET_REFERENCES: &str = "rowid IN (
     SELECT reference.rowid
     FROM json_each(?1) page
     CROSS JOIN notes_asset_references reference ON reference.page_id = page.value
     UNION
     SELECT reference.rowid
     FROM json_each(?1) page
     CROSS JOIN notes_blocks block ON block.page_id = page.value
     CROSS JOIN notes_asset_references reference ON reference.block_id = block.id
     UNION
     SELECT reference.rowid
     FROM json_each(?1) page
     CROSS JOIN notes_comment_threads thread ON thread.page_id = page.value
     CROSS JOIN notes_comments comment ON comment.thread_id = thread.id
     CROSS JOIN notes_asset_references reference ON reference.comment_id = comment.id
     UNION
     SELECT reference.rowid
     FROM json_each(?2) source
     CROSS JOIN notes_asset_references reference ON reference.data_source_id = source.value
 )";

/// Pages that belong to the project directly or through one of its folders.
const ROOT_PAGES: &str = "SELECT id FROM notes_pages WHERE project_id = ?1
     UNION
     SELECT page.id
     FROM notes_folders folder
     CROSS JOIN notes_pages page ON page.folder_id = folder.id
     WHERE folder.project_id = ?1";

/// Databases held by the blocks or pages of a page list. The page and block columns decide, so
/// every parent type is searched.
const DATABASES_OF_PAGES: &str = "SELECT held.id
     FROM json_each(?1) page
     CROSS JOIN notes_blocks block ON block.page_id = page.value
     CROSS JOIN notes_databases held ON held.id = block.id
     UNION
     SELECT held.id
     FROM json_each(?1) page
     CROSS JOIN notes_databases held
         ON held.parent_type IN ('page_id', 'block_id') AND held.parent_page_id = page.value
     UNION
     SELECT held.id
     FROM json_each(?1) page
     CROSS JOIN notes_blocks block ON block.page_id = page.value
     CROSS JOIN notes_databases held ON held.parent_block_id = block.id";

const DATA_SOURCES_OF_DATABASES: &str = "SELECT source.id
     FROM json_each(?1) held
     CROSS JOIN notes_data_sources source ON source.database_id = held.value";

/// Pages nested directly in a page list, in their blocks, or in a data source list.
const PAGES_OF_PARENTS: &str = "SELECT child.id
     FROM json_each(?1) page
     CROSS JOIN notes_pages child
         ON child.parent_type IN ('workspace', 'page_id', 'block_id', 'data_source_id')
         AND child.parent_page_id = page.value
     UNION
     SELECT child.id
     FROM json_each(?1) page
     CROSS JOIN notes_blocks block ON block.page_id = page.value
     CROSS JOIN notes_pages child ON child.parent_block_id = block.id
     UNION
     SELECT child.id
     FROM json_each(?2) source
     CROSS JOIN notes_pages child ON child.parent_data_source_id = source.value";

fn id_list<'a>(ids: impl IntoIterator<Item = &'a String>) -> Result<String, String> {
    serde_json::to_string(&ids.into_iter().collect::<Vec<_>>())
        .map_err(|e| format!("serialize Notes history scope: {e}"))
}

async fn select_ids(
    tx: &mut Transaction<'_, Sqlite>,
    sql: &'static str,
    binds: &[&str],
) -> Result<Vec<String>, String> {
    let mut query = sqlx::query_scalar::<_, String>(sql);
    for bind in binds {
        query = query.bind(*bind);
    }
    query
        .fetch_all(&mut **tx)
        .await
        .map_err(|e| format!("resolve Notes history scope: {e}"))
}

/// Adds ids to a set and returns the ones that were new.
fn add_new(known: &mut BTreeSet<String>, found: Vec<String>) -> Vec<String> {
    found
        .into_iter()
        .filter(|id| known.insert(id.clone()))
        .collect()
}

pub(super) async fn load_project_graph(
    pool: &SqlitePool,
    project_id: &str,
) -> Result<ProjectHistoryGraph, String> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| format!("begin Notes history scope: {e}"))?;
    let exists: Option<i64> = sqlx::query_scalar("SELECT 1 FROM projects WHERE id = ?")
        .bind(project_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| format!("load Notes history project: {e}"))?;
    if exists.is_none() {
        return Err("project not found".to_string());
    }

    let mut page_ids = BTreeSet::new();
    let mut database_ids = BTreeSet::new();
    let mut data_source_ids = BTreeSet::new();
    let roots = select_ids(&mut tx, ROOT_PAGES, &[project_id]).await?;
    let mut frontier = add_new(&mut page_ids, roots);
    while !frontier.is_empty() {
        let pages = id_list(&frontier)?;
        let databases = select_ids(&mut tx, DATABASES_OF_PAGES, &[&pages]).await?;
        let databases = id_list(&add_new(&mut database_ids, databases))?;
        let sources = select_ids(&mut tx, DATA_SOURCES_OF_DATABASES, &[&databases]).await?;
        let sources = id_list(&add_new(&mut data_source_ids, sources))?;
        let children = select_ids(&mut tx, PAGES_OF_PARENTS, &[&pages, &sources]).await?;
        frontier = add_new(&mut page_ids, children);
    }

    let pages = id_list(&page_ids)?;
    let databases = id_list(&database_ids)?;
    let data_sources = id_list(&data_source_ids)?;
    let mut rows_by_table = BTreeMap::new();
    let references = selected_table_rows(
        &mut tx,
        "notes_asset_references",
        ASSET_REFERENCES,
        "",
        &[&pages, &data_sources],
    )
    .await?;
    let asset_ids = references
        .iter()
        .filter_map(|reference| reference.get("asset_id").and_then(Value::as_str))
        .map(ToOwned::to_owned)
        .collect::<BTreeSet<_>>();
    let assets = id_list(&asset_ids)?;
    let projects = id_list([&project_id.to_string()])?;
    let views = selected_table_rows(
        &mut tx,
        "notes_database_views",
        DATABASE_VIEWS,
        "",
        &[&databases, &data_sources],
    )
    .await?;
    rows_by_table.insert("notes_asset_references".to_string(), references);
    rows_by_table.insert("notes_database_views".to_string(), views);
    for table in &SCOPED_TABLES {
        let ids = match table.key {
            ScopeKey::Projects => &projects,
            ScopeKey::Pages => &pages,
            ScopeKey::Databases => &databases,
            ScopeKey::DataSources => &data_sources,
            ScopeKey::Assets => &assets,
        };
        let rows = selected_table_rows(
            &mut tx,
            table.name,
            &table.predicate.replace("{ids}", IN_LIST),
            table.tie_break,
            &[ids],
        )
        .await?;
        rows_by_table.insert(table.name.to_string(), rows);
    }
    tx.commit()
        .await
        .map_err(|e| format!("finish Notes history scope: {e}"))?;
    rows_by_table.retain(|_, rows| !rows.is_empty());
    Ok(ProjectHistoryGraph::new(
        rows_by_table,
        asset_ids.into_iter().collect(),
    ))
}
