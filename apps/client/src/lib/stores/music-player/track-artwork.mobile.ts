import { loadArtworkDataUrl, loadEmbeddedArtworkDataUrl, loadMusicArtworkAssetDataUrl } from "$lib/api/music";
import { isManagedMusicArtworkReference } from "$lib/music/managed-artwork";
import type { MusicTrackArtworkLoader } from "./track-artwork-contracts";

/** Reads the cover as a data URL, because Android runs no loopback media host. */
export const loadTrackArtwork: MusicTrackArtworkLoader = async ({ path, artworkPath }) => {
  if (artworkPath) {
    try {
      return isManagedMusicArtworkReference(artworkPath)
        ? await loadMusicArtworkAssetDataUrl(artworkPath)
        : await loadArtworkDataUrl(artworkPath);
    } catch (error) {
      console.warn("The stored Music cover is unavailable, trying the media file.", error);
    }
  }
  return loadEmbeddedArtworkDataUrl(path);
};
