import type { LocalRootBinding, MusicItemListEntry } from "$lib/music/library/contracts";
import { isOnlineMusicSourceKind, onlineResolutionAllowsPlayback } from "$lib/music/online-eligibility";
import { sidecarArtworkRelativePath } from "$lib/music/artwork-identity";
import { resolveLocalMusicPath } from "$lib/music/platform-paths";
import {
  localFileSourceFromPath,
  spotifyTrackIdFromIdentity,
  spotifyTrackSourceFromId,
  youtubeVideoIdFromIdentity,
  youtubeVideoSourceFromId,
  type SpotifyTrackSource,
  type YouTubeVideoSource,
} from "$lib/music/sources";
import type { MusicSourceQueueEntry } from "$lib/stores/music-player.svelte";

/** The source an online item plays from, or null when its identity is malformed. */
function onlineSource(item: MusicItemListEntry): YouTubeVideoSource | SpotifyTrackSource | null {
  const videoId = youtubeVideoIdFromIdentity(item.identityKey);
  if (videoId) return youtubeVideoSourceFromId(videoId);
  const trackId = spotifyTrackIdFromIdentity(item.identityKey);
  return trackId ? spotifyTrackSourceFromId(trackId, { imageId: item.spotifyImageId }) : null;
}

/** Projects available source-browser tracks into a queue owned by the main player. */
export function projectMusicSourceQueue(
  items: readonly MusicItemListEntry[],
  bindings: readonly LocalRootBinding[],
): MusicSourceQueueEntry[] {
  const bindingPaths = new Map(bindings.map((binding) => [binding.rootId, binding.folderPath]));
  return items.flatMap((item): MusicSourceQueueEntry[] => {
    if (isOnlineMusicSourceKind(item.sourceKind)) {
      const source = onlineSource(item);
      if (!source || !onlineResolutionAllowsPlayback(item.youtubeResolutionState)) return [];
      return [{ itemId: item.id, source: { ...source, title: item.title }, snoozed: item.activeSnoozeCount > 0 }];
    }
    if (item.availability !== "available") return [];
    if (!item.localRootId || !item.relativePath) return [];
    const rootPath = bindingPaths.get(item.localRootId);
    if (!rootPath) return [];
    const path = resolveLocalMusicPath(rootPath, item.relativePath);
    const sidecar = sidecarArtworkRelativePath(item.originalArtworkIdentity);
    const sidecarPath = sidecar ? resolveLocalMusicPath(rootPath, sidecar) : null;
    return [{
      itemId: item.id,
      source: localFileSourceFromPath(path, item.title, item.artworkOverride ?? sidecarPath),
      snoozed: item.activeSnoozeCount > 0,
    }];
  });
}
