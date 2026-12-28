//! Guards of the commands that change every row nested under the one they name, and the choice
//! of comment authors for an import that writes under a shared space.

use sqlx::SqlitePool;

use super::{Item, NoteWrite, allows, home_space, require};
use crate::transfers::notion_api_import::NotionCommentAuthors;
use crate::writes;

/// Refuses a trash or restore of `roots` unless this person may place every row it changes:
/// each root and everything nested under it.
pub async fn require_trash(
    pool: &SqlitePool,
    roots: &[writes::NoteTrashRoot],
    in_trash: bool,
) -> Result<(), String> {
    let rows = trash_rows(pool, roots, in_trash).await?;
    require(pool, &rows, NoteWrite::Placement).await
}

/// Refuses a permanent delete of `page_id` unless this person may place every page it removes.
pub async fn require_permanent_delete(pool: &SqlitePool, page_id: &str) -> Result<(), String> {
    let mut rows = vec![Item::page(page_id)];
    rows.extend(permanent_delete_rows(pool, page_id).await?);
    require(pool, &rows, NoteWrite::Placement).await
}

/// Refuses deleting `project_id` unless this person may place every page that goes with it, so
/// a page shared on its own inside the project is checked against its own space.
pub async fn require_project_delete(pool: &SqlitePool, project_id: &str) -> Result<(), String> {
    let rows: Vec<Item> = writes::project_delete_cascade(pool, project_id)
        .await?
        .iter()
        .map(|id| Item::page(id))
        .collect();
    require(pool, &rows, NoteWrite::Placement).await
}

/// Every row a trash or restore of each root changes, the roots included, so a shared page,
/// block, database, or data source nested under a personal one is checked against its own
/// space.
async fn trash_rows(
    pool: &SqlitePool,
    roots: &[writes::NoteTrashRoot],
    in_trash: bool,
) -> Result<Vec<Item>, String> {
    let mut rows = Vec::new();
    for root in roots {
        rows.push(match root {
            writes::NoteTrashRoot::Page(id) => Item::page(id),
            writes::NoteTrashRoot::Block(id) => Item::block(id),
        });
        let cascade = writes::trash_cascade(pool, root, in_trash).await?;
        rows.extend(cascade.pages.iter().map(|id| Item::page(id)));
        rows.extend(cascade.blocks.iter().map(|id| Item::block(id)));
        rows.extend(cascade.databases.iter().map(|id| Item::database(id)));
        rows.extend(cascade.sources.iter().map(|id| Item::data_source(id)));
    }
    Ok(rows)
}

/// Every page a permanent delete of `page_id` removes.
async fn permanent_delete_rows(pool: &SqlitePool, page_id: &str) -> Result<Vec<Item>, String> {
    Ok(writes::permanent_delete_cascade(pool, page_id)
        .await?
        .iter()
        .map(|id| Item::page(id))
        .collect())
}

/// Deletes the expired trashed pages this person may delete with everything nested in them.
/// A page holding a row of a shared space they may not change stays, so reading a list never
/// deletes rows of other people.
pub async fn purge_expired_trashed_pages(pool: &SqlitePool) -> Result<(), String> {
    let mut permitted = Vec::new();
    for page_id in writes::expired_trashed_page_ids(pool).await? {
        let rows = permanent_delete_rows(pool, &page_id).await?;
        if allows(pool, &rows, NoteWrite::Placement).await? {
            permitted.push(page_id);
        }
    }
    writes::purge_trashed_pages(pool, permitted).await?;
    Ok(())
}

/// Imported Notion comments name the importing person under a shared space, since other
/// members would otherwise read comments in names nobody in the space vouched for.
pub async fn notion_comment_authors(
    pool: &SqlitePool,
    under: &[Item],
) -> Result<NotionCommentAuthors, String> {
    for item in under {
        if home_space(pool, item).await?.is_some() {
            return Ok(NotionCommentAuthors::Importer);
        }
    }
    Ok(NotionCommentAuthors::Source)
}
