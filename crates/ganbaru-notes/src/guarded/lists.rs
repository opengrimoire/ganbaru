//! Lists that first delete the trashed pages whose time ended.

use crate::guard::purge_expired_trashed_pages;
use crate::models::*;
use crate::reads;
use sqlx::SqlitePool;

/// Lists the trash after deleting the pages whose time in it ended.
pub async fn list_trashed_pages(
    pool: &SqlitePool,
    request: Option<NotePageSummaryWindowRequest>,
) -> Result<NotePageSummaryWindowDto, String> {
    purge_expired_trashed_pages(pool).await?;
    reads::list_trashed_page_window(pool, request.unwrap_or_default()).await
}

/// Lists the archive after deleting the trashed pages whose time ended.
pub async fn list_archived_pages(
    pool: &SqlitePool,
    request: Option<NotePageSummaryWindowRequest>,
) -> Result<NotePageSummaryWindowDto, String> {
    purge_expired_trashed_pages(pool).await?;
    reads::list_archived_page_window(pool, request.unwrap_or_default()).await
}

/// Lists the sidebar pages after deleting the trashed pages whose time ended.
pub async fn list_sidebar_pages(
    pool: &SqlitePool,
    request: NoteSidebarPagesRequest,
) -> Result<NoteSidebarPageList, String> {
    purge_expired_trashed_pages(pool).await?;
    reads::list_sidebar_pages(pool, request).await
}
