import type { MusicTabService } from "$lib/api/music";
import type { MusicItemListEntry, MusicSourceCollection } from "$lib/music/library/contracts";
import {
  musicDeviceRootGroups,
  musicPathSegments,
  ONLINE_SOURCE_SERVICES,
  type MusicSourceLocalGroups,
} from "$lib/music/sources/browser";

/** The heading over the online services, where music from any of them is added. */
export const MUSIC_REVIEW_ONLINE_ID = "review-online";

export interface MusicReviewTreeNode {
  id: string;
  /** A heading only groups folders by where they come from: it cannot be selected and the search skips its name. */
  kind: "heading" | "folder";
  name: string;
  /** The tracks at any depth, each one once also when several folders below hold it. */
  itemIds: string[];
  directItems: MusicItemListEntry[];
  children: MusicReviewTreeNode[];
}

export type MusicReviewTreeRow =
  | { kind: "folder"; depth: number; node: MusicReviewTreeNode }
  /** `folderId` tells apart the rows of a track that several online playlists hold. */
  | { kind: "item"; depth: number; item: MusicItemListEntry; folderId: string };

export interface MusicReviewTreeSearchResult {
  rows: MusicReviewTreeRow[];
  matchCount: number;
  /** Matching track ids under each shown folder; a folder whose name matches keeps all of its tracks. */
  matchingItemIds: ReadonlyMap<string, readonly string[]>;
}

export interface MusicReviewSelectionSummary {
  itemCount: number;
  contextLabels: string[];
  hiddenContextCount: number;
}

/** Where the review tree places tracks, with localized names. */
export interface MusicReviewTreeSources {
  collections: readonly MusicSourceCollection[];
  localGroups: MusicSourceLocalGroups;
  names: Record<MusicTabService | "online" | "unlinkedFiles", string>;
  /** Whether online services without tracks show too, so that music can be added to them. */
  emptyServices: boolean;
}

interface MutableNode {
  id: string;
  name: string;
  directItems: MusicItemListEntry[];
  children: Map<string, MutableNode>;
}

function folder(id: string, name: string): MutableNode {
  return { id, name, directItems: [], children: new Map() };
}

/** One shared collator: building Intl state per comparison dominates sorting large libraries. */
const reviewTreeCollator = new Intl.Collator(undefined, { sensitivity: "base" });

function freezeFolders(nodes: Iterable<MutableNode>): MusicReviewTreeNode[] {
  return [...nodes]
    .sort((left, right) => reviewTreeCollator.compare(left.name, right.name))
    .map((node) => freezeFolder(node));
}

function uniqueItemIds(directItems: readonly MusicItemListEntry[], children: readonly { itemIds: readonly string[] }[]): string[] {
  return [...new Set([...directItems.map((item) => item.id), ...children.flatMap((child) => child.itemIds)])];
}

function freezeFolder(node: MutableNode): MusicReviewTreeNode {
  const children = freezeFolders(node.children.values());
  const directItems = [...node.directItems].sort((left, right) => reviewTreeCollator.compare(left.title, right.title));
  return {
    id: node.id,
    kind: "folder",
    name: node.name,
    directItems,
    children,
    itemIds: uniqueItemIds(directItems, children),
  };
}

function heading(id: string, name: string, children: MusicReviewTreeNode[]): MusicReviewTreeNode[] {
  if (children.length === 0) return [];
  return [{ id, kind: "heading", name, directItems: [], children, itemIds: uniqueItemIds([], children) }];
}

/**
 * Projects review items into one heading per device with its local folders, then the local files of no listed folder,
 * then the online services under their own heading. A local track has one place, so a folder linked on several devices
 * shows under this device, or under the first other device when this one has no folder for it. An online track shows
 * in every added playlist that holds it, or beside the playlists of its service when none does.
 */
export function buildMusicReviewTree(
  items: readonly MusicItemListEntry[],
  { collections, localGroups, names, emptyServices }: MusicReviewTreeSources,
): MusicReviewTreeNode[] {
  const roots = new Map<string, MutableNode>();
  const devices = musicDeviceRootGroups(collections, localGroups).map((device) => {
    const folders: MutableNode[] = [];
    for (const { localRootId, name } of device.roots) {
      if (roots.has(localRootId)) continue;
      const root = folder(`review-folder:${localRootId}`, name);
      roots.set(localRootId, root);
      folders.push(root);
    }
    return { ...device, folders };
  });
  const unlinked = folder("review-folder:unlinked", names.unlinkedFiles);
  const services = ONLINE_SOURCE_SERVICES.map(({ itemKind, collectionKind, sourceType }) => ({
    itemKind,
    playlists: new Map(collections
      .filter(({ kind }) => kind === collectionKind)
      .map(({ id, name }) => [id, folder(`review-playlist:${id}`, name)])),
    node: folder(`review-service:${sourceType}`, names[sourceType]),
  }));
  for (const item of items) {
    const service = services.find(({ itemKind }) => itemKind === item.sourceKind);
    if (service) {
      const { node, playlists } = service;
      let placed = false;
      for (const collectionId of new Set(item.sourceCollectionIds)) {
        const playlist = playlists.get(collectionId);
        if (!playlist) continue;
        playlist.directItems.push(item);
        node.children.set(collectionId, playlist);
        placed = true;
      }
      if (!placed) node.directItems.push(item);
      continue;
    }
    let parent = roots.get(item.localRootId ?? "") ?? unlinked;
    for (const segment of musicPathSegments(item.relativePath).slice(0, -1)) {
      let child = parent.children.get(segment);
      if (!child) {
        child = folder(`${parent.id}/${segment}`, segment);
        parent.children.set(segment, child);
      }
      parent = child;
    }
    parent.directItems.push(item);
  }
  const hasTracks = (node: MutableNode): boolean => node.directItems.length > 0 || node.children.size > 0;
  return [
    ...devices.flatMap(({ deviceId, name, folders }) =>
      heading(`review-device:${deviceId ?? ""}`, name, freezeFolders(folders.filter(hasTracks)))),
    ...freezeFolders([unlinked].filter(hasTracks)),
    ...heading(MUSIC_REVIEW_ONLINE_ID, names.online, services
      .filter(({ node }) => emptyServices || hasTracks(node))
      .map(({ node }) => freezeFolder(node))),
  ];
}

/** Returns the path from the root to the first node that `matches`, looking only under nodes that hold the track. */
function reviewTreePath(
  nodes: readonly MusicReviewTreeNode[],
  itemId: string,
  matches: (node: MusicReviewTreeNode) => boolean,
): MusicReviewTreeNode[] {
  for (const node of nodes) {
    if (!node.itemIds.includes(itemId)) continue;
    if (matches(node)) return [node];
    const childPath = reviewTreePath(node.children, itemId, matches);
    if (childPath.length > 0) return [node, ...childPath];
  }
  return [];
}

function holdsDirectly(node: MusicReviewTreeNode, itemId: string): boolean {
  return node.directItems.some((item) => item.id === itemId);
}

/**
 * Returns every track once, in the order shown by the review tree. A track of several playlists has its place in
 * `folderId` when that folder holds it, so that review goes on inside the playlist the user opened, and otherwise in
 * the first folder that holds it.
 */
export function musicReviewTreeItems(
  nodes: readonly MusicReviewTreeNode[],
  folderId: string | null = null,
): MusicItemListEntry[] {
  const inFolder = new Set<string>();
  const ordered = new Map<string, MusicItemListEntry>();
  const visit = (entries: readonly MusicReviewTreeNode[], onItem: (item: MusicItemListEntry, node: MusicReviewTreeNode) => void): void => {
    for (const node of entries) {
      for (const item of node.directItems) onItem(item, node);
      visit(node.children, onItem);
    }
  };
  if (folderId !== null) visit(nodes, (item, node) => { if (node.id === folderId) inFolder.add(item.id); });
  visit(nodes, (item, node) => {
    if (ordered.has(item.id) || (inFolder.has(item.id) && node.id !== folderId)) return;
    ordered.set(item.id, item);
  });
  return [...ordered.values()];
}

/** Returns the ids of {@link musicReviewTreeItems}. */
export function musicReviewTreeItemIds(nodes: readonly MusicReviewTreeNode[], folderId: string | null = null): string[] {
  return musicReviewTreeItems(nodes, folderId).map((item) => item.id);
}

/** Selects the first pending track in visible tree order, falling back to the first reviewed track. */
export function firstMusicReviewTreeItemId(nodes: readonly MusicReviewTreeNode[]): string | null {
  const ordered = musicReviewTreeItems(nodes);
  return ordered.find((item) => item.reviewState !== "reviewed")?.id ?? ordered[0]?.id ?? null;
}

/** Counts unique canonical items that still require review. */
export function musicUnreviewedItemCount(items: readonly MusicItemListEntry[]): number {
  return new Set(items.filter((item) => item.reviewState === "unreviewed").map((item) => item.id)).size;
}

/** Finds the next unreviewed track in the order from `folderId`, wrapping once and honoring session skips. */
export function nextPendingMusicReviewTreeItemId(
  nodes: readonly MusicReviewTreeNode[],
  currentItemId: string,
  skippedItemIds: ReadonlySet<string>,
  folderId: string | null = null,
): string | null {
  const ordered = musicReviewTreeItems(nodes, folderId);
  const currentIndex = ordered.findIndex((item) => item.id === currentItemId);
  for (let offset = 1; offset <= ordered.length; offset += 1) {
    const index = currentIndex >= 0 ? (currentIndex + offset) % ordered.length : offset - 1;
    const item = ordered[index];
    if (!item || skippedItemIds.has(item.id)) continue;
    if (item.reviewState !== "reviewed") return item.id;
  }
  return null;
}

/** Finds the next pending track after a grouped Review selection. */
export function nextPendingMusicReviewSelectionItemId(
  nodes: readonly MusicReviewTreeNode[],
  selectedItemIds: ReadonlySet<string>,
  folderId: string | null = null,
): string | null {
  const orderedIds = musicReviewTreeItemIds(nodes, folderId);
  let anchorId = "";
  for (const itemId of orderedIds) {
    if (selectedItemIds.has(itemId)) anchorId = itemId;
  }
  return nextPendingMusicReviewTreeItemId(nodes, anchorId, selectedItemIds, folderId);
}

/** Summarizes a tree selection without repeating descendant folder names. */
export function summarizeMusicReviewTreeSelection(
  tree: readonly MusicReviewTreeNode[],
  items: readonly MusicItemListEntry[],
  selectedItemIds: ReadonlySet<string>,
  selectedFolderIds: ReadonlySet<string>,
  contextLimit = 2,
): MusicReviewSelectionSummary {
  const selectedItems = items.filter((item) => selectedItemIds.has(item.id));
  const coveredItemIds = new Set<string>();
  const folderLabels: string[] = [];

  const collectFolders = (nodes: readonly MusicReviewTreeNode[], ancestorSelected: boolean): void => {
    for (const node of nodes) {
      const selected = selectedFolderIds.has(node.id);
      if (selected && !ancestorSelected) {
        folderLabels.push(node.name);
        for (const itemId of node.itemIds) coveredItemIds.add(itemId);
      }
      collectFolders(node.children, ancestorSelected || selected);
    }
  };
  collectFolders(tree, false);

  const itemsById = new Map(items.map((item) => [item.id, item]));
  const standaloneTrackLabels = musicReviewTreeItemIds(tree)
    .filter((itemId) => selectedItemIds.has(itemId) && !coveredItemIds.has(itemId))
    .flatMap((itemId) => {
      const item = itemsById.get(itemId);
      return item ? [item.title] : [];
    });
  const labels = [...folderLabels, ...standaloneTrackLabels];
  const limit = Math.max(0, contextLimit);
  return {
    itemCount: selectedItems.length,
    contextLabels: labels.slice(0, limit),
    hiddenContextCount: Math.max(0, labels.length - limit),
  };
}

/** Returns every folder id so the initial Review tree can open completely. */
export function musicReviewTreeFolderIds(
  nodes: readonly MusicReviewTreeNode[],
): Set<string> {
  const ids = new Set<string>();
  const visit = (entries: readonly MusicReviewTreeNode[]): void => {
    for (const node of entries) {
      ids.add(node.id);
      visit(node.children);
    }
  };
  visit(nodes);
  return ids;
}

/** Returns the folders that may stay marked as selected: those with tracks, all of them selected. */
export function musicReviewTreeFullySelectedFolderIds(
  nodes: readonly MusicReviewTreeNode[],
  folderIds: ReadonlySet<string>,
  selectedItemIds: ReadonlySet<string>,
): Set<string> {
  const ids = new Set<string>();
  const visit = (entries: readonly MusicReviewTreeNode[]): void => {
    for (const { id, itemIds, children } of entries) {
      if (folderIds.has(id) && itemIds.length > 0 && itemIds.every((itemId) => selectedItemIds.has(itemId))) ids.add(id);
      visit(children);
    }
  };
  visit(nodes);
  return ids;
}

/**
 * Returns the root-to-leaf folder path that ends in the folder where one review item has its place, which is
 * `folderId` when that folder holds the item.
 */
export function musicReviewTreeAncestorFolderIds(
  nodes: readonly MusicReviewTreeNode[],
  itemId: string,
  folderId: string | null = null,
): string[] {
  const opened = folderId === null ? []
    : reviewTreePath(nodes, itemId, (node) => node.id === folderId && holdsDirectly(node, itemId));
  const path = opened.length > 0 ? opened : reviewTreePath(nodes, itemId, (node) => holdsDirectly(node, itemId));
  return path.map((node) => node.id);
}

/** Centers an active row only when it is outside the visible tree viewport. */
export function musicReviewTreeRevealScrollTop(
  currentScrollTop: number,
  viewportHeight: number,
  rowTop: number,
  rowHeight: number,
): number | null {
  if (rowTop >= 0 && rowTop + rowHeight <= viewportHeight) return null;
  return Math.max(0, currentScrollTop + rowTop - (viewportHeight - rowHeight) / 2);
}

/** Flattens expanded tree nodes into keyboard-friendly visual rows. */
export function flattenMusicReviewTree(
  nodes: readonly MusicReviewTreeNode[],
  expandedIds: ReadonlySet<string>,
  depth = 0,
): MusicReviewTreeRow[] {
  const rows: MusicReviewTreeRow[] = [];
  for (const node of nodes) {
    rows.push({ kind: "folder", depth, node });
    if (!expandedIds.has(node.id)) continue;
    rows.push(...node.directItems.map((item) => ({ kind: "item" as const, depth: depth + 1, item, folderId: node.id })));
    rows.push(...flattenMusicReviewTree(node.children, expandedIds, depth + 1));
  }
  return rows;
}

/** Lowercases a search without trimming it, so spaces the user typed must match; a blank search yields an empty query. */
export function musicReviewTreeQuery(search: string): string {
  return search.trim() ? search.toLocaleLowerCase() : "";
}

/** Lowercased searchable text per list entry; entries are immutable snapshots, so the cache follows their lifetime. */
const reviewTreeSearchText = new WeakMap<MusicItemListEntry, string>();

function reviewTreeItemMatches(item: MusicItemListEntry, query: string): boolean {
  let text = reviewTreeSearchText.get(item);
  if (text === undefined) {
    text = [item.title, item.artist, item.album, item.relativePath ?? ""].join("\n").toLocaleLowerCase();
    reviewTreeSearchText.set(item, text);
  }
  return text.includes(query);
}

function recordWholeFolderMatches(node: MusicReviewTreeNode, matchingItemIds: Map<string, readonly string[]>): void {
  matchingItemIds.set(node.id, node.itemIds);
  for (const child of node.children) recordWholeFolderMatches(child, matchingItemIds);
}

function reviewTreeNameMatches(node: MusicReviewTreeNode, query: string): boolean {
  return node.kind === "folder" && node.name.toLocaleLowerCase().includes(query);
}

/** Counts matching folders and tracks, each track once however many playlists hold it. */
function reviewTreeMatchCount(nodes: readonly MusicReviewTreeNode[], query: string): number {
  const itemIds = new Set<string>();
  let folderCount = 0;
  const visit = (node: MusicReviewTreeNode): void => {
    if (reviewTreeNameMatches(node, query)) folderCount += 1;
    for (const item of node.directItems) {
      if (reviewTreeItemMatches(item, query)) itemIds.add(item.id);
    }
    node.children.forEach(visit);
  };
  nodes.forEach(visit);
  return folderCount + itemIds.size;
}

interface ReviewTreeNodeSearchResult {
  rows: MusicReviewTreeRow[];
  itemIds: readonly string[];
}

function searchReviewTreeNode(
  node: MusicReviewTreeNode,
  query: string,
  depth: number,
  matchingItemIds: Map<string, readonly string[]>,
): ReviewTreeNodeSearchResult {
  if (reviewTreeNameMatches(node, query)) {
    recordWholeFolderMatches(node, matchingItemIds);
    return {
      rows: flattenMusicReviewTree([node], musicReviewTreeFolderIds([node]), depth),
      itemIds: node.itemIds,
    };
  }

  const matchingItems = node.directItems.filter((item) => reviewTreeItemMatches(item, query));
  const childResults = node.children.map((child) => searchReviewTreeNode(child, query, depth + 1, matchingItemIds));
  const matchingChildren = childResults.filter((result) => result.rows.length > 0);
  if (matchingItems.length === 0 && matchingChildren.length === 0) {
    return { rows: [], itemIds: [] };
  }
  const itemIds = uniqueItemIds(matchingItems, matchingChildren);
  matchingItemIds.set(node.id, itemIds);
  return {
    rows: [
      { kind: "folder", depth, node },
      ...matchingItems.map((item) => ({ kind: "item" as const, depth: depth + 1, item, folderId: node.id })),
      ...matchingChildren.flatMap((result) => result.rows),
    ],
    itemIds,
  };
}

/** Searches folders and track metadata for the search as typed, spaces included, while preserving ancestor rows as context. */
export function searchMusicReviewTree(
  nodes: readonly MusicReviewTreeNode[],
  search: string,
): MusicReviewTreeSearchResult {
  const matchingItemIds = new Map<string, readonly string[]>();
  const query = musicReviewTreeQuery(search);
  if (!query) return { rows: [], matchCount: 0, matchingItemIds };
  const results = nodes.map((node) => searchReviewTreeNode(node, query, 0, matchingItemIds));
  return {
    rows: results.flatMap((result) => result.rows),
    matchCount: reviewTreeMatchCount(nodes, query),
    matchingItemIds,
  };
}

/** Hides the rows nested under collapsed folders in an already flattened row list, such as search results. */
export function collapseMusicReviewTreeRows(
  rows: readonly MusicReviewTreeRow[],
  collapsedIds: ReadonlySet<string>,
): MusicReviewTreeRow[] {
  const visible: MusicReviewTreeRow[] = [];
  let hiddenBelowDepth: number | null = null;
  for (const row of rows) {
    if (hiddenBelowDepth !== null && row.depth > hiddenBelowDepth) continue;
    hiddenBelowDepth = row.kind === "folder" && collapsedIds.has(row.node.id) ? row.depth : null;
    visible.push(row);
  }
  return visible;
}

/** Toggles every descendant of a folder while preserving unrelated selections. */
export function toggleMusicReviewTreeSelection(
  selectedIds: ReadonlySet<string>,
  itemIds: readonly string[],
): Set<string> {
  const next = new Set(selectedIds);
  const allSelected = itemIds.length > 0 && itemIds.every((itemId) => next.has(itemId));
  for (const itemId of itemIds) {
    if (allSelected) next.delete(itemId);
    else next.add(itemId);
  }
  return next;
}
