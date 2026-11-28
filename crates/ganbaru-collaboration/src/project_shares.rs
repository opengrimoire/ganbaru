//! The earlier shares inside a project, and what sharing the whole project does to each.
//!
//! An earlier share is a top-level shared space, one whose charter parent is the personal space,
//! whose root is a Notes folder, a Notes page, or a Chat channel inside the project. The sync
//! engine's scope walk stops at every recorded root, so a share of the project neither moves
//! those rows nor finds those spaces; this module finds them by walking the domain parents of
//! each such root up to its project, in the order the engine's scope rules give: a page
//! continues to its child page block, its data source, its row page, its folder, then its
//! project, the first that is set; a block to its parent block or page; a database to its
//! block; a data source to its database; a folder to its parent folder or project; a channel to
//! its project. The walk passes other roots on the way, so a page shared before the folder above
//! it was shared still counts. A walk that reaches a missing row, repeats a row, or runs past
//! [`MAX_PROJECT_WALK`] steps reaches no project.
//!
//! A child space founded after the project was shared hangs from the project space and is never
//! an earlier share, so the same read lists the earlier shares before a project share, after it,
//! and when its sharing stops.

use std::collections::HashSet;

use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync_contracts::{ScopeKind, SpaceId};
use sqlx::{Row, SqlitePool};

use crate::space_read::SpaceReadError;

/// Most parent steps one walk from an earlier share's root to its project takes.
pub const MAX_PROJECT_WALK: usize = 256;

/// Most earlier shares a project lists. A project holding more is refused rather than listed in
/// part, since a share missing from the list would be neither shown nor adopted.
pub const MAX_EARLIER_SHARES: usize = 200;

/// A top-level shared space rooted inside a project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EarlierShare {
    /// The kind of its root.
    pub kind: ScopeKind,
    /// The key of its root.
    pub root_key: String,
    /// The space.
    pub space: SpaceId,
    /// The root's title, empty when the row holds none.
    pub title: String,
    /// Whether the person reading owns the space.
    pub owned: bool,
    /// Whether this device anchors the space.
    pub anchored_here: bool,
    /// How many people other than the owner hold a grant in the space.
    pub others: u64,
    /// Whether child spaces of its own hang from the space.
    pub has_child_spaces: bool,
}

/// What sharing the whole project does to one earlier share.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Adoption {
    /// The share becomes an inheriting child of the project space: the project's people reach
    /// it, and the people it admitted itself keep their grants.
    Inherit,
    /// The person keeps the share to its own people, so the project's people never reach it.
    Restricted,
    /// Another person owns the space, so it stays as it is.
    NotOwner,
    /// Another device anchors the space, so it stays as it is until shared from there.
    AnchoredElsewhere,
    /// Child spaces hang from the space, so it stays as it is: the anchor bounds the depth of
    /// the space it adopts, not of the spaces under it.
    HasChildSpaces,
}

impl EarlierShare {
    /// What sharing the project does to this share when the person keeps the shares in
    /// `restricted` to their own people. Only the owner on the anchoring device adopts a share,
    /// since the space parent entry needs the space's own anchor to sequence it.
    pub fn adoption(&self, restricted: &[(ScopeKind, String)]) -> Adoption {
        if !self.owned {
            Adoption::NotOwner
        } else if !self.anchored_here {
            Adoption::AnchoredElsewhere
        } else if self.has_child_spaces {
            Adoption::HasChildSpaces
        } else if restricted
            .iter()
            .any(|(kind, key)| *kind == self.kind && *key == self.root_key)
        {
            Adoption::Restricted
        } else {
            Adoption::Inherit
        }
    }
}

/// The earlier shares inside project `project_id`, ordered by kind and root key, as `reader`
/// sees them. A vault without shared spaces lists none.
///
/// Every top-level share in the vault is a candidate, and the cap applies to the project's own
/// shares only, so shares in other projects never push this project's out of the list.
///
/// # Errors
///
/// Returns [`SpaceReadError`] when a read fails, a stored space id is malformed, or the project
/// holds more than [`MAX_EARLIER_SHARES`] earlier shares.
pub async fn earlier_shares_in_project(
    pool: &SqlitePool,
    project_id: &str,
    reader: &PersonPublicKey,
) -> Result<Vec<EarlierShare>, SpaceReadError> {
    earlier_shares_up_to(pool, project_id, reader, MAX_EARLIER_SHARES).await
}

/// [`earlier_shares_in_project`] refusing more than `limit` shares.
pub(crate) async fn earlier_shares_up_to(
    pool: &SqlitePool,
    project_id: &str,
    reader: &PersonPublicKey,
    limit: usize,
) -> Result<Vec<EarlierShare>, SpaceReadError> {
    let candidates = sqlx::query(
        "SELECT sc.scope_kind, sc.root_key, s.space_id,
                s.anchor_device_id IS NOT NULL AND s.anchor_device_id = s.local_device_id
                    AS anchored_here,
                EXISTS(SELECT 1 FROM sync_people o
                       WHERE o.space_id = s.space_id AND o.is_owner = 1 AND o.person_key = ?)
                    AS owned,
                (SELECT COUNT(*) FROM sync_people m
                 WHERE m.space_id = s.space_id AND m.is_owner = 0
                   AND m.removed_revision IS NULL
                   AND (m.direct_capabilities IS NOT NULL
                        OR m.inherited_capabilities IS NOT NULL)) AS others,
                EXISTS(SELECT 1 FROM sync_spaces c WHERE c.parent_space_id = s.space_id)
                    AS has_child_spaces
         FROM sync_scopes sc
         JOIN sync_spaces s ON s.space_id = sc.space_id
         JOIN sync_spaces p ON p.space_id = s.parent_space_id
         WHERE sc.state = 'active' AND s.kind = 'shared' AND s.state = 'active'
           AND p.kind = 'personal'
           AND sc.scope_kind IN ('notes_folder', 'notes_page', 'chat_channel')
         ORDER BY sc.scope_kind, sc.root_key",
    )
    .bind(reader.as_bytes().as_slice())
    .fetch_all(pool)
    .await?;
    let mut shares = Vec::new();
    for row in candidates {
        let kind = match row.get::<String, _>("scope_kind").as_str() {
            "notes_folder" => ScopeKind::NotesFolder,
            "notes_page" => ScopeKind::NotesPage,
            "chat_channel" => ScopeKind::ChatChannel,
            _ => return Err(SpaceReadError::Malformed),
        };
        let root_key: String = row.get("root_key");
        let start = match kind {
            ScopeKind::NotesFolder => Step::Folder,
            ScopeKind::ChatChannel => Step::Channel,
            _ => Step::Page,
        };
        if project_of(pool, start, &root_key).await?.as_deref() != Some(project_id) {
            continue;
        }
        if shares.len() == limit {
            return Err(SpaceReadError::TooMany { limit });
        }
        let space = SpaceId::from_slice(&row.get::<Vec<u8>, _>("space_id"))
            .ok_or(SpaceReadError::Malformed)?;
        let others =
            u64::try_from(row.get::<i64, _>("others")).map_err(|_| SpaceReadError::Malformed)?;
        shares.push(EarlierShare {
            kind,
            title: title_of(pool, kind, &root_key).await?,
            root_key,
            space,
            owned: row.get("owned"),
            anchored_here: row.get("anchored_here"),
            others,
            has_child_spaces: row.get("has_child_spaces"),
        });
    }
    Ok(shares)
}

/// A row on the walk from a root to its project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Step {
    Page,
    Block,
    Database,
    DataSource,
    Folder,
    Channel,
    Project,
}

impl Step {
    /// The query naming the next row of a row of this kind, as a kind and key.
    fn parent_query(self) -> &'static str {
        match self {
            Self::Page => {
                "SELECT CASE
                            WHEN child_block_id IS NOT NULL THEN 'block'
                            WHEN parent_data_source_id IS NOT NULL THEN 'data_source'
                            WHEN parent_row_page_id IS NOT NULL THEN 'page'
                            WHEN folder_id IS NOT NULL THEN 'folder'
                            WHEN project_id IS NOT NULL THEN 'project'
                        END AS next_kind,
                        COALESCE(child_block_id, parent_data_source_id, parent_row_page_id,
                                 folder_id, project_id) AS next_key
                 FROM notes_pages WHERE id = ?"
            }
            Self::Block => {
                "SELECT CASE
                            WHEN parent_block_id IS NOT NULL THEN 'block'
                            WHEN parent_page_id IS NOT NULL THEN 'page'
                        END AS next_kind,
                        COALESCE(parent_block_id, parent_page_id) AS next_key
                 FROM notes_blocks WHERE id = ?"
            }
            Self::Database => {
                "SELECT 'block' AS next_kind, block_id AS next_key
                 FROM notes_databases WHERE id = ?"
            }
            Self::DataSource => {
                "SELECT 'database' AS next_kind, database_id AS next_key
                 FROM notes_data_sources WHERE id = ?"
            }
            Self::Folder => {
                "SELECT CASE
                            WHEN parent_folder_id IS NOT NULL THEN 'folder'
                            WHEN project_id IS NOT NULL THEN 'project'
                        END AS next_kind,
                        COALESCE(parent_folder_id, project_id) AS next_key
                 FROM notes_folders WHERE id = ?"
            }
            Self::Channel => {
                "SELECT 'project' AS next_kind, project_id AS next_key
                 FROM chat_channels WHERE id = ?"
            }
            Self::Project => "SELECT NULL AS next_kind, NULL AS next_key",
        }
    }

    fn parse(name: &str) -> Option<Self> {
        match name {
            "page" => Some(Self::Page),
            "block" => Some(Self::Block),
            "database" => Some(Self::Database),
            "data_source" => Some(Self::DataSource),
            "folder" => Some(Self::Folder),
            "project" => Some(Self::Project),
            _ => None,
        }
    }
}

/// The project the walk from row `key` of kind `start` reaches, `None` for a walk that ends
/// before a project, reaches a missing row, repeats a row, or runs too long.
async fn project_of(
    pool: &SqlitePool,
    start: Step,
    key: &str,
) -> Result<Option<String>, SpaceReadError> {
    let mut at = (start, key.to_string());
    let mut passed = HashSet::new();
    for _ in 0..MAX_PROJECT_WALK {
        if at.0 == Step::Project {
            return Ok(Some(at.1));
        }
        if !passed.insert(at.clone()) {
            return Ok(None);
        }
        let Some(row) = sqlx::query(at.0.parent_query())
            .bind(&at.1)
            .fetch_optional(pool)
            .await?
        else {
            return Ok(None);
        };
        let next_kind: Option<String> = row.get("next_kind");
        let next_key: Option<String> = row.get("next_key");
        let (Some(next_kind), Some(next_key)) = (next_kind, next_key) else {
            return Ok(None);
        };
        let Some(next) = Step::parse(&next_kind) else {
            return Err(SpaceReadError::Malformed);
        };
        at = (next, next_key);
    }
    Ok(None)
}

/// The title of the root row `key` of `kind`, empty when the row holds none.
async fn title_of(pool: &SqlitePool, kind: ScopeKind, key: &str) -> Result<String, SpaceReadError> {
    let query = match kind {
        ScopeKind::NotesFolder => "SELECT name FROM notes_folders WHERE id = ?",
        ScopeKind::ChatChannel => "SELECT name FROM chat_channels WHERE id = ?",
        _ => "SELECT title FROM notes_pages WHERE id = ?",
    };
    let title: Option<Option<String>> = sqlx::query_scalar(query)
        .bind(key)
        .fetch_optional(pool)
        .await?;
    Ok(title.flatten().unwrap_or_default())
}
