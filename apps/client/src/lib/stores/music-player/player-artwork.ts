import { musicYouTubeThumbnailDataUrl } from "$lib/music/library/artwork-cache";
import type { MusicSource } from "$lib/music/sources";
import { loadTrackArtwork } from "$lib/stores/music-player/track-artwork";
import type { MusicArtworkTrack, MusicTrackArtworkLoader } from "./track-artwork-contracts";

/** The track whose cover stands for a source, or null for a playlist, which has no cover of its own. */
export function musicArtworkTrack(source: MusicSource): MusicArtworkTrack | null {
  switch (source.kind) {
    case "local-file": return { kind: "local-file", path: source.path, artworkPath: source.artworkPath ?? null };
    case "youtube-video": return { kind: "youtube-video", videoId: source.videoId };
    case "youtube-playlist": return null;
  }
}

/** Loads the cover of whatever the player presents: the stored thumbnail of a video, or the cover of a local track. */
export const loadPlayerArtwork: MusicTrackArtworkLoader = (track, generation) =>
  track.kind === "youtube-video"
    ? musicYouTubeThumbnailDataUrl(track.videoId, "large")
    : loadTrackArtwork(track, generation);
