//! Capability checks a Notes command runs before it writes.
//!
//! A Notes row in a shared space changes only when the person's access in that space allows
//! it. The anchor judges every sealed change, and the local seal drops a change the person may
//! not make, but the dropped change would still stay in the local domain rows and leave this
//! device out of step with the space. These checks refuse the command first, so a refused
//! change never touches the vault.
//!
//! The check resolves each named row's home through the same scope rules the seal uses, read
//! from the domain rows so a row created and not yet sealed resolves too. A row in the personal
//! space needs nothing. A row in an active space needs the person's active entry with the
//! capability the write asks for. A row in a space this device is still binding is let through,
//! as the seal holds its change until the binding finishes and judges it then; only the device
//! that began the share holds such a binding. A row whose home cannot be confirmed is refused.

use ganbaru_collaboration::{MemberStatus, members_of_space};
use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync::Engine;
use ganbaru_sync::manifest::vault::notes as tables;
use ganbaru_sync::manifest::vault::projects::PROJECTS_TABLE;
use ganbaru_sync::scope::{Home, Resolver};
use ganbaru_sync_contracts::{Capabilities, ScopeKind, SpaceId, TableId};
use sqlx::{SqliteConnection, SqlitePool};

// Every refusal starts with `Notes refused (<code>):`, so the interface recognizes it by its
// code and shows its own localized text; the rest is diagnostic text for logs.
/// Refusal for a person whose access in the space does not allow the change.
pub(crate) const NOT_PERMITTED: &str =
    "Notes refused (not_permitted): your access to this shared space does not allow the change";
/// Refusal for a row whose space cannot be confirmed.
pub(crate) const UNRESOLVED: &str =
    "Notes refused (unresolved): the space this belongs to could not be confirmed";
/// Refusal for a shared row on a device without the person identity.
pub(crate) const NO_IDENTITY: &str =
    "Notes refused (no_identity): the person identity is not ready";
/// Refusal for a move that would carry a row into another space.
pub(crate) const ACROSS_SPACES: &str = "Notes refused (across_spaces): moving this would change who can see it, so it has to be copied instead";
/// Refusal for copying a page into another space while a page inside it is shared on its own.
pub(crate) const SHARED_SUBPAGES: &str = "Notes refused (shared_subpages): a page inside is shared on its own, so this cannot be copied to another space";

/// What a command does to the rows it names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NoteWrite {
    /// Changes content: blocks, titles, properties, databases, templates, or aliases.
    Content,
    /// Adds or changes a comment, a reaction, a thread, or a suggestion.
    Comment,
    /// Accepts or rejects a suggestion.
    Decide,
    /// Moves, trashes, restores, archives, or deletes a row. When the row is itself the root of
    /// its space, this changes the space and needs space management.
    Placement,
}

/// One row a command writes or writes under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Item {
    table: TableId,
    key: String,
}

impl Item {
    fn of(table: TableId, key: &str) -> Self {
        Self {
            table,
            key: key.trim().to_string(),
        }
    }

    /// A Notes page.
    pub(crate) fn page(id: &str) -> Self {
        Self::of(tables::PAGES_TABLE, id)
    }

    /// A Notes folder.
    pub(crate) fn folder(id: &str) -> Self {
        Self::of(tables::FOLDERS_TABLE, id)
    }

    /// A Notes block.
    pub(crate) fn block(id: &str) -> Self {
        Self::of(tables::BLOCKS_TABLE, id)
    }

    /// A Notes database.
    pub(crate) fn database(id: &str) -> Self {
        Self::of(tables::DATABASES_TABLE, id)
    }

    /// A Notes data source.
    pub(crate) fn data_source(id: &str) -> Self {
        Self::of(tables::DATA_SOURCES_TABLE, id)
    }

    /// A database view.
    pub(crate) fn view(id: &str) -> Self {
        Self::of(tables::VIEWS_TABLE, id)
    }

    /// A page template.
    pub(crate) fn page_template(id: &str) -> Self {
        Self::of(tables::PAGE_TEMPLATES_TABLE, id)
    }

    /// A data source template.
    pub(crate) fn data_source_template(id: &str) -> Self {
        Self::of(tables::DATA_SOURCE_TEMPLATES_TABLE, id)
    }

    /// A comment thread.
    pub(crate) fn thread(id: &str) -> Self {
        Self::of(tables::THREADS_TABLE, id)
    }

    /// A comment.
    pub(crate) fn comment(id: &str) -> Self {
        Self::of(tables::COMMENTS_TABLE, id)
    }

    /// A suggestion.
    pub(crate) fn suggestion(id: &str) -> Self {
        Self::of(tables::SUGGESTIONS_TABLE, id)
    }

    /// A project, for Notes rows created at a project's top level.
    pub(crate) fn project(id: &str) -> Self {
        Self::of(PROJECTS_TABLE, id)
    }

    /// The root kind this row would be recorded as, for rows that can be a space root.
    fn root_kind(&self) -> Option<ScopeKind> {
        match self.table {
            table if table == tables::PAGES_TABLE => Some(ScopeKind::NotesPage),
            table if table == tables::FOLDERS_TABLE => Some(ScopeKind::NotesFolder),
            _ => None,
        }
    }
}

/// The parent row a page or block names, when it names one.
pub(crate) fn parent_item(parent: &ganbaru_notes::models::NoteParent) -> Option<Item> {
    use ganbaru_notes::models::NoteParent;
    match parent {
        NoteParent::Workspace { .. } => None,
        NoteParent::PageId { page_id } => Some(Item::page(page_id)),
        NoteParent::BlockId { block_id } => Some(Item::block(block_id)),
        NoteParent::DataSourceId { data_source_id } => Some(Item::data_source(data_source_id)),
    }
}

/// The thread or the commented row a new comment writes under.
pub(crate) fn comment_target(request: &ganbaru_notes::models::NoteCommentCreate) -> Vec<Item> {
    request
        .discussion_id
        .as_deref()
        .map(Item::thread)
        .into_iter()
        .chain(request.parent.as_ref().and_then(parent_item))
        .collect()
}

/// The blocks a new database block is placed after or replaces, with its parent.
pub(crate) fn database_placement(
    parent: Option<&ganbaru_notes::models::NoteParent>,
    after_block_id: Option<&str>,
    replace_block_id: Option<&str>,
) -> Vec<Item> {
    parent
        .and_then(parent_item)
        .into_iter()
        .chain(after_block_id.map(Item::block))
        .chain(replace_block_id.map(Item::block))
        .collect()
}

/// The rows a new or moved page or block lands under: its parent, folder, and project.
pub(crate) fn under(
    parent: Option<&ganbaru_notes::models::NoteParent>,
    folder_id: Option<&str>,
    project_id: Option<&str>,
) -> Vec<Item> {
    parent
        .and_then(parent_item)
        .into_iter()
        .chain(folder_id.map(Item::folder))
        .chain(project_id.map(Item::project))
        .collect()
}

/// The rows a layout change writes: the data source, and the database and view it is shown
/// through when named. A view homes in its data source's space first, so a linked view of a
/// data source in another space needs that space as well as its own database's.
pub(crate) fn view_rows(
    data_source_id: &str,
    database_id: Option<&str>,
    view_id: Option<&str>,
) -> Vec<Item> {
    std::iter::once(Item::data_source(data_source_id))
        .chain(database_id.map(Item::database))
        .chain(view_id.map(Item::view))
        .collect()
}

/// The rows creating a linked database view writes under: its placement, the source block it
/// lands beside when no placement is named, and the source data source, since the new view
/// row lives in the space of the data source it shows.
pub(crate) async fn linked_database_rows(
    pool: &SqlitePool,
    request: &ganbaru_notes::models::NoteLinkedDatabaseCreate,
) -> Result<Vec<Item>, String> {
    let mut rows = database_placement(
        request.parent.as_ref(),
        request.after_block_id.as_deref(),
        request.replace_block_id.as_deref(),
    );
    rows.push(Item::block(&request.source_block_id));
    let data_source: Option<String> = sqlx::query_scalar(
        "SELECT json_extract(json_patch(attrs, text), '$.data_source_id') FROM notes_blocks
         WHERE id = ? AND type = 'child_database'",
    )
    .bind(request.source_block_id.trim())
    .fetch_optional(pool)
    .await
    .map_err(|error| format!("read linked database source: {error}"))?
    .flatten();
    rows.extend(data_source.map(|id| Item::data_source(&id)));
    Ok(rows)
}

/// The rows a page lives under, read from its stored parent columns, for a command that adds a
/// sibling next to it. A missing page has none.
pub(crate) async fn page_container(pool: &SqlitePool, page_id: &str) -> Result<Vec<Item>, String> {
    type Parents = (
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    );
    let row: Option<Parents> = sqlx::query_as(
        "SELECT child_block_id, parent_data_source_id, parent_row_page_id, folder_id, project_id
         FROM notes_pages WHERE id = ?",
    )
    .bind(page_id.trim())
    .fetch_optional(pool)
    .await
    .map_err(|error| format!("read Notes page parents: {error}"))?;
    let Some((block, data_source, row_page, folder, project)) = row else {
        return Ok(Vec::new());
    };
    Ok(block
        .map(|id| Item::block(&id))
        .into_iter()
        .chain(data_source.map(|id| Item::data_source(&id)))
        .chain(row_page.map(|id| Item::page(&id)))
        .chain(folder.map(|id| Item::folder(&id)))
        .chain(project.map(|id| Item::project(&id)))
        .collect())
}

/// Refuses unless this person may make `write` to every row of `items`.
pub(crate) async fn require(
    pool: &SqlitePool,
    items: &[Item],
    write: NoteWrite,
) -> Result<(), String> {
    let needs = needs(pool, items, write).await?;
    if needs.is_empty() {
        return Ok(());
    }
    let own = own_person(pool).await?;
    check_needs(pool, &needs, own.as_ref(), now_ms()).await
}

/// Whether this person may make `write` to every row of `items`. Only a failure to read the
/// vault is an error, so a caller can skip the rows it may not change.
pub(crate) async fn allows(
    pool: &SqlitePool,
    items: &[Item],
    write: NoteWrite,
) -> Result<bool, String> {
    let needs = match needs(pool, items, write).await {
        Ok(needs) => needs,
        Err(error) if is_refusal(&error) => return Ok(false),
        Err(error) => return Err(error),
    };
    if needs.is_empty() {
        return Ok(true);
    }
    let own = own_person(pool).await?;
    match check_needs(pool, &needs, own.as_ref(), now_ms()).await {
        Ok(()) => Ok(true),
        Err(error) if is_refusal(&error) => Ok(false),
        Err(error) => Err(error),
    }
}

/// Whether `item` lives in the same space as any row of `others`, for a rule kept per space
/// such as page names. A space still binding counts as the space it binds, and a row of
/// `others` whose home cannot be confirmed counts as elsewhere, since the engine's repair
/// still keeps one value per space once it resolves. Refuses when `item` itself cannot be
/// placed. Reads through `conn`, so a write transaction can check the rule it keeps before it
/// writes.
pub(crate) async fn shares_space_with(
    conn: &mut SqliteConnection,
    item: &Item,
    others: &[Item],
) -> Result<bool, String> {
    if others.is_empty() {
        return Ok(false);
    }
    let engine = Engine::vault();
    let mut resolver = Resolver::new();
    let mut space_of = async |item: &Item| {
        resolver
            .resolve_materialized(&engine, &mut *conn, item.table, &item.key)
            .await
            .map(|home| match home {
                Home::Personal => Some(None),
                Home::Space(space) | Home::Pending(space) => Some(Some(space)),
                Home::Unresolved(_) => None,
            })
            .map_err(|error| format!("resolve Notes space: {error}"))
    };
    let Some(own) = space_of(item).await? else {
        return Err(UNRESOLVED.to_string());
    };
    for other in others {
        if space_of(other).await? == Some(own) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The shared space `item` lives in, for choosing whose names a view shows: `None` for a
/// personal row and for a row whose home cannot be confirmed, since a view never writes.
pub(crate) async fn home_space(pool: &SqlitePool, item: &Item) -> Result<Option<SpaceId>, String> {
    let engine = Engine::vault();
    let mut conn = pool
        .acquire()
        .await
        .map_err(|error| format!("open Notes space read: {error}"))?;
    let home = Resolver::new()
        .resolve_materialized(&engine, &mut conn, item.table, &item.key)
        .await
        .map_err(|error| format!("resolve Notes space: {error}"))?;
    Ok(match home {
        Home::Space(space) | Home::Pending(space) => Some(space),
        Home::Personal | Home::Unresolved(_) => None,
    })
}

/// The spaces a move of `item` under `destination` would leave and enter, each `None` for the
/// personal space, or None when the move stays in its space. The destination is the first row
/// of `destination`, the most specific container, or the personal space when it names none. A
/// row that is the root of its own space keeps that space wherever it moves, so it never
/// crosses. Refuses when either home cannot be confirmed, so a move fails closed.
async fn crossing(
    pool: &SqlitePool,
    item: &Item,
    destination: &[Item],
) -> Result<Option<(Option<SpaceId>, Option<SpaceId>)>, String> {
    let engine = Engine::vault();
    let mut resolver = Resolver::new();
    let mut conn = pool
        .acquire()
        .await
        .map_err(|error| format!("open Notes move check: {error}"))?;
    if is_space_root(&mut conn, item).await? {
        return Ok(None);
    }
    let mut space_of = async |item: &Item| {
        let home = resolver
            .resolve_materialized(&engine, &mut conn, item.table, &item.key)
            .await
            .map_err(|error| format!("resolve Notes space: {error}"))?;
        match home {
            Home::Personal => Ok(None),
            Home::Space(space) | Home::Pending(space) => Ok(Some(space)),
            Home::Unresolved(_) => Err(UNRESOLVED.to_string()),
        }
    };
    let from = space_of(item).await?;
    let to = match destination.first() {
        Some(container) => space_of(container).await?,
        None => None,
    };
    Ok((from != to).then_some((from, to)))
}

/// Whether moving `item` under `destination` would carry it into another space, by the rules
/// of [`crossing`].
pub(crate) async fn moves_across_spaces(
    pool: &SqlitePool,
    item: &Item,
    destination: &[Item],
) -> Result<bool, String> {
    Ok(crossing(pool, item, destination).await?.is_some())
}

/// Refuses a move that would carry `item` into another space, since a move cannot change who
/// can see a row; the caller copies the row instead.
pub(crate) async fn refuse_move_across_spaces(
    pool: &SqlitePool,
    item: &Item,
    destination: &[Item],
) -> Result<(), String> {
    if moves_across_spaces(pool, item, destination).await? {
        return Err(ACROSS_SPACES.to_string());
    }
    Ok(())
}

/// The row a move of block `block_id` carries: a child page block moves with its page, so it
/// is judged as the page and a space root stays free to move; any other block is itself.
pub(crate) async fn moved_block_item(pool: &SqlitePool, block_id: &str) -> Result<Item, String> {
    let block_id = block_id.trim();
    let is_page: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM notes_pages WHERE id = ? AND child_block_id = ?)",
    )
    .bind(block_id)
    .bind(block_id)
    .fetch_one(pool)
    .await
    .map_err(|error| format!("read Notes moved block: {error}"))?;
    Ok(if is_page {
        Item::page(block_id)
    } else {
        Item::block(block_id)
    })
}

/// Whether moving block `block_id` into page `page_id` would carry it into another space.
pub(crate) async fn block_move_crosses_spaces(
    pool: &SqlitePool,
    block_id: &str,
    page_id: &str,
) -> Result<bool, String> {
    let item = moved_block_item(pool, block_id).await?;
    moves_across_spaces(pool, &item, &[Item::page(page_id)]).await
}

/// Refuses copying page `page_id` under `destination` in another space while a page inside it
/// is shared on its own, since sending the original to Trash afterwards would take that share
/// with it.
pub(crate) async fn refuse_copy_over_shared_subpages(
    pool: &SqlitePool,
    page_id: &str,
    destination: &[Item],
) -> Result<(), String> {
    if moves_across_spaces(pool, &Item::page(page_id), destination).await?
        && !shared_subpages(pool, page_id).await?.is_empty()
    {
        return Err(SHARED_SUBPAGES.to_string());
    }
    Ok(())
}

/// The pages below `page_id` that are the root of a shared space of their own, pending ones
/// included, ordered by id.
pub(crate) async fn shared_subpages(
    pool: &SqlitePool,
    page_id: &str,
) -> Result<Vec<SharedSubpage>, String> {
    let page_id = page_id.trim();
    let roots: Vec<(String, String)> = sqlx::query_as(
        "SELECT scopes.root_key, COALESCE(page.title, '')
         FROM sync_scopes AS scopes
         JOIN sync_spaces AS spaces ON spaces.space_id = scopes.space_id
         JOIN notes_pages AS page ON page.id = scopes.root_key
         WHERE scopes.scope_kind = 'notes_page' AND scopes.root_key <> ?
           AND spaces.kind = 'shared' AND spaces.state = 'active'
         ORDER BY scopes.root_key",
    )
    .bind(page_id)
    .fetch_all(pool)
    .await
    .map_err(|error| format!("read Notes shared subpages: {error}"))?;
    let mut inside = Vec::new();
    for (root, title) in roots {
        let ancestors = ganbaru_notes::reads::page_ancestor_ids(pool, &root).await?;
        if ancestors.iter().any(|ancestor| ancestor == page_id) {
            inside.push(SharedSubpage {
                page_id: root,
                title: Some(title).filter(|title| !title.trim().is_empty()),
            });
        }
    }
    Ok(inside)
}

/// What moving page `page_id` under `destination` would do when it leaves its space, or None
/// when it stays: both sides, whether the person may copy it there instead, and the shared
/// subpages that keep the copy from being offered.
pub(crate) async fn move_spaces(
    pool: &SqlitePool,
    page_id: &str,
    destination: &[Item],
) -> Result<Option<MoveSpaces>, String> {
    let page = Item::page(page_id);
    let Some((from_space, to_space)) = crossing(pool, &page, destination).await? else {
        return Ok(None);
    };
    let to = match destination.first() {
        Some(container) => shared_roots_of(pool, container).await?,
        None => Vec::new(),
    };
    let mut sources = page_container(pool, page_id).await?;
    sources.push(page.clone());
    let shared_subpages = shared_subpages(pool, page_id).await?;
    let verdict = if !shared_subpages.is_empty() {
        CopyVerdict::SharedSubpages
    } else if allows(pool, &sources, NoteWrite::Content).await?
        && allows(pool, destination, NoteWrite::Content).await?
        && allows(pool, std::slice::from_ref(&page), NoteWrite::Placement).await?
    {
        CopyVerdict::Allowed
    } else {
        CopyVerdict::NotPermitted
    };
    let own = own_person(pool).await?;
    Ok(Some(MoveSpaces {
        from: shared_roots_of(pool, &page).await?,
        to,
        leaving: space_summary(pool, from_space, own.as_ref()).await?,
        entering: space_summary(pool, to_space, own.as_ref()).await?,
        verdict,
        shared_subpages,
    }))
}

/// The title and audience of a shared space, or None for the personal space.
async fn space_summary(
    pool: &SqlitePool,
    space: Option<SpaceId>,
    own: Option<&PersonPublicKey>,
) -> Result<Option<SpaceSummary>, String> {
    let Some(space) = space else {
        return Ok(None);
    };
    let members = members_of_space(pool, &space, now_ms())
        .await
        .map_err(|error| format!("read Notes space members: {error}"))?;
    let other_people = members
        .iter()
        .filter(|member| Some(&member.person) != own && member.status == MemberStatus::Active)
        .count();
    Ok(Some(SpaceSummary {
        title: crate::collaboration::scoped::space_title(pool, &space).await?,
        other_people: u32::try_from(other_people).unwrap_or(u32::MAX),
    }))
}

/// Whether the copy a move across spaces turns into may be offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum CopyVerdict {
    /// The person may copy the page there and send the original to Trash.
    Allowed,
    /// The person may not edit the page, may not add to the destination, or may not move the
    /// original to Trash.
    NotPermitted,
    /// A page inside is shared on its own, and sending the original to Trash would take it.
    SharedSubpages,
}

/// A shared space as the copy confirmation names it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SpaceSummary {
    /// The shared root's title, None when it is empty or not held.
    pub(crate) title: Option<String>,
    /// How many people other than this person hold active access.
    pub(crate) other_people: u32,
}

/// A page shared on its own below the page being copied.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SharedSubpage {
    /// The page's id.
    pub(crate) page_id: String,
    /// The page's title, None when it is empty.
    pub(crate) title: Option<String>,
}

/// What a move across spaces would change, for the copy the interface offers instead.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MoveSpaces {
    /// Roots of the space the row lives in now, empty for the personal space.
    pub(crate) from: Vec<SharedRoot>,
    /// Roots of the destination's space, empty for the personal space.
    pub(crate) to: Vec<SharedRoot>,
    /// The space the original leaves, None for the personal space.
    pub(crate) leaving: Option<SpaceSummary>,
    /// The space the copy enters, None for the personal space.
    pub(crate) entering: Option<SpaceSummary>,
    /// Whether the copy may be offered.
    pub(crate) verdict: CopyVerdict,
    /// Pages inside that are shared on their own, which keep the copy from being offered.
    pub(crate) shared_subpages: Vec<SharedSubpage>,
}

/// The containers a page placed at `parent` and `folder_id` lives under, most specific first.
/// A workspace placement without a folder keeps the page's project, so that project is the
/// container then.
pub(crate) async fn page_destination(
    pool: &SqlitePool,
    page_id: &str,
    parent: &ganbaru_notes::models::NoteParent,
    folder_id: Option<&str>,
) -> Result<Vec<Item>, String> {
    let destination = under(Some(parent), folder_id, None);
    if !destination.is_empty() {
        return Ok(destination);
    }
    let project = ganbaru_notes::reads::page_project_id(pool, page_id).await?;
    Ok(project.as_deref().map(Item::project).into_iter().collect())
}

/// A shared root a row lives under, as the frontend capability guard names it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SharedRoot {
    /// Scope kind of the root row.
    pub(crate) kind: String,
    /// Key of the root row.
    pub(crate) root_key: String,
}

/// The shared roots of the space `item` lives in, empty for a personal row, so an editor
/// opens read-only only under a shared root and judges it with the person's access there. A
/// row whose home cannot be confirmed is refused, so the editor fails closed.
pub(crate) async fn shared_roots_of(
    pool: &SqlitePool,
    item: &Item,
) -> Result<Vec<SharedRoot>, String> {
    let engine = Engine::vault();
    let mut conn = pool
        .acquire()
        .await
        .map_err(|error| format!("open Notes space read: {error}"))?;
    let home = Resolver::new()
        .resolve_materialized(&engine, &mut conn, item.table, &item.key)
        .await
        .map_err(|error| format!("resolve Notes space: {error}"))?;
    let space = match home {
        Home::Personal => return Ok(Vec::new()),
        Home::Space(space) | Home::Pending(space) => space,
        Home::Unresolved(_) => return Err(UNRESOLVED.to_string()),
    };
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT scope_kind, root_key FROM sync_scopes WHERE space_id = ?
         ORDER BY scope_kind, root_key",
    )
    .bind(space.as_bytes().as_slice())
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| format!("read Notes shared roots: {error}"))?;
    if rows.is_empty() {
        return Err(UNRESOLVED.to_string());
    }
    Ok(rows
        .into_iter()
        .map(|(kind, root_key)| SharedRoot { kind, root_key })
        .collect())
}

fn is_refusal(error: &str) -> bool {
    [NOT_PERMITTED, UNRESOLVED, NO_IDENTITY].contains(&error)
}

/// The capability each shared space asks for, with personal rows and rows of a space still
/// binding left out. Refuses a row whose home cannot be confirmed.
async fn needs(
    pool: &SqlitePool,
    items: &[Item],
    write: NoteWrite,
) -> Result<Vec<(SpaceId, Capabilities)>, String> {
    if items.is_empty() {
        return Ok(Vec::new());
    }
    let engine = Engine::vault();
    let mut resolver = Resolver::new();
    let mut conn = pool
        .acquire()
        .await
        .map_err(|error| format!("open Notes access check: {error}"))?;
    let mut needs: Vec<(SpaceId, Capabilities)> = Vec::new();
    for item in items {
        let home = resolver
            .resolve_materialized(&engine, &mut conn, item.table, &item.key)
            .await
            .map_err(|error| format!("resolve Notes access: {error}"))?;
        let space = match home {
            Home::Personal | Home::Pending(_) => continue,
            Home::Space(space) => space,
            Home::Unresolved(_) => return Err(UNRESOLVED.to_string()),
        };
        let capability = capability(write, is_space_root(&mut conn, item).await?);
        match needs.iter_mut().find(|(known, _)| *known == space) {
            Some((_, held)) => *held = held.union(capability),
            None => needs.push((space, capability)),
        }
    }
    Ok(needs)
}

/// The capability `write` asks for, given whether the row is the root of its space.
pub(crate) fn capability(write: NoteWrite, space_root: bool) -> Capabilities {
    match write {
        NoteWrite::Content | NoteWrite::Decide => Capabilities::EDIT_NOTES,
        NoteWrite::Comment => Capabilities::COMMENT,
        NoteWrite::Placement if space_root => Capabilities::MANAGE_SPACE,
        NoteWrite::Placement => Capabilities::EDIT_NOTES,
    }
}

async fn is_space_root(conn: &mut sqlx::SqliteConnection, item: &Item) -> Result<bool, String> {
    let Some(kind) = item.root_kind() else {
        return Ok(false);
    };
    sqlx::query_scalar::<_, i64>(
        "SELECT 1 FROM sync_scopes WHERE scope_kind = ? AND root_key = ? AND state = 'active'",
    )
    .bind(kind.as_str())
    .bind(&item.key)
    .fetch_optional(&mut *conn)
    .await
    .map(|row| row.is_some())
    .map_err(|error| format!("read Notes space root: {error}"))
}

/// Refuses unless `own` holds an active entry granting the capability in every space.
///
/// Expiry is judged against `now_ms`, this device's clock, so a grant near its expiry may pass
/// here and still be refused by a member whose clock is ahead; the engine's check on receipt
/// stays the authority.
async fn check_needs(
    pool: &SqlitePool,
    needs: &[(SpaceId, Capabilities)],
    own: Option<&PersonPublicKey>,
    now_ms: i64,
) -> Result<(), String> {
    let own = own.ok_or_else(|| NO_IDENTITY.to_string())?;
    for (space, capability) in needs {
        let members = members_of_space(pool, space, now_ms)
            .await
            .map_err(|error| format!("read Notes space access: {error}"))?;
        let permitted = members.iter().any(|member| {
            member.person == *own
                && member.status == MemberStatus::Active
                && member.capabilities.grants(*capability)
        });
        if !permitted {
            return Err(NOT_PERMITTED.to_string());
        }
    }
    Ok(())
}

/// This device's person key, or `None` before a person identity exists.
pub(crate) async fn own_person(pool: &SqlitePool) -> Result<Option<PersonPublicKey>, String> {
    let key: Option<String> =
        sqlx::query_scalar("SELECT public_key FROM contacts_local_identity WHERE singleton = 1")
            .fetch_optional(pool)
            .await
            .map_err(|error| format!("read person identity: {error}"))?;
    Ok(key.and_then(|key| PersonPublicKey::from_text(&key).ok()))
}

fn now_ms() -> i64 {
    crate::vault::now_utc().timestamp_millis()
}

#[cfg(test)]
mod tests;
