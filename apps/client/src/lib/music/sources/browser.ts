import type { MusicTabService } from "$lib/api/music";
import type {
  MusicCollectionKind,
  MusicItemListEntry,
  MusicLibrarySourceKind,
  MusicSourceCollection,
  MusicSourceSummary,
} from "$lib/music/library/contracts";

export const LOCAL_MUSIC_SOURCE_ID = "source-group:local";
export const YOUTUBE_MUSIC_SOURCE_ID = "source-group:youtube";
export const SPOTIFY_MUSIC_SOURCE_ID = "source-group:spotify";
export const SAVED_YOUTUBE_VIDEOS_ID = "source-collection:youtube-saved-videos";
export const SAVED_SPOTIFY_SONGS_ID = "source-collection:spotify-saved-songs";
export const UNLINKED_LOCAL_FILES_ID = "source-collection:local-unlinked";

export type MusicSourceBrowserKind = "group" | "collection" | "folder";
export type MusicSourceBrowserType = "local" | MusicTabService;

export interface MusicSourceBrowserNode {
  id: string;
  kind: MusicSourceBrowserKind;
  sourceType: MusicSourceBrowserType;
  name: string;
  /** Name the path at the top of Sources shows, which leaves out what only the list needs, such as "(this device)". */
  pathName: string;
  /** Another device whose local music group holds the node, or null for this device, unlinked files, and online services. */
  deviceId: string | null;
  collectionId: string | null;
  rootId: string | null;
  relativePath: string;
  directItems: MusicItemListEntry[];
  itemIds: string[];
  children: MusicSourceBrowserNode[];
  /** Pictures of an online playlist, best first; empty for every other node. */
  pictureIds: string[];
  issueCount: number;
}

export interface MusicSourceBrowserNames {
  youtube: string;
  savedVideos: string;
  spotify: string;
  savedSongs: string;
  unlinkedFiles: string;
}

/** Another device whose local music Sources lists in a group of its own. */
export interface MusicSourceOtherDevice {
  deviceId: string;
  /** Group label, already localized. */
  name: string;
  /** Local roots the device has a folder linked for. */
  rootIds: ReadonlySet<string>;
}

/**
 * The local music groups of Sources: one for this device and one for each other device of the vault, even one that
 * links no folder yet. This device's group also holds the roots no device links, so no root goes unlisted.
 */
export interface MusicSourceLocalGroups {
  thisDevice: { name: string; pathName: string; rootIds: ReadonlySet<string> };
  otherDevices: readonly MusicSourceOtherDevice[];
}

/**
 * Scopes a node id to the device group it sits in, so a root linked on several devices has distinct nodes. Nodes of
 * this device keep the bare id.
 */
function scopedNodeId(id: string, deviceId: string | null): string {
  return deviceId === null ? id : `${id}@${deviceId}`;
}

/**
 * Node id of the local music group of a device, or of this device for null.
 *
 * @param deviceId The device of another group, or null for this device.
 */
export function localMusicSourceGroupId(deviceId: string | null): string {
  return scopedNodeId(LOCAL_MUSIC_SOURCE_ID, deviceId);
}

interface MutableNode {
  id: string;
  kind: MusicSourceBrowserKind;
  sourceType: MusicSourceBrowserType;
  name: string;
  pathName: string;
  deviceId: string | null;
  collectionId: string | null;
  rootId: string | null;
  relativePath: string;
  directItems: MusicItemListEntry[];
  children: Map<string, MutableNode>;
  pictureIds: string[];
  issueCount: number;
}

function mutableNode(
  id: string,
  kind: MusicSourceBrowserKind,
  sourceType: MusicSourceBrowserType,
  name: string,
  collectionId: string | null = null,
  rootId: string | null = null,
  relativePath = "",
  deviceId: string | null = null,
): MutableNode {
  return {
    id,
    kind,
    sourceType,
    name,
    pathName: name,
    deviceId,
    collectionId,
    rootId,
    relativePath,
    directItems: [],
    children: new Map(),
    pictureIds: [],
    issueCount: 0,
  };
}

/** Splits a library path, which may come from Windows, into its folder and file names. */
export function musicPathSegments(relativePath: string | null): string[] {
  if (!relativePath) return [];
  return relativePath.replaceAll("\\", "/").split("/").map((part) => part.trim()).filter(Boolean);
}

function collectItemIds(node: MutableNode): string[] {
  return [...new Set([
    ...node.directItems.map((item) => item.id),
    ...[...node.children.values()].flatMap(collectItemIds),
  ])];
}

function freezeTree(node: MutableNode): MusicSourceBrowserNode {
  const children = [...node.children.values()]
    .sort((left, right) => left.name.localeCompare(right.name, undefined, { sensitivity: "base" }))
    .map(freezeTree);
  const directItems = node.directItems.toSorted((left, right) =>
    left.title.localeCompare(right.title, undefined, { sensitivity: "base" }));
  return { ...node, children, directItems, itemIds: collectItemIds(node) };
}

function addLocalFolders(
  collectionNode: MutableNode,
  items: readonly MusicItemListEntry[],
  deviceId: string | null,
): void {
  for (const item of items) {
    const segments = musicPathSegments(item.relativePath);
    segments.pop();
    let parent = collectionNode;
    let path = "";
    for (const segment of segments) {
      path = path ? `${path}/${segment}` : segment;
      let child = parent.children.get(segment);
      if (!child) {
        child = mutableNode(
          scopedNodeId(`source-folder:${collectionNode.rootId ?? "unknown"}:${path}`, deviceId),
          "folder",
          "local",
          segment,
          collectionNode.collectionId,
          collectionNode.rootId,
          path,
          deviceId,
        );
        parent.children.set(segment, child);
      }
      parent = child;
    }
    parent.directItems.push(item);
  }
}

function summaryIssues(summaryById: ReadonlyMap<string, MusicSourceSummary>, collectionId: string): number {
  return summaryById.get(collectionId)?.openIssueCount ?? 0;
}

/** A collection that stands for a local root. */
export type MusicLocalRootCollection = MusicSourceCollection & { localRootId: string };

/** One device's local music with the root collections it lists. */
export interface MusicDeviceRootGroup {
  /** Another device, or null for this device. */
  deviceId: string | null;
  name: string;
  pathName: string;
  roots: MusicLocalRootCollection[];
}

/**
 * Assigns the local roots to the devices that link them: this device first, then the others by name. This device also
 * takes the roots no device links, and a root linked on several devices is listed under each of them.
 */
export function musicDeviceRootGroups(
  collections: readonly MusicSourceCollection[],
  localGroups: MusicSourceLocalGroups,
): MusicDeviceRootGroup[] {
  const roots = collections.filter((entry): entry is MusicLocalRootCollection =>
    entry.kind === "local-root" && Boolean(entry.localRootId));
  const { thisDevice } = localGroups;
  const otherDevices = localGroups.otherDevices
    .toSorted((left, right) => left.name.localeCompare(right.name, undefined, { sensitivity: "base" }));
  const linkedElsewhere = new Set(otherDevices.flatMap((device) => [...device.rootIds]));
  return [
    {
      deviceId: null,
      name: thisDevice.name,
      pathName: thisDevice.pathName,
      roots: roots.filter(({ localRootId }) => thisDevice.rootIds.has(localRootId) || !linkedElsewhere.has(localRootId)),
    },
    ...otherDevices.map(({ deviceId, name, rootIds }) => ({
      deviceId,
      name,
      pathName: name,
      roots: roots.filter(({ localRootId }) => rootIds.has(localRootId)),
    })),
  ];
}

/** Builds the local music group of one device from the root collections it lists. */
function localDeviceGroup(
  { deviceId, name, pathName, roots }: MusicDeviceRootGroup,
  localItems: readonly MusicItemListEntry[],
  summaryById: ReadonlyMap<string, MusicSourceSummary>,
): MutableNode {
  const group = mutableNode(localMusicSourceGroupId(deviceId), "group", "local", name, null, null, "", deviceId);
  group.pathName = pathName;
  for (const collection of roots) {
    const rootId = collection.localRootId;
    const node = mutableNode(
      scopedNodeId(`source-collection:${collection.id}`, deviceId),
      "collection",
      "local",
      collection.name,
      collection.id,
      rootId,
      "",
      deviceId,
    );
    node.issueCount = summaryIssues(summaryById, collection.id);
    addLocalFolders(node, localItems.filter((item) => item.localRootId === rootId), deviceId);
    group.children.set(collection.id, node);
    group.issueCount += node.issueCount;
  }
  return group;
}

/** Where Sources lists the items of an online service. */
export interface OnlineSourceService {
  sourceType: MusicTabService;
  groupId: string;
  itemKind: MusicLibrarySourceKind;
  collectionKind: MusicCollectionKind;
  /** The collection of the items that belong to no saved playlist. */
  savedId: string;
  savedName: "savedVideos" | "savedSongs";
}

export const ONLINE_SOURCE_SERVICES: readonly OnlineSourceService[] = [
  {
    sourceType: "youtube",
    groupId: YOUTUBE_MUSIC_SOURCE_ID,
    itemKind: "youtube-video",
    collectionKind: "youtube-playlist",
    savedId: SAVED_YOUTUBE_VIDEOS_ID,
    savedName: "savedVideos",
  },
  {
    sourceType: "spotify",
    groupId: SPOTIFY_MUSIC_SOURCE_ID,
    itemKind: "spotify-track",
    collectionKind: "spotify-playlist",
    savedId: SAVED_SPOTIFY_SONGS_ID,
    savedName: "savedSongs",
  },
];

/** Builds the group of one online service: its playlists, then the items that belong to none of them. */
function onlineServiceGroup(
  service: OnlineSourceService,
  items: readonly MusicItemListEntry[],
  collections: readonly MusicSourceCollection[],
  summaryById: ReadonlyMap<string, MusicSourceSummary>,
  names: MusicSourceBrowserNames,
): MutableNode {
  const { sourceType } = service;
  const root = mutableNode(service.groupId, "group", sourceType, names[sourceType]);
  const serviceItems = items.filter((item) => item.sourceKind === service.itemKind);
  const playlists = collections.filter((entry) => entry.kind === service.collectionKind);
  const playlistIds = new Set(playlists.map((collection) => collection.id));
  for (const collection of playlists) {
    const node = mutableNode(`source-collection:${collection.id}`, "collection", sourceType, collection.name, collection.id);
    node.issueCount = summaryIssues(summaryById, collection.id);
    node.pictureIds = [collection.spotifyImageId, collection.firstItemPictureId].filter((id) => id !== null);
    node.directItems.push(...serviceItems.filter((item) => item.sourceCollectionIds.includes(collection.id)));
    root.children.set(collection.id, node);
  }
  const saved = serviceItems.filter((item) => !item.sourceCollectionIds.some((id) => playlistIds.has(id)));
  if (saved.length > 0 || playlists.length === 0) {
    const node = mutableNode(service.savedId, "collection", sourceType, names[service.savedName]);
    node.directItems.push(...saved);
    root.children.set(node.id, node);
  }
  for (const summary of summaryById.values()) {
    if (summary.kind === service.collectionKind) root.issueCount += summary.openIssueCount;
  }
  return root;
}

/**
 * Projects canonical library items into Sources: one local music group per device, this device first, then the local
 * files of no listed source folder, which belong to no device, then one group per online service. A root linked on several
 * devices shows under each of them.
 */
export function buildMusicSourceBrowser(
  items: readonly MusicItemListEntry[],
  collections: readonly MusicSourceCollection[],
  summaries: readonly MusicSourceSummary[],
  names: MusicSourceBrowserNames,
  localGroups: MusicSourceLocalGroups,
): MusicSourceBrowserNode[] {
  const summaryById = new Map(summaries.map((summary) => [summary.id, summary]));
  const localItems = items.filter((item) => item.sourceKind === "local-file");
  const deviceGroups = musicDeviceRootGroups(collections, localGroups);
  const deviceRoots = deviceGroups.map((group) => localDeviceGroup(group, localItems, summaryById));

  const knownLocalRootIds = new Set(deviceGroups.flatMap((group) => group.roots.map((root) => root.localRootId)));
  const unlinkedLocalItems = localItems.filter((item) => !item.localRootId || !knownLocalRootIds.has(item.localRootId));
  const unlinkedRoots: MutableNode[] = [];
  if (unlinkedLocalItems.length > 0) {
    const node = mutableNode(UNLINKED_LOCAL_FILES_ID, "collection", "local", names.unlinkedFiles);
    addLocalFolders(node, unlinkedLocalItems, null);
    unlinkedRoots.push(node);
  }

  const onlineRoots = ONLINE_SOURCE_SERVICES.map((service) => onlineServiceGroup(service, items, collections, summaryById, names));
  return [...deviceRoots, ...unlinkedRoots, ...onlineRoots].map(freezeTree);
}

/** Finds one node in the source tree. */
export function findMusicSourceBrowserNode(
  nodes: readonly MusicSourceBrowserNode[],
  nodeId: string | null,
): MusicSourceBrowserNode | null {
  if (!nodeId) return null;
  for (const node of nodes) {
    if (node.id === nodeId) return node;
    const child = findMusicSourceBrowserNode(node.children, nodeId);
    if (child) return child;
  }
  return null;
}

/** Returns the selected node path from root to leaf. */
export function musicSourceBrowserPath(
  nodes: readonly MusicSourceBrowserNode[],
  nodeId: string,
): MusicSourceBrowserNode[] {
  for (const node of nodes) {
    if (node.id === nodeId) return [node];
    const childPath = musicSourceBrowserPath(node.children, nodeId);
    if (childPath.length > 0) return [node, ...childPath];
  }
  return [];
}

/** Returns the unique tracks contained by one source node and all descendants. */
export function musicSourceBrowserItems(node: MusicSourceBrowserNode): MusicItemListEntry[] {
  const byId = new Map<string, MusicItemListEntry>();
  const collect = (current: MusicSourceBrowserNode): void => {
    current.directItems.forEach((item) => byId.set(item.id, item));
    current.children.forEach(collect);
  };
  collect(node);
  return [...byId.values()];
}

/** Returns every unique track under the source groups, once even when several device groups list it. */
export function allMusicSourceBrowserItems(nodes: readonly MusicSourceBrowserNode[]): MusicItemListEntry[] {
  const byId = new Map<string, MusicItemListEntry>();
  nodes.flatMap(musicSourceBrowserItems).forEach((item) => byId.set(item.id, item));
  return [...byId.values()];
}
