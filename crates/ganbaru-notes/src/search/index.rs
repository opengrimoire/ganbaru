//! Keeps the Notes search index equal to its sources.
//!
//! Triggers queue every changed source in `notes_search_dirty` inside the transaction that
//! changes it, sync apply included. A search first derives the entries of the queued sources
//! again and writes the ones that differ, so its cost follows the edits since the last search
//! and not the size of the vault. A full build runs the same derivation over every source, and
//! only happens when the index has never been built or was built with another [`INDEX_FORMAT`].
//!
//! Titles of related pages are part of an entry's text, so a page whose title or visibility
//! changes queues its neighbours. Edit times of related rows are not stored with the entry:
//! the search reads them, and a touched neighbour needs no new entry.

use super::{indexable_json_text, join_text, properties};
use crate::models::{NoteBlockRow, NotePageAliasRow};
use sqlx::{AssertSqlSafe, Connection, FromRow, SqliteConnection, SqlitePool};
use std::collections::HashMap;

const FORMAT_KEY: &str = "format";
/// Version of the entry derivation. Raise it when the same sources derive other entries.
const INDEX_FORMAT: &str = "1";
/// The name that comments without a stored author name were indexed under.
const LOCAL_AUTHOR_KEY: &str = "local_author_name";

/// The sources one derivation reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Scope {
    /// Every source of the vault.
    All,
    /// The sources queued in `notes_search_dirty`.
    Queued,
}

impl Scope {
    /// A `FROM` item that yields the rows of `table`, named `alias`, whose `key` column is in
    /// the scope. Starting from the queue keeps the read independent of the table's size.
    pub(super) fn from(self, kind: &str, table: &str, alias: &str, key: &str) -> String {
        match self {
            Self::All => format!("{table} AS {alias}"),
            Self::Queued => format!(
                "(SELECT id FROM notes_search_dirty WHERE kind = '{kind}') AS queued
                 CROSS JOIN {table} AS {alias} ON {alias}.{key} = queued.id"
            ),
        }
    }

    /// A condition that holds for rows whose `column` is in the scope.
    pub(super) fn contains(self, kind: &str, column: &str) -> String {
        match self {
            Self::All => "1 = 1".to_string(),
            Self::Queued => {
                format!("{column} IN (SELECT id FROM notes_search_dirty WHERE kind = '{kind}')")
            }
        }
    }
}

/// What the index needs before it answers a search.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PendingWork {
    Nothing,
    Queued { author_changed: bool },
    Everything,
}

#[derive(Debug, FromRow, PartialEq, Eq)]
struct IndexEntry {
    id: String,
    source_type: String,
    page_id: String,
    block_id: Option<String>,
    comment_id: Option<String>,
    property_id: Option<String>,
    target_page_id: Option<String>,
    block_type: Option<String>,
    title: String,
    body: String,
    metadata: String,
    source_last_edited_time: String,
}

#[derive(FromRow)]
struct StoredEntry {
    search_rowid: i64,
    #[sqlx(flatten)]
    entry: IndexEntry,
}

/// Brings the index up to date with every committed edit.
pub async fn ensure_current(pool: &SqlitePool) -> Result<(), String> {
    let mut connection = pool
        .acquire()
        .await
        .map_err(|e| format!("acquire notes search index connection: {e}"))?;
    let author = crate::local_user::local_author_name(&mut connection).await?;
    if pending_work(&mut connection, &author).await? == PendingWork::Nothing {
        return Ok(());
    }
    let mut tx = connection
        .begin()
        .await
        .map_err(|e| format!("begin notes search index update: {e}"))?;
    // Another search can have updated the index since the check above.
    let author = crate::local_user::local_author_name(&mut tx).await?;
    match pending_work(&mut tx, &author).await? {
        PendingWork::Nothing => {}
        PendingWork::Queued { author_changed } => {
            update_queued(&mut tx, &author, author_changed).await?;
        }
        PendingWork::Everything => {
            build_everything(&mut tx, &author).await?;
        }
    }
    tx.commit()
        .await
        .map_err(|e| format!("commit notes search index update: {e}"))
}

/// Builds the whole index again and returns its number of entries.
pub async fn rebuild_index(pool: &SqlitePool) -> Result<i64, String> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| format!("begin notes search index rebuild: {e}"))?;
    let author = crate::local_user::local_author_name(&mut tx).await?;
    let entry_count = build_everything(&mut tx, &author).await?;
    tx.commit()
        .await
        .map_err(|e| format!("commit notes search index rebuild: {e}"))?;
    Ok(entry_count)
}

async fn pending_work(
    connection: &mut SqliteConnection,
    author: &str,
) -> Result<PendingWork, String> {
    let (format, indexed_author, has_queued): (Option<String>, Option<String>, bool) =
        sqlx::query_as(
            "SELECT (SELECT value FROM notes_search_index_state WHERE key = ?),
                    (SELECT value FROM notes_search_index_state WHERE key = ?),
                    EXISTS (SELECT 1 FROM notes_search_dirty)",
        )
        .bind(FORMAT_KEY)
        .bind(LOCAL_AUTHOR_KEY)
        .fetch_one(&mut *connection)
        .await
        .map_err(|e| format!("load notes search index state: {e}"))?;
    if format.as_deref() != Some(INDEX_FORMAT) {
        return Ok(PendingWork::Everything);
    }
    let author_changed = indexed_author.as_deref() != Some(author);
    if has_queued || author_changed {
        return Ok(PendingWork::Queued { author_changed });
    }
    Ok(PendingWork::Nothing)
}

async fn build_everything(connection: &mut SqliteConnection, author: &str) -> Result<i64, String> {
    let entries = derive_entries(connection, Scope::All, author).await?;
    run(
        connection,
        "DELETE FROM notes_search_fts",
        "clear notes search FTS rows",
    )
    .await?;
    run(
        connection,
        "DELETE FROM notes_search_index",
        "clear notes search index rows",
    )
    .await?;
    for entry in &entries {
        insert_entry(connection, entry).await?;
    }
    finish(connection, author).await?;
    Ok(entries.len() as i64)
}

async fn update_queued(
    connection: &mut SqliteConnection,
    author: &str,
    author_changed: bool,
) -> Result<(), String> {
    if author_changed {
        run(
            connection,
            "INSERT INTO notes_search_dirty (kind, id)
             SELECT 'comment', id FROM notes_comments WHERE display_name IS NULL
             ON CONFLICT (kind, id) DO NOTHING",
            "queue comments of the local author for search",
        )
        .await?;
    }
    expand_queue(connection).await?;
    let mut stored = stored_entries_in_queue(connection).await?;
    for entry in derive_entries(connection, Scope::Queued, author).await? {
        match stored.remove(&entry.id) {
            None => insert_entry(connection, &entry).await?,
            Some(previous) if previous.entry == entry => {}
            Some(previous) => update_entry(connection, &previous, &entry).await?,
        }
    }
    for previous in stored.into_values() {
        // The delete trigger of the index removes the full text row.
        sqlx::query("DELETE FROM notes_search_index WHERE search_rowid = ?")
            .bind(previous.search_rowid)
            .execute(&mut *connection)
            .await
            .map_err(|e| format!("delete notes search index row: {e}"))?;
    }
    finish(connection, author).await
}

/// Reduces the queue to the kinds that name entries: `page`, `block`, `comment`, and `file`.
async fn expand_queue(connection: &mut SqliteConnection) -> Result<(), String> {
    run(
        connection,
        "INSERT INTO notes_search_dirty (kind, id)
         SELECT 'page_links', page.id
         FROM notes_search_dirty AS queued
         CROSS JOIN notes_pages AS page ON page.parent_data_source_id = queued.id
         WHERE queued.kind = 'data_source'
         ON CONFLICT (kind, id) DO NOTHING",
        "queue data source rows for search",
    )
    .await?;
    // A `child_page` block has the id of its page and shows the page's title.
    run(
        connection,
        "INSERT INTO notes_search_dirty (kind, id)
         SELECT 'page', id FROM notes_search_dirty WHERE kind = 'page_links'
         UNION ALL
         SELECT 'block', id FROM notes_search_dirty WHERE kind = 'page_links'
         UNION ALL
         SELECT 'page', edge.target_page_id
         FROM notes_search_dirty AS queued
         CROSS JOIN notes_relation_edges AS edge ON edge.source_page_id = queued.id
         WHERE queued.kind = 'page_links'
         UNION ALL
         SELECT 'page', edge.source_page_id
         FROM notes_search_dirty AS queued
         CROSS JOIN notes_relation_edges AS edge ON edge.target_page_id = queued.id
         WHERE queued.kind = 'page_links'
         ON CONFLICT (kind, id) DO NOTHING",
        "queue related pages for search",
    )
    .await
}

/// The entries the queued sources have now, by entry id.
async fn stored_entries_in_queue(
    connection: &mut SqliteConnection,
) -> Result<HashMap<String, StoredEntry>, String> {
    let rows = sqlx::query_as::<_, StoredEntry>(
        "SELECT entry.*
         FROM notes_search_dirty AS queued
         CROSS JOIN notes_search_index AS entry ON entry.page_id = queued.id
         WHERE queued.kind = 'page' AND entry.source_type IN ('page', 'alias', 'property')
         UNION ALL
         SELECT entry.*
         FROM notes_search_dirty AS queued
         CROSS JOIN notes_search_index AS entry ON entry.id = queued.kind || ':' || queued.id
         WHERE queued.kind IN ('block', 'comment')
         UNION ALL
         SELECT entry.*
         FROM notes_search_dirty AS queued
         CROSS JOIN notes_search_index AS entry
             ON entry.id >= 'file:' || queued.id || ':' AND entry.id < 'file:' || queued.id || ';'
         WHERE queued.kind = 'file'",
    )
    .fetch_all(&mut *connection)
    .await
    .map_err(|e| format!("load queued notes search index rows: {e}"))?;
    Ok(rows
        .into_iter()
        .map(|row| (row.entry.id.clone(), row))
        .collect())
}

/// Empties the queue and records what the index was built with.
async fn finish(connection: &mut SqliteConnection, author: &str) -> Result<(), String> {
    run(
        connection,
        "DELETE FROM notes_search_dirty",
        "clear the notes search queue",
    )
    .await?;
    sqlx::query(
        "INSERT INTO notes_search_index_state (key, value) VALUES (?, ?), (?, ?)
         ON CONFLICT (key) DO UPDATE SET
            value = excluded.value,
            updated_at = excluded.updated_at
         WHERE value IS NOT excluded.value",
    )
    .bind(FORMAT_KEY)
    .bind(INDEX_FORMAT)
    .bind(LOCAL_AUTHOR_KEY)
    .bind(author)
    .execute(&mut *connection)
    .await
    .map_err(|e| format!("record notes search index state: {e}"))?;
    Ok(())
}

async fn run(
    connection: &mut SqliteConnection,
    sql: &'static str,
    action: &str,
) -> Result<(), String> {
    sqlx::query(sql)
        .execute(&mut *connection)
        .await
        .map(|_| ())
        .map_err(|e| format!("{action}: {e}"))
}

async fn insert_entry(connection: &mut SqliteConnection, entry: &IndexEntry) -> Result<(), String> {
    let search_rowid = sqlx::query(
        "INSERT INTO notes_search_index (
            id, source_type, page_id, block_id, comment_id, property_id, target_page_id,
            block_type, title, body, metadata, source_last_edited_time
         )
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&entry.id)
    .bind(&entry.source_type)
    .bind(&entry.page_id)
    .bind(&entry.block_id)
    .bind(&entry.comment_id)
    .bind(&entry.property_id)
    .bind(&entry.target_page_id)
    .bind(&entry.block_type)
    .bind(&entry.title)
    .bind(&entry.body)
    .bind(&entry.metadata)
    .bind(&entry.source_last_edited_time)
    .execute(&mut *connection)
    .await
    .map_err(|e| format!("insert notes search index row: {e}"))?
    .last_insert_rowid();
    sqlx::query(
        "INSERT INTO notes_search_fts (rowid, index_id, title, body, metadata)
         VALUES (?, ?, ?, ?, ?)",
    )
    .bind(search_rowid)
    .bind(&entry.id)
    .bind(&entry.title)
    .bind(&entry.body)
    .bind(&entry.metadata)
    .execute(&mut *connection)
    .await
    .map_err(|e| format!("insert notes search FTS row: {e}"))?;
    Ok(())
}

async fn update_entry(
    connection: &mut SqliteConnection,
    previous: &StoredEntry,
    entry: &IndexEntry,
) -> Result<(), String> {
    sqlx::query(
        "UPDATE notes_search_index
         SET source_type = ?, page_id = ?, block_id = ?, comment_id = ?, property_id = ?,
             target_page_id = ?, block_type = ?, title = ?, body = ?, metadata = ?,
             source_last_edited_time = ?, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         WHERE search_rowid = ?",
    )
    .bind(&entry.source_type)
    .bind(&entry.page_id)
    .bind(&entry.block_id)
    .bind(&entry.comment_id)
    .bind(&entry.property_id)
    .bind(&entry.target_page_id)
    .bind(&entry.block_type)
    .bind(&entry.title)
    .bind(&entry.body)
    .bind(&entry.metadata)
    .bind(&entry.source_last_edited_time)
    .bind(previous.search_rowid)
    .execute(&mut *connection)
    .await
    .map_err(|e| format!("update notes search index row: {e}"))?;
    let before = &previous.entry;
    if (&before.title, &before.body, &before.metadata)
        == (&entry.title, &entry.body, &entry.metadata)
    {
        return Ok(());
    }
    sqlx::query("UPDATE notes_search_fts SET title = ?, body = ?, metadata = ? WHERE rowid = ?")
        .bind(&entry.title)
        .bind(&entry.body)
        .bind(&entry.metadata)
        .bind(previous.search_rowid)
        .execute(&mut *connection)
        .await
        .map_err(|e| format!("update notes search FTS row: {e}"))?;
    Ok(())
}

async fn derive_entries(
    connection: &mut SqliteConnection,
    scope: Scope,
    author: &str,
) -> Result<Vec<IndexEntry>, String> {
    let mut entries = Vec::new();
    append_page_entries(connection, scope, &mut entries).await?;
    append_alias_entries(connection, scope, &mut entries).await?;
    append_property_value_entries(connection, scope, &mut entries).await?;
    append_block_entries(connection, scope, &mut entries).await?;
    append_comment_entries(connection, scope, author, &mut entries).await?;
    append_relation_entries(connection, scope, &mut entries).await?;
    append_file_entries(connection, scope, &mut entries).await?;
    Ok(entries)
}

async fn append_property_value_entries(
    connection: &mut SqliteConnection,
    scope: Scope,
    entries: &mut Vec<IndexEntry>,
) -> Result<(), String> {
    for row in properties::property_search_entries(connection, scope).await? {
        entries.push(IndexEntry {
            id: row.id,
            source_type: "property".to_string(),
            page_id: row.page_id,
            block_id: None,
            comment_id: None,
            property_id: Some(row.property_id),
            target_page_id: None,
            block_type: None,
            title: row.title,
            body: row.body,
            metadata: row.metadata,
            source_last_edited_time: row.source_last_edited_time,
        });
    }
    Ok(())
}

async fn append_page_entries(
    connection: &mut SqliteConnection,
    scope: Scope,
    entries: &mut Vec<IndexEntry>,
) -> Result<(), String> {
    let rows = sqlx::query_as::<_, PageIndexRow>(AssertSqlSafe(format!(
        "SELECT page.id, page.title, {} AS properties, page.icon, page.cover, page.url,
                page.public_url, page.source_provider, page.source_object_id,
                page.source_workspace_id, page.source_last_edited_time, page.last_edited_time
         FROM {}",
        crate::page_property_storage::page_properties_sql("page"),
        scope.from("page", "notes_pages", "page", "id"),
    )))
    .fetch_all(&mut *connection)
    .await
    .map_err(|e| format!("load notes pages for search index: {e}"))?;
    for row in rows {
        let property_text = indexable_json_text(&row.properties, "page properties")?;
        let metadata = page_metadata_text(&row)?;
        entries.push(IndexEntry {
            id: format!("page:{}", row.id),
            source_type: "page".to_string(),
            page_id: row.id,
            block_id: None,
            comment_id: None,
            property_id: None,
            target_page_id: None,
            block_type: None,
            title: row.title,
            body: property_text,
            metadata,
            source_last_edited_time: row.last_edited_time,
        });
    }
    Ok(())
}

async fn append_alias_entries(
    connection: &mut SqliteConnection,
    scope: Scope,
    entries: &mut Vec<IndexEntry>,
) -> Result<(), String> {
    let rows = sqlx::query_as::<_, NotePageAliasRow>(AssertSqlSafe(format!(
        "SELECT alias.id, alias.page_id, alias.alias, alias.normalized_alias,
                alias.created_time, alias.last_edited_time
         FROM {}
         CROSS JOIN notes_pages AS page ON page.id = alias.page_id
         WHERE page.in_trash = 0
           AND page.archived = 0
           AND (
               page.parent_type != 'data_source_id'
               OR EXISTS (
                   SELECT 1
                   FROM notes_data_sources AS data_source
                   JOIN notes_databases AS database ON database.id = data_source.database_id
                   WHERE data_source.id = page.parent_data_source_id
                     AND data_source.in_trash = 0
                     AND database.in_trash = 0
               )
           )",
        scope.from("page", "notes_page_aliases", "alias", "page_id"),
    )))
    .fetch_all(&mut *connection)
    .await
    .map_err(|e| format!("load notes page aliases for search index: {e}"))?;
    for row in rows {
        entries.push(IndexEntry {
            id: format!("alias:{}", row.id),
            source_type: "alias".to_string(),
            page_id: row.page_id,
            block_id: None,
            comment_id: None,
            property_id: None,
            target_page_id: None,
            block_type: None,
            title: row.alias,
            body: String::new(),
            metadata: "page alias".to_string(),
            source_last_edited_time: row.last_edited_time,
        });
    }
    Ok(())
}

/// Blocks whose page is not resolved yet are left out: the index names an existing page. Sync
/// resolves the page in a later write of the same apply, which queues the block again.
async fn append_block_entries(
    connection: &mut SqliteConnection,
    scope: Scope,
    entries: &mut Vec<IndexEntry>,
) -> Result<(), String> {
    let rows = sqlx::query_as::<_, NoteBlockRow>(AssertSqlSafe(format!(
        "SELECT {} FROM {} CROSS JOIN notes_pages AS page ON page.id = block.page_id",
        crate::note_block_row_columns!("block"),
        scope.from("block", "notes_blocks", "block", "id"),
    )))
    .fetch_all(&mut *connection)
    .await
    .map_err(|e| format!("load notes blocks for search index: {e}"))?;
    for row in rows {
        let payload_text = indexable_json_text(&row.payload, "block payload")?;
        let metadata = join_text([
            Some(row.block_type.replace('_', " ")),
            row.source_provider.clone(),
            row.source_object_id.clone(),
            row.source_last_edited_time.clone(),
            Some(payload_text),
        ]);
        entries.push(IndexEntry {
            id: format!("block:{}", row.id),
            source_type: "block".to_string(),
            page_id: row.page_id,
            block_id: Some(row.id),
            comment_id: None,
            property_id: None,
            target_page_id: None,
            block_type: Some(row.block_type),
            title: String::new(),
            body: row.plain_text,
            metadata,
            source_last_edited_time: row.last_edited_time,
        });
    }
    Ok(())
}

async fn append_comment_entries(
    connection: &mut SqliteConnection,
    scope: Scope,
    author: &str,
    entries: &mut Vec<IndexEntry>,
) -> Result<(), String> {
    let rows = sqlx::query_as::<_, CommentIndexRow>(AssertSqlSafe(format!(
        "SELECT
            comment.id,
            comment.plain_text,
            comment.display_name,
            comment.attachments,
            thread.page_id,
            thread.parent_block_id,
            comment.last_edited_time
         FROM {}
         CROSS JOIN notes_comment_threads AS thread ON thread.id = comment.thread_id
         CROSS JOIN notes_pages AS page ON page.id = thread.page_id",
        scope.from("comment", "notes_comments", "comment", "id"),
    )))
    .fetch_all(&mut *connection)
    .await
    .map_err(|e| format!("load notes comments for search index: {e}"))?;
    for row in rows {
        let attachment_text = indexable_json_text(&row.attachments, "comment attachments")?;
        let display_name =
            crate::local_user::resolved_display_name_json(row.display_name.as_deref(), author);
        let display_name_text = indexable_json_text(&display_name, "comment display name")?;
        entries.push(IndexEntry {
            id: format!("comment:{}", row.id),
            source_type: "comment".to_string(),
            page_id: row.page_id,
            block_id: row.parent_block_id,
            comment_id: Some(row.id),
            property_id: None,
            target_page_id: None,
            block_type: None,
            title: String::new(),
            body: row.plain_text,
            metadata: join_text([Some(display_name_text), Some(attachment_text)]),
            source_last_edited_time: row.last_edited_time,
        });
    }
    Ok(())
}

/// The cross joins keep the links first: otherwise the planner reads every active page and
/// looks each one up among the links.
async fn append_relation_entries(
    connection: &mut SqliteConnection,
    scope: Scope,
    entries: &mut Vec<IndexEntry>,
) -> Result<(), String> {
    let rows = sqlx::query_as::<_, RelationIndexRow>(AssertSqlSafe(format!(
        "SELECT
            link.source_page_id AS page_id,
            link.source_property_id AS property_id,
            link.source_property_name AS property_name,
            link.target_page_id,
            target_page.title AS target_title,
            MAX(MAX(link.created_time), source_page.last_edited_time) AS source_last_edited_time
         FROM notes_relation_links AS link
         CROSS JOIN notes_pages AS source_page ON source_page.id = link.source_page_id
         CROSS JOIN notes_pages AS target_page ON target_page.id = link.target_page_id
         CROSS JOIN notes_data_sources AS source_data_source
              ON source_data_source.id = link.source_data_source_id
         CROSS JOIN notes_databases AS source_database
              ON source_database.id = source_data_source.database_id
         CROSS JOIN notes_data_sources AS target_data_source
              ON target_data_source.id = link.target_data_source_id
         CROSS JOIN notes_databases AS target_database
              ON target_database.id = target_data_source.database_id
         WHERE {}
           AND source_page.in_trash = 0
           AND source_page.archived = 0
           AND target_page.in_trash = 0
           AND target_page.archived = 0
           AND source_data_source.in_trash = 0
           AND target_data_source.in_trash = 0
           AND source_database.in_trash = 0
           AND target_database.in_trash = 0
         GROUP BY link.source_page_id, link.source_property_id, link.target_page_id",
        scope.contains("page", "link.source_page_id"),
    )))
    .fetch_all(&mut *connection)
    .await
    .map_err(|e| format!("load notes relation links for search index: {e}"))?;
    for row in rows {
        entries.push(IndexEntry {
            id: format!(
                "property:{}:{}:{}",
                row.page_id, row.property_id, row.target_page_id
            ),
            source_type: "property".to_string(),
            page_id: row.page_id,
            block_id: None,
            comment_id: None,
            property_id: Some(row.property_id),
            target_page_id: Some(row.target_page_id),
            block_type: None,
            title: row.property_name,
            body: row.target_title,
            metadata: "database relation".to_string(),
            source_last_edited_time: row.source_last_edited_time,
        });
    }
    Ok(())
}

async fn append_file_entries(
    connection: &mut SqliteConnection,
    scope: Scope,
    entries: &mut Vec<IndexEntry>,
) -> Result<(), String> {
    let rows = sqlx::query_as::<_, FileIndexRow>(AssertSqlSafe(format!(
        "SELECT
            asset.id AS asset_id,
            asset.asset_path,
            asset.kind,
            asset.source_type AS asset_source_type,
            asset.original_name,
            asset.content_type,
            asset.storage_state,
            reference.owner_type,
            reference.owner_id,
            reference.page_id,
            reference.block_id,
            reference.comment_id,
            reference.property_id,
            reference.role,
            block.type AS block_type,
            max(asset.updated_at, reference.updated_at) AS source_last_edited_time
         FROM {}
         CROSS JOIN notes_assets AS asset ON asset.id = reference.asset_id
         LEFT JOIN notes_blocks AS block ON block.id = reference.block_id
         WHERE reference.page_id IS NOT NULL",
        scope.from("file", "notes_asset_references", "reference", "asset_id"),
    )))
    .fetch_all(&mut *connection)
    .await
    .map_err(|e| format!("load notes file references for search index: {e}"))?;
    for row in rows {
        let body = join_text([
            row.original_name.clone(),
            Some(row.asset_path.clone()),
            Some(row.kind.clone()),
            Some(row.content_type.clone()),
        ]);
        let metadata = join_text([
            Some(row.role.clone()),
            Some(row.owner_type.clone()),
            Some(row.owner_id.clone()),
            Some(row.asset_source_type.clone()),
            Some(row.storage_state.clone()),
        ]);
        entries.push(IndexEntry {
            id: format!(
                "file:{}:{}:{}:{}",
                row.asset_id, row.owner_type, row.owner_id, row.role
            ),
            source_type: "file".to_string(),
            page_id: row.page_id,
            block_id: row.block_id,
            comment_id: row.comment_id,
            property_id: row.property_id,
            target_page_id: None,
            block_type: row.block_type,
            title: row.original_name.unwrap_or_default(),
            body,
            metadata,
            source_last_edited_time: row.source_last_edited_time,
        });
    }
    Ok(())
}

fn page_metadata_text(row: &PageIndexRow) -> Result<String, String> {
    let icon_text = row
        .icon
        .as_deref()
        .map(|icon| indexable_json_text(icon, "page icon"))
        .transpose()?;
    let cover_text = row
        .cover
        .as_deref()
        .map(|cover| indexable_json_text(cover, "page cover"))
        .transpose()?;
    Ok(join_text([
        row.url.clone(),
        row.public_url.clone(),
        row.source_provider.clone(),
        row.source_object_id.clone(),
        row.source_workspace_id.clone(),
        row.source_last_edited_time.clone(),
        icon_text,
        cover_text,
    ]))
}

#[derive(FromRow)]
struct PageIndexRow {
    id: String,
    title: String,
    properties: String,
    icon: Option<String>,
    cover: Option<String>,
    url: Option<String>,
    public_url: Option<String>,
    source_provider: Option<String>,
    source_object_id: Option<String>,
    source_workspace_id: Option<String>,
    source_last_edited_time: Option<String>,
    last_edited_time: String,
}

#[derive(FromRow)]
struct CommentIndexRow {
    id: String,
    plain_text: String,
    display_name: Option<String>,
    attachments: String,
    page_id: String,
    parent_block_id: Option<String>,
    last_edited_time: String,
}

#[derive(FromRow)]
struct RelationIndexRow {
    page_id: String,
    property_id: String,
    property_name: String,
    target_page_id: String,
    target_title: String,
    source_last_edited_time: String,
}

#[derive(FromRow)]
struct FileIndexRow {
    asset_id: String,
    asset_path: String,
    kind: String,
    asset_source_type: String,
    original_name: Option<String>,
    content_type: String,
    storage_state: String,
    owner_type: String,
    owner_id: String,
    page_id: String,
    block_id: Option<String>,
    comment_id: Option<String>,
    property_id: Option<String>,
    role: String,
    block_type: Option<String>,
    source_last_edited_time: String,
}

#[cfg(test)]
mod tests;
