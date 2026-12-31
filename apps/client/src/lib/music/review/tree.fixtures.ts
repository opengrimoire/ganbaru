import type { MusicItemListEntry, MusicSourceCollection } from "$lib/music/library/contracts";
import { buildMusicReviewTree, type MusicReviewTreeNode, type MusicReviewTreeSources } from "./tree";

/** Builds the source collection of a local root for tests. */
export function localRootCollection(localRootId: string, name: string): MusicSourceCollection {
  return {
    id: `collection:${localRootId}`, kind: "local-root", identityKey: localRootId, name, localRootId,
    youtubePlaylistId: null, spotifyPlaylistId: null, spotifyImageId: null, firstItemPictureId: null, refreshState: "idle",
    lastSuccessfulRefreshAtMs: null,
    previousSuccessfulRefreshAtMs: null, lastRefreshErrorCode: null, snapshotGeneration: 0, createdAtMs: 0,
    updatedAtMs: 0, version: 1, discoveryEnabled: true, removedAtMs: null,
  };
}

/** Builds the source collection of an added YouTube playlist for tests. */
export function youtubePlaylistCollection(id: string, name: string): MusicSourceCollection {
  return { ...localRootCollection(id, name), id, kind: "youtube-playlist", localRootId: null, youtubePlaylistId: id };
}

/** Builds a review tree for tests: the root `root-1`, named Music, is on this device unless `sources` says otherwise. */
export function reviewTreeOf(
  items: readonly MusicItemListEntry[],
  sources: Partial<MusicReviewTreeSources> = {},
): MusicReviewTreeNode[] {
  return buildMusicReviewTree(items, {
    collections: [localRootCollection("root-1", "Music")],
    localGroups: {
      thisDevice: { name: "Local (Laptop) (this device)", pathName: "Local (Laptop)", rootIds: new Set(["root-1"]) },
      otherDevices: [],
    },
    names: { youtube: "YouTube", spotify: "Spotify", online: "Online", unlinkedFiles: "Unlinked files" },
    emptyServices: false,
    ...sources,
  });
}
