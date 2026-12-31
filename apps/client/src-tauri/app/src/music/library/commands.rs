use crate::db::connect_sqlite;
use ganbaru_music_library::*;
#[cfg(desktop)]
use ganbaru_music_services::library_files;
use ganbaru_music_services::library_transfer;
#[cfg(not(target_os = "ios"))]
use ganbaru_music_services::soundscape_library;
#[cfg(not(target_os = "ios"))]
use ganbaru_music_services::track_files::{self, TrackChange};
use ganbaru_vault::access::VaultAccess;

fn connection_error(error: String) -> MusicLibraryError {
    MusicLibraryError::runtime("open music library", error)
}

fn vault(app: &tauri::AppHandle) -> MusicLibraryResult<VaultAccess> {
    crate::vault::access(app).map_err(connection_error)
}

/// Brings the synced files in step after a change that can add, move, or remove some.
fn after_library_change<T>(
    app: &tauri::AppHandle,
    result: MusicLibraryResult<T>,
) -> MusicLibraryResult<T> {
    #[cfg(not(target_os = "ios"))]
    if result.is_ok()
        && let Some(music) = crate::music::handles::try_service(app)
    {
        track_files::schedule(music, TrackChange::Settled);
    }
    result
}

/// Does the same as [`after_library_change`] once a refresh ended.
fn after_refresh(
    app: &tauri::AppHandle,
    result: MusicLibraryResult<MusicRefreshJobProgress>,
) -> MusicLibraryResult<MusicRefreshJobProgress> {
    match result {
        Ok(progress)
            if matches!(
                progress.state,
                MusicRefreshJobState::Completed
                    | MusicRefreshJobState::Partial
                    | MusicRefreshJobState::Cancelled
            ) =>
        {
            after_library_change(app, Ok(progress))
        }
        other => other,
    }
}

#[tauri::command]
pub async fn music_library_start_local_refresh(
    app: tauri::AppHandle,
    db_url: String,
    request: MusicLocalRefreshRequest,
) -> MusicLibraryResult<MusicRefreshJobProgress> {
    #[cfg(target_os = "android")]
    {
        let pool = connect_sqlite(app.clone(), db_url)
            .await
            .map_err(connection_error)?;
        let started = super::mobile_refresh::start(&app, &pool, request).await;
        after_refresh(&app, started)
    }
    #[cfg(desktop)]
    after_refresh(
        &app,
        library_files::start_refresh(&vault(&app)?, &db_url, request).await,
    )
}

#[tauri::command]
pub async fn music_library_refresh_progress(
    app: tauri::AppHandle,
    db_url: String,
    job_id: String,
) -> MusicLibraryResult<MusicRefreshJobProgress> {
    let pool = connect_sqlite(app.clone(), db_url)
        .await
        .map_err(connection_error)?;
    #[cfg(target_os = "android")]
    let progress = ganbaru_music_library::document_tree_refresh::progress(&pool, &job_id).await;
    #[cfg(desktop)]
    let progress = ganbaru_music_library::local_refresh::progress(&pool, &job_id).await;
    after_refresh(&app, progress)
}

#[tauri::command]
pub async fn music_library_cancel_refresh(
    app: tauri::AppHandle,
    db_url: String,
    job_id: String,
    cancelled_at: i64,
) -> MusicLibraryResult<MusicRefreshJobProgress> {
    let pool = connect_sqlite(app, db_url)
        .await
        .map_err(connection_error)?;
    #[cfg(target_os = "android")]
    return ganbaru_music_library::document_tree_refresh::cancel(&pool, &job_id, cancelled_at)
        .await;
    #[cfg(desktop)]
    ganbaru_music_library::local_refresh::cancel(&pool, &job_id, cancelled_at).await
}

#[tauri::command]
pub async fn music_library_upsert_youtube_video(
    app: tauri::AppHandle,
    db_url: String,
    request: MusicYouTubeVideoWrite,
) -> MusicLibraryResult<MusicWriteReceipt> {
    let pool = connect_sqlite(app.clone(), db_url)
        .await
        .map_err(connection_error)?;
    let written = ganbaru_music_library::youtube::upsert_video(&pool, request).await?;
    #[cfg(desktop)]
    crate::music::handles::open_tab_or_log(&app).await;
    Ok(written)
}

#[tauri::command]
pub async fn music_library_youtube_duplicate_count(
    app: tauri::AppHandle,
    db_url: String,
    video_ids: Vec<String>,
) -> MusicLibraryResult<i64> {
    let pool = connect_sqlite(app, db_url)
        .await
        .map_err(connection_error)?;
    ganbaru_music_library::youtube::duplicate_video_count(&pool, video_ids).await
}

#[tauri::command]
pub async fn music_library_apply_youtube_playlist_snapshot(
    app: tauri::AppHandle,
    db_url: String,
    request: MusicYouTubePlaylistSnapshotWrite,
) -> MusicLibraryResult<MusicYouTubeSnapshotResult> {
    let pool = connect_sqlite(app.clone(), db_url)
        .await
        .map_err(connection_error)?;
    let written = ganbaru_music_library::youtube::apply_playlist_snapshot(&pool, request).await?;
    #[cfg(desktop)]
    crate::music::handles::open_tab_or_log(&app).await;
    Ok(written)
}

#[tauri::command]
pub async fn music_library_upsert_spotify_track(
    app: tauri::AppHandle,
    db_url: String,
    request: MusicSpotifyTrackWrite,
) -> MusicLibraryResult<MusicWriteReceipt> {
    let pool = connect_sqlite(app.clone(), db_url)
        .await
        .map_err(connection_error)?;
    let written = ganbaru_music_library::spotify::upsert_track(&pool, request).await?;
    #[cfg(desktop)]
    crate::music::handles::open_tab_or_log(&app).await;
    Ok(written)
}

/// Reads what a typed link leads to, without using the network.
#[tauri::command]
pub fn music_link_read(input: String) -> ganbaru_music_library::source_link::MusicLinkReading {
    ganbaru_music_library::source_link::read_music_link(&input).into()
}

#[tauri::command]
pub async fn music_library_spotify_duplicate_count(
    app: tauri::AppHandle,
    db_url: String,
    track_ids: Vec<String>,
) -> MusicLibraryResult<i64> {
    let pool = connect_sqlite(app, db_url)
        .await
        .map_err(connection_error)?;
    ganbaru_music_library::spotify::duplicate_track_count(&pool, track_ids).await
}

#[tauri::command]
pub async fn music_library_apply_spotify_playlist_snapshot(
    app: tauri::AppHandle,
    db_url: String,
    request: MusicSpotifyPlaylistSnapshotWrite,
) -> MusicLibraryResult<MusicSpotifySnapshotResult> {
    let pool = connect_sqlite(app.clone(), db_url)
        .await
        .map_err(connection_error)?;
    let written = ganbaru_music_library::spotify::apply_playlist_snapshot(&pool, request).await?;
    #[cfg(desktop)]
    crate::music::handles::open_tab_or_log(&app).await;
    Ok(written)
}

#[cfg(desktop)]
#[tauri::command]
pub async fn music_library_create_relink_plan(
    app: tauri::AppHandle,
    db_url: String,
    request: MusicRelinkPlanRequest,
) -> MusicLibraryResult<MusicRelinkPlanSummary> {
    library_files::create_relink_plan(&vault(&app)?, &db_url, request).await
}

#[cfg(desktop)]
#[tauri::command]
pub async fn music_library_relink_plan_entries(
    app: tauri::AppHandle,
    db_url: String,
    plan_id: String,
    offset: i64,
    limit: i64,
) -> MusicLibraryResult<MusicRelinkPlanWindow> {
    let pool = connect_sqlite(app, db_url)
        .await
        .map_err(connection_error)?;
    ganbaru_music_library::relink::plan_entries(&pool, &plan_id, offset, limit).await
}

#[cfg(desktop)]
#[tauri::command]
pub async fn music_library_apply_relink_plan(
    app: tauri::AppHandle,
    db_url: String,
    request: MusicRelinkApplyRequest,
) -> MusicLibraryResult<MusicRelinkPlanSummary> {
    let pool = connect_sqlite(app.clone(), db_url)
        .await
        .map_err(connection_error)?;
    let result = ganbaru_music_library::relink::apply_plan(&pool, request).await;
    after_library_change(&app, result)
}

#[cfg(desktop)]
#[tauri::command]
pub async fn music_library_cancel_relink_plan(
    app: tauri::AppHandle,
    db_url: String,
    plan_id: String,
    cancelled_at: i64,
) -> MusicLibraryResult<MusicRelinkPlanSummary> {
    let pool = connect_sqlite(app, db_url)
        .await
        .map_err(connection_error)?;
    ganbaru_music_library::relink::cancel_plan(&pool, &plan_id, cancelled_at).await
}

#[tauri::command]
pub async fn music_library_source_removal_impact(
    app: tauri::AppHandle,
    db_url: String,
    collection_id: String,
) -> MusicLibraryResult<MusicSourceRemovalImpact> {
    let pool = connect_sqlite(app, db_url)
        .await
        .map_err(connection_error)?;
    ganbaru_music_library::source_lifecycle::removal_impact(&pool, &collection_id).await
}

#[tauri::command]
pub async fn music_library_remove_source(
    app: tauri::AppHandle,
    db_url: String,
    request: MusicSourceRemovalRequest,
) -> MusicLibraryResult<MusicSourceRemovalImpact> {
    let pool = connect_sqlite(app.clone(), db_url)
        .await
        .map_err(connection_error)?;
    let result = ganbaru_music_library::source_lifecycle::remove_source(&pool, request).await;
    after_library_change(&app, result)
}

#[tauri::command]
pub async fn music_library_attention_tracks(
    app: tauri::AppHandle,
    db_url: String,
    offset: i64,
    limit: i64,
) -> MusicLibraryResult<Vec<MusicAttentionTrack>> {
    let pool = connect_sqlite(app, db_url)
        .await
        .map_err(connection_error)?;
    ganbaru_music_library::attention::tracks(&pool, offset, limit).await
}

#[tauri::command]
pub async fn music_library_remove_attention_tracks(
    app: tauri::AppHandle,
    db_url: String,
    request: MusicAttentionRequest,
) -> MusicLibraryResult<MusicAttentionResult> {
    let pool = connect_sqlite(app.clone(), db_url)
        .await
        .map_err(connection_error)?;
    let result = ganbaru_music_library::attention::remove_tracks(&pool, request).await;
    after_library_change(&app, result)
}

#[tauri::command]
pub async fn music_library_use_found_files(
    app: tauri::AppHandle,
    db_url: String,
    request: MusicAttentionRequest,
) -> MusicLibraryResult<MusicAttentionResult> {
    let pool = connect_sqlite(app.clone(), db_url)
        .await
        .map_err(connection_error)?;
    let result = ganbaru_music_library::attention::use_found_files(&pool, request).await;
    after_library_change(&app, result)
}

#[tauri::command]
pub async fn music_library_create_playlist(
    app: tauri::AppHandle,
    db_url: String,
    request: MusicPlaylistCreate,
) -> MusicLibraryResult<MusicWriteReceipt> {
    let pool = connect_sqlite(app, db_url)
        .await
        .map_err(connection_error)?;
    ganbaru_music_library::writes::create_playlist(&pool, request).await
}

#[tauri::command]
pub async fn music_library_update_playlist(
    app: tauri::AppHandle,
    db_url: String,
    request: MusicPlaylistUpdate,
) -> MusicLibraryResult<MusicWriteReceipt> {
    let pool = connect_sqlite(app, db_url)
        .await
        .map_err(connection_error)?;
    ganbaru_music_library::writes::update_playlist(&pool, request).await
}

#[tauri::command]
pub async fn music_library_reorder_playlists(
    app: tauri::AppHandle,
    db_url: String,
    request: MusicPlaylistsReorder,
) -> MusicLibraryResult<Vec<MusicOrderReceipt>> {
    let pool = connect_sqlite(app, db_url)
        .await
        .map_err(connection_error)?;
    ganbaru_music_library::playlist_edits::reorder_playlists(&pool, request).await
}

#[tauri::command]
pub async fn music_library_duplicate_playlist(
    app: tauri::AppHandle,
    db_url: String,
    request: MusicPlaylistDuplicate,
) -> MusicLibraryResult<MusicWriteReceipt> {
    let pool = connect_sqlite(app, db_url)
        .await
        .map_err(connection_error)?;
    ganbaru_music_library::writes::duplicate_playlist(&pool, request).await
}

#[tauri::command]
pub async fn music_library_playlist_delete_impact(
    app: tauri::AppHandle,
    db_url: String,
    playlist_id: String,
) -> MusicLibraryResult<MusicPlaylistDeleteImpact> {
    let pool = connect_sqlite(app, db_url)
        .await
        .map_err(connection_error)?;
    ganbaru_music_library::writes::playlist_delete_impact(&pool, &playlist_id).await
}

#[tauri::command]
pub async fn music_library_playlist_file_sync_size(
    app: tauri::AppHandle,
    db_url: String,
    playlist_id: String,
) -> MusicLibraryResult<MusicPlaylistFileSyncSize> {
    let pool = connect_sqlite(app, db_url)
        .await
        .map_err(connection_error)?;
    ganbaru_music_library::track_files::playlist_file_sync_size(&pool, &playlist_id).await
}

#[tauri::command]
pub async fn music_library_set_playlist_file_sync(
    app: tauri::AppHandle,
    db_url: String,
    request: MusicPlaylistFileSyncWrite,
) -> MusicLibraryResult<MusicWriteReceipt> {
    let pool = connect_sqlite(app.clone(), db_url)
        .await
        .map_err(connection_error)?;
    let result = ganbaru_music_library::track_files::set_playlist_file_sync(&pool, request).await;
    after_library_change(&app, result)
}

#[tauri::command]
pub async fn music_library_delete_playlist(
    app: tauri::AppHandle,
    db_url: String,
    request: MusicPlaylistDelete,
) -> MusicLibraryResult<MusicPlaylistDeleteImpact> {
    let pool = connect_sqlite(app.clone(), db_url)
        .await
        .map_err(connection_error)?;
    let result = ganbaru_music_library::writes::delete_playlist(&pool, request).await;
    after_library_change(&app, result)
}

#[tauri::command]
pub async fn music_library_set_review_state(
    app: tauri::AppHandle,
    db_url: String,
    request: MusicReviewWrite,
) -> MusicLibraryResult<MusicWriteReceipt> {
    let pool = connect_sqlite(app, db_url)
        .await
        .map_err(connection_error)?;
    ganbaru_music_library::writes::set_review_state(&pool, request).await
}

#[tauri::command]
pub async fn music_library_set_metadata_overrides(
    app: tauri::AppHandle,
    db_url: String,
    request: MusicMetadataOverrideWrite,
) -> MusicLibraryResult<MusicWriteReceipt> {
    let vault_root = crate::vault::active_vault_path(&app).map_err(connection_error)?;
    let pool = connect_sqlite(app, db_url)
        .await
        .map_err(connection_error)?;
    ganbaru_music_library::writes::set_metadata_overrides(&pool, &vault_root, request).await
}

#[tauri::command]
pub async fn music_library_set_item_signals(
    app: tauri::AppHandle,
    db_url: String,
    request: MusicItemSignalsWrite,
) -> MusicLibraryResult<Vec<MusicWriteReceipt>> {
    let pool = connect_sqlite(app, db_url)
        .await
        .map_err(connection_error)?;
    ganbaru_music_library::writes::set_item_signals(&pool, request).await
}

#[tauri::command]
pub async fn music_library_upsert_memberships(
    app: tauri::AppHandle,
    db_url: String,
    request: MusicBulkMembershipWrite,
) -> MusicLibraryResult<Vec<MusicWriteReceipt>> {
    let pool = connect_sqlite(app.clone(), db_url)
        .await
        .map_err(connection_error)?;
    let result = ganbaru_music_library::writes::upsert_memberships(&pool, request).await;
    after_library_change(&app, result)
}

#[tauri::command]
pub async fn music_library_bulk_edit_memberships(
    app: tauri::AppHandle,
    db_url: String,
    request: MusicBulkMembershipEdit,
) -> MusicLibraryResult<MusicBulkMembershipResult> {
    let pool = connect_sqlite(app.clone(), db_url)
        .await
        .map_err(connection_error)?;
    let result = ganbaru_music_library::playlist_edits::bulk_edit_memberships(&pool, request).await;
    after_library_change(&app, result)
}

#[tauri::command]
pub async fn music_library_membership_matrix(
    app: tauri::AppHandle,
    db_url: String,
    item_ids: Vec<String>,
) -> MusicLibraryResult<Vec<MusicMembershipMatrixEntry>> {
    let pool = connect_sqlite(app, db_url)
        .await
        .map_err(connection_error)?;
    ganbaru_music_library::queries::membership_matrix(&pool, item_ids).await
}

#[tauri::command]
pub async fn music_library_reorder_playlist(
    app: tauri::AppHandle,
    db_url: String,
    request: MusicPlaylistReorder,
) -> MusicLibraryResult<MusicPlaylistReorderResult> {
    let pool = connect_sqlite(app, db_url)
        .await
        .map_err(connection_error)?;
    ganbaru_music_library::playlist_edits::reorder_playlist(&pool, request).await
}

#[tauri::command]
pub async fn music_library_playlist_playback_entries(
    app: tauri::AppHandle,
    db_url: String,
    playlist_id: String,
    now_ms: i64,
) -> MusicLibraryResult<Vec<MusicPlaylistPlaybackEntry>> {
    let pool = connect_sqlite(app, db_url)
        .await
        .map_err(connection_error)?;
    ganbaru_music_library::queries::playlist_playback_entries(&pool, &playlist_id, now_ms).await
}

#[tauri::command]
pub async fn music_library_context_assignments(
    app: tauri::AppHandle,
    db_url: String,
    owner_kind: MusicAssignmentOwnerKind,
    owner_id: String,
) -> MusicLibraryResult<Vec<MusicContextAssignment>> {
    let pool = connect_sqlite(app, db_url)
        .await
        .map_err(connection_error)?;
    ganbaru_music::assignments::load_assignments(&pool, owner_kind, &owner_id).await
}

#[tauri::command]
pub async fn music_library_bulk_set_review_state(
    app: tauri::AppHandle,
    db_url: String,
    request: MusicBulkReviewWrite,
) -> MusicLibraryResult<MusicBulkMembershipResult> {
    let pool = connect_sqlite(app, db_url)
        .await
        .map_err(connection_error)?;
    ganbaru_music_library::playlist_edits::bulk_set_review_state(&pool, request).await
}

#[tauri::command]
pub async fn music_library_apply_review_selection(
    app: tauri::AppHandle,
    db_url: String,
    request: MusicReviewSelectionWrite,
) -> MusicLibraryResult<MusicReviewSelectionResult> {
    let pool = connect_sqlite(app.clone(), db_url)
        .await
        .map_err(connection_error)?;
    let result =
        ganbaru_music_library::playlist_edits::apply_review_selection(&pool, request).await;
    after_library_change(&app, result)
}

#[tauri::command]
pub async fn music_library_bulk_snooze(
    app: tauri::AppHandle,
    db_url: String,
    request: MusicBulkSnoozeWrite,
) -> MusicLibraryResult<MusicBulkMembershipResult> {
    let pool = connect_sqlite(app, db_url)
        .await
        .map_err(connection_error)?;
    ganbaru_music_library::playlist_edits::bulk_snooze(&pool, request).await
}

#[tauri::command]
pub async fn music_library_save_item_skip_ranges(
    app: tauri::AppHandle,
    db_url: String,
    request: MusicItemSkipRangesWrite,
) -> MusicLibraryResult<MusicItemSkipRanges> {
    let pool = connect_sqlite(app.clone(), db_url)
        .await
        .map_err(connection_error)?;
    let saved = ganbaru_music_library::writes::save_item_skip_ranges(&pool, request).await?;
    if let Some(music) = crate::music::handles::try_service(&app)
        && let Err(error) = music.skip_ranges_changed(saved.item_id.clone())
    {
        // The save holds either way, and the next queue reads it.
        eprintln!("music library: {error}");
    }
    Ok(saved)
}

#[tauri::command]
pub async fn music_library_remove_memberships(
    app: tauri::AppHandle,
    db_url: String,
    request: MusicMembershipRemove,
) -> MusicLibraryResult<()> {
    let pool = connect_sqlite(app.clone(), db_url)
        .await
        .map_err(connection_error)?;
    let result = ganbaru_music_library::writes::remove_memberships(&pool, request).await;
    after_library_change(&app, result)
}

#[tauri::command]
pub async fn music_library_remove_snooze(
    app: tauri::AppHandle,
    db_url: String,
    request: MusicSnoozeRemove,
) -> MusicLibraryResult<()> {
    let pool = connect_sqlite(app, db_url)
        .await
        .map_err(connection_error)?;
    ganbaru_music_library::writes::remove_snooze(&pool, request).await
}

#[tauri::command]
pub async fn music_library_preview_transfer(
    app: tauri::AppHandle,
    db_url: String,
    vault_id: String,
    source: MusicTransferSource,
) -> MusicLibraryResult<MusicTransferPreview> {
    library_transfer::preview_transfer(&vault(&app)?, &db_url, vault_id, source).await
}

#[tauri::command]
pub async fn music_library_commit_transfer(
    app: tauri::AppHandle,
    db_url: String,
    vault_id: String,
    request: MusicTransferCommit,
) -> MusicLibraryResult<MusicInterchangeImportResult> {
    let result = library_transfer::commit_transfer(
        &vault(&app)?,
        #[cfg(desktop)]
        crate::music::handles::try_service(&app),
        &db_url,
        vault_id,
        request,
    )
    .await;
    after_library_change(&app, result)
}

#[tauri::command]
pub async fn music_library_export_transfer(
    app: tauri::AppHandle,
    db_url: String,
    vault_id: String,
    request: MusicTransferExport,
) -> MusicLibraryResult<bool> {
    let file = library_transfer::export_transfer(&vault(&app)?, &db_url, vault_id, request).await?;
    crate::music::music_pick_and_write_interchange_file(
        app,
        "ganbaru-music-playlists".to_string(),
        file.contents,
        file.extension.to_string(),
    )
    .await
    .map_err(|error| MusicLibraryError::runtime("save Music export", error))
}

#[tauri::command]
pub async fn music_library_item_window(
    app: tauri::AppHandle,
    db_url: String,
    request: MusicItemWindowRequest,
) -> MusicLibraryResult<MusicItemWindow> {
    let pool = connect_sqlite(app, db_url)
        .await
        .map_err(connection_error)?;
    ganbaru_music_library::queries::item_window(&pool, request).await
}

#[tauri::command]
pub async fn music_library_playlist_summaries(
    app: tauri::AppHandle,
    db_url: String,
    now_ms: i64,
    offset: i64,
    limit: i64,
) -> MusicLibraryResult<Vec<MusicPlaylistSummary>> {
    let pool = connect_sqlite(app, db_url)
        .await
        .map_err(connection_error)?;
    ganbaru_music_library::queries::playlist_summaries(&pool, now_ms, offset, limit).await
}

#[tauri::command]
pub async fn music_library_source_summaries(
    app: tauri::AppHandle,
    db_url: String,
    now_ms: i64,
    offset: i64,
    limit: i64,
) -> MusicLibraryResult<Vec<MusicSourceSummary>> {
    let pool = connect_sqlite(app, db_url)
        .await
        .map_err(connection_error)?;
    ganbaru_music_library::queries::source_summaries(&pool, now_ms, offset, limit).await
}

#[tauri::command]
pub async fn music_library_issues(
    app: tauri::AppHandle,
    db_url: String,
    offset: i64,
    limit: i64,
) -> MusicLibraryResult<Vec<MusicIssue>> {
    let pool = connect_sqlite(app, db_url)
        .await
        .map_err(connection_error)?;
    ganbaru_music_library::queries::issues(&pool, offset, limit).await
}

#[tauri::command]
pub async fn music_library_inspector_detail(
    app: tauri::AppHandle,
    db_url: String,
    item_id: String,
) -> MusicLibraryResult<MusicInspectorDetail> {
    let pool = connect_sqlite(app, db_url)
        .await
        .map_err(connection_error)?;
    ganbaru_music_library::queries::inspector_detail(&pool, &item_id).await
}

#[tauri::command]
pub async fn music_library_local_roots(
    app: tauri::AppHandle,
    db_url: String,
    offset: i64,
    limit: i64,
) -> MusicLibraryResult<Vec<MusicLocalRoot>> {
    let pool = connect_sqlite(app, db_url)
        .await
        .map_err(connection_error)?;
    ganbaru_music_library::queries::local_roots(&pool, offset, limit).await
}

#[tauri::command]
pub async fn music_library_create_local_root(
    app: tauri::AppHandle,
    db_url: String,
    request: MusicLocalRootCreate,
) -> MusicLibraryResult<MusicWriteReceipt> {
    let pool = connect_sqlite(app, db_url)
        .await
        .map_err(connection_error)?;
    ganbaru_music_library::writes::create_local_root(&pool, request).await
}

#[cfg(desktop)]
#[tauri::command]
pub async fn music_library_preview_item_repair(
    app: tauri::AppHandle,
    db_url: String,
    item_id: String,
    file_path: String,
) -> MusicLibraryResult<MusicItemRepairPreview> {
    library_files::preview_item_repair(&vault(&app)?, &db_url, item_id, file_path).await
}

#[cfg(desktop)]
#[tauri::command]
pub async fn music_library_apply_item_repair(
    app: tauri::AppHandle,
    db_url: String,
    request: MusicItemRepairApply,
) -> MusicLibraryResult<MusicWriteReceipt> {
    let result = library_files::apply_item_repair(&vault(&app)?, &db_url, request).await;
    after_library_change(&app, result)
}

#[cfg(desktop)]
#[tauri::command]
pub async fn music_library_undo_item_repair(
    app: tauri::AppHandle,
    db_url: String,
    location_id: String,
    root_id: String,
) -> MusicLibraryResult<()> {
    let pool = connect_sqlite(app.clone(), db_url)
        .await
        .map_err(connection_error)?;
    let result = ganbaru_music_library::item_repair::undo(&pool, &location_id, &root_id).await;
    after_library_change(&app, result)
}

#[tauri::command]
pub async fn music_library_source_collections(
    app: tauri::AppHandle,
    db_url: String,
    offset: i64,
    limit: i64,
) -> MusicLibraryResult<Vec<MusicSourceCollection>> {
    let pool = connect_sqlite(app, db_url)
        .await
        .map_err(connection_error)?;
    ganbaru_music_library::queries::source_collections(&pool, offset, limit).await
}

#[tauri::command]
pub async fn music_library_playlist_detail(
    app: tauri::AppHandle,
    db_url: String,
    playlist_id: String,
) -> MusicLibraryResult<MusicPlaylist> {
    let pool = connect_sqlite(app, db_url)
        .await
        .map_err(connection_error)?;
    ganbaru_music_library::queries::playlist_detail(&pool, &playlist_id).await
}

#[cfg(not(target_os = "ios"))]
#[tauri::command]
pub async fn music_library_soundscapes(
    app: tauri::AppHandle,
    db_url: String,
) -> MusicLibraryResult<Vec<MusicSoundscapeDefinition>> {
    soundscape_library::definitions(&vault(&app)?, &db_url).await
}

#[cfg(not(target_os = "ios"))]
#[tauri::command]
pub async fn music_library_soundscape_presets(
    app: tauri::AppHandle,
    db_url: String,
) -> MusicLibraryResult<Vec<MusicSoundscapePreset>> {
    let pool = connect_sqlite(app, db_url)
        .await
        .map_err(connection_error)?;
    ganbaru_music_library::soundscape_presets::presets(&pool).await
}

#[cfg(not(target_os = "ios"))]
#[tauri::command]
pub async fn music_library_upsert_soundscape_preset(
    app: tauri::AppHandle,
    db_url: String,
    request: MusicSoundscapePresetWrite,
) -> MusicLibraryResult<MusicSoundscapePreset> {
    let pool = connect_sqlite(app, db_url)
        .await
        .map_err(connection_error)?;
    ganbaru_music_library::soundscape_presets::upsert(&pool, request).await
}

#[cfg(not(target_os = "ios"))]
#[tauri::command]
pub async fn music_library_remove_soundscape_preset(
    app: tauri::AppHandle,
    db_url: String,
    preset_id: String,
    expected_version: i64,
) -> MusicLibraryResult<()> {
    let pool = connect_sqlite(app, db_url)
        .await
        .map_err(connection_error)?;
    ganbaru_music_library::soundscape_presets::remove(&pool, &preset_id, expected_version).await
}

/// Saves the level a preset plays at relative to the Music volume; the latest slider position wins.
#[cfg(not(target_os = "ios"))]
#[tauri::command]
pub async fn music_library_set_soundscape_preset_level(
    app: tauri::AppHandle,
    db_url: String,
    preset_id: String,
    level_milli: i64,
    updated_at_ms: i64,
) -> MusicLibraryResult<MusicSoundscapePreset> {
    let pool = connect_sqlite(app, db_url)
        .await
        .map_err(connection_error)?;
    ganbaru_music_library::soundscape_presets::set_level(
        &pool,
        &preset_id,
        level_milli,
        updated_at_ms,
    )
    .await
}

#[cfg(not(target_os = "ios"))]
#[tauri::command]
pub async fn music_library_upsert_soundscape(
    app: tauri::AppHandle,
    db_url: String,
    request: MusicSoundscapeWrite,
) -> MusicLibraryResult<MusicSoundscapeDefinition> {
    let saved = soundscape_library::upsert(
        &vault(&app)?,
        &db_url,
        request,
        #[cfg(target_os = "android")]
        {
            let app = app.clone();
            move |path| crate::music::soundscape_loops::authorize(&app, path).map(|_| ())
        },
    )
    .await?;
    #[cfg(target_os = "android")]
    if saved.file_changed {
        crate::music::soundscape_loops::prune(&app).await;
    }
    Ok(saved.definition)
}

#[cfg(not(target_os = "ios"))]
#[tauri::command]
pub async fn music_library_remove_soundscape(
    app: tauri::AppHandle,
    db_url: String,
    soundscape_id: String,
    expected_version: i64,
) -> MusicLibraryResult<()> {
    soundscape_library::remove(&vault(&app)?, &db_url, &soundscape_id, expected_version).await?;
    #[cfg(target_os = "android")]
    crate::music::soundscape_loops::prune(&app).await;
    Ok(())
}

#[cfg(not(target_os = "ios"))]
#[tauri::command]
pub async fn music_library_soundscape_state(
    app: tauri::AppHandle,
    db_url: String,
) -> MusicLibraryResult<MusicSoundscapeState> {
    let pool = connect_sqlite(app, db_url)
        .await
        .map_err(connection_error)?;
    ganbaru_music_library::soundscapes::state(&pool).await
}

#[cfg(not(target_os = "ios"))]
#[tauri::command]
pub async fn music_library_update_soundscape_state(
    app: tauri::AppHandle,
    db_url: String,
    request: MusicSoundscapeStateWrite,
) -> MusicLibraryResult<MusicSoundscapeState> {
    let pool = connect_sqlite(app, db_url)
        .await
        .map_err(connection_error)?;
    ganbaru_music_library::soundscapes::update_state(&pool, request).await
}
