mod index;
mod properties;

pub use index::{ensure_current, rebuild_index};

use crate::models::{
    NoteBlockRow, NoteCommentAnchorRow, NoteCommentRow, NotePageSummaryDto, NoteSearchResultDto,
    NoteSearchWindowDto,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{FromRow, QueryBuilder, Sqlite, SqlitePool};
use std::cmp::Ordering;
use std::collections::HashSet;

const DEFAULT_PAGE_SIZE: i64 = 20;
const MAX_PAGE_SIZE: i64 = 50;

#[derive(Deserialize, Serialize)]
struct SearchCursor {
    source_order: i64,
    #[serde(with = "exact_rank")]
    rank: f64,
    sort_time: String,
    index_id: String,
}

/// Carries a cursor rank as its shortest round-trip decimal text, so the keyset comparison sees
/// the exact rank SQLite returned; a parsed JSON number can be one unit in the last place off.
mod exact_rank {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(rank: &f64, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(rank)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(serde::de::Error::custom)
    }
}

pub async fn search_window(
    pool: &SqlitePool,
    query: &str,
    page_size: Option<i64>,
    include_resolved_comments: bool,
    cursor: Option<&str>,
) -> Result<NoteSearchWindowDto, String> {
    let query = query.trim();
    validate_search_query(query)?;
    let fts_query = fts_query(query)?;
    let page_size = normalized_page_size(page_size)?;
    let cursor = cursor
        .map(|value| {
            serde_json::from_str::<SearchCursor>(value)
                .map_err(|_| "invalid search cursor".to_string())
        })
        .transpose()?;
    index::ensure_current(pool).await?;

    let mut matches_query = QueryBuilder::<Sqlite>::new(
        "SELECT id, page_id, block_id, comment_id, property_id, block_type, title, body,
                metadata, source_last_edited_time, rank, source_order FROM (SELECT
            idx.id,
            idx.page_id,
            idx.block_id,
            idx.comment_id,
            idx.property_id,
            idx.block_type,
            idx.title,
            idx.body,
            idx.metadata,
            -- An edit of the related page, or of the data source a value belongs to, also dates
            -- the entry. Reading it here keeps such an edit from writing every entry it dates.
            CASE
              WHEN idx.target_page_id IS NOT NULL THEN max(
                idx.source_last_edited_time,
                COALESCE((SELECT target.last_edited_time FROM notes_pages AS target
                          WHERE target.id = idx.target_page_id), ''))
              WHEN idx.source_type = 'property' THEN max(
                idx.source_last_edited_time,
                COALESCE((SELECT data_source.last_edited_time
                          FROM notes_data_sources AS data_source
                          WHERE data_source.id = page.parent_data_source_id), ''))
              ELSE idx.source_last_edited_time
            END AS source_last_edited_time,
            bm25(notes_search_fts, 3.0, 1.5, 0.7) AS rank,
            CASE
              WHEN idx.source_type = 'page' THEN 0
              WHEN idx.source_type IN ('property', 'alias') THEN 1
              WHEN idx.source_type = 'block' THEN 2
              WHEN idx.source_type = 'file' AND idx.block_id IS NOT NULL THEN 3
              WHEN idx.source_type = 'file' AND idx.comment_id IS NOT NULL THEN 5
              WHEN idx.source_type = 'file' THEN 1
              WHEN idx.source_type = 'comment' THEN 5
              WHEN idx.source_type = 'metadata' THEN 6
              ELSE 7
            END AS source_order
         FROM notes_search_fts
         JOIN notes_search_index AS idx ON idx.search_rowid = notes_search_fts.rowid
         JOIN notes_pages AS page ON page.id = idx.page_id
         LEFT JOIN notes_blocks AS block ON block.id = idx.block_id
         LEFT JOIN notes_comments AS comment ON comment.id = idx.comment_id
         LEFT JOIN notes_comment_threads AS thread ON thread.id = comment.thread_id
         LEFT JOIN notes_blocks AS target_block ON target_block.id = thread.parent_block_id
         WHERE notes_search_fts MATCH ",
    );
    matches_query.push_bind(&fts_query);
    matches_query.push(
        "
           AND page.in_trash = 0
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
           )
           AND (
               idx.block_id IS NULL
               OR (block.id IS NOT NULL AND block.in_trash = 0)
           )
           AND (
               idx.comment_id IS NULL
               OR (
                   comment.id IS NOT NULL
                   AND comment.deleted_at IS NULL
                   AND thread.id IS NOT NULL
                   AND (",
    );
    matches_query.push_bind(include_resolved_comments);
    matches_query.push(
        " OR thread.status = 'open')
                   AND (
                       thread.parent_block_id IS NULL
                       OR (target_block.id IS NOT NULL AND target_block.in_trash = 0)
                   )
               )
           )
         ) AS ranked WHERE 1 = 1",
    );
    if let Some(cursor) = &cursor {
        push_search_cursor(&mut matches_query, cursor);
    }
    matches_query
        .push(" ORDER BY source_order ASC, rank ASC, source_last_edited_time DESC, id ASC LIMIT ");
    matches_query.push_bind(page_size * 6 + 1);
    let matches = matches_query
        .build_query_as::<SearchIndexMatch>()
        .fetch_all(pool)
        .await
        .map_err(|e| format!("search notes FTS index: {e}"))?;

    let raw_window_full = matches.len() > (page_size * 6) as usize;
    let mut candidates = Vec::new();
    for row in matches {
        if let Some(candidate) = search_candidate(pool, row, query).await? {
            candidates.push(candidate);
        }
    }
    candidates.sort_by(|left, right| {
        left.source_order
            .cmp(&right.source_order)
            .then_with(|| {
                left.rank
                    .partial_cmp(&right.rank)
                    .unwrap_or(Ordering::Equal)
            })
            .then_with(|| right.sort_time.cmp(&left.sort_time))
            .then_with(|| left.index_id.cmp(&right.index_id))
    });

    let mut seen = HashSet::new();
    let mut results = Vec::new();
    let mut next_cursor = None;
    let candidate_count = candidates.len();
    let mut processed_count = 0;
    for candidate in candidates {
        processed_count += 1;
        next_cursor = Some(SearchCursor {
            source_order: candidate.source_order,
            rank: candidate.rank,
            sort_time: candidate.sort_time.clone(),
            index_id: candidate.index_id.clone(),
        });
        if seen.insert(candidate.id) {
            results.push(candidate.result);
        }
        if results.len() >= page_size as usize {
            break;
        }
    }
    let has_more = processed_count < candidate_count || raw_window_full;
    let next_cursor = has_more
        .then_some(next_cursor)
        .flatten()
        .map(|cursor| {
            serde_json::to_string(&cursor).map_err(|e| format!("serialize search cursor: {e}"))
        })
        .transpose()?;
    Ok(NoteSearchWindowDto::new(results, next_cursor))
}

#[cfg(test)]
pub async fn search(
    pool: &SqlitePool,
    query: &str,
    page_size: Option<i64>,
    include_resolved_comments: bool,
) -> Result<Vec<NoteSearchResultDto>, String> {
    search_window(pool, query, page_size, include_resolved_comments, None)
        .await
        .map(NoteSearchWindowDto::into_results)
}

fn push_search_cursor(query: &mut QueryBuilder<Sqlite>, cursor: &SearchCursor) {
    query
        .push(" AND (source_order > ")
        .push_bind(cursor.source_order);
    query
        .push(" OR (source_order = ")
        .push_bind(cursor.source_order);
    query.push(" AND (rank > ").push_bind(cursor.rank);
    query.push(" OR (rank = ").push_bind(cursor.rank);
    query
        .push(" AND (source_last_edited_time < ")
        .push_bind(cursor.sort_time.clone());
    query
        .push(" OR (source_last_edited_time = ")
        .push_bind(cursor.sort_time.clone());
    query
        .push(" AND id > ")
        .push_bind(cursor.index_id.clone())
        .push("))))))");
}

async fn search_candidate(
    pool: &SqlitePool,
    row: SearchIndexMatch,
    query: &str,
) -> Result<Option<SearchCandidate>, String> {
    let snippet = search_snippet(&row.best_text(), query);
    if let Some(comment_id) = row.comment_id.as_deref() {
        let comment = load_comment_row(pool, comment_id).await?;
        let target = comment_thread_search_target(pool, &comment.thread_id).await?;
        let source_page = load_page_summary(pool, &target.page_id).await?;
        return Ok(Some(SearchCandidate {
            index_id: row.id.clone(),
            id: format!("comment:{comment_id}"),
            source_order: source_order(&row),
            rank: row.rank,
            sort_time: row.source_last_edited_time,
            result: NoteSearchResultDto::comment(
                source_page,
                comment,
                target.block_id,
                target.status,
                target.anchor,
                snippet,
                &crate::local_user::local_author_name_from_pool(pool).await?,
            )?,
        }));
    }

    if let Some(block_id) = row.block_id.as_deref() {
        let block = load_block_row(pool, block_id).await?;
        let source_page = load_page_summary(pool, &block.page_id).await?;
        return Ok(Some(SearchCandidate {
            index_id: row.id.clone(),
            id: format!("block:{block_id}"),
            source_order: source_order(&row),
            rank: row.rank,
            sort_time: row.source_last_edited_time,
            result: NoteSearchResultDto::block(source_page, block, snippet),
        }));
    }

    let page = load_page_summary(pool, &row.page_id).await?;
    let sort_time = row.source_last_edited_time.clone();
    Ok(Some(SearchCandidate {
        index_id: row.id.clone(),
        id: format!("page:{}", row.page_id),
        source_order: source_order(&row),
        rank: row.rank,
        sort_time: sort_time.clone(),
        result: NoteSearchResultDto::page(page, snippet, sort_time),
    }))
}

async fn load_page_summary(pool: &SqlitePool, page_id: &str) -> Result<NotePageSummaryDto, String> {
    sqlx::query_as::<_, NotePageSummaryDto>(sqlx::AssertSqlSafe(format!(
        "SELECT {} FROM notes_pages WHERE id = ? AND in_trash = 0 AND archived = 0",
        crate::workspace_shell::page_projection()
    )))
    .bind(page_id)
    .fetch_one(pool)
    .await
    .map_err(|e| format!("load notes search result page summary: {e}"))
}

async fn load_block_row(pool: &SqlitePool, block_id: &str) -> Result<NoteBlockRow, String> {
    sqlx::query_as::<_, NoteBlockRow>(concat!(
        "SELECT ",
        crate::note_block_row_columns!("notes_blocks"),
        "
         FROM notes_blocks
         WHERE id = ?"
    ))
    .bind(block_id)
    .fetch_one(pool)
    .await
    .map_err(|e| format!("load notes search result block: {e}"))
}

async fn load_comment_row(pool: &SqlitePool, comment_id: &str) -> Result<NoteCommentRow, String> {
    sqlx::query_as::<_, NoteCommentRow>(
        "SELECT id, thread_id, rich_text, plain_text, created_by, display_name, attachments,
                deleted_at, created_time, last_edited_time
         FROM notes_comments WHERE id = ?",
    )
    .bind(comment_id)
    .fetch_one(pool)
    .await
    .map_err(|e| format!("load notes search result comment: {e}"))
}

async fn comment_thread_search_target(
    pool: &SqlitePool,
    thread_id: &str,
) -> Result<CommentThreadSearchTarget, String> {
    let row: CommentThreadSearchTargetRow = sqlx::query_as(
        "SELECT page_id, parent_block_id, status
         FROM notes_comment_threads
         WHERE id = ?",
    )
    .bind(thread_id)
    .fetch_one(pool)
    .await
    .map_err(|e| format!("load notes comment thread target: {e}"))?;
    let anchor = sqlx::query_as::<_, NoteCommentAnchorRow>(
        "SELECT thread_id, page_id, block_id, start_offset, end_offset, anchor_text,
                prefix_text, suffix_text, created_time, last_edited_time
         FROM notes_comment_thread_anchors
         WHERE thread_id = ?",
    )
    .bind(thread_id)
    .fetch_optional(pool)
    .await
    .map_err(|e| format!("load notes comment search anchor: {e}"))?;
    Ok(CommentThreadSearchTarget {
        page_id: row.page_id,
        block_id: row.parent_block_id,
        status: row.status,
        anchor,
    })
}

fn validate_search_query(query: &str) -> Result<(), String> {
    if query.is_empty() {
        return Err("search query must not be empty".to_string());
    }
    if query.chars().count() > 200 {
        return Err("search query must be 200 characters or fewer".to_string());
    }
    if query
        .chars()
        .any(|character| character.is_control() && character != '\n' && character != '\t')
    {
        return Err("search query must not contain control characters".to_string());
    }
    Ok(())
}

fn normalized_page_size(page_size: Option<i64>) -> Result<i64, String> {
    let page_size = page_size.unwrap_or(DEFAULT_PAGE_SIZE);
    if page_size <= 0 {
        return Err("search page size must be greater than zero".to_string());
    }
    Ok(page_size.min(MAX_PAGE_SIZE))
}

fn fts_query(query: &str) -> Result<String, String> {
    let mut terms = Vec::new();
    for segment in query.split_whitespace() {
        for term in segment.split(|character: char| !character.is_alphanumeric()) {
            let term = term.trim().to_lowercase();
            if !term.is_empty() {
                terms.push(term);
            }
        }
    }
    terms.sort();
    terms.dedup();
    if terms.is_empty() {
        return Err("search query must contain searchable text".to_string());
    }
    Ok(terms
        .into_iter()
        .take(12)
        .map(|term| format!("{term}*"))
        .collect::<Vec<_>>()
        .join(" AND "))
}

fn indexable_json_text(raw: &str, label: &str) -> Result<String, String> {
    let value: Value = serde_json::from_str(raw).map_err(|e| format!("parse {label}: {e}"))?;
    let mut parts = Vec::new();
    collect_indexable_json_text(&value, None, &mut parts);
    Ok(parts.join(" "))
}

fn collect_indexable_json_text(value: &Value, key: Option<&str>, parts: &mut Vec<String>) {
    if key.is_some_and(should_skip_json_key) {
        return;
    }
    match value {
        Value::Null => {}
        Value::Bool(value) => parts.push(value.to_string()),
        Value::Number(value) => parts.push(value.to_string()),
        Value::String(value) => push_indexable_text(parts, value),
        Value::Array(items) => {
            for item in items {
                collect_indexable_json_text(item, None, parts);
            }
        }
        Value::Object(object) => {
            for (child_key, child_value) in object {
                collect_indexable_json_text(child_value, Some(child_key), parts);
            }
        }
    }
}

fn push_indexable_text(parts: &mut Vec<String>, text: &str) {
    let trimmed = text.trim();
    if trimmed.is_empty() || looks_like_internal_identifier(trimmed) {
        return;
    }
    let clipped = trimmed.chars().take(500).collect::<String>();
    if !parts.iter().any(|part| part == &clipped) {
        parts.push(clipped);
    }
}

fn should_skip_json_key(key: &str) -> bool {
    matches!(
        key,
        "id" | "object"
            | "type"
            | "color"
            | "source_type"
            | "source_object_id"
            | "source_workspace_id"
            | "sha256"
            | "byte_size"
            | "content_type"
            | "ganbaru_asset_path"
            | "sync_version"
    )
}

fn looks_like_internal_identifier(value: &str) -> bool {
    let hexish = value
        .chars()
        .all(|character| character.is_ascii_hexdigit() || character == '-');
    hexish && value.chars().filter(|character| *character != '-').count() >= 24
}

fn join_text(parts: impl IntoIterator<Item = Option<String>>) -> String {
    parts
        .into_iter()
        .flatten()
        .map(|part| part.trim().to_string())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn source_order(row: &SearchIndexMatch) -> i64 {
    row.source_order
}

fn search_snippet(text: &str, query: &str) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= 160 {
        return trimmed.to_string();
    }
    let normalized_text = trimmed.to_lowercase();
    let normalized_query = query.trim().to_lowercase();
    let match_index = normalized_text.find(&normalized_query).unwrap_or(0);
    let prefix = trimmed
        .char_indices()
        .take_while(|(index, _)| *index < match_index)
        .count();
    let start = prefix.saturating_sub(50);
    let snippet = trimmed.chars().skip(start).take(160).collect::<String>();
    if start == 0 {
        snippet
    } else {
        format!("...{snippet}")
    }
}

#[derive(FromRow)]
struct SearchIndexMatch {
    id: String,
    page_id: String,
    block_id: Option<String>,
    comment_id: Option<String>,
    property_id: Option<String>,
    block_type: Option<String>,
    title: String,
    body: String,
    metadata: String,
    source_last_edited_time: String,
    rank: f64,
    source_order: i64,
}

impl SearchIndexMatch {
    fn best_text(&self) -> String {
        join_text([
            Some(self.title.clone()),
            Some(self.body.clone()),
            Some(self.metadata.clone()),
            self.block_type.clone(),
            self.property_id.clone(),
            Some(self.id.clone()),
        ])
    }
}

struct SearchCandidate {
    index_id: String,
    id: String,
    source_order: i64,
    rank: f64,
    sort_time: String,
    result: NoteSearchResultDto,
}

struct CommentThreadSearchTarget {
    page_id: String,
    block_id: Option<String>,
    status: String,
    anchor: Option<NoteCommentAnchorRow>,
}

#[derive(FromRow)]
struct CommentThreadSearchTargetRow {
    page_id: String,
    parent_block_id: Option<String>,
    status: String,
}
