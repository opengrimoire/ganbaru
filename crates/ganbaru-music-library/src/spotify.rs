//! Checks and saves the Spotify songs and playlists that the user adds.

use crate::online::{
    self, OnlineMedia, OnlineService, OnlineSnapshot, validate_duration, validate_playlist_name,
    validate_text, validate_time,
};
use ganbaru_sync::domains::music::{is_spotify_id, is_spotify_image_id};
use sqlx::SqlitePool;
use std::{borrow::Cow, collections::HashSet};

use super::*;

const MAX_SPOTIFY_PLAYLIST_ITEMS: usize = 5_000;
const MAX_SPOTIFY_TITLE_CHARS: usize = 500;
const MAX_SPOTIFY_ARTIST_CHARS: usize = 300;
/// How the ids of all album covers start, before four digits that name the size and the format.
const ALBUM_COVER_KIND: &str = "ab67616d0000";
/// The digits of the 300 pixel JPEG.
const MEDIUM_COVER_SIZE: &str = "1e02";

/// Names the medium JPEG of an album cover, whichever size and format `image_id` names.
///
/// Spotify's page also shows small WebP covers, which the app does not load. The ids of other
/// pictures, such as the ones of playlists, stay as they are.
pub fn medium_cover_id(image_id: &str) -> Cow<'_, str> {
    match image_id
        .strip_prefix(ALBUM_COVER_KIND)
        .and_then(|rest| rest.get(MEDIUM_COVER_SIZE.len()..))
    {
        Some(cover) if is_spotify_image_id(image_id) => {
            Cow::Owned(format!("{ALBUM_COVER_KIND}{MEDIUM_COVER_SIZE}{cover}"))
        }
        _ => Cow::Borrowed(image_id),
    }
}

/// Counts the songs among `track_ids` that the library already has.
///
/// # Errors
///
/// Returns an error when an id is invalid or the library cannot be read.
pub async fn duplicate_track_count(
    pool: &SqlitePool,
    track_ids: Vec<String>,
) -> MusicLibraryResult<i64> {
    validate_count(track_ids.len(), "trackIds")?;
    let unique = track_ids.into_iter().collect::<HashSet<_>>();
    for (index, track_id) in unique.iter().enumerate() {
        validate_id(track_id, &format!("trackIds[{index}]"))?;
    }
    online::duplicate_count(pool, OnlineService::Spotify, &unique).await
}

/// Returns whether the library has any Spotify song.
///
/// # Errors
///
/// Returns an error when the library cannot be read.
pub async fn has_tracks(pool: &SqlitePool) -> MusicLibraryResult<bool> {
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM music_library_items WHERE source_kind = 'spotify-track')",
    )
    .fetch_one(pool)
    .await
    .map_err(|error| MusicLibraryError::database("look for Spotify songs", error))
}

/// Saves one song, adding it when the library does not have it.
///
/// # Errors
///
/// Returns an error when the request is invalid or the library cannot be written.
pub async fn upsert_track(
    pool: &SqlitePool,
    request: MusicSpotifyTrackWrite,
) -> MusicLibraryResult<MusicWriteReceipt> {
    validate_track_write(&request)?;
    online::upsert(
        pool,
        OnlineService::Spotify,
        &track_media(&request),
        request.resolved_at_ms,
    )
    .await
}

/// Saves what playback reports about a song that the library still has, and returns whether the
/// report changed it. A queue can outlive the songs it lists, and playing one must not add it
/// again.
///
/// # Errors
///
/// Returns an error when the report is invalid or the library cannot be written.
pub async fn update_track(
    pool: &SqlitePool,
    request: MusicSpotifyTrackWrite,
) -> MusicLibraryResult<bool> {
    validate_track_write(&request)?;
    online::update(
        pool,
        OnlineService::Spotify,
        &track_media(&request),
        request.resolved_at_ms,
    )
    .await
}

/// Saves a playlist with the songs read from its page.
///
/// # Errors
///
/// Returns an error when the snapshot is invalid, the user stopped following the playlist, or the
/// library cannot be written.
pub async fn apply_playlist_snapshot(
    pool: &SqlitePool,
    request: MusicSpotifyPlaylistSnapshotWrite,
) -> MusicLibraryResult<MusicSpotifySnapshotResult> {
    validate_playlist_snapshot(&request)?;
    let media = request
        .tracks
        .iter()
        .map(|track| OnlineMedia {
            media_id: &track.track_id,
            title: &track.title,
            artist: &track.artist,
            duration_ms: track.duration_ms,
            cover_id: track.image_id.as_deref().map(medium_cover_id),
            resolution_state: MusicYouTubeResolutionState::Ready,
        })
        .collect();
    let outcome = online::apply_snapshot(
        pool,
        OnlineService::Spotify,
        &OnlineSnapshot {
            playlist_id: &request.playlist_id,
            name: &request.name,
            cover_id: request.image_id.as_deref().map(medium_cover_id),
            media,
            partial: request.partial,
            resolved_at_ms: request.resolved_at_ms,
        },
    )
    .await?;
    Ok(MusicSpotifySnapshotResult {
        collection_id: outcome.collection_id,
        canonical_item_count: outcome.canonical_item_count,
        newly_discovered_count: outcome.newly_discovered_count,
        repeated_track_count: outcome.repeated_count,
        generation: outcome.generation,
    })
}

fn track_media(request: &MusicSpotifyTrackWrite) -> OnlineMedia<'_> {
    OnlineMedia {
        media_id: &request.track_id,
        title: &request.title,
        artist: &request.artist,
        duration_ms: request.duration_ms,
        cover_id: request.image_id.as_deref().map(medium_cover_id),
        resolution_state: request.resolution_state,
    }
}

fn validate_track_write(request: &MusicSpotifyTrackWrite) -> MusicLibraryResult<()> {
    validate_id(&request.track_id, "trackId")?;
    validate_text(&request.title, "title", MAX_SPOTIFY_TITLE_CHARS)?;
    validate_text(&request.artist, "artist", MAX_SPOTIFY_ARTIST_CHARS)?;
    validate_image_id(request.image_id.as_deref(), "imageId")?;
    validate_time(request.resolved_at_ms, "resolvedAt")?;
    validate_duration(request.duration_ms, "durationMs")
}

fn validate_playlist_snapshot(
    request: &MusicSpotifyPlaylistSnapshotWrite,
) -> MusicLibraryResult<()> {
    validate_id(&request.playlist_id, "playlistId")?;
    validate_playlist_name(&request.name, MAX_SPOTIFY_TITLE_CHARS)?;
    validate_image_id(request.image_id.as_deref(), "imageId")?;
    validate_time(request.resolved_at_ms, "timestamp")?;
    validate_count(request.tracks.len(), "tracks")?;
    for (index, track) in request.tracks.iter().enumerate() {
        let field = |name: &str| format!("tracks[{index}].{name}");
        validate_id(&track.track_id, &field("trackId"))?;
        validate_text(&track.title, &field("title"), MAX_SPOTIFY_TITLE_CHARS)?;
        validate_text(&track.artist, &field("artist"), MAX_SPOTIFY_ARTIST_CHARS)?;
        validate_image_id(track.image_id.as_deref(), &field("imageId"))?;
        validate_duration(track.duration_ms, &field("durationMs"))?;
    }
    Ok(())
}

fn validate_count(count: usize, field: &str) -> MusicLibraryResult<()> {
    if count > MAX_SPOTIFY_PLAYLIST_ITEMS {
        return Err(MusicLibraryError::validation(
            field,
            format!("cannot contain more than {MAX_SPOTIFY_PLAYLIST_ITEMS} items"),
        ));
    }
    Ok(())
}

fn validate_id(id: &str, field: &str) -> MusicLibraryResult<()> {
    if !is_spotify_id(id) {
        return Err(MusicLibraryError::validation(field, "is not a Spotify id"));
    }
    Ok(())
}

fn validate_image_id(image_id: Option<&str>, field: &str) -> MusicLibraryResult<()> {
    if image_id.is_some_and(|image_id| !is_spotify_image_id(image_id)) {
        return Err(MusicLibraryError::validation(
            field,
            "is not a Spotify image id",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::pool;

    const SONG_A: &str = "4uLU6hMCjMI75M1A2tKUQC";
    const SONG_B: &str = "7ouMYWpwJ422jRcDASZB7P";
    const SONG_C: &str = "0VjIjW4GlUZAMYd2vXMi3b";
    const COVER_A: &str = "ab67616d00001e0215ebbedaacef61af244262a8";
    const COVER_B: &str = "ab67616d00001e02ffffffffffffffffffffffff";
    const PLAYLIST: &str = "5kQz7WmVb2TnRx9LpGc3Yd";

    fn song(track_id: &str, title: &str) -> MusicSpotifyTrackWrite {
        MusicSpotifyTrackWrite {
            track_id: track_id.to_string(),
            title: title.to_string(),
            artist: "Artist".to_string(),
            image_id: Some(COVER_A.to_string()),
            duration_ms: Some(213_000),
            resolution_state: MusicYouTubeResolutionState::Ready,
            resolved_at_ms: 1_700_000_000_000,
        }
    }

    fn snapshot(
        track_ids: &[&str],
        partial: bool,
        at_ms: i64,
    ) -> MusicSpotifyPlaylistSnapshotWrite {
        MusicSpotifyPlaylistSnapshotWrite {
            playlist_id: PLAYLIST.to_string(),
            name: "Focus".to_string(),
            image_id: None,
            tracks: track_ids
                .iter()
                .map(|track_id| MusicSpotifyPlaylistTrackWrite {
                    track_id: track_id.to_string(),
                    title: format!("Song {track_id}"),
                    artist: "Artist".to_string(),
                    image_id: None,
                    duration_ms: Some(1_000),
                })
                .collect(),
            partial,
            resolved_at_ms: at_ms,
        }
    }

    async fn item(pool: &SqlitePool, id: &str) -> MusicLibraryItem {
        queries::inspector_detail(pool, id).await.unwrap().item
    }

    /// Song id, position, and whether the latest complete read missed it.
    async fn listing(pool: &SqlitePool) -> Vec<(String, i64, bool)> {
        sqlx::query_as(
            "SELECT substr(item.identity_key, 15), source_item.source_position,
                    source_item.missing_from_latest_snapshot
             FROM music_source_collection_items AS source_item
             JOIN music_library_items AS item ON item.id = source_item.item_id
             ORDER BY source_item.source_position, item.identity_key",
        )
        .fetch_all(pool)
        .await
        .unwrap()
    }

    #[test]
    fn a_song_keeps_its_cover_and_names_when_a_later_report_has_none() {
        crate::test_support::block_on(async {
            let pool = pool().await;
            let added = upsert_track(&pool, song(SONG_A, "First")).await.unwrap();
            assert_eq!(added.id, format!("music-spotify-{SONG_A}"));

            let bare = MusicSpotifyTrackWrite {
                title: String::new(),
                artist: String::new(),
                image_id: None,
                duration_ms: None,
                ..song(SONG_A, "")
            };
            let unchanged = upsert_track(&pool, bare).await.unwrap();
            assert_eq!(unchanged.version, added.version);

            let stored = item(&pool, &added.id).await;
            assert_eq!(stored.source_kind, MusicLibrarySourceKind::SpotifyTrack);
            assert_eq!(stored.media_kind, MusicMediaKind::Audio);
            assert_eq!(stored.spotify_track_id.as_deref(), Some(SONG_A));
            assert_eq!(stored.spotify_image_id.as_deref(), Some(COVER_A));
            assert_eq!(stored.youtube_video_id, None);
            assert_eq!(stored.original_title, "First");
            assert_eq!(stored.duration_ms, Some(213_000));

            let recovered = MusicSpotifyTrackWrite {
                image_id: Some(COVER_B.to_string()),
                ..song(SONG_A, "First")
            };
            assert!(update_track(&pool, recovered.clone()).await.unwrap());
            assert!(!update_track(&pool, recovered).await.unwrap());
            assert_eq!(
                item(&pool, &added.id).await.spotify_image_id.as_deref(),
                Some(COVER_B)
            );
        });
    }

    #[test]
    fn a_song_keeps_its_medium_cover_whichever_size_playback_reports() {
        crate::test_support::block_on(async {
            let pool = pool().await;
            let added = upsert_track(&pool, song(SONG_A, "First")).await.unwrap();
            for size in ["4851", "b273", "11eb"] {
                let played = MusicSpotifyTrackWrite {
                    image_id: Some(COVER_A.replace("1e02", size)),
                    ..song(SONG_A, "First")
                };
                assert!(!update_track(&pool, played).await.unwrap());
            }
            assert_eq!(
                item(&pool, &added.id).await.spotify_image_id.as_deref(),
                Some(COVER_A)
            );
        });
    }

    #[test]
    fn only_album_covers_have_a_medium_id() {
        let playlist = "ab67706c0000da84ffffffffffffffffffffffff";
        assert_eq!(medium_cover_id(playlist), playlist);
        assert_eq!(medium_cover_id("ab67616d0000"), "ab67616d0000");
        assert_eq!(medium_cover_id(COVER_A), COVER_A);
    }

    #[test]
    fn a_song_added_without_names_shows_its_id_until_they_are_known() {
        crate::test_support::block_on(async {
            let pool = pool().await;
            let added = upsert_track(
                &pool,
                MusicSpotifyTrackWrite {
                    artist: String::new(),
                    image_id: None,
                    duration_ms: None,
                    resolution_state: MusicYouTubeResolutionState::Resolving,
                    ..song(SONG_A, "")
                },
            )
            .await
            .unwrap();
            assert_eq!(item(&pool, &added.id).await.original_title, SONG_A);
            assert!(update_track(&pool, song(SONG_A, "Named")).await.unwrap());
            let resolved: (String, bool) = sqlx::query_as(
                "SELECT original_title, metadata_resolved FROM music_library_items WHERE id = ?",
            )
            .bind(&added.id)
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(resolved, ("Named".to_string(), true));
        });
    }

    #[test]
    fn a_report_about_a_removed_song_does_not_add_it() {
        crate::test_support::block_on(async {
            let pool = pool().await;
            assert!(!update_track(&pool, song(SONG_A, "Gone")).await.unwrap());
            assert!(!has_tracks(&pool).await.unwrap());
        });
    }

    #[test]
    fn a_playlist_keeps_its_order_and_counts_repeated_songs() {
        crate::test_support::block_on(async {
            let pool = pool().await;
            upsert_track(&pool, song(SONG_B, "Known")).await.unwrap();
            let result = apply_playlist_snapshot(
                &pool,
                snapshot(&[SONG_A, SONG_B, SONG_A], false, 1_700_000_000_000),
            )
            .await
            .unwrap();
            assert_eq!(result.canonical_item_count, 2);
            assert_eq!(result.newly_discovered_count, 1);
            assert_eq!(result.repeated_track_count, 1);
            assert_eq!(
                listing(&pool).await,
                [
                    (SONG_A.to_string(), 0, false),
                    (SONG_B.to_string(), 1, false)
                ]
            );
            let source = queries::source_summaries(&pool, 1_700_000_100_000, 0, 10)
                .await
                .unwrap()
                .remove(0);
            assert_eq!(source.kind, MusicCollectionKind::SpotifyPlaylist);
            assert_eq!(source.spotify_playlist_id.as_deref(), Some(PLAYLIST));
            assert_eq!(source.youtube_playlist_id, None);
            assert_eq!(
                item(&pool, &format!("music-spotify-{SONG_B}"))
                    .await
                    .spotify_image_id
                    .as_deref(),
                Some(COVER_A)
            );
        });
    }

    #[test]
    fn a_playlist_keeps_its_cover_and_names_the_picture_of_its_first_song() {
        crate::test_support::block_on(async {
            let pool = pool().await;
            let at = 1_700_000_000_000;
            let playlist = |image_id: Option<&str>, at_ms| {
                let mut request = snapshot(&[SONG_B, SONG_A, SONG_C], false, at_ms);
                request.image_id = image_id.map(str::to_string);
                request.tracks[1].image_id = Some(COVER_B.to_string());
                request.tracks[2].image_id = Some(COVER_A.to_string());
                request
            };
            let pictures = async || {
                let collection = queries::source_collections(&pool, 0, 10)
                    .await
                    .unwrap()
                    .remove(0);
                (
                    collection.spotify_image_id,
                    collection.first_item_picture_id,
                    collection.version,
                )
            };
            let first = Some(COVER_B.to_string());

            apply_playlist_snapshot(&pool, playlist(None, at))
                .await
                .unwrap();
            let (cover, picture, version) = pictures().await;
            assert_eq!((cover, &picture), (None, &first));

            apply_playlist_snapshot(&pool, playlist(Some(COVER_A), at + 1))
                .await
                .unwrap();
            let known = pictures().await;
            assert_eq!(known.0.as_deref(), Some(COVER_A));
            assert!(known.2 > version);

            apply_playlist_snapshot(&pool, playlist(None, at + 2))
                .await
                .unwrap();
            assert_eq!(pictures().await.0.as_deref(), Some(COVER_A));

            let refused = playlist(Some("https://i.scdn.co/image/x"), at + 3);
            assert!(apply_playlist_snapshot(&pool, refused).await.is_err());
        });
    }

    #[test]
    fn only_a_complete_read_marks_songs_as_gone() {
        crate::test_support::block_on(async {
            let pool = pool().await;
            let at = 1_700_000_000_000;
            apply_playlist_snapshot(&pool, snapshot(&[SONG_A, SONG_B, SONG_C], false, at))
                .await
                .unwrap();
            apply_playlist_snapshot(&pool, snapshot(&[SONG_C], true, at + 1))
                .await
                .unwrap();
            assert_eq!(
                listing(&pool).await,
                [
                    (SONG_C.to_string(), 0, false),
                    (SONG_A.to_string(), 1, false),
                    (SONG_B.to_string(), 2, false),
                ]
            );
            apply_playlist_snapshot(&pool, snapshot(&[SONG_C, SONG_A], false, at + 2))
                .await
                .unwrap();
            let gone = listing(&pool)
                .await
                .into_iter()
                .filter_map(|(track_id, _, missing)| missing.then_some(track_id))
                .collect::<Vec<_>>();
            assert_eq!(gone, [SONG_B]);
        });
    }

    #[test]
    fn an_unavailable_song_is_an_online_issue_and_not_a_local_one() {
        crate::test_support::block_on(async {
            let pool = pool().await;
            upsert_track(
                &pool,
                MusicSpotifyTrackWrite {
                    resolution_state: MusicYouTubeResolutionState::Unavailable,
                    ..song(SONG_A, "Removed")
                },
            )
            .await
            .unwrap();
            let issues = queries::issues(&pool, 0, 10).await.unwrap();
            assert_eq!(issues.len(), 1);
            assert_eq!(issues[0].issue_kind, "spotify-unavailable");
        });
    }

    #[test]
    fn duplicate_count_ignores_repeated_and_unknown_songs() {
        crate::test_support::block_on(async {
            let pool = pool().await;
            upsert_track(&pool, song(SONG_A, "Known")).await.unwrap();
            let ids = [SONG_A, SONG_A, SONG_B].map(str::to_string).to_vec();
            assert_eq!(duplicate_track_count(&pool, ids).await.unwrap(), 1);
        });
    }

    #[test]
    fn ids_and_texts_outside_their_bounds_are_refused() {
        crate::test_support::block_on(async {
            let pool = pool().await;
            let refused = [
                song("short", "Title"),
                song("4uLU6hMCjMI75M1A2tKU-C", "Title"),
                song(SONG_A, &"t".repeat(MAX_SPOTIFY_TITLE_CHARS + 1)),
                MusicSpotifyTrackWrite {
                    image_id: Some("https://i.scdn.co/image/x".to_string()),
                    ..song(SONG_A, "Title")
                },
                MusicSpotifyTrackWrite {
                    duration_ms: Some(-1),
                    ..song(SONG_A, "Title")
                },
            ];
            for request in refused {
                assert!(upsert_track(&pool, request).await.is_err());
            }
            let mut unnamed = snapshot(&[SONG_A], false, 1_700_000_000_000);
            unnamed.name = " ".to_string();
            assert!(apply_playlist_snapshot(&pool, unnamed).await.is_err());
            assert!(!has_tracks(&pool).await.unwrap());
        });
    }
}
