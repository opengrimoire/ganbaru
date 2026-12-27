import { musicSpotifyCoverDataUrl, musicYouTubeThumbnailDataUrl } from "$lib/music/library/artwork-cache";
import type { MusicSource } from "$lib/music/sources";
import { loadTrackArtwork } from "$lib/stores/music-player/track-artwork";
import type { MusicArtworkTrack, MusicTrackArtworkLoader } from "./track-artwork-contracts";

/** The track whose cover stands for a source. */
export function musicArtworkTrack(source: MusicSource): MusicArtworkTrack {
  switch (source.kind) {
    case "local-file": return { kind: "local-file", path: source.path, artworkPath: source.artworkPath ?? null };
    case "youtube-video": return { kind: "youtube-video", videoId: source.videoId };
    case "spotify-track": return { kind: "spotify-track", imageId: source.imageId };
  }
}

/** Loads the cover of whatever the player presents: the stored picture of an online item, or the cover of a local track. */
export const loadPlayerArtwork: MusicTrackArtworkLoader = (track, generation) => {
  switch (track.kind) {
    case "local-file": return loadTrackArtwork(track, generation);
    case "youtube-video": return musicYouTubeThumbnailDataUrl(track.videoId, "large");
    case "spotify-track": return track.imageId ? musicSpotifyCoverDataUrl(track.imageId) : Promise.resolve(null);
  }
};
