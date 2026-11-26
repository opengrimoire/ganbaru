//! The space each page lives in, as names are resolved within it.
//!
//! A page's space is the shared space of the nearest recorded scope root above it, a page, a
//! folder, or a project, and the personal space when no root stands above it. The walk follows
//! the sync engine's scope rules for Notes rows: a page continues to its child page block, its
//! data source, its row page, its folder, then its project, the first that is set; a block to
//! its parent block or page; a database to its block; a data source to its database; a folder
//! to its parent folder or project. A space still binding counts as the space it binds. A page
//! whose walk reaches a missing row or repeats a row has no known space, so a name it holds or
//! links to resolves nowhere.

use sqlx::{FromRow, SqlitePool};
use std::collections::{HashMap, HashSet};

/// Where a walk stands: a row of a Notes or Projects table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Kind {
    Page,
    Block,
    Database,
    DataSource,
    Folder,
    Project,
}

/// The space a page lives in.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PageSpace {
    /// No recorded scope root stands above the page.
    Personal,
    /// The shared space of the nearest root, as its lowercase hex id.
    Shared(String),
}

/// The space of every page, `None` for a page whose space cannot be known. A vault without any
/// recorded Notes or Projects scope root places every page in the personal space.
pub async fn page_spaces(pool: &SqlitePool) -> Result<HashMap<String, Option<PageSpace>>, String> {
    let roots = sqlx::query_as::<_, RootRow>(
        "SELECT scope_kind, root_key, lower(hex(space_id)) AS space
         FROM sync_scopes
         WHERE scope_kind IN ('notes_page', 'notes_folder', 'project')",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| format!("load notes scope roots: {e}"))?;
    let pages = sqlx::query_as::<_, ParentRow>(
        "SELECT id,
                CASE
                    WHEN child_block_id IS NOT NULL THEN 'block'
                    WHEN parent_data_source_id IS NOT NULL THEN 'data_source'
                    WHEN parent_row_page_id IS NOT NULL THEN 'page'
                    WHEN folder_id IS NOT NULL THEN 'folder'
                    WHEN project_id IS NOT NULL THEN 'project'
                END AS next_kind,
                COALESCE(child_block_id, parent_data_source_id, parent_row_page_id, folder_id,
                         project_id) AS next_key
         FROM notes_pages",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| format!("load notes page parents for spaces: {e}"))?;
    if roots.is_empty() {
        return Ok(pages
            .into_iter()
            .map(|page| (page.id, Some(PageSpace::Personal)))
            .collect());
    }
    let mut walker = Walker::default();
    for root in roots {
        let kind = match root.scope_kind.as_str() {
            "notes_page" => Kind::Page,
            "notes_folder" => Kind::Folder,
            _ => Kind::Project,
        };
        walker.roots.insert((kind, root.root_key), root.space);
    }
    for (kind, sql) in [
        (
            Kind::Block,
            "SELECT id,
                    CASE
                        WHEN parent_block_id IS NOT NULL THEN 'block'
                        WHEN parent_page_id IS NOT NULL THEN 'page'
                    END AS next_kind,
                    COALESCE(parent_block_id, parent_page_id) AS next_key
             FROM notes_blocks",
        ),
        (
            Kind::Database,
            "SELECT id, 'block' AS next_kind, block_id AS next_key FROM notes_databases",
        ),
        (
            Kind::DataSource,
            "SELECT id, 'database' AS next_kind, database_id AS next_key FROM notes_data_sources",
        ),
        (
            Kind::Folder,
            "SELECT id,
                    CASE
                        WHEN parent_folder_id IS NOT NULL THEN 'folder'
                        WHEN project_id IS NOT NULL THEN 'project'
                    END AS next_kind,
                    COALESCE(parent_folder_id, project_id) AS next_key
             FROM notes_folders",
        ),
        (
            Kind::Project,
            "SELECT id, NULL AS next_kind, NULL AS next_key FROM projects",
        ),
    ] {
        let rows = sqlx::query_as::<_, ParentRow>(sql)
            .fetch_all(pool)
            .await
            .map_err(|e| format!("load notes parents for spaces: {e}"))?;
        walker.insert(kind, rows)?;
    }
    let page_ids: Vec<String> = pages.iter().map(|page| page.id.clone()).collect();
    walker.insert(Kind::Page, pages)?;
    Ok(page_ids
        .into_iter()
        .map(|id| {
            let space = walker.space_of(Kind::Page, &id);
            (id, space)
        })
        .collect())
}

#[derive(FromRow)]
struct RootRow {
    scope_kind: String,
    root_key: String,
    space: String,
}

#[derive(FromRow)]
struct ParentRow {
    id: String,
    next_kind: Option<String>,
    next_key: Option<String>,
}

/// The parent rows and roots a walk reads, with the spaces found so far.
#[derive(Default)]
struct Walker {
    roots: HashMap<(Kind, String), String>,
    parents: HashMap<(Kind, String), Option<(Kind, String)>>,
    found: HashMap<(Kind, String), Option<PageSpace>>,
}

impl Walker {
    fn insert(&mut self, kind: Kind, rows: Vec<ParentRow>) -> Result<(), String> {
        for row in rows {
            let next = match (row.next_kind.as_deref(), row.next_key) {
                (Some(next_kind), Some(next_key)) => Some((parse_kind(next_kind)?, next_key)),
                _ => None,
            };
            self.parents.insert((kind, row.id), next);
        }
        Ok(())
    }

    /// The space of row `key` of `kind`, remembering it for every row the walk passes.
    fn space_of(&mut self, kind: Kind, key: &str) -> Option<PageSpace> {
        let mut path = Vec::new();
        let mut passed = HashSet::new();
        let mut at = (kind, key.to_string());
        let space = loop {
            if let Some(space) = self.found.get(&at) {
                break space.clone();
            }
            if !passed.insert(at.clone()) {
                break None;
            }
            path.push(at.clone());
            if let Some(space) = self.roots.get(&at) {
                break Some(PageSpace::Shared(space.clone()));
            }
            match self.parents.get(&at) {
                None => break None,
                Some(None) => break Some(PageSpace::Personal),
                Some(Some(next)) => at = next.clone(),
            }
        };
        for row in path {
            self.found.insert(row, space.clone());
        }
        space
    }
}

fn parse_kind(value: &str) -> Result<Kind, String> {
    match value {
        "page" => Ok(Kind::Page),
        "block" => Ok(Kind::Block),
        "database" => Ok(Kind::Database),
        "data_source" => Ok(Kind::DataSource),
        "folder" => Ok(Kind::Folder),
        "project" => Ok(Kind::Project),
        other => Err(format!("unknown notes parent kind {other}")),
    }
}
