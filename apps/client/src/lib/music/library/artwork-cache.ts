import { getSpotifyCover, getYouTubeThumbnail, loadArtworkDataUrl, loadEmbeddedArtworkDataUrl, loadMusicArtworkAssetDataUrl, type YouTubeThumbnailSize } from "$lib/api/music";
import { loadAssetUrl } from "$lib/api/asset-url-cache";
import { clearMusicVideoThumbnails } from "$lib/music/library/video-thumbnail-cache";
import { isManagedMusicArtworkReference } from "$lib/music/managed-artwork";

const MAX_CACHED_ARTWORK = 96;
const MAX_CACHED_EMBEDDED_ARTWORK = 12;
/** Large pictures weigh about ten times a small one, and only the player shows them. */
const MAX_CACHED_YOUTUBE_THUMBNAILS: Readonly<Record<YouTubeThumbnailSize, number>> = { small: 96, large: 4 };
const MAX_CACHED_SPOTIFY_COVERS = 96;
const ONLINE_MEMORY_CACHE_MS = 20 * 60 * 60 * 1000;
const ONLINE_MISSING_RETRY_MS = 10 * 60 * 1000;
const artworkCache = new Map<string, Promise<string | null>>();
const embeddedArtworkCache = new Map<string, Promise<string | null>>();
interface OnlinePictureCacheEntry {
  promise: Promise<string | null>;
  expiresAt: number;
}
type OnlinePictureCache = Map<string, OnlinePictureCacheEntry>;
const youtubeThumbnailCaches: Readonly<Record<YouTubeThumbnailSize, OnlinePictureCache>> = {
  small: new Map(),
  large: new Map(),
};
const spotifyCoverCache: OnlinePictureCache = new Map();

/** Loads a validated artwork image once and bounds retained data URLs. */
export function musicArtworkDataUrl(path: string): Promise<string | null> {
  const cached = artworkCache.get(path);
  if (cached) {
    artworkCache.delete(path);
    artworkCache.set(path, cached);
    return cached;
  }
  const request = loadArtworkDataUrl(path).catch(() => null);
  artworkCache.set(path, request);
  while (artworkCache.size > MAX_CACHED_ARTWORK) {
    const oldest = artworkCache.keys().next().value;
    if (typeof oldest !== "string") break;
    artworkCache.delete(oldest);
  }
  return request;
}

/** Loads managed artwork of the active vault through the shared vault asset cache. */
export function musicArtworkAssetDataUrl(reference: string): Promise<string | null> {
  return Promise.resolve()
    .then(() => loadAssetUrl("music-artwork", reference, () => loadMusicArtworkAssetDataUrl(reference)))
    .catch(() => null);
}

/** Loads artwork named by a managed reference or by a local file path. */
export function musicArtworkImageDataUrl(pathOrReference: string): Promise<string | null> {
  return isManagedMusicArtworkReference(pathOrReference)
    ? musicArtworkAssetDataUrl(pathOrReference)
    : musicArtworkDataUrl(pathOrReference);
}

export function clearMusicArtworkCache(): void {
  artworkCache.clear();
  embeddedArtworkCache.clear();
  youtubeThumbnailCaches.small.clear();
  youtubeThumbnailCaches.large.clear();
  spotifyCoverCache.clear();
  clearMusicVideoThumbnails();
}

/** Reuses the requests of pictures already shown, while native storage handles disk expiry. */
function onlinePictureDataUrl(
  cache: OnlinePictureCache,
  limit: number,
  id: string,
  load: () => Promise<string | null>,
): Promise<string | null> {
  const cached = cache.get(id);
  if (cached && cached.expiresAt > Date.now()) {
    cache.delete(id);
    cache.set(id, cached);
    return cached.promise;
  }
  const entry: OnlinePictureCacheEntry = {
    promise: Promise.resolve(null),
    expiresAt: Date.now() + ONLINE_MEMORY_CACHE_MS,
  };
  entry.promise = load().then((url) => {
    entry.expiresAt = Date.now() + (url ? ONLINE_MEMORY_CACHE_MS : ONLINE_MISSING_RETRY_MS);
    return url;
  }).catch((error: unknown) => {
    console.warn(`Could not load the picture of ${id}`, error);
    entry.expiresAt = Date.now() + ONLINE_MISSING_RETRY_MS;
    return null;
  });
  cache.set(id, entry);
  while (cache.size > limit) {
    const oldest = cache.keys().next().value;
    if (typeof oldest !== "string") break;
    cache.delete(oldest);
  }
  return entry.promise;
}

/** Loads the thumbnail of a YouTube video. */
export function musicYouTubeThumbnailDataUrl(videoId: string, size: YouTubeThumbnailSize): Promise<string | null> {
  return onlinePictureDataUrl(
    youtubeThumbnailCaches[size],
    MAX_CACHED_YOUTUBE_THUMBNAILS[size],
    videoId,
    () => getYouTubeThumbnail(videoId, size),
  );
}

/** Loads the cover of a Spotify song. */
export function musicSpotifyCoverDataUrl(imageId: string): Promise<string | null> {
  return onlinePictureDataUrl(spotifyCoverCache, MAX_CACHED_SPOTIFY_COVERS, imageId, () => getSpotifyCover(imageId));
}

/** Extracts embedded artwork once and bounds retained builder preview data URLs. */
export function musicEmbeddedArtworkDataUrl(path: string, identity = path): Promise<string | null> {
  const cached = embeddedArtworkCache.get(identity);
  if (cached) {
    embeddedArtworkCache.delete(identity);
    embeddedArtworkCache.set(identity, cached);
    return cached;
  }
  const request = loadEmbeddedArtworkDataUrl(path).catch(() => null);
  embeddedArtworkCache.set(identity, request);
  while (embeddedArtworkCache.size > MAX_CACHED_EMBEDDED_ARTWORK) {
    const oldest = embeddedArtworkCache.keys().next().value;
    if (typeof oldest !== "string") break;
    embeddedArtworkCache.delete(oldest);
  }
  return request;
}
