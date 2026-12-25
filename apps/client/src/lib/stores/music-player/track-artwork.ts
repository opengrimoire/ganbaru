import { registerTrackArtwork } from "$lib/api/music";
import type { LocalMusicArtworkTrack, MusicTrackArtworkLoader } from "./track-artwork-contracts";

/** Serves the cover from the loopback media host, which also falls back from the stored cover to the media file. */
export const loadTrackArtwork: MusicTrackArtworkLoader<LocalMusicArtworkTrack> = (track, generation) =>
  registerTrackArtwork(track.path, track.artworkPath, generation);
