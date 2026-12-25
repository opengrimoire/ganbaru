import { getYouTubeThumbnail, loadArtworkDataUrl, loadEmbeddedArtworkDataUrl, loadMusicArtworkAssetDataUrl, type YouTubeThumbnailSize } from "$lib/api/music";
import { loadAssetUrl } from "$lib/api/asset-url-cache";
import { isManagedMusicArtworkReference } from "$lib/music/managed-artwork";

const MAX_CACHED_ARTWORK = 96;
const MAX_CACHED_EMBEDDED_ARTWORK = 12;
/** Large pictures weigh about ten times a small one, and only the player shows them. */
const MAX_CACHED_YOUTUBE_THUMBNAILS: Readonly<Record<YouTubeThumbnailSize, number>> = { small: 96, large: 4 };
const YOUTUBE_MEMORY_CACHE_MS = 20 * 60 * 60 * 1000;
const YOUTUBE_MISSING_RETRY_MS = 10 * 60 * 1000;
const artworkCache = new Map<string, Promise<string | null>>();
const embeddedArtworkCache = new Map<string, Promise<string | null>>();
interface YouTubeThumbnailCacheEntry {
  promise: Promise<string | null>;
  expiresAt: number;
}
const youtubeThumbnailCaches: Readonly<Record<YouTubeThumbnailSize, Map<string, YouTubeThumbnailCacheEntry>>> = {
  small: new Map(),
  large: new Map(),
};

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
}

/** Reuses visible YouTube thumbnail requests while native storage handles disk expiry. */
export function musicYouTubeThumbnailDataUrl(videoId: string, size: YouTubeThumbnailSize): Promise<string | null> {
  const cache = youtubeThumbnailCaches[size];
  const cached = cache.get(videoId);
  if (cached && cached.expiresAt > Date.now()) {
    cache.delete(videoId);
    cache.set(videoId, cached);
    return cached.promise;
  }
  const entry: YouTubeThumbnailCacheEntry = {
    promise: Promise.resolve(null),
    expiresAt: Date.now() + YOUTUBE_MEMORY_CACHE_MS,
  };
  entry.promise = getYouTubeThumbnail(videoId, size).then((url) => {
    entry.expiresAt = Date.now() + (url ? YOUTUBE_MEMORY_CACHE_MS : YOUTUBE_MISSING_RETRY_MS);
    return url;
  }).catch((error: unknown) => {
    console.warn(`Could not load YouTube thumbnail for ${videoId}`, error);
    entry.expiresAt = Date.now() + YOUTUBE_MISSING_RETRY_MS;
    return null;
  });
  cache.set(videoId, entry);
  while (cache.size > MAX_CACHED_YOUTUBE_THUMBNAILS[size]) {
    const oldest = cache.keys().next().value;
    if (typeof oldest !== "string") break;
    cache.delete(oldest);
  }
  return entry.promise;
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
