import type { MusicTabService } from "$lib/api/music";
import type { MusicItemListEntry, MusicSourceCollection } from "$lib/music/library/contracts";
import {
  musicDeviceRootGroups,
  musicPathSegments,
  ONLINE_SOURCE_SERVICES,
  type MusicSourceLocalGroups,
} from "$lib/music/sources/browser";

export interface MusicReviewTreeNode {
  id: string;
  /** A heading only groups folders by where they come from: it cannot be selected and the search skips its name. */
  kind: "heading" | "folder";
  name: string;
  /** The online service whose songs the folder holds, or null for local music. */
  service: MusicTabService | null;
  itemIds: string[];
  directItems: MusicItemListEntry[];
  children: MusicReviewTreeNode[];
}

export type MusicReviewTreeRow =
  | { kind: "folder"; depth: number; node: MusicReviewTreeNode }
  | { kind: "item"; depth: number; item: MusicItemListEntry };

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

function freezeFolder(node: MutableNode, service: MusicTabService | null = null): MusicReviewTreeNode {
  const children = freezeFolders(node.children.values());
  const directItems = [...node.directItems].sort((left, right) => reviewTreeCollator.compare(left.title, right.title));
  return {
    id: node.id,
    kind: "folder",
    name: node.name,
    service,
    directItems,
    children,
    itemIds: [...directItems.map((item) => item.id), ...children.flatMap((child) => child.itemIds)],
  };
}

function heading(id: string, name: string, children: MusicReviewTreeNode[]): MusicReviewTreeNode[] {
  if (children.length === 0) return [];
  return [{ id, kind: "heading", name, service: null, directItems: [], children, itemIds: children.flatMap((child) => child.itemIds) }];
}

/**
 * Projects review items into one heading per device with its local folders, then the local files of no listed folder,
 * then the online services under their own heading. Every track has one place, so a folder linked on several devices
 * shows under this device, or under the first other device when this one has no folder for it.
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
  const services = ONLINE_SOURCE_SERVICES.map(({ itemKind, sourceType }) => ({
    itemKind,
    sourceType,
    node: folder(`review-service:${sourceType}`, names[sourceType]),
  }));
  for (const item of items) {
    const service = services.find(({ itemKind }) => itemKind === item.sourceKind);
    if (service) {
      service.node.directItems.push(item);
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
    ...heading("review-online", names.online, services
      .filter(({ node }) => emptyServices || hasTracks(node))
      .map(({ node, sourceType }) => freezeFolder(node, sourceType))),
  ];
}

/** Returns tracks in the same folder-first, title-sorted order shown by the review tree. */
export function musicReviewTreeItems(nodes: readonly MusicReviewTreeNode[]): MusicItemListEntry[] {
  const ordered: MusicItemListEntry[] = [];
  const visit = (entries: readonly MusicReviewTreeNode[]): void => {
    for (const node of entries) {
      ordered.push(...node.directItems);
      visit(node.children);
    }
  };
  visit(nodes);
  return ordered;
}

/** Returns track ids in the same folder-first, title-sorted order shown by the review tree. */
export function musicReviewTreeItemIds(nodes: readonly MusicReviewTreeNode[]): string[] {
  return musicReviewTreeItems(nodes).map((item) => item.id);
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

/** Finds the next unreviewed track in tree order, wrapping once and honoring session skips. */
export function nextPendingMusicReviewTreeItemId(
  nodes: readonly MusicReviewTreeNode[],
  currentItemId: string,
  skippedItemIds: ReadonlySet<string>,
): string | null {
  const ordered = musicReviewTreeItems(nodes);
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
): string | null {
  const orderedIds = musicReviewTreeItemIds(nodes);
  let anchorId = "";
  for (const itemId of orderedIds) {
    if (selectedItemIds.has(itemId)) anchorId = itemId;
  }
  return nextPendingMusicReviewTreeItemId(nodes, anchorId, selectedItemIds);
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
  const standaloneTrackLabels = tree.flatMap((node) => node.itemIds)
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

/** Returns the root-to-leaf folder path containing one review item. */
export function musicReviewTreeAncestorFolderIds(
  nodes: readonly MusicReviewTreeNode[],
  itemId: string,
): string[] {
  for (const node of nodes) {
    if (!node.itemIds.includes(itemId)) continue;
    const childPath = musicReviewTreeAncestorFolderIds(node.children, itemId);
    return [node.id, ...childPath];
  }
  return [];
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
    rows.push(...node.directItems.map((item) => ({ kind: "item" as const, depth: depth + 1, item })));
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

function reviewTreeMatchCount(node: MusicReviewTreeNode, query: string): number {
  return Number(reviewTreeNameMatches(node, query))
    + node.directItems.filter((item) => reviewTreeItemMatches(item, query)).length
    + node.children.reduce((total, child) => total + reviewTreeMatchCount(child, query), 0);
}

interface ReviewTreeNodeSearchResult extends MusicReviewTreeSearchResult {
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
      matchCount: reviewTreeMatchCount(node, query),
      matchingItemIds,
      itemIds: node.itemIds,
    };
  }

  const matchingItems = node.directItems.filter((item) => reviewTreeItemMatches(item, query));
  const childResults = node.children.map((child) => searchReviewTreeNode(child, query, depth + 1, matchingItemIds));
  const matchingChildren = childResults.filter((result) => result.rows.length > 0);
  if (matchingItems.length === 0 && matchingChildren.length === 0) {
    return { rows: [], matchCount: 0, matchingItemIds, itemIds: [] };
  }
  const itemIds = [
    ...matchingItems.map((item) => item.id),
    ...matchingChildren.flatMap((result) => result.itemIds),
  ];
  matchingItemIds.set(node.id, itemIds);
  return {
    rows: [
      { kind: "folder", depth, node },
      ...matchingItems.map((item) => ({ kind: "item" as const, depth: depth + 1, item })),
      ...matchingChildren.flatMap((result) => result.rows),
    ],
    matchCount: matchingItems.length
      + matchingChildren.reduce((total, result) => total + result.matchCount, 0),
    matchingItemIds,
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
    matchCount: results.reduce((total, result) => total + result.matchCount, 0),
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
