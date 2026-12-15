import { listQuickNotes, listQuickNoteTags } from "$lib/api/quick-notes";
import type {
  QuickNote,
  QuickNotesCollection,
  QuickNotesWindow,
  QuickNoteTag,
} from "$lib/quick-notes/types";

export interface QuickNotesInitialSnapshot {
  tags: QuickNoteTag[];
  window: QuickNotesWindow;
}

let cachedTags: QuickNoteTag[] | null = null;
let cachedWindow: QuickNotesWindow | null = null;
const cachedViews = new Map<string, QuickNotesWindow>();
let preloadPromise: Promise<QuickNotesInitialSnapshot> | null = null;
let cacheEpoch = 0;
/** Whether this window has held the All view, so it opens Quick notes and keeps the snapshot current. */
let residentInUse = false;
let refreshTimer: ReturnType<typeof setTimeout> | null = null;

/**
 * Quiet period after the last change before the snapshot is read again, so a burst of changes costs one read while a
 * reopen right after an edit still finds a current snapshot.
 */
export const QUICK_NOTES_SNAPSHOT_REFRESH_QUIET_MS = 100;

function viewKey(collection: QuickNotesCollection, tagId: string | null): string {
  return collection === "active" ? `active:${tagId ?? "all"}` : collection;
}

function copyWindow(window: QuickNotesWindow): QuickNotesWindow {
  return { notes: [...window.notes], nextCursor: window.nextCursor };
}

function snapshot(): QuickNotesInitialSnapshot | null {
  if (!cachedTags || !cachedWindow) return null;
  return {
    tags: [...cachedTags],
    window: copyWindow(cachedWindow),
  };
}

/** Returns the current resident Quick notes startup snapshot, if ready. */
export function readQuickNotesInitialSnapshot(): QuickNotesInitialSnapshot | null {
  return snapshot();
}

/** Starts one shared initial All-view read for the title-bar Quick notes panel. */
export function preloadQuickNotesInitialSnapshot(): Promise<QuickNotesInitialSnapshot> {
  const current = snapshot();
  if (current) return Promise.resolve(current);
  if (preloadPromise) return preloadPromise;
  const requestEpoch = cacheEpoch;
  const request = Promise.all([
    listQuickNoteTags(),
    listQuickNotes("active", "", null, null),
  ]).then(([tags, window]): Promise<QuickNotesInitialSnapshot> | QuickNotesInitialSnapshot => {
    if (requestEpoch !== cacheEpoch) {
      preloadPromise = null;
      return preloadQuickNotesInitialSnapshot();
    }
    cachedTags = [...tags];
    cacheQuickNotesViewWindow("active", null, window);
    return snapshot()!;
  });
  preloadPromise = request;
  void request.then(
    () => { if (preloadPromise === request) preloadPromise = null; },
    () => { if (preloadPromise === request) preloadPromise = null; },
  );
  return request;
}

/** Refreshes the cached tag portion after a canonical tag read. */
export function cacheQuickNoteTags(tags: readonly QuickNoteTag[]): void {
  cachedTags = [...tags];
}

/** Refreshes the cached All-view window after a canonical collection read. */
export function cacheQuickNotesAllWindow(window: QuickNotesWindow): void {
  cacheQuickNotesViewWindow("active", null, window);
}

/**
 * A saved change that keeps every note in its collection and its place there, such as a color or reminder change.
 * `movesBetweenTags` marks a tag change, which can move notes into or out of a tag view, and `reordersArchive` a change
 * to the last change time, which orders Archive.
 */
export interface QuickNotesResidentPatch {
  apply: (notes: readonly QuickNote[]) => QuickNote[];
  movesBetweenTags: boolean;
  reordersArchive: boolean;
}

/**
 * Applies a saved change to the resident views instead of dropping them, so the next open neither waits on a read nor
 * needs a refresh. A view the change can reorder or change the members of is dropped instead.
 */
export function patchQuickNotesInitialSnapshot(patch: QuickNotesResidentPatch): void {
  // A read already in flight started before the change, so its result must not land.
  cacheEpoch += 1;
  for (const [key, window] of [...cachedViews]) {
    const tagView = key.startsWith("active:") && key !== viewKey("active", null);
    if ((patch.movesBetweenTags && tagView) || (patch.reordersArchive && key === viewKey("archive", null))) {
      cachedViews.delete(key);
      continue;
    }
    const next = { notes: patch.apply(window.notes), nextCursor: window.nextCursor };
    cachedViews.set(key, next);
    if (cachedWindow === window) cachedWindow = next;
  }
}

/** Returns a resident non-search collection window when it has been visited. */
export function readQuickNotesViewWindow(
  collection: QuickNotesCollection,
  tagId: string | null,
): QuickNotesWindow | null {
  const window = cachedViews.get(viewKey(collection, tagId));
  return window ? copyWindow(window) : null;
}

/** Caches one bounded non-search collection window for instant view revisits. */
export function cacheQuickNotesViewWindow(
  collection: QuickNotesCollection,
  tagId: string | null,
  window: QuickNotesWindow,
): void {
  const copy = copyWindow(window);
  cachedViews.set(viewKey(collection, tagId), copy);
  if (collection === "active" && tagId === null) {
    cachedWindow = copy;
    residentInUse = true;
  }
}

/**
 * Drops resident data after a mutation so the next read cannot reuse stale notes, then reads the snapshot again once
 * changes go quiet, in a window that has used it, so the next open does not wait on a read.
 */
export function invalidateQuickNotesInitialSnapshot(): void {
  cacheEpoch += 1;
  cachedTags = null;
  cachedWindow = null;
  cachedViews.clear();
  if (residentInUse) scheduleSnapshotRefresh();
}

function scheduleSnapshotRefresh(): void {
  if (refreshTimer !== null) clearTimeout(refreshTimer);
  refreshTimer = setTimeout(() => {
    refreshTimer = null;
    if (snapshot()) return;
    void preloadQuickNotesInitialSnapshot().catch((error: unknown) => {
      console.warn("Refreshing the Quick notes snapshot failed", error);
    });
  }, QUICK_NOTES_SNAPSHOT_REFRESH_QUIET_MS);
}

/** Forgets every resident view and stops a pending refresh, as in a window that never opened Quick notes. */
export function resetQuickNotesInitialSnapshot(): void {
  if (refreshTimer !== null) clearTimeout(refreshTimer);
  refreshTimer = null;
  residentInUse = false;
  invalidateQuickNotesInitialSnapshot();
}
