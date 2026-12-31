//! Refresh of a local source from a scanned document tree, for platforms that hand out documents
//! instead of folder paths.
//!
//! The caller scans the tree between [`validate_request`] and [`record_scan`], so no transaction
//! is open while a document provider answers.

use sqlx::{FromRow, SqlitePool};

use crate::local_scan::{self, LocalScanOutcome, LocalScanValues};
use crate::{
    MusicCollectionKind, MusicLibraryError, MusicLibraryResult, MusicLocalRefreshRequest,
    MusicRefreshJobProgress, MusicRefreshJobState, bounded_item_description,
};

/// The media that one scan of a document tree found.
#[derive(Clone, Debug, Default)]
pub struct DocumentTreeScan {
    pub tracks: Vec<DocumentTrack>,
    /// Whether the scan stopped at a limit, so an absent track may still exist.
    pub truncated: bool,
}

/// One media document of a scanned tree.
#[derive(Clone, Debug, Default)]
pub struct DocumentTrack {
    pub relative_path: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub track_number: Option<i64>,
    pub has_sidecar_artwork: bool,
    pub embedded_artwork_candidate: bool,
    pub duration_ms: Option<i64>,
    pub file_size_bytes: Option<i64>,
    pub modified_at_ms: Option<i64>,
    pub media_kind: String,
}

#[derive(FromRow)]
struct RefreshJobRow {
    id: String,
    source_collection_id: String,
    local_root_id: Option<String>,
    kind: String,
    state: String,
    generation: i64,
    discovered_count: i64,
    processed_count: i64,
    skipped_count: i64,
    issue_count: i64,
    truncated_count: i64,
    absence_determined: i64,
    status_message: String,
    requested_at_ms: i64,
    started_at_ms: Option<i64>,
    finished_at_ms: Option<i64>,
    updated_at_ms: i64,
}

impl TryFrom<RefreshJobRow> for MusicRefreshJobProgress {
    type Error = MusicLibraryError;

    fn try_from(row: RefreshJobRow) -> MusicLibraryResult<Self> {
        Ok(Self {
            job_id: row.id,
            collection_id: row.source_collection_id,
            root_id: row.local_root_id,
            kind: MusicCollectionKind::try_from(row.kind.as_str())
                .map_err(|message| MusicLibraryError::validation("kind", message))?,
            state: MusicRefreshJobState::try_from(row.state.as_str())
                .map_err(|message| MusicLibraryError::validation("state", message))?,
            generation: row.generation,
            discovered_count: row.discovered_count,
            processed_count: row.processed_count,
            skipped_count: row.skipped_count,
            issue_count: row.issue_count,
            truncated_count: row.truncated_count,
            absence_determined: row.absence_determined == 1,
            status_message: row.status_message,
            requested_at_ms: row.requested_at_ms,
            started_at_ms: row.started_at_ms,
            finished_at_ms: row.finished_at_ms,
            updated_at_ms: row.updated_at_ms,
        })
    }
}

/// Records a scan as a finished refresh of its source.
pub async fn record_scan(
    pool: &SqlitePool,
    request: &MusicLocalRefreshRequest,
    tree: &DocumentTreeScan,
) -> MusicLibraryResult<MusicRefreshJobProgress> {
    let mut transaction = pool
        .begin()
        .await
        .map_err(|error| MusicLibraryError::database("begin Android music refresh", error))?;

    let collection_root: Option<(Option<String>, i64)> = sqlx::query_as(
        "SELECT local_root_id, discovery_enabled FROM music_source_collections
         WHERE id = ? AND kind = 'local-root' AND removed_at_ms IS NULL",
    )
    .bind(&request.collection_id)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(|error| MusicLibraryError::database("load Android music source", error))?;
    match collection_root {
        Some((Some(root_id), 1)) if root_id == request.root_id => {}
        Some((_, 0)) => {
            return Err(MusicLibraryError::conflict(
                "discovery is disabled for this local music source",
            ));
        }
        _ => {
            return Err(MusicLibraryError::not_found(
                "local source collection",
                &request.collection_id,
            ));
        }
    }

    let generation = sqlx::query_scalar::<_, i64>(
        "SELECT COALESCE(MAX(candidate), 0) FROM (
            SELECT snapshot_generation AS candidate FROM music_source_collections WHERE id = ?
            UNION ALL
            SELECT generation AS candidate FROM music_refresh_jobs WHERE source_collection_id = ?
         )",
    )
    .bind(&request.collection_id)
    .bind(&request.collection_id)
    .fetch_one(&mut *transaction)
    .await
    .map_err(|error| MusicLibraryError::database("allocate Android music generation", error))?
        + 1;

    sqlx::query(
        "UPDATE music_refresh_jobs
         SET state = 'cancelled', status_message = 'Superseded by a newer refresh.',
             finished_at_ms = ?, updated_at_ms = ?
         WHERE source_collection_id = ? AND state IN ('queued', 'running')",
    )
    .bind(request.requested_at_ms)
    .bind(request.requested_at_ms)
    .bind(&request.collection_id)
    .execute(&mut *transaction)
    .await
    .map_err(|error| MusicLibraryError::database("cancel stale Android music refresh", error))?;

    let job_state = if tree.truncated {
        "partial"
    } else {
        "completed"
    };
    let source_state = if tree.truncated { "partial" } else { "idle" };
    let status_message = if tree.truncated {
        "The selected folder was partially indexed because it reached the scan limit."
    } else {
        "Music folder is up to date."
    };
    let track_count = i64::try_from(tree.tracks.len()).unwrap_or(i64::MAX);
    sqlx::query(
        "INSERT INTO music_refresh_jobs
            (id, source_collection_id, local_root_id, kind, state, generation,
             discovered_count, processed_count, truncated_count, absence_determined,
             status_message, requested_at_ms, started_at_ms, finished_at_ms, updated_at_ms)
         VALUES (?, ?, ?, 'local-root', ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&request.job_id)
    .bind(&request.collection_id)
    .bind(&request.root_id)
    .bind(job_state)
    .bind(generation)
    .bind(track_count)
    .bind(track_count)
    .bind(if tree.truncated { 1_i64 } else { 0_i64 })
    .bind(if tree.truncated { 0_i64 } else { 1_i64 })
    .bind(status_message)
    .bind(request.requested_at_ms)
    .bind(request.requested_at_ms)
    .bind(request.requested_at_ms)
    .bind(request.requested_at_ms)
    .execute(&mut *transaction)
    .await
    .map_err(|error| MusicLibraryError::database("record Android music refresh", error))?;

    let mut written = false;
    for (position, track) in tree.tracks.iter().enumerate() {
        let outcome = persist_track(
            &mut transaction,
            request,
            generation,
            i64::try_from(position).unwrap_or(i64::MAX),
            track,
        )
        .await?;
        written |= outcome == LocalScanOutcome::Written;
    }
    if !tree.truncated {
        local_scan::mark_unseen(
            &mut transaction,
            &request.collection_id,
            &request.root_id,
            generation,
        )
        .await?;
    }
    local_scan::reconcile_item_availability(&mut transaction, &request.root_id).await?;
    if !tree.truncated {
        crate::attention::follow_moved_files(&mut transaction, request.requested_at_ms).await?;
    }

    sqlx::query(
        "UPDATE music_source_collections
         SET refresh_state = ?, previous_successful_refresh_at_ms = last_successful_refresh_at_ms,
             last_successful_refresh_at_ms = ?, last_refresh_error_code = NULL,
             snapshot_generation = ?, version = version + 1
         WHERE id = ?",
    )
    .bind(source_state)
    .bind(request.requested_at_ms)
    .bind(generation)
    .bind(&request.collection_id)
    .execute(&mut *transaction)
    .await
    .map_err(|error| MusicLibraryError::database("finish Android music source refresh", error))?;

    transaction
        .commit()
        .await
        .map_err(|error| MusicLibraryError::database("commit Android music refresh", error))?;
    if written {
        crate::search::rebuild(pool, request.requested_at_ms).await?;
    }
    progress(pool, &request.job_id).await
}

async fn persist_track(
    transaction: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    request: &MusicLocalRefreshRequest,
    generation: i64,
    position: i64,
    track: &DocumentTrack,
) -> MusicLibraryResult<LocalScanOutcome> {
    validate_relative_path(&track.relative_path)?;
    let media_kind = match track.media_kind.as_str() {
        "audio" => "audio",
        "video" => "video",
        _ => "unknown",
    };
    let artwork_identity = if track.embedded_artwork_candidate {
        Some(format!(
            "embedded:saf:{}:{}:{}",
            track.relative_path,
            track.file_size_bytes.unwrap_or_default(),
            track.modified_at_ms.unwrap_or_default()
        ))
    } else {
        track
            .has_sidecar_artwork
            .then(|| format!("sidecar:{}", track.relative_path))
    };
    let lightweight_fingerprint = format!(
        "saf:{}:{}",
        track.file_size_bytes.unwrap_or_default(),
        track.modified_at_ms.unwrap_or_default(),
    );
    let title = bounded_item_description(track.title.trim());
    let artist = bounded_item_description(track.artist.trim());
    let album = bounded_item_description(track.album.trim());
    let values = LocalScanValues {
        relative_path: &track.relative_path,
        media_kind,
        title,
        artist,
        album,
        track_number: track.track_number,
        duration_ms: track.duration_ms,
        artwork_identity: artwork_identity.as_deref(),
        file_size_bytes: track.file_size_bytes,
        modified_at_ms: track.modified_at_ms,
        lightweight_fingerprint: &lightweight_fingerprint,
        strong_fingerprint: None,
    };
    local_scan::persist_scanned_file(
        transaction,
        &request.collection_id,
        &request.root_id,
        &values,
        Some(position),
        generation,
        request.requested_at_ms,
        request.requested_at_ms,
    )
    .await
}

pub async fn progress(
    pool: &SqlitePool,
    job_id: &str,
) -> MusicLibraryResult<MusicRefreshJobProgress> {
    let row = sqlx::query_as::<_, RefreshJobRow>(
        "SELECT id, source_collection_id, local_root_id, kind, state, generation,
                discovered_count, processed_count, skipped_count, issue_count,
                truncated_count, absence_determined, status_message, requested_at_ms,
                started_at_ms, finished_at_ms, updated_at_ms
         FROM music_refresh_jobs WHERE id = ?",
    )
    .bind(job_id)
    .fetch_optional(pool)
    .await
    .map_err(|error| MusicLibraryError::database("load Android music refresh", error))?
    .ok_or_else(|| MusicLibraryError::not_found("music refresh job", job_id))?;
    row.try_into()
}

pub async fn cancel(
    pool: &SqlitePool,
    job_id: &str,
    _cancelled_at: i64,
) -> MusicLibraryResult<MusicRefreshJobProgress> {
    progress(pool, job_id).await
}

/// Refuses a request that does not name a document tree this device chose.
pub fn validate_request(request: &MusicLocalRefreshRequest) -> MusicLibraryResult<()> {
    for (field, value) in [
        ("jobId", request.job_id.as_str()),
        ("rootId", request.root_id.as_str()),
        ("collectionId", request.collection_id.as_str()),
        ("folderPath", request.folder_path.as_str()),
    ] {
        if value.trim().is_empty() {
            return Err(MusicLibraryError::validation(field, "is required"));
        }
    }
    if request.requested_at_ms <= 0 {
        return Err(MusicLibraryError::validation(
            "requestedAt",
            "must be a positive Unix epoch millisecond value",
        ));
    }
    if !request.folder_path.starts_with("content://") {
        return Err(MusicLibraryError::validation(
            "folderPath",
            "must be an Android document-tree URI",
        ));
    }
    if !request.available_roots.iter().any(|binding| {
        binding.root_id == request.root_id && binding.folder_path == request.folder_path
    }) {
        return Err(MusicLibraryError::validation(
            "availableRoots",
            "must include the selected Android music folder",
        ));
    }
    Ok(())
}

fn validate_relative_path(path: &str) -> MusicLibraryResult<()> {
    if path.is_empty()
        || path.starts_with('/')
        || path
            .split('/')
            .any(|segment| segment.is_empty() || segment == "." || segment == "..")
    {
        return Err(MusicLibraryError::validation(
            "relativePath",
            "contains an unsafe Android document path",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MusicAvailableRootPath;

    const TREE: &str = "content://documents/tree/music";

    async fn pool_with_source() -> SqlitePool {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        ganbaru_db::test_support::apply_migrated_template(&pool)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO music_local_roots (id, name, created_at_ms, updated_at_ms)
             VALUES ('root-1', 'Phone', 1700000000000, 1700000000000);
             INSERT INTO music_source_collections
                (id, kind, identity_key, name, local_root_id, created_at_ms, updated_at_ms)
             VALUES ('collection-1', 'local-root', 'local-root:root-1', 'Phone', 'root-1',
                     1700000000000, 1700000000000);",
        )
        .execute(&pool)
        .await
        .unwrap();
        pool
    }

    fn request(job_id: &str, requested_at_ms: i64) -> MusicLocalRefreshRequest {
        MusicLocalRefreshRequest {
            job_id: job_id.into(),
            root_id: "root-1".into(),
            collection_id: "collection-1".into(),
            folder_path: TREE.into(),
            available_roots: vec![MusicAvailableRootPath {
                root_id: "root-1".into(),
                folder_path: TREE.into(),
            }],
            requested_at_ms,
        }
    }

    fn scan(names: &[&str], truncated: bool) -> DocumentTreeScan {
        DocumentTreeScan {
            tracks: names
                .iter()
                .map(|name| DocumentTrack {
                    relative_path: (*name).into(),
                    title: (*name).into(),
                    media_kind: "audio".into(),
                    file_size_bytes: Some(10),
                    modified_at_ms: Some(1),
                    ..DocumentTrack::default()
                })
                .collect(),
            truncated,
        }
    }

    async fn missing(pool: &SqlitePool) -> Vec<String> {
        sqlx::query_scalar(
            "SELECT relative_path FROM music_local_locations
             WHERE availability = 'missing' ORDER BY relative_path",
        )
        .fetch_all(pool)
        .await
        .unwrap()
    }

    #[test]
    fn only_a_complete_scan_marks_absent_tracks_missing() {
        crate::test_support::block_on(async {
            let pool = pool_with_source().await;
            let start = 1_700_000_000_000;
            let first = record_scan(
                &pool,
                &request("job-1", start),
                &scan(&["a.mp3", "b.mp3"], false),
            )
            .await
            .unwrap();
            assert_eq!(first.state, MusicRefreshJobState::Completed);
            assert_eq!((first.generation, first.processed_count), (1, 2));

            let partial = record_scan(&pool, &request("job-2", start + 1), &scan(&["a.mp3"], true))
                .await
                .unwrap();
            assert_eq!(partial.state, MusicRefreshJobState::Partial);
            assert!(missing(&pool).await.is_empty());

            record_scan(
                &pool,
                &request("job-3", start + 2),
                &scan(&["a.mp3"], false),
            )
            .await
            .unwrap();
            assert_eq!(missing(&pool).await, ["b.mp3"]);
        });
    }

    #[test]
    fn an_unsafe_document_path_records_nothing() {
        crate::test_support::block_on(async {
            let pool = pool_with_source().await;
            let request = request("job-1", 1_700_000_000_000);
            assert!(
                record_scan(&pool, &request, &scan(&["a.mp3", "../b.mp3"], false))
                    .await
                    .is_err()
            );
            assert!(progress(&pool, "job-1").await.is_err());
        });
    }

    #[test]
    fn only_a_document_tree_that_this_device_chose_is_scanned() {
        assert!(validate_request(&request("job-1", 1)).is_ok());
        let mut folder = request("job-1", 1);
        folder.folder_path = "/sdcard/Music".into();
        assert!(validate_request(&folder).is_err());
        let mut other = request("job-1", 1);
        other.available_roots.clear();
        assert!(validate_request(&other).is_err());
    }
}
