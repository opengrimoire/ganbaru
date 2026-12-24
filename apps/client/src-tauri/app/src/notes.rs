use sqlx::SqlitePool;
use tauri::{AppHandle, Runtime, State};

/// Connects to the vault database for a Notes command after the person identity exists. Notes
/// authors are person ids, so the first Notes use of a vault creates the identity; later uses read only the stored public key row. A linked device
/// that cannot create it waits for sync to deliver the coordinator's identity, and Notes writes
/// then refuse with a clear message until it arrives.
pub(crate) async fn connect_notes<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
) -> Result<SqlitePool, String> {
    let pool = crate::db::connect_sqlite(app.clone(), db_url).await?;
    let has_identity =
        sqlx::query_scalar::<_, i64>("SELECT 1 FROM contacts_local_identity WHERE singleton = 1")
            .fetch_optional(&pool)
            .await
            .map_err(|error| format!("read person identity: {error}"))?
            .is_some();
    if has_identity {
        return Ok(pool);
    }
    match crate::contacts::identity::ensure_identity(&app, &pool).await {
        Ok(_) | Err(crate::contacts::ContactsError::IdentityUnavailable(_)) => Ok(pool),
        Err(error) => Err(format!("create person identity: {}", error.into_message())),
    }
}

pub(crate) mod conflicts;
mod data_source_layouts;
mod data_source_row_hierarchy;
mod database_management;
#[cfg(desktop)]
mod export_dialogs;
pub(crate) mod external_links;
mod file_assets;
pub(crate) mod guard;
pub(crate) mod notion_api_import;
mod page_cover_assets;
mod page_icon_assets;
pub(crate) mod people;
pub(crate) mod people_property;
pub(crate) mod project_history;
#[cfg(desktop)]
pub mod working_markdown;

use ganbaru_notes::{
    comments, data_sources, databases, folders, links, local_user, mention_notifications,
    page_history, reads, search, suggestions, templates, transfers, undo_state, workspace_shell,
    writes,
};

pub use data_source_layouts::*;
pub use data_source_row_hierarchy::*;
pub use database_management::*;
pub use file_assets::*;
pub use ganbaru_notes::models::*;
pub use page_cover_assets::*;
pub use page_icon_assets::*;
#[allow(unused_imports)]
pub use project_history::*;

#[cfg(desktop)]
use crate::native_dialogs::on_file_dialog_thread;
use guard::{Item, NoteWrite};

/// Commit one bounded editor operation with its durable retry receipt.
#[tauri::command]
pub async fn notes_apply_compound_edit<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: writes::compound::NoteCompoundEdit,
) -> Result<project_history::NotesMutationResultDto<writes::compound::NoteCompoundEditResult>, String>
{
    let pool = connect_notes(app, db_url).await?;
    let rows = compound_edit_rows(&pool, &request).await?;
    guard::require(&pool, &rows, NoteWrite::Content).await?;
    for operation in &request.operations {
        if let writes::compound::NoteEditOperation::MoveBetweenPages {
            block_id,
            destination_page_id,
            ..
        } = operation
            && guard::block_move_crosses_spaces(&pool, block_id, destination_page_id).await?
        {
            return Err(guard::ACROSS_SPACES.to_string());
        }
    }
    let value = writes::compound::apply_compound_edit(&pool, request).await?;
    project_history::mutation_result(&pool, value).await
}

/// The rows a compound edit writes under: its own page, both ends of each move between pages,
/// the source block of each copied database, and for a linked database the source block and the data source its new view lives with. The
/// edit refuses any other block that lies outside these pages.
async fn compound_edit_rows(
    pool: &SqlitePool,
    request: &writes::compound::NoteCompoundEdit,
) -> Result<Vec<Item>, String> {
    let mut rows = vec![Item::page(&request.page_id)];
    for operation in &request.operations {
        match operation {
            writes::compound::NoteEditOperation::MoveBetweenPages {
                source_page_id,
                destination_page_id,
                ..
            } => {
                rows.push(Item::page(source_page_id));
                rows.push(Item::page(destination_page_id));
            }
            writes::compound::NoteEditOperation::CopyDatabase { request } => {
                rows.push(Item::block(&request.source_block_id));
            }
            writes::compound::NoteEditOperation::LinkDatabase { request } => {
                rows.extend(guard::linked_database_rows(pool, request).await?);
            }
            _ => {}
        }
    }
    Ok(rows)
}

/// Refuses a trash or restore of `roots` unless this person may place every row it changes:
/// each root and everything nested under it.
async fn require_trash(
    pool: &SqlitePool,
    roots: &[writes::NoteTrashRoot],
    in_trash: bool,
) -> Result<(), String> {
    let rows = trash_rows(pool, roots, in_trash).await?;
    guard::require(pool, &rows, NoteWrite::Placement).await
}

/// Refuses a permanent delete of `page_id` unless this person may place every page it removes.
async fn require_permanent_delete(pool: &SqlitePool, page_id: &str) -> Result<(), String> {
    let mut rows = vec![Item::page(page_id)];
    rows.extend(permanent_delete_rows(pool, page_id).await?);
    guard::require(pool, &rows, NoteWrite::Placement).await
}

/// Refuses deleting `project_id` unless this person may place every page that goes with it, so
/// a page shared on its own inside the project is checked against its own space.
pub(crate) async fn require_project_delete(
    pool: &SqlitePool,
    project_id: &str,
) -> Result<(), String> {
    let rows: Vec<Item> = writes::project_delete_cascade(pool, project_id)
        .await?
        .iter()
        .map(|id| Item::page(id))
        .collect();
    guard::require(pool, &rows, NoteWrite::Placement).await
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
async fn purge_expired_trashed_pages(pool: &SqlitePool) -> Result<(), String> {
    let mut permitted = Vec::new();
    for page_id in writes::expired_trashed_page_ids(pool).await? {
        let rows = permanent_delete_rows(pool, &page_id).await?;
        if guard::allows(pool, &rows, NoteWrite::Placement).await? {
            permitted.push(page_id);
        }
    }
    writes::purge_trashed_pages(pool, permitted).await?;
    Ok(())
}

#[tauri::command]
pub async fn notes_load_workspace_shell<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: NoteWorkspaceShellRequest,
) -> Result<NoteWorkspaceShellDto, String> {
    let pool = connect_notes(app, db_url).await?;
    workspace_shell::load_workspace_shell(&pool, request).await
}

/// How many Notes pages a person loses when a project is deleted, for the warning before it.
#[tauri::command]
pub async fn notes_count_project_pages<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    project_id: String,
) -> Result<i64, String> {
    let pool = connect_notes(app, db_url).await?;
    writes::count_project_pages(&pool, &project_id).await
}

#[tauri::command]
pub async fn notes_list_trashed_pages<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: Option<NotePageSummaryWindowRequest>,
) -> Result<NotePageSummaryWindowDto, String> {
    let pool = connect_notes(app, db_url).await?;
    purge_expired_trashed_pages(&pool).await?;
    reads::list_trashed_page_window(&pool, request.unwrap_or_default()).await
}

#[tauri::command]
pub async fn notes_list_archived_pages<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: Option<NotePageSummaryWindowRequest>,
) -> Result<NotePageSummaryWindowDto, String> {
    let pool = connect_notes(app, db_url).await?;
    purge_expired_trashed_pages(&pool).await?;
    reads::list_archived_page_window(&pool, request.unwrap_or_default()).await
}

#[tauri::command]
pub async fn notes_list_sidebar_pages<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: NoteSidebarPagesRequest,
) -> Result<NoteSidebarPageList, String> {
    let pool = connect_notes(app, db_url).await?;
    purge_expired_trashed_pages(&pool).await?;
    reads::list_sidebar_pages(&pool, request).await
}

#[tauri::command]
pub async fn notes_list_folders<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
) -> Result<Vec<NoteFolderDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    folders::list_folders(&pool).await
}

#[tauri::command]
pub async fn notes_create_folder<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    folder: NoteFolderCreate,
) -> Result<project_history::NotesMutationResultDto<NoteFolderDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    let parent = match folder.parent_folder_id.as_deref() {
        Some(parent) => Item::folder(parent),
        None => Item::project(&folder.project_id),
    };
    guard::require(&pool, &[parent], NoteWrite::Content).await?;
    let value = folders::create_folder(&pool, folder).await?;
    project_history::mutation_result(&pool, value).await
}

#[tauri::command]
pub async fn notes_update_folder<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    folder_id: String,
    update: NoteFolderUpdate,
) -> Result<project_history::NotesMutationResultDto<NoteFolderDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    guard_folder_update(&pool, &folder_id, &update).await?;
    let value = folders::update_folder(&pool, &folder_id, update).await?;
    project_history::mutation_result(&pool, value).await
}

/// A rename changes the folder's content; a move to another parent changes where it lives and
/// writes under the new parent too.
async fn guard_folder_update(
    pool: &SqlitePool,
    folder_id: &str,
    update: &NoteFolderUpdate,
) -> Result<(), String> {
    let current: Option<(Option<String>, String)> =
        sqlx::query_as("SELECT parent_folder_id, project_id FROM notes_folders WHERE id = ?")
            .bind(folder_id.trim())
            .fetch_optional(pool)
            .await
            .map_err(|e| format!("load Notes folder access: {e}"))?;
    let Some((parent_folder_id, project_id)) = current else {
        return guard::require(pool, &[Item::folder(folder_id)], NoteWrite::Placement).await;
    };
    if parent_folder_id.as_deref().map(str::trim)
        == update.parent_folder_id.as_deref().map(str::trim)
    {
        return guard::require(pool, &[Item::folder(folder_id)], NoteWrite::Content).await;
    }
    guard::require(pool, &[Item::folder(folder_id)], NoteWrite::Placement).await?;
    let destination = match update.parent_folder_id.as_deref() {
        Some(parent) => Item::folder(parent),
        None => Item::project(&project_id),
    };
    let destination = [destination];
    guard::require(pool, &destination, NoteWrite::Content).await?;
    guard::refuse_move_across_spaces(pool, &Item::folder(folder_id), &destination).await
}

#[tauri::command]
pub async fn notes_delete_folder<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    folder_id: String,
) -> Result<project_history::NotesMutationResultDto<String>, String> {
    let pool = connect_notes(app, db_url).await?;
    guard::require(&pool, &[Item::folder(&folder_id)], NoteWrite::Placement).await?;
    let value = folders::delete_folder(&pool, &folder_id).await?;
    project_history::mutation_result(&pool, value).await
}

#[tauri::command]
pub async fn notes_list_backlinks<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    page_id: String,
) -> Result<Vec<NoteBacklinkDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    links::backlinks::list_backlinks(&pool, &page_id).await
}

#[tauri::command]
pub async fn notes_page_breadcrumb<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    page_id: String,
) -> Result<Vec<NotePageBreadcrumbItemDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    reads::page_breadcrumb(&pool, &page_id).await
}

#[tauri::command]
pub async fn notes_page_location<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    page_id: String,
) -> Result<Vec<String>, String> {
    let pool = connect_notes(app, db_url).await?;
    reads::page_location(&pool, &page_id).await
}

/// The project a page belongs to through its ancestors, or none for a page outside every project.
#[tauri::command]
pub async fn notes_page_project<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    page_id: String,
) -> Result<Option<String>, String> {
    let pool = connect_notes(app, db_url).await?;
    reads::page_project_id(&pool, &page_id).await
}

/// The shared roots of the space a page lives in, empty for a page of the personal space.
#[tauri::command]
pub async fn notes_page_shared_roots<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    page_id: String,
) -> Result<Vec<guard::SharedRoot>, String> {
    let pool = connect_notes(app, db_url).await?;
    guard::shared_roots_of(&pool, &Item::page(&page_id)).await
}

/// The spaces moving a page to `request` would leave and enter, or None when it stays in its
/// space, so the sidebar offers a copy before a move the guard refuses.
#[tauri::command]
pub async fn notes_page_move_spaces<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    page_id: String,
    request: NoteMovePage,
) -> Result<Option<guard::MoveSpaces>, String> {
    let pool = connect_notes(app, db_url).await?;
    let under = guard::page_destination(
        &pool,
        &page_id,
        &request.parent,
        request.folder_id.as_deref(),
    )
    .await?;
    guard::move_spaces(&pool, &page_id, &under).await
}

/// Whether moving block `block_id` into page `page_id` would carry it into another space, so
/// the editor refuses the move before it is queued.
#[tauri::command]
pub async fn notes_block_move_crosses_spaces<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    block_id: String,
    page_id: String,
) -> Result<bool, String> {
    let pool = connect_notes(app, db_url).await?;
    guard::block_move_crosses_spaces(&pool, &block_id, &page_id).await
}

/// Most tasks a page's mention menu offers from its project group.
const MENTION_SCOPE_TASK_LIMIT: u32 = 500;
/// Most Calendar events a page's mention menu offers from its project group.
const MENTION_SCOPE_EVENT_LIMIT: u32 = 500;

/// The tasks and Calendar events a page may mention: those of the projects in its project group.
#[derive(serde::Serialize)]
pub struct NotesMentionScopeDto {
    pub tasks: Vec<ganbaru_projects::task_summaries::ProjectTaskSummary>,
    pub events: Vec<ganbaru_calendar::reads::project_events::CalendarProjectEventSummary>,
}

/// List the tasks and Calendar events a page may mention. A page outside every project gets neither.
#[tauri::command]
pub async fn notes_list_mention_scope<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    page_id: String,
) -> Result<NotesMentionScopeDto, String> {
    let pool = connect_notes(app, db_url).await?;
    let project_ids = reads::page_project_group_project_ids(&pool, &page_id).await?;
    let tasks = ganbaru_projects::task_summaries::list_task_summaries(
        &pool,
        &project_ids,
        MENTION_SCOPE_TASK_LIMIT,
    )
    .await?;
    let now: chrono::DateTime<chrono::Utc> = std::time::SystemTime::now().into();
    let now = now.to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let events = ganbaru_calendar::reads::project_events::list_project_event_summaries(
        &pool,
        &project_ids,
        &now,
        MENTION_SCOPE_EVENT_LIMIT,
    )
    .await?;
    Ok(NotesMentionScopeDto { tasks, events })
}

#[tauri::command]
pub async fn notes_search<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    query: String,
    page_size: Option<i64>,
    include_resolved_comments: Option<bool>,
    cursor: Option<String>,
) -> Result<NoteSearchWindowDto, String> {
    let pool = connect_notes(app, db_url).await?;
    search::search_window(
        &pool,
        &query,
        page_size,
        include_resolved_comments.unwrap_or(false),
        cursor.as_deref(),
    )
    .await
}

#[tauri::command]
pub async fn notes_list_page_aliases<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    page_id: String,
) -> Result<Vec<NotePageAliasDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    links::list_page_aliases(&pool, &page_id).await
}

#[tauri::command]
pub async fn notes_add_page_alias<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    page_id: String,
    request: NotePageAliasCreate,
) -> Result<project_history::NotesMutationResultDto<Vec<NotePageAliasDto>>, String> {
    let pool = connect_notes(app, db_url).await?;
    let page = Item::page(&page_id);
    guard::require(&pool, std::slice::from_ref(&page), NoteWrite::Content).await?;
    project_history::ensure_page_baseline_for_mutation(&pool, &page_id).await?;
    let value = links::add_page_alias(&pool, &page_id, request, async |conn, holders| {
        let holders: Vec<Item> = holders.iter().map(|id| Item::page(id)).collect();
        guard::shares_space_with(conn, &page, &holders).await
    })
    .await?;
    project_history::mutation_result(&pool, value).await
}

#[tauri::command]
pub async fn notes_delete_page_alias<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    page_id: String,
    alias_id: String,
) -> Result<project_history::NotesMutationResultDto<Vec<NotePageAliasDto>>, String> {
    let pool = connect_notes(app, db_url).await?;
    guard::require(&pool, &[Item::page(&page_id)], NoteWrite::Content).await?;
    project_history::ensure_page_baseline_for_mutation(&pool, &page_id).await?;
    let value = links::delete_page_alias(&pool, &page_id, &alias_id).await?;
    project_history::mutation_result(&pool, value).await
}

#[tauri::command]
pub async fn notes_list_unresolved_links<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    page_id: String,
) -> Result<Vec<NoteUnresolvedLinkDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    links::list_unresolved_links(&pool, &page_id).await
}

#[tauri::command]
pub async fn notes_resolve_unresolved_link<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    link_id: String,
    request: NoteUnresolvedLinkResolve,
) -> Result<project_history::NotesMutationResultDto<Vec<NoteUnresolvedLinkDto>>, String> {
    let pool = connect_notes(app, db_url).await?;
    let source_page_id = links::unresolved_link_source_page(&pool, &link_id).await?;
    guard::require(&pool, &[Item::page(&source_page_id)], NoteWrite::Content).await?;
    project_history::ensure_page_baseline_for_mutation(&pool, &source_page_id).await?;
    let value = links::resolve_unresolved_link(&pool, &link_id, request).await?;
    project_history::mutation_result(&pool, value).await
}

#[tauri::command]
pub async fn notes_import_html_page<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: NoteHtmlImportRequest,
) -> Result<project_history::NotesMutationResultDto<NoteHtmlImportDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    let under = guard::under(Some(&request.parent), None, request.project_id.as_deref());
    guard::require(&pool, &under, NoteWrite::Content).await?;
    let value = transfers::html_import::import_page(&pool, request).await?;
    project_history::mutation_result(&pool, value).await
}

/// Imports Notion pages and data sources; a request with `import_id` can be stopped with
/// `notes_cancel_notion_api_import`, keeping the sources finished before the stop.
#[tauri::command]
pub async fn notes_import_notion_api<R: Runtime>(
    app: AppHandle<R>,
    imports: State<'_, notion_api_import::NotionApiImportCancellations>,
    db_url: String,
    request: NoteNotionApiImportRequest,
) -> Result<project_history::NotesMutationResultDto<NoteNotionApiImportDto>, String> {
    let registered = request
        .import_id
        .as_deref()
        .map(|import_id| imports.register(import_id))
        .transpose()?;
    let pool = connect_notes(app, db_url).await?;
    let under = guard::under(Some(&request.parent), None, request.project_id.as_deref());
    guard::require(&pool, &under, NoteWrite::Content).await?;
    let unaddressed = transfers::notion_api_import::NotionImportCancellation::new();
    let cancellation = registered
        .as_ref()
        .map_or(&unaddressed, |registered| registered.cancellation());
    let comment_authors = notion_comment_authors(&pool, &under).await?;
    let value = transfers::notion_api_import::import_from_api(
        &pool,
        request,
        cancellation,
        comment_authors,
    )
    .await?;
    drop(registered);
    project_history::mutation_result(&pool, value).await
}

/// Imported Notion comments name the importing person under a shared space, since other
/// members would otherwise read comments in names nobody in the space vouched for.
async fn notion_comment_authors(
    pool: &SqlitePool,
    under: &[Item],
) -> Result<transfers::notion_api_import::NotionCommentAuthors, String> {
    for item in under {
        if guard::home_space(pool, item).await?.is_some() {
            return Ok(transfers::notion_api_import::NotionCommentAuthors::Importer);
        }
    }
    Ok(transfers::notion_api_import::NotionCommentAuthors::Source)
}

/// Stops a running Notion API import; `false` when no import with that ID is running.
#[tauri::command]
pub fn notes_cancel_notion_api_import(
    imports: State<'_, notion_api_import::NotionApiImportCancellations>,
    import_id: String,
) -> Result<bool, String> {
    imports.cancel(&import_id)
}

#[cfg(desktop)]
#[tauri::command]
pub async fn notes_import_notion_export_folder<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: NoteNotionExportImportRequest,
) -> Result<project_history::NotesMutationResultDto<Option<NoteNotionExportImportDto>>, String> {
    let pool = connect_notes(app.clone(), db_url).await?;
    let under = guard::under(Some(&request.parent), None, request.project_id.as_deref());
    guard::require(&pool, &under, NoteWrite::Content).await?;
    let value = export_dialogs::pick_and_import_notion_export(&app, &pool, request).await?;
    project_history::mutation_result(&pool, value).await
}

#[cfg(desktop)]
#[tauri::command]
pub async fn notes_pick_and_write_html_archive<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: NoteHtmlExportRequest,
) -> Result<NoteHtmlArchiveSaveDto, String> {
    let pool = connect_notes(app.clone(), db_url).await?;
    export_dialogs::pick_and_write_archive(&app, &pool, request).await
}

#[cfg(desktop)]
#[tauri::command]
pub async fn notes_pick_and_write_json_graph<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: NoteJsonGraphExportRequest,
) -> Result<NoteJsonGraphExportSaveDto, String> {
    let pool = connect_notes(app.clone(), db_url).await?;
    export_dialogs::pick_and_write_graph(&app, &pool, request).await
}

#[cfg(desktop)]
#[tauri::command]
pub async fn notes_pick_and_write_agent_bridge<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: NoteAgentBridgeExportRequest,
) -> Result<NoteAgentBridgeExportSaveDto, String> {
    let pool = connect_notes(app.clone(), db_url).await?;
    export_dialogs::pick_and_write_bridge(&app, &pool, request).await
}

#[tauri::command]
pub async fn notes_local_user<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
) -> Result<NoteLocalUserDto, String> {
    let pool = connect_notes(app, db_url).await?;
    local_user::load_local_user(&pool).await
}

#[tauri::command]
pub async fn notes_list_page_templates<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
) -> Result<Vec<NotePageTemplateDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    templates::list_page_templates(&pool).await
}

#[tauri::command]
pub async fn notes_create_page_template_from_page<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: NotePageTemplateCreateFromPage,
) -> Result<NotePageTemplateDto, String> {
    let pool = connect_notes(app, db_url).await?;
    let source = [Item::page(&request.source_page_id)];
    guard::require(&pool, &source, NoteWrite::Content).await?;
    templates::create_page_template_from_page(&pool, request).await
}

#[tauri::command]
pub async fn notes_apply_page_template<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    template_id: String,
    request: NotePageTemplateApply,
) -> Result<NoteLoadedPage, String> {
    let pool = connect_notes(app, db_url).await?;
    let under = guard::under(Some(&request.parent), None, request.project_id.as_deref());
    guard::require(&pool, &under, NoteWrite::Content).await?;
    templates::apply_page_template(&pool, &template_id, request).await
}

#[tauri::command]
pub async fn notes_update_page_template<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    template_id: String,
    update: NotePageTemplateUpdate,
) -> Result<NotePageTemplateDto, String> {
    let pool = connect_notes(app, db_url).await?;
    let template = [Item::page_template(&template_id)];
    guard::require(&pool, &template, NoteWrite::Content).await?;
    templates::update_page_template(&pool, &template_id, update).await
}

#[tauri::command]
pub async fn notes_duplicate_page_template<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    template_id: String,
    request: NotePageTemplateDuplicate,
) -> Result<NotePageTemplateDto, String> {
    let pool = connect_notes(app, db_url).await?;
    let template = [Item::page_template(&template_id)];
    guard::require(&pool, &template, NoteWrite::Content).await?;
    templates::duplicate_page_template(&pool, &template_id, request).await
}

#[tauri::command]
pub async fn notes_delete_page_template<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    template_id: String,
) -> Result<String, String> {
    let pool = connect_notes(app, db_url).await?;
    let template = [Item::page_template(&template_id)];
    guard::require(&pool, &template, NoteWrite::Placement).await?;
    templates::delete_page_template(&pool, &template_id).await
}

#[tauri::command]
pub async fn notes_load_page_history_settings<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
) -> Result<NotePageHistorySettingsDto, String> {
    let pool = connect_notes(app, db_url).await?;
    page_history::load_page_history_settings(&pool).await
}

#[cfg(test)]
pub(crate) async fn load_workspace_shell_for_first_use_contract(
    pool: &sqlx::SqlitePool,
) -> Result<NoteWorkspaceShellDto, String> {
    workspace_shell::load_workspace_shell(
        pool,
        NoteWorkspaceShellRequest {
            project_id: None,
            expanded_page_ids: Vec::new(),
            seed_page_ids: Vec::new(),
            selected_page_id: None,
            page_cursor: None,
            folder_cursor: None,
            destination_candidates: false,
            page_query: None,
            include_navigation_index: true,
        },
    )
    .await
}

#[tauri::command]
pub async fn notes_update_page_history_settings<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    update: NotePageHistorySettingsUpdate,
) -> Result<NotePageHistorySettingsDto, String> {
    let pool = connect_notes(app, db_url).await?;
    page_history::update_page_history_settings(&pool, update).await
}

#[tauri::command]
pub async fn notes_list_page_history_snapshots<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    page_id: String,
) -> Result<Vec<NotePageHistorySnapshotDto>, String> {
    let pool = connect_notes(app.clone(), db_url).await?;
    let snapshots = page_history::list_page_history_snapshots(&pool, &page_id).await?;
    let people = people::for_page(&app, &pool, &page_id).await?;
    let label = |contact_id: &str| people.label(contact_id);
    Ok(snapshots
        .into_iter()
        .map(|snapshot| snapshot.with_author(&label))
        .collect())
}

#[tauri::command]
pub async fn notes_load_page_history_snapshot<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    page_id: String,
    snapshot_id: String,
) -> Result<NoteLoadedPage, String> {
    let pool = connect_notes(app, db_url).await?;
    page_history::load_page_history_snapshot(&pool, &page_id, &snapshot_id).await
}

#[tauri::command]
pub async fn notes_restore_page_history_snapshot<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    page_id: String,
    snapshot_id: String,
) -> Result<project_history::NotesMutationResultDto<NoteLoadedPage>, String> {
    let pool = connect_notes(app, db_url).await?;
    guard::require(&pool, &[Item::page(&page_id)], NoteWrite::Content).await?;
    project_history::ensure_page_baseline_for_mutation(&pool, &page_id).await?;
    let value = page_history::restore_page_history_snapshot(&pool, &page_id, &snapshot_id).await?;
    project_history::mutation_result(&pool, value).await
}

#[tauri::command]
pub async fn notes_copy_page_history_blocks<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    page_id: String,
    snapshot_id: String,
    request: NotePageHistoryCopyBlocks,
) -> Result<project_history::NotesMutationResultDto<NotePaginatedBlockList>, String> {
    let pool = connect_notes(app, db_url).await?;
    guard::require(&pool, &[Item::page(&page_id)], NoteWrite::Content).await?;
    project_history::ensure_page_baseline_for_mutation(&pool, &page_id).await?;
    let value =
        page_history::copy_page_history_blocks(&pool, &page_id, &snapshot_id, request).await?;
    project_history::mutation_result(&pool, value).await
}

#[tauri::command]
pub async fn notes_list_comments<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    page_id: String,
    include_resolved: Option<bool>,
    block_ids: Option<Vec<String>>,
) -> Result<Vec<NoteCommentThreadDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    comments::list_comments_for_blocks(
        &pool,
        &page_id,
        include_resolved.unwrap_or(false),
        block_ids.as_deref(),
    )
    .await
}

#[tauri::command]
pub async fn notes_mark_comment_threads_read<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: NoteCommentThreadReadUpdate,
) -> Result<Vec<NoteCommentThreadDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    comments::mark_comment_threads_read(&pool, request).await
}

#[tauri::command]
pub async fn notes_create_comment<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: NoteCommentCreate,
) -> Result<project_history::NotesMutationResultDto<NoteCommentThreadDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    guard::require(&pool, &guard::comment_target(&request), NoteWrite::Comment).await?;
    let value = comments::create_comment(&pool, request).await?;
    project_history::mutation_result(&pool, value).await
}

#[tauri::command]
pub async fn notes_update_comment<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    comment_id: String,
    update: NoteCommentUpdate,
) -> Result<project_history::NotesMutationResultDto<NoteCommentThreadDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    guard::require(&pool, &[Item::comment(&comment_id)], NoteWrite::Comment).await?;
    let value = comments::update_comment(&pool, &comment_id, update).await?;
    project_history::mutation_result(&pool, value).await
}

#[tauri::command]
pub async fn notes_delete_comment<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    comment_id: String,
) -> Result<project_history::NotesMutationResultDto<NoteCommentThreadDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    guard::require(&pool, &[Item::comment(&comment_id)], NoteWrite::Comment).await?;
    let value = comments::delete_comment(&pool, &comment_id).await?;
    project_history::mutation_result(&pool, value).await
}

#[tauri::command]
pub async fn notes_resolve_comment_thread<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    discussion_id: String,
    resolved: Option<bool>,
) -> Result<project_history::NotesMutationResultDto<NoteCommentThreadDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    guard::require(&pool, &[Item::thread(&discussion_id)], NoteWrite::Comment).await?;
    let value =
        comments::resolve_comment_thread(&pool, &discussion_id, resolved.unwrap_or(true)).await?;
    project_history::mutation_result(&pool, value).await
}

/// Add or remove the local user's emoji reaction on one comment.
#[tauri::command]
pub async fn notes_toggle_comment_reaction<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    comment_id: String,
    emoji: String,
) -> Result<project_history::NotesMutationResultDto<NoteCommentThreadDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    guard::require(&pool, &[Item::comment(&comment_id)], NoteWrite::Comment).await?;
    let value = comments::toggle_comment_reaction(&pool, &comment_id, &emoji).await?;
    project_history::mutation_result(&pool, value).await
}

/// Mute or unmute reply notifications for the local user on one discussion.
#[tauri::command]
pub async fn notes_set_comment_thread_muted<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    discussion_id: String,
    muted: bool,
) -> Result<NoteCommentThreadDto, String> {
    let pool = connect_notes(app, db_url).await?;
    comments::set_comment_thread_muted(&pool, &discussion_id, muted).await
}

#[tauri::command]
pub async fn notes_list_suggestions<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    page_id: String,
    include_decided: Option<bool>,
) -> Result<Vec<NoteSuggestionDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    suggestions::list_suggestions(&pool, &page_id, include_decided.unwrap_or(false)).await
}

#[tauri::command]
pub async fn notes_create_suggestion<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: NoteSuggestionCreate,
) -> Result<project_history::NotesMutationResultDto<NoteSuggestionDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    guard::require(&pool, &[Item::block(&request.block_id)], NoteWrite::Comment).await?;
    let value = suggestions::create_suggestion(&pool, request).await?;
    project_history::mutation_result(&pool, value).await
}

#[tauri::command]
pub async fn notes_accept_suggestion<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    suggestion_id: String,
) -> Result<project_history::NotesMutationResultDto<NoteSuggestionDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    let suggestion = [Item::suggestion(&suggestion_id)];
    guard::require(&pool, &suggestion, NoteWrite::Decide).await?;
    let value = suggestions::accept_suggestion(&pool, &suggestion_id).await?;
    project_history::mutation_result(&pool, value).await
}

#[tauri::command]
pub async fn notes_reject_suggestion<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    suggestion_id: String,
) -> Result<project_history::NotesMutationResultDto<NoteSuggestionDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    let suggestion = [Item::suggestion(&suggestion_id)];
    guard::require(&pool, &suggestion, NoteWrite::Decide).await?;
    let value = suggestions::reject_suggestion(&pool, &suggestion_id).await?;
    project_history::mutation_result(&pool, value).await
}

#[tauri::command]
pub async fn notes_list_pending_mention_notifications<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
) -> Result<Vec<NoteMentionNotificationDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    mention_notifications::list_pending(&pool).await
}

/// How many days back [`notes_list_recent_mentions`] reads, the window Chat notices use.
const RECENT_MENTION_WINDOW_DAYS: i64 = 7;

/// Lists the recent mentions of the local person that other people wrote in Notes, newest first,
/// leaving out people the vault blocked and naming each author as a contact or as a member of a
/// shared space.
#[tauri::command]
pub async fn notes_list_recent_mentions<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
) -> Result<Vec<mention_notifications::RecentPersonMention>, String> {
    let pool = connect_notes(app, db_url).await?;
    recent_mentions(&pool).await
}

/// The recent mentions of the local person that other people wrote in Notes, newest first, as
/// [`notes_list_recent_mentions`] lists them.
pub(crate) async fn recent_mentions(
    pool: &sqlx::SqlitePool,
) -> Result<Vec<mention_notifications::RecentPersonMention>, String> {
    let since = (chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now())
        - chrono::Duration::days(RECENT_MENTION_WINDOW_DAYS))
    .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let blocked = crate::contacts::store::blocked_keys(pool).await?;
    let mut mentions = mention_notifications::list_recent_person_mentions(pool, &since).await?;
    mentions.retain(|mention| !blocked.contains(&mention.author.to_text()));
    for mention in &mut mentions {
        mention.author_name =
            crate::contacts::store::known_person_name(pool, &mention.author).await?;
    }
    Ok(mentions)
}

#[tauri::command]
pub async fn notes_mark_mention_notifications_delivered<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: NoteMentionNotificationDeliveryUpdate,
) -> Result<Vec<NoteMentionNotificationDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    mention_notifications::mark_delivered(&pool, request).await
}

/// Read which comment activity on one page notifies the local user.
#[tauri::command]
pub async fn notes_get_page_notification_settings<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    page_id: String,
) -> Result<NotePageNotificationSettingsDto, String> {
    let pool = connect_notes(app, db_url).await?;
    mention_notifications::page_notification_settings(&pool, &page_id).await
}

/// Choose which comment activity on one page notifies the local user.
#[tauri::command]
pub async fn notes_set_page_notification_level<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    page_id: String,
    level: String,
) -> Result<NotePageNotificationSettingsDto, String> {
    let pool = connect_notes(app, db_url).await?;
    mention_notifications::set_page_notification_level(&pool, &page_id, &level).await
}

#[tauri::command]
pub async fn notes_create_page<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    page: NotePageCreate,
) -> Result<project_history::NotesMutationResultDto<NoteLoadedPage>, String> {
    let pool = connect_notes(app, db_url).await?;
    let under = guard::under(
        Some(&page.parent),
        page.folder_id.as_deref(),
        page.project_id.as_deref(),
    );
    guard::require(&pool, &under, NoteWrite::Content).await?;
    let value = writes::create_page(&pool, page).await?;
    project_history::mutation_result(&pool, value).await
}

#[tauri::command]
pub async fn notes_create_child_page_from_block<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    block_id: String,
    request: NoteChildPageFromBlockCreate,
) -> Result<project_history::NotesMutationResultDto<NoteLoadedPage>, String> {
    let pool = connect_notes(app, db_url).await?;
    guard::require(&pool, &[Item::block(&block_id)], NoteWrite::Content).await?;
    let value = writes::create_child_page_from_block(&pool, &block_id, request).await?;
    project_history::mutation_result(&pool, value).await
}

#[tauri::command]
pub async fn notes_create_database<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: NoteDatabaseCreate,
) -> Result<project_history::NotesMutationResultDto<NoteCreatedDatabaseDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    let placement = guard::database_placement(
        request.parent.as_ref(),
        request.after_block_id.as_deref(),
        request.replace_block_id.as_deref(),
    );
    guard::require(&pool, &placement, NoteWrite::Content).await?;
    let value = databases::create_database(&pool, request).await?;
    project_history::mutation_result(&pool, value).await
}

#[tauri::command]
pub async fn notes_database_reference<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    block_id: String,
) -> Result<NoteDatabaseReferenceDto, String> {
    let pool = connect_notes(app, db_url).await?;
    databases::database_reference(&pool, &block_id).await
}

#[tauri::command]
pub async fn notes_duplicate_database<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: NoteDatabaseDuplicate,
) -> Result<project_history::NotesMutationResultDto<NoteCreatedDatabaseDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    let mut placement = guard::database_placement(
        request.parent.as_ref(),
        request.after_block_id.as_deref(),
        request.replace_block_id.as_deref(),
    );
    placement.push(Item::block(&request.source_block_id));
    guard::require(&pool, &placement, NoteWrite::Content).await?;
    let value = databases::duplicate_database(&pool, request).await?;
    project_history::mutation_result(&pool, value).await
}

#[tauri::command]
pub async fn notes_create_linked_database_view<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: NoteLinkedDatabaseCreate,
) -> Result<project_history::NotesMutationResultDto<NoteCreatedDatabaseDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    let rows = guard::linked_database_rows(&pool, &request).await?;
    guard::require(&pool, &rows, NoteWrite::Content).await?;
    let value = databases::create_linked_database_view(&pool, request).await?;
    project_history::mutation_result(&pool, value).await
}

#[tauri::command]
pub async fn notes_rename_database<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    database_id: String,
    update: NoteDatabaseRename,
) -> Result<project_history::NotesMutationResultDto<String>, String> {
    let pool = connect_notes(app, db_url).await?;
    let database = [Item::database(&database_id)];
    guard::require(&pool, &database, NoteWrite::Content).await?;
    let value = databases::rename_database(&pool, &database_id, update).await?;
    project_history::mutation_result(&pool, value).await
}

#[tauri::command]
pub async fn notes_list_database_views<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    database_id: String,
) -> Result<Vec<NoteDatabaseViewDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    databases::view_management::list_database_views(&pool, &database_id).await
}

#[tauri::command]
pub async fn notes_duplicate_database_view<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: NoteDatabaseViewDuplicate,
) -> Result<project_history::NotesMutationResultDto<NoteDatabaseViewDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    let database = [Item::database(&request.database_id)];
    guard::require(&pool, &database, NoteWrite::Content).await?;
    let value = databases::view_management::duplicate_database_view(&pool, request).await?;
    project_history::mutation_result(&pool, value).await
}

#[tauri::command]
pub async fn notes_rename_database_view<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    database_id: String,
    view_id: String,
    update: NoteDatabaseViewRename,
) -> Result<project_history::NotesMutationResultDto<NoteDatabaseViewDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    let database = [Item::database(&database_id)];
    guard::require(&pool, &database, NoteWrite::Content).await?;
    let value =
        databases::view_management::rename_database_view(&pool, &database_id, &view_id, update)
            .await?;
    project_history::mutation_result(&pool, value).await
}

#[tauri::command]
pub async fn notes_reorder_database_views<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    database_id: String,
    view_ids: Vec<String>,
) -> Result<project_history::NotesMutationResultDto<Vec<NoteDatabaseViewDto>>, String> {
    let pool = connect_notes(app, db_url).await?;
    let database = [Item::database(&database_id)];
    guard::require(&pool, &database, NoteWrite::Content).await?;
    let value =
        databases::view_management::reorder_database_views(&pool, &database_id, &view_ids).await?;
    project_history::mutation_result(&pool, value).await
}

#[tauri::command]
pub async fn notes_delete_database_view<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    database_id: String,
    view_id: String,
) -> Result<project_history::NotesMutationResultDto<String>, String> {
    let pool = connect_notes(app, db_url).await?;
    let database = [Item::database(&database_id)];
    guard::require(&pool, &database, NoteWrite::Content).await?;
    let value =
        databases::view_management::delete_database_view(&pool, &database_id, &view_id).await?;
    project_history::mutation_result(&pool, value).await
}

#[tauri::command]
pub async fn notes_list_data_sources<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
) -> Result<Vec<NoteDataSourceListItemDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    data_sources::schema::list_data_sources(&pool).await
}

#[tauri::command]
pub async fn notes_data_source_schema<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    data_source_id: String,
    database_id: Option<String>,
    view_id: Option<String>,
) -> Result<NoteDataSourceSchemaDto, String> {
    let pool = connect_notes(app, db_url).await?;
    data_sources::schema::data_source_schema(
        &pool,
        &data_source_id,
        database_id.as_deref(),
        view_id.as_deref(),
    )
    .await
}

#[tauri::command]
pub async fn notes_update_data_source_schema<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    data_source_id: String,
    database_id: Option<String>,
    view_id: Option<String>,
    update: NoteDataSourceSchemaUpdate,
) -> Result<project_history::NotesMutationResultDto<NoteDataSourceSchemaDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    let source = [Item::data_source(&data_source_id)];
    guard::require(&pool, &source, NoteWrite::Content).await?;
    let value = data_sources::schema::update_data_source_schema(
        &pool,
        &data_source_id,
        database_id.as_deref(),
        view_id.as_deref(),
        update,
    )
    .await?;
    project_history::mutation_result(&pool, value).await
}

#[tauri::command]
pub async fn notes_list_data_source_row_pages<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    data_source_id: String,
) -> Result<Vec<NotePageDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    data_sources::rows::list_data_source_row_pages(&pool, &data_source_id).await
}

#[tauri::command]
pub async fn notes_create_data_source_row_page<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    data_source_id: String,
    request: NoteDataSourceRowPageCreate,
) -> Result<project_history::NotesMutationResultDto<NoteLoadedPage>, String> {
    let pool = connect_notes(app, db_url).await?;
    let source = [Item::data_source(&data_source_id)];
    guard::require(&pool, &source, NoteWrite::Content).await?;
    people_property::require_nameable_new_row(&pool, &data_source_id, request.properties.as_ref())
        .await?;
    let value =
        data_sources::rows::create_data_source_row_page(&pool, &data_source_id, request).await?;
    project_history::mutation_result(&pool, value).await
}

#[tauri::command]
pub async fn notes_import_data_source_csv<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    data_source_id: String,
    request: NoteDataSourceCsvImportRequest,
) -> Result<project_history::NotesMutationResultDto<NoteDataSourceCsvImportDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    let source = [Item::data_source(&data_source_id)];
    guard::require(&pool, &source, NoteWrite::Content).await?;
    let value = data_sources::csv_import::import_csv(&pool, &data_source_id, request).await?;
    project_history::mutation_result(&pool, value).await
}

#[cfg(desktop)]
#[tauri::command]
pub async fn notes_pick_and_write_data_source_csv<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    data_source_id: String,
    request: NoteDataSourceCsvExportRequest,
) -> Result<NoteDataSourceCsvExportSaveDto, String> {
    let pool = connect_notes(app.clone(), db_url).await?;
    export_dialogs::pick_and_write_csv(&app, &pool, &data_source_id, request).await
}

#[tauri::command]
pub async fn notes_list_data_source_templates<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    data_source_id: String,
) -> Result<Vec<NoteDataSourceTemplateDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    data_sources::templates::list_data_source_templates(&pool, &data_source_id).await
}

#[tauri::command]
pub async fn notes_create_data_source_template_from_row<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    data_source_id: String,
    request: NoteDataSourceTemplateCreateFromRow,
) -> Result<project_history::NotesMutationResultDto<NoteDataSourceTemplateDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    let source = [
        Item::data_source(&data_source_id),
        Item::page(&request.source_page_id),
    ];
    guard::require(&pool, &source, NoteWrite::Content).await?;
    let value = data_sources::templates::create_data_source_template_from_row(
        &pool,
        &data_source_id,
        request,
    )
    .await?;
    project_history::mutation_result(&pool, value).await
}

#[tauri::command]
pub async fn notes_apply_data_source_template<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    data_source_id: String,
    template_id: String,
    request: NoteDataSourceTemplateApply,
) -> Result<project_history::NotesMutationResultDto<NoteLoadedPage>, String> {
    let pool = connect_notes(app, db_url).await?;
    let source = [Item::data_source(&data_source_id)];
    guard::require(&pool, &source, NoteWrite::Content).await?;
    let value = data_sources::templates::apply_data_source_template(
        &pool,
        &data_source_id,
        &template_id,
        request,
    )
    .await?;
    project_history::mutation_result(&pool, value).await
}

#[tauri::command]
pub async fn notes_delete_data_source_template<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    data_source_id: String,
    template_id: String,
) -> Result<project_history::NotesMutationResultDto<String>, String> {
    let pool = connect_notes(app, db_url).await?;
    let template = [Item::data_source_template(&template_id)];
    guard::require(&pool, &template, NoteWrite::Placement).await?;
    let value =
        data_sources::templates::delete_data_source_template(&pool, &data_source_id, &template_id)
            .await?;
    project_history::mutation_result(&pool, value).await
}

#[tauri::command]
pub async fn notes_duplicate_page<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    page_id: String,
    request: NoteDuplicatePage,
) -> Result<project_history::NotesMutationResultDto<NoteLoadedPage>, String> {
    let pool = connect_notes(app, db_url).await?;
    let mut sources = guard::page_container(&pool, &page_id).await?;
    sources.push(Item::page(&page_id));
    guard::require(&pool, &sources, NoteWrite::Content).await?;
    if let Some(destination) = request.destination.as_ref() {
        let under = guard::page_destination(
            &pool,
            &page_id,
            &destination.parent,
            destination.folder_id.as_deref(),
        )
        .await?;
        guard::require(&pool, &under, NoteWrite::Content).await?;
        guard::refuse_copy_over_shared_subpages(&pool, &page_id, &under).await?;
    }
    let value = writes::duplicate_page(&pool, &page_id, request).await?;
    project_history::mutation_result(&pool, value).await
}

#[tauri::command]
pub async fn notes_move_page<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    page_id: String,
    request: NoteMovePage,
) -> Result<project_history::NotesMutationResultDto<NoteLoadedPage>, String> {
    let pool = connect_notes(app, db_url).await?;
    guard::require(&pool, &[Item::page(&page_id)], NoteWrite::Placement).await?;
    let under = guard::page_destination(
        &pool,
        &page_id,
        &request.parent,
        request.folder_id.as_deref(),
    )
    .await?;
    guard::require(&pool, &under, NoteWrite::Content).await?;
    guard::refuse_move_across_spaces(&pool, &Item::page(&page_id), &under).await?;
    project_history::create_safety_checkpoint_for_page(&pool, &page_id, "before_move").await?;
    let value = writes::move_page(&pool, &page_id, request).await?;
    project_history::mutation_result(&pool, value).await
}

#[tauri::command]
pub async fn notes_update_page<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    page_id: String,
    update: NotePageUpdate,
) -> Result<project_history::NotesMutationResultDto<NotePageDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    guard_page_update(&pool, &page_id, &update).await?;
    let value = writes::update_page(&pool, &page_id, update).await?;
    project_history::mutation_result(&pool, value).await
}

/// A title, property, or appearance change is content, also at the root of a space; a new
/// parent moves the page and writes under that parent too.
async fn guard_page_update(
    pool: &SqlitePool,
    page_id: &str,
    update: &NotePageUpdate,
) -> Result<(), String> {
    let page = [Item::page(page_id)];
    let Some(parent) = update.parent.as_ref() else {
        return guard::require(pool, &page, NoteWrite::Content).await;
    };
    guard::require(pool, &page, NoteWrite::Placement).await?;
    let under = guard::page_destination(pool, page_id, parent, None).await?;
    guard::require(pool, &under, NoteWrite::Content).await?;
    guard::refuse_move_across_spaces(pool, &page[0], &under).await?;
    if update.title.is_some() || update.properties.is_some() {
        guard::require(pool, &page, NoteWrite::Content).await?;
    }
    Ok(())
}

#[tauri::command]
pub async fn notes_trash_page<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    page_id: String,
    in_trash: Option<bool>,
) -> Result<project_history::NotesMutationResultDto<NotePageDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    let in_trash = in_trash.unwrap_or(true);
    require_trash(
        &pool,
        &[writes::NoteTrashRoot::Page(page_id.clone())],
        in_trash,
    )
    .await?;
    project_history::create_safety_checkpoint_for_page(&pool, &page_id, "before_trash").await?;
    purge_expired_trashed_pages(&pool).await?;
    let value = writes::trash_page(&pool, &page_id, in_trash).await?;
    project_history::mutation_result(&pool, value).await
}

#[tauri::command]
pub async fn notes_archive_page<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    page_id: String,
    archived: Option<bool>,
) -> Result<project_history::NotesMutationResultDto<NotePageDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    guard::require(&pool, &[Item::page(&page_id)], NoteWrite::Placement).await?;
    project_history::create_safety_checkpoint_for_page(&pool, &page_id, "before_archive").await?;
    let value = writes::archive_page(&pool, &page_id, archived.unwrap_or(true)).await?;
    project_history::mutation_result(&pool, value).await
}

#[tauri::command]
pub async fn notes_permanently_delete_page<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    page_id: String,
) -> Result<project_history::NotesMutationResultDto<Vec<String>>, String> {
    let pool = connect_notes(app, db_url).await?;
    require_permanent_delete(&pool, &page_id).await?;
    project_history::create_safety_checkpoint_for_page(&pool, &page_id, "before_permanent_delete")
        .await?;
    purge_expired_trashed_pages(&pool).await?;
    let value = writes::permanently_delete_page(&pool, &page_id).await?;
    project_history::mutation_result(&pool, value).await
}

#[tauri::command]
pub async fn notes_load_page<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    page_id: String,
) -> Result<NoteLoadedPage, String> {
    let pool = connect_notes(app, db_url).await?;
    reads::load_page(&pool, &page_id).await
}

#[tauri::command]
pub async fn notes_open_page<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    page_id: String,
) -> Result<NotePageOpenDto, String> {
    let pool = connect_notes(app, db_url).await?;
    reads::open_page(&pool, &page_id).await
}

#[tauri::command]
pub async fn notes_block_frontier<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    parent_ids: Vec<String>,
) -> Result<NoteBlockFrontierDto, String> {
    let pool = connect_notes(app, db_url).await?;
    reads::block_frontier(&pool, &parent_ids).await
}

#[tauri::command]
pub async fn notes_block_outline_frontier<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    page_id: String,
    parent_ids: Vec<String>,
) -> Result<Vec<NoteBlockOutlineDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    reads::block_outline_frontier(&pool, &page_id, &parent_ids).await
}

#[tauri::command]
pub async fn notes_hydrate_blocks<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: NoteBlockHydrationRequest,
) -> Result<Vec<NoteBlockDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    reads::hydrate_blocks(&pool, request).await
}

#[tauri::command]
pub async fn notes_block_children<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    parent_id: String,
    start_cursor: Option<String>,
    page_size: Option<i64>,
) -> Result<NotePaginatedBlockList, String> {
    let pool = connect_notes(app, db_url).await?;
    reads::block_children(&pool, &parent_id, start_cursor.as_deref(), page_size).await
}

#[tauri::command]
pub async fn notes_append_block_children<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: NoteAppendBlockChildren,
) -> Result<project_history::NotesMutationResultDto<NotePaginatedBlockList>, String> {
    let pool = connect_notes(app, db_url).await?;
    let under = guard::under(Some(&request.parent), None, None);
    guard::require(&pool, &under, NoteWrite::Content).await?;
    let value = writes::append_block_children(&pool, request).await?;
    project_history::mutation_result(&pool, value).await
}

#[tauri::command]
pub async fn notes_update_block<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    block_id: String,
    update: NoteBlockUpdate,
    expected_content_revision: Option<String>,
) -> Result<project_history::NotesMutationResultDto<NoteBlockDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    guard::require(&pool, &[Item::block(&block_id)], NoteWrite::Content).await?;
    let value = writes::update_block_if_unchanged(
        &pool,
        &block_id,
        update,
        expected_content_revision.as_deref(),
    )
    .await?;
    project_history::mutation_result(&pool, value).await
}

#[tauri::command]
pub async fn notes_trash_block<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    block_id: String,
    in_trash: Option<bool>,
) -> Result<project_history::NotesMutationResultDto<NoteBlockDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    let in_trash = in_trash.unwrap_or(true);
    require_trash(
        &pool,
        &[writes::NoteTrashRoot::Block(block_id.clone())],
        in_trash,
    )
    .await?;
    let value = writes::trash_block(&pool, &block_id, in_trash).await?;
    project_history::mutation_result(&pool, value).await
}

#[tauri::command]
pub async fn notes_trash_blocks<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    request: NoteTrashBlocks,
) -> Result<project_history::NotesMutationResultDto<NotePaginatedBlockList>, String> {
    let pool = connect_notes(app, db_url).await?;
    let roots: Vec<writes::NoteTrashRoot> = request
        .block_ids
        .iter()
        .map(|id| writes::NoteTrashRoot::Block(id.clone()))
        .collect();
    require_trash(&pool, &roots, request.in_trash.unwrap_or(true)).await?;
    let value = writes::trash_blocks(&pool, request).await?;
    project_history::mutation_result(&pool, value).await
}

#[tauri::command]
pub async fn notes_move_block<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    block_id: String,
    request: NoteMoveBlock,
) -> Result<project_history::NotesMutationResultDto<NoteBlockDto>, String> {
    let pool = connect_notes(app, db_url).await?;
    guard::require(&pool, &[Item::block(&block_id)], NoteWrite::Placement).await?;
    let under = guard::under(Some(&request.parent), None, None);
    guard::require(&pool, &under, NoteWrite::Content).await?;
    let moved = guard::moved_block_item(&pool, &block_id).await?;
    guard::refuse_move_across_spaces(&pool, &moved, &under).await?;
    let value = writes::move_block(&pool, &block_id, request).await?;
    project_history::mutation_result(&pool, value).await
}

#[tauri::command]
pub async fn notes_load_undo_state<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    page_id: String,
) -> Result<Option<String>, String> {
    let pool = connect_notes(app, db_url).await?;
    undo_state::load_undo_state(&pool, &page_id).await
}

#[tauri::command]
pub async fn notes_save_undo_state<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    page_id: String,
    state_json: String,
) -> Result<(), String> {
    let pool = connect_notes(app, db_url).await?;
    undo_state::save_undo_state(&pool, &page_id, &state_json).await
}

#[tauri::command]
pub async fn notes_clear_undo_state<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
    page_id: String,
) -> Result<(), String> {
    let pool = connect_notes(app, db_url).await?;
    undo_state::clear_undo_state(&pool, &page_id).await
}
