//! Notes: pages with block trees, nested pages, page mentions, history snapshots, the large
//! pages, and the databases, followed by the derived search and link indexes.
//!
//! Pages and blocks go in through bulk SQL with the stored payload split the block store uses,
//! because the domain page and block writes take a history snapshot and a random id on every
//! call. History snapshots store their blocks through the domain bundle store. The databases
//! and their row pages go through the domain writes, then get seeded ids and stamps.
//!
//! History retention is set to 365 days and every snapshot falls inside the last 365 days
//! before the anchor, so a pruning pass keeps them while the clock stays within a year of the
//! anchor. Project-level history versions fall inside the same window; see
//! [`project_history`].

mod project_history;

use super::rng::{SplitMix64, plus_minutes, rank_key, stamp};
use super::{Progress, Seed, names};
use chrono::{DateTime, Duration, Utc};
use ganbaru_notes::NoteBlockRow;
use ganbaru_notes::block_storage::split_block_payload;
use ganbaru_notes::validation::plain_text_from_payload;
use project_history::ProjectHistory;
use serde_json::{Value, json};
use sqlx::{Sqlite, Transaction};
use std::collections::HashMap;

/// History retention the seeded vault keeps, in days.
const HISTORY_RETENTION_DAYS: i64 = 365;
/// Share of top-level pages placed in a project.
const PROJECT_PAGE_PERCENT: u64 = 30;
/// Share of pages nested under an earlier page.
const NESTED_PAGE_PERCENT: u64 = 20;
/// Share of text blocks that mention an earlier page.
const MENTION_PERCENT: u64 = 5;
/// The snapshot reason an ordinary edit session records.
const HISTORY_REASON: &str = "update_block";
/// Code block languages.
const LANGUAGES: &[&str] = &["rust", "typescript", "python", "sql", "shell"];

/// One page before it is written.
struct PagePlan {
    id: String,
    title: String,
    parent_page_id: Option<String>,
    project_id: Option<String>,
    created: DateTime<Utc>,
    edited: DateTime<Utc>,
}

/// Seeds the profile's pages, blocks, and history snapshots, then the add-on pages and
/// databases, then rebuilds the derived indexes.
pub(super) async fn seed(seed: &Seed<'_>) -> Result<(), String> {
    let mut rng = seed.rng("notes");
    let author = {
        let mut connection = seed.pool.acquire().await.map_err(|e| e.to_string())?;
        ganbaru_notes::local_user::current_person_id(&mut connection).await?
    };
    let projects: Vec<String> = sqlx::query_scalar("SELECT id FROM projects ORDER BY id")
        .fetch_all(seed.pool)
        .await
        .map_err(|e| format!("read projects for Notes: {e}"))?;
    let mut tx = seed.pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query(
        "INSERT INTO notes_page_history_settings (id, retention_days, updated_at)
         VALUES (1, ?, ?)
         ON CONFLICT(id) DO UPDATE SET
            retention_days = excluded.retention_days,
            updated_at = excluded.updated_at",
    )
    .bind(HISTORY_RETENTION_DAYS)
    .bind(stamp(seed.history_start()))
    .execute(&mut *tx)
    .await
    .map_err(|e| format!("seed Notes history settings: {e}"))?;

    let pages = usize::try_from(seed.counts.notes_pages).unwrap_or(0);
    let sizes = block_budget(
        pages,
        usize::try_from(seed.counts.notes_blocks).unwrap_or(0),
        &mut rng,
    );
    let snapshots = usize::try_from(seed.counts.notes_history_snapshots).unwrap_or(0);
    let history_floor = seed.anchor() - Duration::days(HISTORY_RETENTION_DAYS);
    let mut next_top_slot: HashMap<String, usize> = HashMap::new();
    let mut written: Vec<(String, Option<String>)> = Vec::with_capacity(pages);
    let mut history = ProjectHistory::default();
    let checkpoint_period = Duration::days(project_history::CHECKPOINT_DAYS);
    let mut next_checkpoint = history_floor + checkpoint_period;
    let mut progress = Progress::new(seed.options, "notes page", pages as u64);
    for (index, size) in sizes.into_iter().enumerate() {
        let created = seed.at_fraction(index as u64, pages as u64);
        if created >= next_checkpoint {
            if history.has_changes() {
                tx.commit().await.map_err(|e| e.to_string())?;
                history.checkpoint(seed, next_checkpoint).await?;
                tx = seed.pool.begin().await.map_err(|e| e.to_string())?;
            }
            while next_checkpoint <= created {
                next_checkpoint += checkpoint_period;
            }
        }
        let own_snapshots = share(snapshots, pages, index);
        let snapshot_times =
            snapshot_times(created.max(history_floor), seed.anchor(), own_snapshots);
        let edited = snapshot_times.last().map_or_else(
            || plus_minutes(created, rng.range(5, 600)),
            |last| plus_minutes(*last, 1),
        );
        let nested = size >= 2 && !written.is_empty() && rng.chance(NESTED_PAGE_PERCENT);
        let (parent_page_id, project_id) = if nested {
            let (parent, project) = rng.pick(&written).clone();
            (Some(parent), project)
        } else {
            let project = (rng.chance(PROJECT_PAGE_PERCENT) && !projects.is_empty())
                .then(|| rng.pick(&projects).clone());
            (None, project)
        };
        let page = PagePlan {
            id: rng.uuid(),
            title: rng.sentence(1, 5),
            parent_page_id,
            project_id,
            created,
            edited,
        };
        insert_page(&mut tx, &page).await?;
        let own_blocks = if let Some(parent) = &page.parent_page_id {
            let slot = next_top_slot.entry(parent.clone()).or_insert(0);
            let order_key = rank_key(*slot)?;
            *slot += 1;
            insert_child_page_block(&mut tx, &page, parent, &order_key).await?;
            size - 1
        } else {
            size
        };
        let mention_targets: Vec<String> = written.iter().map(|(id, _)| id.clone()).collect();
        let blocks = page_blocks(&mut rng, &page, own_blocks, &mention_targets)?;
        insert_blocks(&mut tx, &blocks).await?;
        next_top_slot.insert(
            page.id.clone(),
            blocks
                .iter()
                .filter(|block| block.parent_type == "page_id")
                .count(),
        );
        for (revision, at) in snapshot_times.iter().enumerate() {
            let kept = blocks.len() * (revision + 1) / (own_snapshots + 1);
            insert_snapshot(&mut tx, &mut rng, &page, &blocks[..kept], *at, &author).await?;
        }
        if let Some(project_id) = &page.project_id
            && created >= history_floor
        {
            history.record(project_id, &page.id, &page.title);
        }
        written.push((page.id.clone(), page.project_id.clone()));
        progress.step();
    }
    if history.has_changes() {
        tx.commit().await.map_err(|e| e.to_string())?;
        history
            .checkpoint(seed, next_checkpoint.min(seed.anchor()))
            .await?;
        tx = seed.pool.begin().await.map_err(|e| e.to_string())?;
    }
    seed_large_pages(seed, &mut tx, &mut rng).await?;
    seed_database_hosts(seed, &mut tx).await?;
    tx.commit().await.map_err(|e| e.to_string())?;
    history.finish(seed).await?;
    seed_databases(seed, &mut rng).await?;
    rebuild_indexes(seed).await
}

/// Blocks per page: about `total / pages` each, varied in pairs so the sum stays exact.
fn block_budget(pages: usize, total: usize, rng: &mut SplitMix64) -> Vec<usize> {
    if pages == 0 {
        return Vec::new();
    }
    let base = total / pages;
    let mut sizes = vec![base; pages];
    for size in sizes.iter_mut().take(total % pages) {
        *size += 1;
    }
    for pair in sizes.chunks_mut(2) {
        if let [left, right] = pair {
            let spread = (*right).saturating_sub(1) / 2;
            let delta = usize::try_from(rng.below(spread as u64 + 1)).unwrap_or(0);
            *left += delta;
            *right -= delta;
        }
    }
    sizes
}

/// The share of `total` that falls on item `index` of `count`, so the shares sum to `total`.
pub(super) fn share(total: usize, count: usize, index: usize) -> usize {
    if count == 0 {
        return 0;
    }
    total * (index + 1) / count - total * index / count
}

/// `count` instants spread evenly between `start` and `end`.
fn snapshot_times(start: DateTime<Utc>, end: DateTime<Utc>, count: usize) -> Vec<DateTime<Utc>> {
    let span = (end - start).num_minutes().max(1);
    (0..count)
        .map(|index| {
            let offset = span * (index as i64 + 1) / (count as i64 + 1);
            plus_minutes(start, offset)
        })
        .collect()
}

async fn insert_page(tx: &mut Transaction<'_, Sqlite>, page: &PagePlan) -> Result<(), String> {
    let parent_type = if page.parent_page_id.is_some() {
        "page_id"
    } else {
        "workspace"
    };
    let child_block_id = page.parent_page_id.as_ref().map(|_| page.id.as_str());
    sqlx::query(
        "INSERT INTO notes_pages
            (id, parent_type, parent_page_id, child_block_id, project_id, title, created_time,
             last_edited_time)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&page.id)
    .bind(parent_type)
    .bind(&page.parent_page_id)
    .bind(child_block_id)
    .bind(&page.project_id)
    .bind(&page.title)
    .bind(stamp(page.created))
    .bind(stamp(page.edited))
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("seed Notes page: {e}"))?;
    Ok(())
}

/// The `child_page` block a nested page owns on its parent, sharing the page id.
async fn insert_child_page_block(
    tx: &mut Transaction<'_, Sqlite>,
    page: &PagePlan,
    parent: &str,
    order_key: &str,
) -> Result<(), String> {
    let block = NoteBlockRow {
        id: page.id.clone(),
        page_id: parent.to_string(),
        parent_type: "page_id".to_string(),
        parent_page_id: Some(parent.to_string()),
        parent_block_id: None,
        has_children: 0,
        in_trash: 0,
        block_type: "child_page".to_string(),
        payload: json!({ "title": page.title }).to_string(),
        plain_text: page.title.clone(),
        order_key: order_key.to_string(),
        source_provider: None,
        source_object_id: None,
        source_last_edited_time: None,
        created_time: stamp(page.created),
        last_edited_time: stamp(page.created),
    };
    insert_blocks(tx, std::slice::from_ref(&block)).await
}

/// A rich text run of plain `text`.
fn rich_text(text: &str) -> Value {
    json!({
        "type": "text",
        "text": { "content": text, "link": null },
        "annotations": {
            "bold": false,
            "italic": false,
            "strikethrough": false,
            "underline": false,
            "code": false,
            "color": "default"
        },
        "plain_text": text,
        "href": null
    })
}

/// A mention of the page `page_id`.
fn page_mention(page_id: &str) -> Value {
    json!({
        "type": "mention",
        "mention": { "type": "page", "page": { "id": page_id } },
        "annotations": {
            "bold": false,
            "italic": false,
            "strikethrough": false,
            "underline": false,
            "code": false,
            "color": "default"
        },
        "plain_text": "",
        "href": null
    })
}

/// The type and payload of one generated block.
fn block_content(
    rng: &mut SplitMix64,
    first: bool,
    mention: Option<&str>,
) -> (&'static str, Value) {
    if first {
        return (
            "heading_1",
            json!({ "rich_text": [rich_text(&rng.sentence(2, 6))], "color": "default" }),
        );
    }
    let roll = rng.below(100);
    let block_type = match roll {
        0..=59 => "paragraph",
        60..=74 => "bulleted_list_item",
        75..=84 => "to_do",
        85..=89 => "heading_2",
        90..=94 => "code",
        95..=97 => "quote",
        _ => "divider",
    };
    let mut runs = vec![rich_text(&rng.sentence(4, 24))];
    if let Some(target) = mention {
        runs.push(page_mention(target));
    }
    let payload = match block_type {
        "divider" => json!({}),
        "to_do" => json!({ "rich_text": runs, "checked": rng.chance(50), "color": "default" }),
        "code" => json!({
            "rich_text": [rich_text(&rng.sentence(3, 12))],
            "caption": [],
            "language": *rng.pick(LANGUAGES)
        }),
        _ => json!({ "rich_text": runs, "color": "default" }),
    };
    (block_type, payload)
}

/// The `count` blocks of `page` in depth-first order. A fifth of list items nest under the
/// list item before them.
fn page_blocks(
    rng: &mut SplitMix64,
    page: &PagePlan,
    count: usize,
    mention_targets: &[String],
) -> Result<Vec<NoteBlockRow>, String> {
    let mut blocks: Vec<NoteBlockRow> = Vec::with_capacity(count);
    let mut top = 0;
    // The last top-level list item and the number of children it holds.
    let mut list_parent: Option<(usize, usize)> = None;
    for index in 0..count {
        let mention = (index > 0 && !mention_targets.is_empty() && rng.chance(MENTION_PERCENT))
            .then(|| rng.pick(mention_targets).as_str());
        let (block_type, payload) = block_content(rng, index == 0, mention);
        let nest = block_type == "bulleted_list_item" && list_parent.is_some() && rng.chance(20);
        let (parent_type, parent_page_id, parent_block_id, order_key) = match (nest, list_parent) {
            (true, Some((parent, children))) => {
                list_parent = Some((parent, children + 1));
                blocks[parent].has_children = 1;
                (
                    "block_id",
                    None,
                    Some(blocks[parent].id.clone()),
                    rank_key(children)?,
                )
            }
            _ => {
                let order_key = rank_key(top)?;
                top += 1;
                list_parent = (block_type == "bulleted_list_item").then_some((index, 0));
                ("page_id", Some(page.id.clone()), None, order_key)
            }
        };
        blocks.push(NoteBlockRow {
            id: rng.uuid(),
            page_id: page.id.clone(),
            parent_type: parent_type.to_string(),
            parent_page_id,
            parent_block_id,
            has_children: 0,
            in_trash: 0,
            block_type: block_type.to_string(),
            plain_text: plain_text_from_payload(block_type, &payload),
            payload: payload.to_string(),
            order_key,
            source_provider: None,
            source_object_id: None,
            source_last_edited_time: None,
            created_time: stamp(page.created),
            last_edited_time: stamp(page.edited),
        });
    }
    Ok(blocks)
}

async fn insert_blocks(
    tx: &mut Transaction<'_, Sqlite>,
    blocks: &[NoteBlockRow],
) -> Result<(), String> {
    for block in blocks {
        let payload: Value = serde_json::from_str(&block.payload).map_err(|e| e.to_string())?;
        let content = split_block_payload(&block.block_type, &payload)?;
        sqlx::query(
            "INSERT INTO notes_blocks
                (id, page_id, parent_type, parent_page_id, parent_block_id, type, attrs, text,
                 plain_text, order_key, created_time, last_edited_time)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&block.id)
        .bind(&block.page_id)
        .bind(&block.parent_type)
        .bind(&block.parent_page_id)
        .bind(&block.parent_block_id)
        .bind(&block.block_type)
        .bind(&content.attrs)
        .bind(&content.text)
        .bind(&block.plain_text)
        .bind(&block.order_key)
        .bind(&block.created_time)
        .bind(&block.last_edited_time)
        .execute(&mut **tx)
        .await
        .map_err(|e| format!("seed Notes block: {e}"))?;
    }
    Ok(())
}

/// One history snapshot of `page` holding `blocks`, an earlier and shorter state of the page.
async fn insert_snapshot(
    tx: &mut Transaction<'_, Sqlite>,
    rng: &mut SplitMix64,
    page: &PagePlan,
    blocks: &[NoteBlockRow],
    at: DateTime<Utc>,
    author: &str,
) -> Result<(), String> {
    let mut blocks = blocks.to_vec();
    for index in 0..blocks.len() {
        let id = blocks[index].id.clone();
        blocks[index].has_children = i64::from(
            blocks[index + 1..]
                .iter()
                .any(|block| block.parent_block_id.as_deref() == Some(&id)),
        );
    }
    let blocks_json =
        serde_json::to_string(&blocks).map_err(|e| format!("serialize snapshot blocks: {e}"))?;
    let hash =
        ganbaru_notes::project_history::store_page_history_blocks_tx(tx, &blocks_json).await?;
    let properties = json!({
        "title": { "id": "title", "type": "title", "title": [rich_text(&page.title)] }
    });
    let parent_type = if page.parent_page_id.is_some() {
        "page_id"
    } else {
        "workspace"
    };
    sqlx::query(
        "INSERT INTO notes_page_history_snapshots
            (id, page_id, parent_type, parent_page_id, title, properties, blocks,
             block_bundle_hash, block_count, reason, created_by, created_time, page_created_time,
             page_last_edited_time)
         VALUES (?, ?, ?, ?, ?, ?, '[]', ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(rng.uuid())
    .bind(&page.id)
    .bind(parent_type)
    .bind(&page.parent_page_id)
    .bind(&page.title)
    .bind(properties.to_string())
    .bind(&hash)
    .bind(blocks.len() as i64)
    .bind(HISTORY_REASON)
    .bind(author)
    .bind(stamp(at))
    .bind(stamp(page.created))
    .bind(stamp(at))
    .execute(&mut **tx)
    .await
    .map_err(|e| format!("seed Notes history snapshot: {e}"))?;
    Ok(())
}

/// The add-on pages of [`super::AddOnFixtures::large_page_blocks`] blocks each.
async fn seed_large_pages(
    seed: &Seed<'_>,
    tx: &mut Transaction<'_, Sqlite>,
    rng: &mut SplitMix64,
) -> Result<(), String> {
    let created = seed.history_start();
    for index in 0..seed.add_ons.large_pages {
        let page = PagePlan {
            id: names::large_page_id(index),
            title: format!("{} {}", names::LARGE_PAGE_TITLE, index + 1),
            parent_page_id: None,
            project_id: None,
            created,
            edited: plus_minutes(seed.anchor(), -60),
        };
        insert_page(tx, &page).await?;
        let count = usize::try_from(seed.add_ons.large_page_blocks).unwrap_or(0);
        let blocks = page_blocks(rng, &page, count, &[])?;
        insert_blocks(tx, &blocks).await?;
    }
    Ok(())
}

/// The empty pages that hold the add-on databases.
async fn seed_database_hosts(
    seed: &Seed<'_>,
    tx: &mut Transaction<'_, Sqlite>,
) -> Result<(), String> {
    for index in 0..seed.add_ons.databases {
        let page = PagePlan {
            id: names::database_host_page_id(index),
            title: format!("{} {}", names::LARGE_DATABASE_TITLE, index + 1),
            parent_page_id: None,
            project_id: None,
            created: seed.history_start(),
            edited: seed.history_start(),
        };
        insert_page(tx, &page).await?;
    }
    Ok(())
}

/// The add-on databases with a priority, an estimate, and a done flag on every row, through
/// the domain writes.
async fn seed_databases(seed: &Seed<'_>, rng: &mut SplitMix64) -> Result<(), String> {
    use ganbaru_notes::data_sources::{rows, schema};
    use ganbaru_notes::{
        NoteDataSourceRowPageCreate, NoteDataSourceSchemaUpdate, NoteDatabaseCreate, NoteParent,
    };
    const PRIORITIES: &[(&str, &str, &str)] = &[
        ("high", "High", "red"),
        ("normal", "Normal", "blue"),
        ("low", "Low", "gray"),
    ];
    for index in 0..seed.add_ons.databases {
        let host = names::database_host_page_id(index);
        let data_source_id = names::database_data_source_id(index);
        ganbaru_notes::databases::create_database(
            seed.pool,
            NoteDatabaseCreate {
                id: names::database_id(index),
                data_source_id: data_source_id.clone(),
                view_id: names::database_view_id(index),
                title: format!("{} {}", names::LARGE_DATABASE_TITLE, index + 1),
                parent: Some(NoteParent::PageId {
                    page_id: host.clone(),
                }),
                after_block_id: None,
                replace_block_id: None,
                icon: None,
                cover: None,
            },
        )
        .await?;
        let options: Vec<Value> = PRIORITIES
            .iter()
            .map(|(id, name, color)| json!({ "id": id, "name": name, "color": color }))
            .collect();
        schema::update_data_source_schema(
            seed.pool,
            &data_source_id,
            None,
            None,
            NoteDataSourceSchemaUpdate {
                properties: json!({
                    "Name": { "id": "title", "name": "Name", "type": "title", "title": {} },
                    "Priority": {
                        "id": "priority",
                        "name": "Priority",
                        "type": "select",
                        "select": { "options": options }
                    },
                    "Estimate": {
                        "id": "estimate",
                        "name": "Estimate",
                        "type": "number",
                        "number": { "format": "number" }
                    },
                    "Done": { "id": "done", "name": "Done", "type": "checkbox", "checkbox": {} }
                }),
            },
        )
        .await?;
        for _ in 0..seed.add_ons.database_rows {
            let priority = &options[usize::try_from(rng.below(options.len() as u64)).unwrap_or(0)];
            rows::create_data_source_row_page(
                seed.pool,
                &data_source_id,
                NoteDataSourceRowPageCreate {
                    id: rng.uuid(),
                    title: rng.sentence(2, 6),
                    first_block_id: rng.uuid(),
                    properties: Some(json!({
                        "Priority": { "select": priority },
                        "Estimate": { "number": rng.range(1, 13) },
                        "Done": { "checkbox": rng.chance(40) }
                    })),
                },
            )
            .await?;
        }
    }
    restamp_databases(seed).await
}

/// Gives the domain-written database rows seeded stamps and drops the snapshots the domain
/// recorded with random ids, which the profile does not count.
async fn restamp_databases(seed: &Seed<'_>) -> Result<(), String> {
    let at = stamp(seed.history_start());
    let statements = [
        "UPDATE notes_databases SET created_time = ?1, last_edited_time = ?1",
        "UPDATE notes_data_sources SET created_time = ?1, last_edited_time = ?1",
        "UPDATE notes_database_views SET created_time = ?1, last_edited_time = ?1",
        "UPDATE notes_pages SET created_time = ?1, last_edited_time = ?1
         WHERE parent_type = 'data_source_id' OR id IN (SELECT parent_page_id FROM notes_databases)",
        "UPDATE notes_blocks SET created_time = ?1, last_edited_time = ?1
         WHERE page_id IN (SELECT id FROM notes_pages WHERE parent_type = 'data_source_id')
            OR id IN (SELECT id FROM notes_databases)",
        "DELETE FROM notes_page_history_snapshots
         WHERE page_id IN (SELECT parent_page_id FROM notes_databases)
            OR page_id IN (SELECT id FROM notes_pages WHERE parent_type = 'data_source_id')",
        "DELETE FROM notes_page_history_pending",
        "DELETE FROM notes_project_history_dirty",
    ];
    let mut tx = seed.pool.begin().await.map_err(|e| e.to_string())?;
    let (deletes, updates): (Vec<&str>, Vec<&str>) = statements
        .into_iter()
        .partition(|statement| statement.starts_with("DELETE"));
    for statement in deletes {
        sqlx::query(sqlx::AssertSqlSafe(statement))
            .execute(&mut *tx)
            .await
            .map_err(|e| format!("clear Notes database side rows: {e}"))?;
    }
    super::set_applying(&mut tx, true).await?;
    for statement in updates {
        sqlx::query(sqlx::AssertSqlSafe(statement))
            .bind(&at)
            .execute(&mut *tx)
            .await
            .map_err(|e| format!("restamp Notes databases: {e}"))?;
    }
    super::set_applying(&mut tx, false).await?;
    tx.commit().await.map_err(|e| e.to_string())
}

/// Rebuilds the search, backlink, link fact, unresolved link, and mention notification
/// indexes, then gives their state rows the anchor stamp.
async fn rebuild_indexes(seed: &Seed<'_>) -> Result<(), String> {
    ganbaru_notes::search::rebuild_index(seed.pool).await?;
    ganbaru_notes::links::backlinks::rebuild_index(seed.pool).await?;
    ganbaru_notes::links::facts::rebuild_index(seed.pool).await?;
    ganbaru_notes::links::rebuild_unresolved_index(seed.pool).await?;
    ganbaru_notes::mention_notifications::refresh_all(seed.pool).await?;
    let at = stamp(seed.anchor());
    let statements = [
        "UPDATE notes_search_index SET updated_at = ?1",
        "UPDATE notes_search_index_state SET updated_at = ?1",
        "UPDATE notes_backlink_index SET updated_at = ?1",
        "UPDATE notes_backlink_index_state SET updated_at = ?1",
        "UPDATE notes_link_facts SET updated_at = ?1",
        "UPDATE notes_link_facts_state SET updated_at = ?1",
        "UPDATE notes_unresolved_link_index_state SET updated_at = ?1",
        "UPDATE notes_history_bundles SET created_at = ?1",
    ];
    for statement in statements {
        sqlx::query(sqlx::AssertSqlSafe(statement))
            .bind(&at)
            .execute(seed.pool)
            .await
            .map_err(|e| format!("restamp Notes indexes: {e}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan() -> PagePlan {
        PagePlan {
            id: "page".to_string(),
            title: "Page".to_string(),
            parent_page_id: None,
            project_id: None,
            created: DateTime::<Utc>::default(),
            edited: DateTime::<Utc>::default(),
        }
    }

    #[test]
    fn block_budgets_sum_to_the_total_and_keep_every_page_non_empty() {
        let mut rng = SplitMix64::new(3);
        for (pages, total) in [(1, 5), (2, 7), (5, 60), (1250, 50_000), (7, 7)] {
            let sizes = block_budget(pages, total, &mut rng);
            assert_eq!(sizes.len(), pages);
            assert_eq!(sizes.iter().sum::<usize>(), total);
            assert!(sizes.iter().all(|size| *size >= 1), "{sizes:?}");
        }
        assert!(block_budget(0, 10, &mut rng).is_empty());
    }

    #[test]
    fn shares_sum_to_the_total() {
        for (total, count) in [(5_000, 1_250), (6, 6), (3, 7), (0, 4)] {
            assert_eq!(
                (0..count)
                    .map(|index| share(total, count, index))
                    .sum::<usize>(),
                total
            );
        }
        assert_eq!(share(5, 0, 0), 0);
    }

    #[test]
    fn generated_blocks_have_valid_payloads_and_a_consistent_tree() {
        let mut rng = SplitMix64::new(11);
        let targets = vec!["5eed0000-0000-4000-8000-000000000001".to_string()];
        let blocks = page_blocks(&mut rng, &plan(), 400, &targets).unwrap();
        assert_eq!(blocks.len(), 400);
        assert_eq!(blocks[0].block_type, "heading_1");
        for (index, block) in blocks.iter().enumerate() {
            let payload: Value = serde_json::from_str(&block.payload).unwrap();
            ganbaru_notes::validation::validate_block_payload(&block.block_type, &payload)
                .unwrap_or_else(|error| panic!("{}: {error}", block.block_type));
            if let Some(parent) = &block.parent_block_id {
                let position = blocks.iter().position(|other| &other.id == parent).unwrap();
                assert!(position < index, "a child follows its parent");
                assert_eq!(blocks[position].has_children, 1);
                assert_eq!(blocks[position].block_type, "bulleted_list_item");
            }
        }
        assert!(blocks.iter().any(|block| block.parent_block_id.is_some()));
        assert!(blocks.iter().any(|block| {
            block
                .payload
                .contains("5eed0000-0000-4000-8000-000000000001")
        }));
    }

    #[test]
    fn snapshot_times_fall_strictly_inside_the_window() {
        let start = DateTime::<Utc>::default();
        let end = start + Duration::days(10);
        let times = snapshot_times(start, end, 4);
        assert_eq!(times.len(), 4);
        assert!(times.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(times.iter().all(|at| *at > start && *at < end));
        assert!(snapshot_times(start, end, 0).is_empty());
    }
}
