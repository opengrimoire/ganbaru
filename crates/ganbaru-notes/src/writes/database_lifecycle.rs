//! Ownership-aware trash journaling for Notes page and block graphs.

use crate::page_lifecycle::{self, PageMove};
use crate::{data_sources, page_history, project_history};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{AssertSqlSafe, Sqlite, Transaction};
use std::collections::{HashSet, VecDeque};

const JOURNAL_KEY: &str = "__ganbaru_trash";
const MAX_TRASH_OBJECTS: usize = super::database_copy::MAX_COPY_OBJECTS;

/// A restored `child_page` block shows only a live page nested through it, so restoring an older
/// block deletion never shows the block of a page that was trashed or archived since.
const CHILD_PAGE_BLOCK_RESTORABLE_SQL: &str = "(notes_blocks.type <> 'child_page' OR EXISTS (
    SELECT 1 FROM notes_pages WHERE notes_pages.id = notes_blocks.id
      AND notes_pages.child_block_id = notes_blocks.id
      AND notes_pages.in_trash = 0 AND notes_pages.archived = 0))";

#[derive(Clone, Hash, PartialEq, Eq)]
enum TrashObject {
    Page(String),
    Block(String),
    Database(String),
    Source(String),
}

#[derive(Default, Serialize, Deserialize)]
struct TrashJournal {
    token: String,
    pages: Vec<String>,
    blocks: Vec<String>,
    databases: Vec<String>,
    sources: Vec<String>,
}

/// Move an owned block closure to Trash, or restore only records changed by that deletion.
pub(super) async fn set_block_trash(
    tx: &mut Transaction<'_, Sqlite>,
    id: &str,
    in_trash: bool,
) -> Result<(), String> {
    set_graph_trash(tx, TrashObject::Block(id.to_string()), in_trash).await
}

/// Move a page, nested notes, and owned database row graphs together.
pub(super) async fn set_page_trash(
    tx: &mut Transaction<'_, Sqlite>,
    id: &str,
    in_trash: bool,
) -> Result<(), String> {
    set_graph_trash(tx, TrashObject::Page(id.to_string()), in_trash).await
}

/// The root of a trash or restore a caller asks to check before it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoteTrashRoot {
    /// A page, with its nested pages and owned database rows.
    Page(String),
    /// A block, with its child blocks and the pages nested through them.
    Block(String),
}

/// The pages, blocks, databases, and data sources a trash or restore changes, so a caller can
/// check every one before it writes, not only the row it names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NoteTrashCascade {
    /// Pages the operation moves into or out of the trash.
    pub pages: Vec<String>,
    /// Blocks the operation moves into or out of the trash.
    pub blocks: Vec<String>,
    /// Databases the operation moves into or out of the trash.
    pub databases: Vec<String>,
    /// Data sources the operation moves into or out of the trash.
    pub sources: Vec<String>,
}

/// The rows `set_page_trash` or `set_block_trash` would change for `root`, read in a
/// transaction that is rolled back. A root already in the requested state changes nothing.
pub async fn trash_cascade(
    pool: &sqlx::SqlitePool,
    root: &NoteTrashRoot,
    in_trash: bool,
) -> Result<NoteTrashCascade, String> {
    let object = match root {
        NoteTrashRoot::Page(id) => TrashObject::Page(id.trim().to_string()),
        NoteTrashRoot::Block(id) => TrashObject::Block(id.trim().to_string()),
    };
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| format!("begin Notes trash cascade read: {e}"))?;
    let journal = graph_to_change(&mut tx, &object, in_trash).await?;
    tx.rollback()
        .await
        .map_err(|e| format!("end Notes trash cascade read: {e}"))?;
    let (_, _, id) = root_location(&object);
    let root_page = matches!(object, TrashObject::Page(_)).then(|| id.to_string());
    let root_block = matches!(object, TrashObject::Block(_)).then(|| id.to_string());
    let mut cascade = match journal {
        Some(journal) => NoteTrashCascade {
            pages: journal.pages,
            blocks: journal.blocks,
            databases: journal.databases,
            sources: journal.sources,
        },
        None => NoteTrashCascade {
            pages: root_page.into_iter().collect(),
            blocks: root_block.into_iter().collect(),
            ..NoteTrashCascade::default()
        },
    };
    for ids in [
        &mut cascade.pages,
        &mut cascade.blocks,
        &mut cascade.databases,
        &mut cascade.sources,
    ] {
        ids.sort();
        ids.dedup();
    }
    Ok(cascade)
}

/// The graph `set_graph_trash` changes for `root`: the active graph for a trash, the journal
/// or owner graph for a restore, and `None` when a restore touches only the root itself.
async fn graph_to_change(
    tx: &mut Transaction<'_, Sqlite>,
    root: &TrashObject,
    in_trash: bool,
) -> Result<Option<TrashJournal>, String> {
    let (table, column, id) = root_location(root);
    let state: i64 = sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT in_trash FROM {table} WHERE id = ?"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| format!("load Notes trash root: {e}"))?
    .ok_or_else(|| "Notes trash target not found".to_string())?;
    if in_trash {
        if state != 0 {
            return Ok(Some(TrashJournal::default()));
        }
        return collect_graph(tx, root.clone(), None).await.map(Some);
    }
    if let Some(column) = column {
        let journal = read_metadata(tx, table, column, id)
            .await?
            .get(JOURNAL_KEY)
            .cloned()
            .map(serde_json::from_value::<TrashJournal>)
            .transpose()
            .map_err(|e| format!("parse Notes trash journal: {e}"))?;
        if let Some(journal) = journal {
            validate_journal(&journal)?;
            return Ok(Some(journal));
        }
    }
    match root_trash_owner(tx, root).await? {
        Some(token) => collect_graph(tx, root.clone(), Some(&token))
            .await
            .map(Some),
        None => Ok(None),
    }
}

async fn set_graph_trash(
    tx: &mut Transaction<'_, Sqlite>,
    root: TrashObject,
    in_trash: bool,
) -> Result<(), String> {
    let (table, column, id) = root_location(&root);
    let state: i64 = sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT in_trash FROM {table} WHERE id = ?"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| format!("load Notes trash root: {e}"))?
    .ok_or_else(|| "Notes trash target not found".to_string())?;
    let mut metadata = match column {
        Some(column) => read_metadata(tx, table, column, id).await?,
        None => Value::Object(serde_json::Map::new()),
    };
    if in_trash {
        if state != 0 {
            return Ok(());
        }
        let mut journal = collect_graph(tx, root.clone(), None).await?;
        journal.token = super::ids::new_note_id(tx, &mut HashSet::new()).await?;
        let since = page_lifecycle::lifecycle_now_tx(tx).await?;
        for page in &journal.pages {
            page_history::record_page_snapshot_tx(tx, page, "trash_page").await?;
            project_history::mark_page_dirty_tx(tx, page, "Trash Notes content", true).await?;
            // A trashed root page forgets its archive, while a nested page keeps its own
            // archive choice and returns to Archive when the deletion is restored.
            let keep_archive = !matches!(&root, TrashObject::Page(root_id) if root_id == page);
            let request = PageMove::Trash {
                owner: Some(journal.token.clone()),
                since: since.clone(),
                keep_archive,
            };
            page_lifecycle::move_page_lifecycle_tx(tx, page, &request).await?;
            data_sources::rollups::invalidate_rollup_cache_for_page_tx(tx, page).await?;
        }
        for block in &journal.blocks {
            sqlx::query("UPDATE notes_blocks SET in_trash = 1, trash_owner = ?,
                last_edited_time = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ? AND in_trash = 0")
                .bind(&journal.token).bind(block).execute(&mut **tx).await
                .map_err(|e| format!("trash owned Notes block: {e}"))?;
        }
        for database in &journal.databases {
            sqlx::query("UPDATE notes_databases SET in_trash = 1,
                last_edited_time = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ? AND in_trash = 0")
                .bind(database).execute(&mut **tx).await.map_err(|e| format!("trash Notes database shell: {e}"))?;
        }
        for source in &journal.sources {
            sqlx::query("UPDATE notes_data_sources SET in_trash = 1,
                last_edited_time = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ? AND in_trash = 0")
                .bind(source).execute(&mut **tx).await.map_err(|e| format!("trash owned Notes database source: {e}"))?;
        }
        // The journal lists only active records changed by this operation. Page roots keep no
        // journal: their trash owner token finds the same graph on restore.
        if let Some(column) = column {
            metadata[JOURNAL_KEY] = serde_json::to_value(&journal)
                .map_err(|e| format!("serialize Notes trash journal: {e}"))?;
            write_metadata(tx, table, column, id, &metadata).await?;
        }
    } else {
        let journal = metadata
            .get(JOURNAL_KEY)
            .cloned()
            .map(serde_json::from_value::<TrashJournal>)
            .transpose()
            .map_err(|e| format!("parse Notes trash journal: {e}"))?;
        if let (Some(journal), Some(column)) = (journal, column) {
            validate_journal(&journal)?;
            restore_journal(tx, &journal).await?;
            metadata = read_metadata(tx, table, column, id).await?;
            if let Some(object) = metadata.as_object_mut() {
                object.remove(JOURNAL_KEY);
            }
            write_metadata(tx, table, column, id, &metadata).await?;
        } else if let Some(token) = root_trash_owner(tx, &root).await? {
            let mut journal = collect_graph(tx, root.clone(), Some(&token)).await?;
            journal.token = token;
            validate_journal(&journal)?;
            restore_journal(tx, &journal).await?;
        } else {
            // History restoration and page moves can trash individual records without a graph journal.
            // Restore only that record, preserving independently trashed descendants.
            if table == "notes_pages" {
                let request = PageMove::Restore { owner: None };
                page_lifecycle::move_page_lifecycle_tx(tx, id, &request).await?;
            } else {
                let child_page_guard = if table == "notes_blocks" {
                    format!(" AND {CHILD_PAGE_BLOCK_RESTORABLE_SQL}")
                } else {
                    String::new()
                };
                sqlx::query(AssertSqlSafe(format!(
                    "UPDATE {table} SET in_trash = 0,
                    last_edited_time = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ?{child_page_guard}"
                )))
                .bind(id)
                .execute(&mut **tx)
                .await
                .map_err(|e| format!("restore individual Notes trash root: {e}"))?;
            }
        }
    }
    Ok(())
}

/// Read the deletion token stored on a trashed page or block root.
async fn root_trash_owner(
    tx: &mut Transaction<'_, Sqlite>,
    root: &TrashObject,
) -> Result<Option<String>, String> {
    let table = match root {
        TrashObject::Page(_) => "notes_pages",
        TrashObject::Block(_) => "notes_blocks",
        TrashObject::Database(_) | TrashObject::Source(_) => return Ok(None),
    };
    let (_, _, id) = root_location(root);
    let owner: Option<Option<String>> = sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT trash_owner FROM {table} WHERE id = ?"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| format!("load Notes trash owner: {e}"))?;
    Ok(owner.flatten())
}

/// The table of a trash graph object and the JSON column that holds its trash journal when it is
/// the root. Only block roots keep a journal: page roots restore through their trash owner token,
/// and databases and sources are trashed only as part of a page or block graph.
fn root_location(root: &TrashObject) -> (&'static str, Option<&'static str>, &str) {
    match root {
        TrashObject::Page(id) => ("notes_pages", None, id),
        TrashObject::Block(id) => ("notes_blocks", Some("attrs"), id),
        TrashObject::Database(id) => ("notes_databases", None, id),
        TrashObject::Source(id) => ("notes_data_sources", None, id),
    }
}

/// Reads the JSON metadata column that holds a trash root's journal.
async fn read_metadata(
    tx: &mut Transaction<'_, Sqlite>,
    table: &str,
    column: &str,
    id: &str,
) -> Result<Value, String> {
    let raw: String = sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT {column} FROM {table} WHERE id = ?"
    )))
    .bind(id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| format!("load Notes trash metadata: {e}"))?;
    serde_json::from_str(&raw).map_err(|e| format!("parse Notes trash metadata: {e}"))
}

async fn write_metadata(
    tx: &mut Transaction<'_, Sqlite>,
    table: &str,
    column: &str,
    id: &str,
    value: &Value,
) -> Result<(), String> {
    sqlx::query(AssertSqlSafe(format!(
        "UPDATE {table} SET {column} = ? WHERE id = ?"
    )))
    .bind(value.to_string())
    .bind(id)
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("save Notes trash metadata: {e}"))?;
    Ok(())
}

async fn collect_graph(
    tx: &mut Transaction<'_, Sqlite>,
    root: TrashObject,
    token: Option<&str>,
) -> Result<TrashJournal, String> {
    let mut queue = VecDeque::from([root]);
    let mut seen = HashSet::new();
    let mut journal = TrashJournal::default();
    while let Some(object) = queue.pop_front() {
        if !seen.insert(object.clone()) {
            continue;
        }
        if seen.len() > MAX_TRASH_OBJECTS {
            return Err("Notes trash graph exceeds the object limit".to_string());
        }
        let (table, _, id) = root_location(&object);
        let (state_query, owner) = match (&object, token) {
            (TrashObject::Page(_), Some(_)) => ("in_trash = 1 AND trash_owner = ?".to_string(), true),
            (TrashObject::Block(_), Some(_)) => ("in_trash = 1 AND trash_owner = ?".to_string(), true),
            (TrashObject::Database(_), Some(_)) => ("in_trash = 1 AND EXISTS(SELECT 1 FROM notes_blocks WHERE id = notes_databases.id AND trash_owner = ?)".to_string(), true),
            (TrashObject::Source(_), Some(_)) => ("in_trash = 1 AND EXISTS(SELECT 1 FROM notes_blocks WHERE id = notes_data_sources.database_id AND trash_owner = ?)".to_string(), true),
            _ => ("in_trash = 0".to_string(), false),
        };
        let statement =
            format!("SELECT EXISTS(SELECT 1 FROM {table} WHERE id = ? AND {state_query})");
        let mut query = sqlx::query_scalar::<_, bool>(AssertSqlSafe(statement.as_str())).bind(id);
        if owner {
            query = query.bind(token);
        }
        let active = query
            .fetch_one(&mut **tx)
            .await
            .map_err(|e| format!("check Notes trash graph state: {e}"))?;
        if !active {
            continue;
        }
        match object {
            TrashObject::Page(id) => {
                journal.pages.push(id.clone());
                let blocks = bounded_ids(
                    tx,
                    "SELECT id FROM notes_blocks WHERE page_id = ? AND in_trash = 0 LIMIT ?",
                    &id,
                    token,
                )
                .await?;
                queue.extend(blocks.into_iter().map(TrashObject::Block));
                let children = bounded_ids(
                    tx,
                    "SELECT id FROM notes_pages WHERE parent_page_id = ? AND in_trash = 0 LIMIT ?",
                    &id,
                    token,
                )
                .await?;
                queue.extend(children.into_iter().map(TrashObject::Page));
            }
            TrashObject::Block(id) => {
                journal.blocks.push(id.clone());
                let children = bounded_ids(tx, "SELECT id FROM notes_blocks WHERE parent_block_id = ? AND in_trash = 0 LIMIT ?", &id, token).await?;
                queue.extend(children.into_iter().map(TrashObject::Block));
                let pages = bounded_ids(tx, "SELECT id FROM notes_pages WHERE (parent_block_id = ? OR id = ?) AND in_trash = 0 LIMIT ?", &id, token).await?;
                queue.extend(pages.into_iter().map(TrashObject::Page));
                queue.push_back(TrashObject::Database(id));
            }
            TrashObject::Database(id) => {
                journal.databases.push(id.clone());
                // A linked shell owns no shared source. Its views never widen this traversal.
                let sources = bounded_ids(tx, "SELECT id FROM notes_data_sources WHERE database_id = ? AND in_trash = 0 LIMIT ?", &id, token).await?;
                queue.extend(sources.into_iter().map(TrashObject::Source));
            }
            TrashObject::Source(id) => {
                journal.sources.push(id.clone());
                let rows = bounded_ids(tx, "SELECT id FROM notes_pages WHERE parent_data_source_id = ? AND in_trash = 0 LIMIT ?", &id, token).await?;
                queue.extend(rows.into_iter().map(TrashObject::Page));
            }
        }
    }
    Ok(journal)
}

async fn bounded_ids(
    tx: &mut Transaction<'_, Sqlite>,
    query: &str,
    id: &str,
    token: Option<&str>,
) -> Result<Vec<String>, String> {
    let query = if token.is_some() {
        query.replace("in_trash = 0", "in_trash = 1")
    } else {
        query.to_string()
    };
    let mut request = sqlx::query_scalar::<_, String>(AssertSqlSafe(query.as_str())).bind(id);
    if query.contains("OR id = ?") {
        request = request.bind(id);
    }
    let ids = request
        .bind((MAX_TRASH_OBJECTS + 1) as i64)
        .fetch_all(&mut **tx)
        .await
        .map_err(|e| format!("load owned Notes trash graph: {e}"))?;
    if ids.len() > MAX_TRASH_OBJECTS {
        return Err("Notes trash graph exceeds the object limit".to_string());
    }
    Ok(ids)
}

fn validate_journal(journal: &TrashJournal) -> Result<(), String> {
    crate::validation::require_uuid(&journal.token, "trash token")?;
    let count = journal.pages.len()
        + journal.blocks.len()
        + journal.databases.len()
        + journal.sources.len();
    if count > MAX_TRASH_OBJECTS {
        return Err("Notes trash journal exceeds the object limit".to_string());
    }
    for id in journal
        .pages
        .iter()
        .chain(&journal.blocks)
        .chain(&journal.databases)
        .chain(&journal.sources)
    {
        crate::validation::require_uuid(id, "trash object id")?;
    }
    Ok(())
}

async fn restore_journal(
    tx: &mut Transaction<'_, Sqlite>,
    journal: &TrashJournal,
) -> Result<(), String> {
    // Restore shells and sources only while their owning block still carries this deletion's token.
    for id in &journal.databases {
        sqlx::query(
            "UPDATE notes_databases SET in_trash = 0,
            last_edited_time = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ? AND EXISTS (
            SELECT 1 FROM notes_blocks WHERE id = notes_databases.id AND trash_owner = ?)",
        )
        .bind(id)
        .bind(&journal.token)
        .execute(&mut **tx)
        .await
        .map_err(|e| format!("restore Notes database shell: {e}"))?;
    }
    for id in &journal.sources {
        sqlx::query("UPDATE notes_data_sources SET in_trash = 0,
            last_edited_time = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ? AND EXISTS (
            SELECT 1 FROM notes_blocks WHERE id = notes_data_sources.database_id AND trash_owner = ?)")
            .bind(id).bind(&journal.token).execute(&mut **tx).await.map_err(|e| format!("restore owned Notes data source: {e}"))?;
    }
    let restore = PageMove::Restore {
        owner: Some(journal.token.clone()),
    };
    for id in &journal.pages {
        page_lifecycle::move_page_lifecycle_tx(tx, id, &restore).await?;
        data_sources::rollups::invalidate_rollup_cache_for_page_tx(tx, id).await?;
    }
    for id in &journal.blocks {
        sqlx::query(AssertSqlSafe(format!("UPDATE notes_blocks SET in_trash = 0, trash_owner = NULL,
            last_edited_time = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ? AND trash_owner = ?
            AND {CHILD_PAGE_BLOCK_RESTORABLE_SQL}")))
            .bind(id).bind(&journal.token).execute(&mut **tx).await.map_err(|e| format!("restore owned Notes block: {e}"))?;
    }
    Ok(())
}
