//! Imports that create pages from another format.

use crate::guard::{self, NoteWrite};
use crate::models::*;
use crate::project_history::{NotesMutationResultDto, mutation_result};
use crate::transfers::{self, notion_api_import::NotionImportCancellation};
use sqlx::SqlitePool;
use std::path::{Path, PathBuf};

/// Imports an HTML document as a page.
pub async fn import_html_page(
    pool: &SqlitePool,
    request: NoteHtmlImportRequest,
) -> Result<NotesMutationResultDto<NoteHtmlImportDto>, String> {
    let under = guard::under(Some(&request.parent), None, request.project_id.as_deref());
    guard::require(pool, &under, NoteWrite::Content).await?;
    let value = transfers::html_import::import_page(pool, request).await?;
    mutation_result(pool, value).await
}

/// Imports pages through the Notion API until `cancellation` stops it, keeping the sources
/// finished before the stop. Comments keep an author only when the destination may name them.
pub async fn import_notion_api(
    pool: &SqlitePool,
    request: NoteNotionApiImportRequest,
    cancellation: &NotionImportCancellation,
) -> Result<NotesMutationResultDto<NoteNotionApiImportDto>, String> {
    let under = guard::under(Some(&request.parent), None, request.project_id.as_deref());
    guard::require(pool, &under, NoteWrite::Content).await?;
    let comment_authors = guard::notion_comment_authors(pool, &under).await?;
    let value =
        transfers::notion_api_import::import_from_api(pool, request, cancellation, comment_authors)
            .await?;
    mutation_result(pool, value).await
}

/// A Notion export folder a person picked, and where its files go.
pub struct PickedNotionExport<Root> {
    /// The folder of the export.
    pub export_root: PathBuf,
    /// The vault that receives the pages, with what keeps it writable until the import ends.
    pub vault_root: Root,
    /// The home folder of the person, which the import refuses to read as a whole.
    pub home: Option<PathBuf>,
}

/// Imports the Notion export folder `pick` returns, after the check of the destination, so a
/// refused import asks for no folder. `None` means the person picked none.
pub async fn import_notion_export_folder<Root: AsRef<Path>>(
    pool: &SqlitePool,
    request: NoteNotionExportImportRequest,
    pick: impl AsyncFnOnce() -> Result<Option<PickedNotionExport<Root>>, String>,
) -> Result<NotesMutationResultDto<Option<NoteNotionExportImportDto>>, String> {
    let under = guard::under(Some(&request.parent), None, request.project_id.as_deref());
    guard::require(pool, &under, NoteWrite::Content).await?;
    let value = match pick().await? {
        Some(picked) => Some(
            transfers::notion_export_import::import_folder(
                pool,
                picked.vault_root.as_ref(),
                &picked.export_root,
                picked.home.as_deref(),
                request,
            )
            .await?,
        ),
        None => None,
    };
    mutation_result(pool, value).await
}
