import type {
  LocalRootBinding,
  MusicInspectorDetail,
  MusicPlaylistSummary,
  MusicWeight,
} from "$lib/music/library/contracts";
import {
  musicArtworkAssetDataUrl,
  musicArtworkImageDataUrl,
  musicEmbeddedArtworkDataUrl,
  musicSpotifyCoverDataUrl,
  musicYouTubeThumbnailDataUrl,
} from "$lib/music/library/artwork-cache";
import { isManagedMusicArtworkReference } from "$lib/music/managed-artwork";
import { orderMusicPlaylists } from "$lib/music/playlists/order";
import { sidecarArtworkRelativePath } from "$lib/music/artwork-identity";
import { resolveLocalMusicPath } from "$lib/music/platform-paths";
import { BUILD_PLATFORM_PROFILE } from "$lib/platform";
import { localFileSourceFromPath, spotifyTrackSourceFromId, youtubeVideoSourceFromId, type MusicSource } from "./sources";

export function parseMusicReviewAutoplay(value: unknown): boolean {
  return value === true;
}

/** Uses newly learned playback metadata while a retained Review item is still stale. */
export function musicReviewDurationMs(
  liveDurationMs: number | null,
  savedDurationMs: number | null,
): number {
  for (const durationMs of [liveDurationMs, savedDurationMs]) {
    if (durationMs !== null && Number.isFinite(durationMs) && durationMs > 0) return durationMs;
  }
  return 0;
}

export function musicReviewSource(
  detail: MusicInspectorDetail,
  bindings: readonly LocalRootBinding[],
): MusicSource | null {
  const item = detail.item;
  if (item.sourceKind === "youtube-video" && item.youtubeVideoId) {
    return youtubeVideoSourceFromId(item.youtubeVideoId);
  }
  if (item.sourceKind === "spotify-track" && item.spotifyTrackId) {
    return spotifyTrackSourceFromId(item.spotifyTrackId, { imageId: item.spotifyImageId });
  }
  const availableLocation = detail.locations.find((location) => location.availability === "available");
  if (!availableLocation) return null;
  const folder = bindings.find((binding) => binding.rootId === availableLocation.rootId)?.folderPath;
  if (!folder) return null;
  const originalSidecar = sidecarArtworkRelativePath(item.originalArtworkIdentity);
  const artworkPath = item.artworkOverride
    ?? (originalSidecar ? resolveLocalMusicPath(folder, originalSidecar) : null);
  return localFileSourceFromPath(
    resolveLocalMusicPath(folder, availableLocation.relativePath),
    item.titleOverride ?? item.originalTitle,
    artworkPath,
  );
}

/** The file whose frames Review shows for a local video, or null for anything else and on a device that plays no local video. */
export function musicReviewVideoPath(
  detail: MusicInspectorDetail,
  bindings: readonly LocalRootBinding[],
): string | null {
  const { sourceKind, mediaKind } = detail.item;
  if (BUILD_PLATFORM_PROFILE.shell !== "desktop" || sourceKind !== "local-file" || mediaKind !== "video") return null;
  const source = musicReviewSource(detail, bindings);
  return source?.kind === "local-file" ? source.path : null;
}

/** Loads builder-only review artwork without starting another media decoder. */
export function musicReviewArtworkDataUrl(
  detail: MusicInspectorDetail,
  bindings: readonly LocalRootBinding[],
): Promise<string | null> {
  if (isManagedMusicArtworkReference(detail.item.artworkOverride)) {
    return musicArtworkAssetDataUrl(detail.item.artworkOverride);
  }
  if (detail.item.sourceKind === "youtube-video" && detail.item.youtubeVideoId) {
    return musicYouTubeThumbnailDataUrl(detail.item.youtubeVideoId, "small");
  }
  if (detail.item.spotifyImageId) return musicSpotifyCoverDataUrl(detail.item.spotifyImageId);
  const source = musicReviewSource(detail, bindings);
  if (!source || source.kind !== "local-file") return Promise.resolve(null);
  if (source.artworkPath) return musicArtworkImageDataUrl(source.artworkPath);
  if (detail.item.originalArtworkIdentity?.startsWith("embedded:")) {
    return musicEmbeddedArtworkDataUrl(source.path, detail.item.originalArtworkIdentity);
  }
  return Promise.resolve(null);
}

export function sortReviewPlaylists(
  playlists: readonly MusicPlaylistSummary[],
  search: string,
): MusicPlaylistSummary[] {
  const query = search.trim().toLocaleLowerCase();
  return orderMusicPlaylists(
    playlists.filter((playlist) => !query || playlist.name.toLocaleLowerCase().includes(query)),
  );
}

export function nextMusicWeight(weight: MusicWeight): MusicWeight {
  const weights: MusicWeight[] = ["rarely", "less-often", "normal", "more-often", "much-more-often"];
  return weights[(weights.indexOf(weight) + 1) % weights.length] ?? "normal";
}

export function isMusicReviewEditableTarget(target: EventTarget | null): boolean {
  return target instanceof HTMLElement
    && Boolean(target.closest("input, textarea, select, [contenteditable='true']"));
}
