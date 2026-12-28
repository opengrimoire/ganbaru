//! Android Storage Access Framework refresh into the shared canonical music library.

use ganbaru_mobile_media::{MobileMediaExt, MobileMediaTree};
use ganbaru_music_library::{
    MusicLibraryError, MusicLibraryResult, MusicLocalRefreshRequest, MusicRefreshJobProgress,
    document_tree_refresh::{self, DocumentTrack, DocumentTreeScan},
};
use sqlx::SqlitePool;

const MAX_MEDIA_FILES: u32 = 5_000;
const MAX_TREE_DEPTH: u32 = 48;

pub(super) async fn start(
    app: &tauri::AppHandle,
    pool: &SqlitePool,
    request: MusicLocalRefreshRequest,
) -> MusicLibraryResult<MusicRefreshJobProgress> {
    document_tree_refresh::validate_request(&request)?;
    let tree = app
        .mobile_media()
        .scan_media_tree(&request.folder_path, MAX_MEDIA_FILES, MAX_TREE_DEPTH)
        .await
        .map_err(|error| MusicLibraryError::runtime("scan selected Android music folder", error))?;
    document_tree_refresh::record_scan(pool, &request, &scan(tree)).await
}

fn scan(tree: MobileMediaTree) -> DocumentTreeScan {
    DocumentTreeScan {
        truncated: tree.truncated,
        tracks: tree
            .tracks
            .into_iter()
            .map(|track| DocumentTrack {
                relative_path: track.relative_path,
                title: track.title,
                artist: track.artist,
                album: track.album,
                track_number: track.track_number,
                has_sidecar_artwork: track.artwork_uri.is_some(),
                embedded_artwork_candidate: track.embedded_artwork_candidate,
                duration_ms: track.duration_ms,
                file_size_bytes: track.file_size_bytes,
                modified_at_ms: track.modified_at_ms,
                media_kind: track.media_kind,
            })
            .collect(),
    }
}
