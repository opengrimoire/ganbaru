//! Checks and saves the YouTube videos and playlists that the user adds.

use crate::online::{
    self, OnlineMedia, OnlineService, OnlineSnapshot, validate_duration, validate_playlist_name,
    validate_text, validate_time,
};
use sqlx::SqlitePool;
use std::collections::{HashMap, HashSet};

use super::*;

const MAX_YOUTUBE_PLAYLIST_ITEMS: usize = 5_000;
const MAX_YOUTUBE_TITLE_CHARS: usize = 500;
const MAX_YOUTUBE_CHANNEL_CHARS: usize = 300;

pub async fn duplicate_video_count(
    pool: &SqlitePool,
    video_ids: Vec<String>,
) -> MusicLibraryResult<i64> {
    if video_ids.len() > MAX_YOUTUBE_PLAYLIST_ITEMS {
        return Err(MusicLibraryError::validation(
            "videoIds",
            format!("cannot contain more than {MAX_YOUTUBE_PLAYLIST_ITEMS} items"),
        ));
    }
    let unique = video_ids.into_iter().collect::<HashSet<_>>();
    for (index, video_id) in unique.iter().enumerate() {
        validate_video_id(video_id, &format!("videoIds[{index}]"))?;
    }
    online::duplicate_count(pool, OnlineService::YouTube, &unique).await
}

/// Returns whether the library has any YouTube video.
///
/// # Errors
///
/// Returns an error when the library cannot be read.
pub async fn has_videos(pool: &SqlitePool) -> MusicLibraryResult<bool> {
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM music_library_items WHERE youtube_video_id IS NOT NULL)",
    )
    .fetch_one(pool)
    .await
    .map_err(|error| MusicLibraryError::database("look for YouTube videos", error))
}

pub async fn upsert_video(
    pool: &SqlitePool,
    request: MusicYouTubeVideoWrite,
) -> MusicLibraryResult<MusicWriteReceipt> {
    validate_video_write(&request)?;
    online::upsert(
        pool,
        OnlineService::YouTube,
        &video_media(&request),
        request.resolved_at_ms,
    )
    .await
}

/// Saves what playback reports about a video that the library still has, and returns whether the
/// report changed it. A queue can outlive the videos it lists, and playing one must not add it
/// again.
///
/// # Errors
///
/// Returns an error when the report is invalid or the library cannot be written.
pub async fn update_video(
    pool: &SqlitePool,
    request: MusicYouTubeVideoWrite,
) -> MusicLibraryResult<bool> {
    validate_video_write(&request)?;
    online::update(
        pool,
        OnlineService::YouTube,
        &video_media(&request),
        request.resolved_at_ms,
    )
    .await
}

fn video_media(request: &MusicYouTubeVideoWrite) -> OnlineMedia<'_> {
    OnlineMedia {
        media_id: &request.video_id,
        title: &request.title,
        artist: &request.channel,
        duration_ms: request.duration_ms,
        cover_id: None,
        resolution_state: request.resolution_state,
    }
}

pub async fn apply_playlist_snapshot(
    pool: &SqlitePool,
    request: MusicYouTubePlaylistSnapshotWrite,
) -> MusicLibraryResult<MusicYouTubeSnapshotResult> {
    validate_playlist_snapshot(&request)?;
    let metadata = request
        .videos
        .iter()
        .map(|video| (video.video_id.as_str(), video))
        .collect::<HashMap<_, _>>();
    let media = request
        .video_ids
        .iter()
        .map(|video_id| {
            let video = metadata.get(video_id.as_str());
            OnlineMedia {
                media_id: video_id,
                title: video.map_or("", |video| &video.title),
                artist: video.map_or("", |video| &video.channel),
                duration_ms: video.and_then(|video| video.duration_ms),
                cover_id: None,
                resolution_state: if video.is_some() {
                    MusicYouTubeResolutionState::Ready
                } else {
                    MusicYouTubeResolutionState::Resolving
                },
            }
        })
        .collect();
    let outcome = online::apply_snapshot(
        pool,
        OnlineService::YouTube,
        &OnlineSnapshot {
            playlist_id: &request.playlist_id,
            name: &request.name,
            cover_id: None,
            media,
            partial: request.partial,
            resolved_at_ms: request.resolved_at_ms,
        },
    )
    .await?;
    Ok(MusicYouTubeSnapshotResult {
        collection_id: outcome.collection_id,
        canonical_item_count: outcome.canonical_item_count,
        newly_discovered_count: outcome.newly_discovered_count,
        repeated_video_count: outcome.repeated_count,
        generation: outcome.generation,
    })
}

fn validate_video_write(request: &MusicYouTubeVideoWrite) -> MusicLibraryResult<()> {
    validate_video_id(&request.video_id, "videoId")?;
    validate_text(&request.title, "title", MAX_YOUTUBE_TITLE_CHARS)?;
    validate_text(&request.channel, "channel", MAX_YOUTUBE_CHANNEL_CHARS)?;
    validate_time(request.resolved_at_ms, "resolvedAt")?;
    validate_duration(request.duration_ms, "durationMs")
}

fn validate_playlist_snapshot(
    request: &MusicYouTubePlaylistSnapshotWrite,
) -> MusicLibraryResult<()> {
    validate_playlist_id(&request.playlist_id)?;
    validate_playlist_name(&request.name, MAX_YOUTUBE_TITLE_CHARS)?;
    validate_time(request.resolved_at_ms, "timestamp")?;
    if request.video_ids.len() > MAX_YOUTUBE_PLAYLIST_ITEMS {
        return Err(MusicLibraryError::validation(
            "videoIds",
            format!("cannot contain more than {MAX_YOUTUBE_PLAYLIST_ITEMS} items"),
        ));
    }
    for (index, video_id) in request.video_ids.iter().enumerate() {
        validate_video_id(video_id, &format!("videoIds[{index}]"))?;
    }
    if request.videos.len() > request.video_ids.len() {
        return Err(MusicLibraryError::validation(
            "videos",
            "cannot contain more entries than videoIds",
        ));
    }
    let video_ids = request.video_ids.iter().collect::<HashSet<_>>();
    let mut metadata_ids = HashSet::new();
    for (index, video) in request.videos.iter().enumerate() {
        validate_video_id(&video.video_id, &format!("videos[{index}].videoId"))?;
        validate_text(
            &video.title,
            &format!("videos[{index}].title"),
            MAX_YOUTUBE_TITLE_CHARS,
        )?;
        validate_text(
            &video.channel,
            &format!("videos[{index}].channel"),
            MAX_YOUTUBE_CHANNEL_CHARS,
        )?;
        validate_duration(video.duration_ms, &format!("videos[{index}].durationMs"))?;
        if !video_ids.contains(&video.video_id) || !metadata_ids.insert(video.video_id.as_str()) {
            return Err(MusicLibraryError::validation(
                "videos",
                "must contain unique metadata for videos in videoIds",
            ));
        }
    }
    Ok(())
}

fn validate_playlist_id(playlist_id: &str) -> MusicLibraryResult<()> {
    if playlist_id.len() < 6
        || playlist_id.len() > 100
        || !playlist_id
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
    {
        return Err(MusicLibraryError::validation(
            "playlistId",
            "is not a supported YouTube playlist id",
        ));
    }
    Ok(())
}

fn validate_video_id(video_id: &str, field: &str) -> MusicLibraryResult<()> {
    if video_id.len() != 11
        || !video_id
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
    {
        return Err(MusicLibraryError::validation(
            field,
            "is not a supported YouTube video id",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::{collection_id, youtube_item_id, youtube_playlist_identity_key};

    async fn pool() -> SqlitePool {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::raw_sql("PRAGMA foreign_keys=ON")
            .execute(&pool)
            .await
            .unwrap();
        ganbaru_db::test_support::apply_migrated_template(&pool)
            .await
            .unwrap();
        pool
    }

    fn snapshot(video_ids: Vec<&str>) -> MusicYouTubePlaylistSnapshotWrite {
        MusicYouTubePlaylistSnapshotWrite {
            playlist_id: "PLabcdef12345".to_string(),
            name: "Focus soundtrack".to_string(),
            video_ids: video_ids.into_iter().map(str::to_string).collect(),
            videos: Vec::new(),
            partial: false,
            resolved_at_ms: 1_700_000_000_000,
        }
    }

    #[test]
    fn duplicate_video_count_deduplicates_preview_ids() {
        crate::test_support::block_on(async {
            let pool = pool().await;
            upsert_video(
                &pool,
                MusicYouTubeVideoWrite {
                    video_id: "abcDEF_1234".to_string(),
                    title: "Known video".to_string(),
                    channel: String::new(),
                    duration_ms: None,
                    resolution_state: MusicYouTubeResolutionState::Ready,
                    resolved_at_ms: 1_700_000_000_000,
                },
            )
            .await
            .unwrap();
            assert_eq!(
                duplicate_video_count(
                    &pool,
                    vec![
                        "abcDEF_1234".to_string(),
                        "abcDEF_1234".to_string(),
                        "xyzABC_5678".to_string(),
                    ],
                )
                .await
                .unwrap(),
                1
            );
        });
    }

    #[test]
    fn direct_video_states_preserve_metadata_and_review_state() {
        crate::test_support::block_on(async {
            let pool = pool().await;
            let first = upsert_video(
                &pool,
                MusicYouTubeVideoWrite {
                    video_id: "abcDEF_1234".to_string(),
                    title: "Opening theme".to_string(),
                    channel: "Official channel".to_string(),
                    duration_ms: Some(95_000),
                    resolution_state: MusicYouTubeResolutionState::Ready,
                    resolved_at_ms: 1_700_000_000_000,
                },
            )
            .await
            .unwrap();
            sqlx::query("UPDATE music_library_items SET review_state = 'reviewed' WHERE id = ?")
                .bind(&first.id)
                .execute(&pool)
                .await
                .unwrap();
            upsert_video(
                &pool,
                MusicYouTubeVideoWrite {
                    video_id: "abcDEF_1234".to_string(),
                    title: String::new(),
                    channel: String::new(),
                    duration_ms: None,
                    resolution_state: MusicYouTubeResolutionState::Unavailable,
                    resolved_at_ms: 1_700_000_100_000,
                },
            )
            .await
            .unwrap();
            let stored: (String, String, i64, String, String) = sqlx::query_as(
                "SELECT original_title, original_artist, duration_ms, review_state,
                        youtube_resolution_state FROM music_library_items WHERE id = ?",
            )
            .bind(first.id)
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(stored.0, "Opening theme");
            assert_eq!(stored.1, "Official channel");
            assert_eq!(stored.2, 95_000);
            assert_eq!(stored.3, "reviewed");
            assert_eq!(stored.4, "unavailable");
        });
    }

    #[test]
    fn a_playback_report_changes_a_known_video_and_never_adds_one() {
        crate::test_support::block_on(async {
            let pool = pool().await;
            let report = |resolution_state| MusicYouTubeVideoWrite {
                video_id: "abcDEF_1234".into(),
                title: String::new(),
                channel: String::new(),
                duration_ms: None,
                resolution_state,
                resolved_at_ms: 1_700_000_100_000,
            };
            let unavailable = MusicYouTubeResolutionState::Unavailable;
            assert!(!update_video(&pool, report(unavailable)).await.unwrap());
            assert!(!has_videos(&pool).await.unwrap());

            let known = MusicYouTubeVideoWrite {
                title: "Opening theme".into(),
                duration_ms: Some(95_000),
                ..report(MusicYouTubeResolutionState::Ready)
            };
            upsert_video(&pool, known).await.unwrap();
            assert!(update_video(&pool, report(unavailable)).await.unwrap());
            assert!(!update_video(&pool, report(unavailable)).await.unwrap());
            let later = MusicYouTubeVideoWrite {
                resolved_at_ms: 1_700_000_200_000,
                ..report(unavailable)
            };
            assert!(!update_video(&pool, later).await.unwrap());
            let stored: (String, i64, String) = sqlx::query_as(
                "SELECT original_title, duration_ms, youtube_resolution_state
                 FROM music_library_items",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(
                stored,
                ("Opening theme".into(), 95_000, "unavailable".into())
            );
        });
    }

    #[test]
    fn playlist_snapshots_deduplicate_reorder_and_mark_removed_videos() {
        crate::test_support::block_on(async {
            let pool = pool().await;
            let first = apply_playlist_snapshot(
                &pool,
                snapshot(vec!["abcDEF_1234", "xyzXYZ_5678", "abcDEF_1234"]),
            )
            .await
            .unwrap();
            assert_eq!(first.canonical_item_count, 2);
            assert_eq!(first.newly_discovered_count, 2);
            assert_eq!(first.repeated_video_count, 1);
            let mut reordered = snapshot(vec!["xyzXYZ_5678", "abcDEF_1234"]);
            reordered.resolved_at_ms += 1;
            let second = apply_playlist_snapshot(&pool, reordered).await.unwrap();
            assert_eq!(second.newly_discovered_count, 0);
            assert_eq!(second.collection_id, first.collection_id);
            assert_eq!(
                first.collection_id,
                collection_id(&youtube_playlist_identity_key("PLabcdef12345"))
            );
            let order: Vec<String> = sqlx::query_scalar(
                "SELECT item.youtube_video_id
                 FROM music_source_collection_items AS source_item
                 JOIN music_library_items AS item ON item.id = source_item.item_id
                 WHERE source_item.collection_id = ?
                   AND source_item.missing_from_latest_snapshot = 0
                 ORDER BY source_item.source_position",
            )
            .bind(&first.collection_id)
            .fetch_all(&pool)
            .await
            .unwrap();
            assert_eq!(order, vec!["xyzXYZ_5678", "abcDEF_1234"]);

            let mut removed = snapshot(vec!["abcDEF_1234"]);
            removed.resolved_at_ms += 2;
            apply_playlist_snapshot(&pool, removed).await.unwrap();
            let removed_from_snapshot: i64 = sqlx::query_scalar(
                "SELECT missing_from_latest_snapshot
                 FROM music_source_collection_items AS source_item
                 JOIN music_library_items AS item ON item.id = source_item.item_id
                 WHERE source_item.collection_id = ?
                   AND item.youtube_video_id = 'xyzXYZ_5678'",
            )
            .bind(&first.collection_id)
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(removed_from_snapshot, 1);
        });
    }

    #[test]
    fn playlist_snapshot_saves_resolved_metadata_as_playable() {
        crate::test_support::block_on(async {
            let pool = pool().await;
            let mut request = snapshot(vec!["01L4CFQdrWA", "O4iot2Jy_D0"]);
            request.videos.push(MusicYouTubePlaylistVideoWrite {
                video_id: "01L4CFQdrWA".to_string(),
                title: "Endless Embrace".to_string(),
                channel: "MYTH & ROID - Topic".to_string(),
                duration_ms: Some(240_000),
            });
            apply_playlist_snapshot(&pool, request).await.unwrap();

            let resolved: (String, String, String, String) = sqlx::query_as(
                "SELECT original_title, original_artist, availability, youtube_resolution_state
                 FROM music_library_items WHERE youtube_video_id = '01L4CFQdrWA'",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(resolved.0, "Endless Embrace");
            assert_eq!(resolved.1, "MYTH & ROID - Topic");
            assert_eq!(resolved.2, "available");
            assert_eq!(resolved.3, "ready");

            let unresolved: (String, String) = sqlx::query_as(
                "SELECT availability, youtube_resolution_state
                 FROM music_library_items WHERE youtube_video_id = 'O4iot2Jy_D0'",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(unresolved.0, "unknown");
            assert_eq!(unresolved.1, "resolving");
        });
    }

    async fn positions(pool: &SqlitePool) -> Vec<(String, i64, bool)> {
        sqlx::query_as(
            "SELECT item.youtube_video_id, source_item.source_position,
                    source_item.missing_from_latest_snapshot
             FROM music_source_collection_items AS source_item
             JOIN music_library_items AS item ON item.id = source_item.item_id
             ORDER BY source_item.source_position, item.youtube_video_id",
        )
        .fetch_all(pool)
        .await
        .unwrap()
    }

    #[test]
    fn a_partial_snapshot_keeps_unlisted_videos_after_the_listed_ones() {
        crate::test_support::block_on(async {
            let pool = pool().await;
            apply_playlist_snapshot(
                &pool,
                snapshot(vec![
                    "gone_567890",
                    "first_67890",
                    "other_67890",
                    "third_67890",
                ]),
            )
            .await
            .unwrap();
            apply_playlist_snapshot(
                &pool,
                snapshot(vec!["first_67890", "other_67890", "third_67890"]),
            )
            .await
            .unwrap();
            let gone = ("gone_567890".to_string(), 0, true);
            assert!(positions(&pool).await.contains(&gone));

            let mut partial = snapshot(vec!["third_67890", "fresh_67890"]);
            partial.partial = true;
            apply_playlist_snapshot(&pool, partial.clone())
                .await
                .unwrap();
            let expected = vec![
                gone,
                ("third_67890".to_string(), 0, false),
                ("fresh_67890".to_string(), 1, false),
                ("first_67890".to_string(), 2, false),
                ("other_67890".to_string(), 3, false),
            ];
            assert_eq!(positions(&pool).await, expected);

            sqlx::raw_sql(
                "CREATE TEMP TABLE moved (item_id TEXT);
                 CREATE TEMP TRIGGER watch_moves AFTER UPDATE ON music_source_collection_items
                 WHEN old.source_position IS NOT new.source_position
                 BEGIN INSERT INTO moved VALUES (new.item_id); END;",
            )
            .execute(&pool)
            .await
            .unwrap();
            apply_playlist_snapshot(&pool, partial).await.unwrap();
            assert_eq!(positions(&pool).await, expected);
            let moved: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM moved")
                .fetch_one(&pool)
                .await
                .unwrap();
            assert_eq!(moved, 0);

            apply_playlist_snapshot(&pool, snapshot(vec!["third_67890"]))
                .await
                .unwrap();
            assert_eq!(
                positions(&pool)
                    .await
                    .into_iter()
                    .filter(|(_, _, missing)| !missing)
                    .collect::<Vec<_>>(),
                [("third_67890".to_string(), 0, false)]
            );
        });
    }

    #[test]
    fn playlist_durations_are_saved_and_kept_when_not_listed() {
        crate::test_support::block_on(async {
            let pool = pool().await;
            let listed = |duration_ms| {
                let mut request = snapshot(vec!["abcDEF_1234"]);
                request.videos.push(MusicYouTubePlaylistVideoWrite {
                    video_id: "abcDEF_1234".to_string(),
                    title: "Song".to_string(),
                    channel: String::new(),
                    duration_ms,
                });
                request
            };
            for duration_ms in [Some(61_000), None] {
                apply_playlist_snapshot(&pool, listed(duration_ms))
                    .await
                    .unwrap();
                let stored: Option<i64> =
                    sqlx::query_scalar("SELECT duration_ms FROM music_library_items")
                        .fetch_one(&pool)
                        .await
                        .unwrap();
                assert_eq!(stored, Some(61_000));
            }
            assert!(
                apply_playlist_snapshot(&pool, listed(Some(-1)))
                    .await
                    .is_err()
            );
        });
    }

    #[test]
    fn playlist_refresh_keeps_terminal_states_and_resolved_metadata_flags() {
        crate::test_support::block_on(async {
            let pool = pool().await;
            let video = |video_id: &str, title: &str, state| MusicYouTubeVideoWrite {
                video_id: video_id.to_string(),
                title: title.to_string(),
                channel: String::new(),
                duration_ms: None,
                resolution_state: state,
                resolved_at_ms: 1_700_000_000_000,
            };
            upsert_video(
                &pool,
                video("abcDEF_1234", "", MusicYouTubeResolutionState::Unavailable),
            )
            .await
            .unwrap();
            upsert_video(
                &pool,
                video("xyzXYZ_5678", "Known", MusicYouTubeResolutionState::Ready),
            )
            .await
            .unwrap();
            apply_playlist_snapshot(&pool, snapshot(vec!["abcDEF_1234", "xyzXYZ_5678"]))
                .await
                .unwrap();
            let stored = |video_id: &'static str| {
                let pool = pool.clone();
                async move {
                    sqlx::query_as::<_, (String, bool)>(
                        "SELECT youtube_resolution_state, metadata_resolved
                         FROM music_library_items WHERE youtube_video_id = ?",
                    )
                    .bind(video_id)
                    .fetch_one(&pool)
                    .await
                    .unwrap()
                }
            };
            assert_eq!(
                stored("abcDEF_1234").await,
                ("unavailable".to_string(), false)
            );
            assert_eq!(stored("xyzXYZ_5678").await, ("ready".to_string(), true));

            // Playback asks to resolve again; only an explicit request leaves a terminal state.
            upsert_video(
                &pool,
                video("abcDEF_1234", "", MusicYouTubeResolutionState::Resolving),
            )
            .await
            .unwrap();
            assert_eq!(
                stored("abcDEF_1234").await,
                ("resolving".to_string(), false)
            );
            upsert_video(
                &pool,
                video("xyzXYZ_5678", "", MusicYouTubeResolutionState::Resolving),
            )
            .await
            .unwrap();
            assert_eq!(stored("xyzXYZ_5678").await, ("ready".to_string(), true));
        });
    }

    #[test]
    fn youtube_ids_and_failure_states_are_strictly_validated() {
        assert!(validate_video_id("short", "videoId").is_err());
        assert!(validate_playlist_snapshot(&snapshot(vec![])).is_ok());
        let mut invalid = snapshot(vec!["not valid!!"]);
        assert!(validate_playlist_snapshot(&invalid).is_err());
        invalid.video_ids.clear();
        invalid.playlist_id = "bad list".to_string();
        assert!(validate_playlist_snapshot(&invalid).is_err());
    }

    #[test]
    fn confirmed_empty_playlist_snapshot_is_persisted_without_placeholder_items() {
        crate::test_support::block_on(async {
            let pool = pool().await;
            let result = apply_playlist_snapshot(&pool, snapshot(vec![]))
                .await
                .unwrap();
            assert_eq!(result.canonical_item_count, 0);
            let item_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM music_library_items")
                .fetch_one(&pool)
                .await
                .unwrap();
            assert_eq!(item_count, 0);
        });
    }

    #[test]
    fn a_playlist_and_video_added_again_after_published_deletions_take_successor_keys() {
        use ganbaru_sync::manifest::vault::music::{COLLECTIONS, ITEMS};
        crate::test_support::block_on(async {
            let pool = pool().await;
            let first = apply_playlist_snapshot(&pool, snapshot(vec!["abcDEF_1234"]))
                .await
                .unwrap();
            let item = youtube_item_id("abcDEF_1234");
            for (table, key) in [(&COLLECTIONS, &first.collection_id), (&ITEMS, &item)] {
                sqlx::query(
                    "INSERT OR IGNORE INTO sync_spaces (space_id, vault_id, created_at_ms)
                     VALUES (zeroblob(16), 'vault', 0)",
                )
                .execute(&pool)
                .await
                .unwrap();
                sqlx::query(
                    "INSERT INTO sync_rows (table_id, row_key, space_id, state)
         VALUES (?, ?, (SELECT space_id FROM sync_spaces WHERE kind = 'personal'), 'live')",
                )
                .bind(i64::from(table.id.0))
                .bind(key)
                .execute(&pool)
                .await
                .unwrap();
            }
            sqlx::raw_sql(
                "DELETE FROM music_source_collections;
                 DELETE FROM music_library_items;",
            )
            .execute(&pool)
            .await
            .unwrap();

            let mut again = snapshot(vec!["abcDEF_1234"]);
            again.resolved_at_ms += 1;
            let second = apply_playlist_snapshot(&pool, again).await.unwrap();
            assert_eq!(second.collection_id, format!("{}-2", first.collection_id));
            let items: Vec<String> = sqlx::query_scalar("SELECT id FROM music_library_items")
                .fetch_all(&pool)
                .await
                .unwrap();
            assert_eq!(items, [format!("{item}-2")]);
        });
    }
}
