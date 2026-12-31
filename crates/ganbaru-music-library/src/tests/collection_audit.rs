//! Audit of a real music collection, which no repository fixture can stand in for.

use crate::artwork::{ArtworkImage, extract_embedded_artwork, read_artwork_file};
use crate::session::{
    models::{SessionQueueEntry, SessionQueueIntent, SourceKind},
    policy::SessionPolicy,
    queue,
};
use crate::{MusicLocalRefreshRequest, local_refresh};
use std::collections::BTreeMap;
use std::path::Path;

/// Copy of a vault database. The audit refreshes the library in it, so never name a live vault.
const DATABASE_VARIABLE: &str = "GANBARU_MUSIC_AUDIT_DATABASE";
/// Folder that the only local root of that database is linked to.
const FOLDER_VARIABLE: &str = "GANBARU_MUSIC_AUDIT_FOLDER";

/// Loads the cover of a queued track from the same places as playback.
fn load_cover(entry: &SessionQueueEntry, path: &str) -> Result<Option<ArtworkImage>, String> {
    match entry.source.artwork_path.as_deref() {
        Some(stored) if Path::new(stored).is_absolute() => {
            read_artwork_file(Path::new(stored)).map(Some)
        }
        Some(managed) => Err(format!("managed cover is not part of the audit: {managed}")),
        None => extract_embedded_artwork(Path::new(path)),
    }
}

fn describe(entry: &SessionQueueEntry) -> String {
    let Some(path) = entry.source.path.as_deref() else {
        return "unbound".to_string();
    };
    if !Path::new(path).is_file() {
        return "missing-file".to_string();
    }
    let source = entry.source.artwork_path.as_deref().unwrap_or("embedded");
    match load_cover(entry, path) {
        Ok(None) => "no-cover".to_string(),
        Ok(Some(cover)) => {
            match ganbaru_image_metadata::parse_display_image_metadata(&cover.bytes) {
                Ok(image) => format!(
                    "cover\t{}x{}\t{}\t{source}",
                    image.width,
                    image.height,
                    cover.bytes.len()
                ),
                Err(error) => format!("unreadable-cover\t{error:?}\t{source}"),
            }
        }
        Err(error) => format!("failed-cover\t{error}\t{source}"),
    }
}

/// Refreshes the library, then prints one tab-separated row for each entry of each playlist queue.
#[tokio::test]
#[ignore = "audits a real collection named by environment variables"]
async fn real_collection_shows_every_cover_in_every_playlist() {
    let database = std::env::var(DATABASE_VARIABLE).expect(DATABASE_VARIABLE);
    let folder = std::env::var(FOLDER_VARIABLE).expect(FOLDER_VARIABLE);
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(sqlx::sqlite::SqliteConnectOptions::new().filename(database))
        .await
        .unwrap();
    let (collection_id, root_id): (String, String) = sqlx::query_as(
        "SELECT id, local_root_id FROM music_source_collections WHERE kind = 'local-root'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let now = jiff::Timestamp::now().as_millisecond();
    let request = MusicLocalRefreshRequest {
        job_id: format!("audit-{now}"),
        root_id: root_id.clone(),
        collection_id,
        folder_path: folder.clone(),
        available_roots: vec![crate::MusicAvailableRootPath {
            root_id: root_id.clone(),
            folder_path: folder.clone(),
        }],
        requested_at_ms: now,
    };
    local_refresh::prepare(&pool, &request).await.unwrap();
    let started = std::time::Instant::now();
    let progress = local_refresh::run_prepared(&pool, request).await.unwrap();
    eprintln!("refresh took {:?}: {progress:?}", started.elapsed());

    let files = queue::DeviceFiles {
        roots: BTreeMap::from([(root_id, folder)]),
        vault_root: None,
    };
    let playlists: Vec<(String, String)> =
        sqlx::query_as("SELECT id, name FROM music_playlists ORDER BY name")
            .fetch_all(&pool)
            .await
            .unwrap();
    let mut failures = 0;
    for (playlist_id, name) in playlists {
        let mut state = SessionPolicy::new("audit".into(), 1);
        let definition = SessionQueueIntent::SavedPlaylist {
            playlist_id,
            explicit_item_id: None,
            avoid_item_id: None,
        };
        let mut connection = pool.acquire().await.unwrap();
        if let Err(error) =
            queue::load_queue(&mut connection, &files, &definition, &mut state, now).await
        {
            println!("{name}\tqueue-error\t{error}");
            continue;
        }
        for entry in state.queue.iter() {
            if entry.source.kind != SourceKind::LocalFile {
                continue;
            }
            let outcome = describe(entry);
            failures += usize::from(!outcome.starts_with("cover") && outcome != "no-cover");
            println!(
                "{name}\t{}\t{:?}\t{outcome}",
                entry.source.path.as_deref().unwrap_or(&entry.source.title),
                entry.backend
            );
        }
    }
    pool.close().await;
    assert_eq!(failures, 0, "some queued tracks cannot load");
}
