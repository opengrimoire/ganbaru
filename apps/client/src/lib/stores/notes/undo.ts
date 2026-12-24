import { notesUndoSnapshotOperations } from "$lib/notes/history/undo-operations";
import { isNotesEditConflict } from "$lib/api/notes/mutation";
import { createNotesCompoundPersistence, notesEditReferences, notesMergedSinceCaptureError } from "./compound-edits";
import type { NotesCompoundEditResult } from "$lib/api/notes/compound-edits";
import { reconcileNotesUndoSnapshot } from "$lib/notes/history/undo-compound";
import type { NotesPostMutationResult } from "$lib/notes/post-mutation";
import {
  clearNotesUndoState,
  loadNotesUndoState,
  saveNotesUndoState,
} from "$lib/api/notes";
import type { NotesTreeState } from "$lib/notes/blocks/tree";
import type { NotesDocumentSelection, NotesTextSelection } from "$lib/notes/editor/selection";
import {
  createNotesUndoSnapshot,
  createNotesUndoSnapshotForBlocks,
  parseNotesUndoStateJson,
  recordNotesUndoEntry,
  serializeNotesUndoState,
  trimNotesUndoStateToByteLimit,
  type NotesUndoEntry,
  type NotesUndoRecordOptions,
  type NotesUndoSnapshot,
  type NotesUndoState,
} from "$lib/notes/history/undo-history";
import type { NotesBlock, NotesChildDatabaseBlock } from "$lib/notes/types";

const EMPTY_UNDO_STATE: NotesUndoState = { undo: [], redo: [] };

/**
 * Idle time before undo history is saved. Typing pauses are shorter, so a burst saves once at
 * rest; leaving the page, hiding the window, and closing save at once.
 */
export const NOTES_UNDO_PERSIST_IDLE_MS = 2_000;

export interface NotesUndoControllerContext {
  loadUndoReferences?: (pageId: string, blockIds: readonly string[]) => Promise<NotesBlock[]>;
  readCanonicalRevision?: (id: string) => string | undefined;
  captureToken?: () => number;
  mergedSince?: (blockId: string, token: number) => boolean;
  acknowledgeCanonicalBlocks?: (blocks: readonly NotesBlock[]) => void;
  applyPostMutation: (result: NotesPostMutationResult) => void;
  enqueueEditorMutation: (mutation: () => Promise<void>) => Promise<void>;
  readSelectedPageId: () => string | null;
  readTreeState: () => NotesTreeState;
  loadPageTreeForUndo: (pageId: string) => Promise<void>;
  requestBlockFocus: (
    blockId: string | null,
    selection?: NotesTextSelection | null,
  ) => void;
  restoreDocumentSelection?: (pageId: string, selection: NotesDocumentSelection | null) => void;
  flushPendingMutations: () => Promise<void>;
  applyLocalSnapshot: (target: NotesUndoSnapshot, source: NotesUndoSnapshot) => void;
}

export interface NotesUndoController {
  persist: () => Promise<void>;
  dispose: () => void;
  reset: (pageId: string | null) => void;
  hydrate: (pageId: string | null) => Promise<void>;
  snapshot: (
    focusBlockId: string | null,
    extraBlocks?: readonly NotesBlock[],
    focusSelection?: NotesTextSelection | null,
  ) => NotesUndoSnapshot | null;
  snapshotBlocks: (
    focusBlockId: string | null,
    blockIds: readonly string[],
    extraBlocks?: readonly NotesBlock[],
    focusSelection?: NotesTextSelection | null,
    includeChildLists?: boolean,
  ) => NotesUndoSnapshot | null;
  record: (options: Omit<NotesUndoRecordOptions, "id">) => void;
  reconcileDatabaseIdentity: (block: NotesChildDatabaseBlock) => void;
  reconcileCanonicalBlocks: (blocks: readonly NotesBlock[]) => void;
  reconcileCompoundUndo: (result: NotesCompoundEditResult) => void;
  undo: () => Promise<boolean>;
  redo: () => Promise<boolean>;
  canUndo: () => boolean;
  canRedo: () => boolean;
}

function stackWithLimit(entries: readonly NotesUndoEntry[]): NotesUndoEntry[] {
  return entries.slice(-40);
}

/**
 * Create per-page Notes undo and redo history with SQLite-backed recovery state.
 */
export function createNotesUndoController(
  context: NotesUndoControllerContext,
): NotesUndoController {
  let state: NotesUndoState = EMPTY_UNDO_STATE;
  let hydratedPageId: string | null = null;
  let hydrateRequestId = 0;
  let persistTimer: ReturnType<typeof setTimeout> | null = null;
  let mutationChain = Promise.resolve();
  const pendingEntries = new Map<NotesUndoEntry, number>();
  /** When each snapshot was captured, so an entry knows whether a merge came after it. */
  const snapshotTokens = new WeakMap<NotesUndoSnapshot, number>();
  /** The earliest capture of each entry by ID; a coalesced entry keeps its first one. */
  const entryTokens = new Map<string, number>();

  function readToken(): number {
    return context.captureToken?.() ?? 0;
  }

  function withToken(snapshot: NotesUndoSnapshot | null): NotesUndoSnapshot | null {
    if (snapshot) snapshotTokens.set(snapshot, readToken());
    return snapshot;
  }

  /** The blocks an entry changes whose text a merge produced after the entry was captured. */
  function mergedSubjects(entry: NotesUndoEntry): Set<string> {
    const token = entryTokens.get(entry.id) ?? 0;
    const merged = new Set([...entry.before.blocks, ...entry.after.blocks].map(({ id }) => id)
      .filter((id) => context.mergedSince?.(id, token) ?? false));
    if (merged.size === 0) return merged;
    const operations = [
      ...notesUndoSnapshotOperations(entry.before, entry.after),
      ...notesUndoSnapshotOperations(entry.after, entry.before),
    ];
    const subjects = new Set(operations.flatMap((operation) => "block_id" in operation ? [operation.block_id] : []));
    return new Set([...merged].filter((id) => subjects.has(id)));
  }

  function isStale(entry: NotesUndoEntry): boolean {
    return mergedSubjects(entry).size > 0;
  }

  function retainedEntries(): NotesUndoEntry[] {
    return [...new Set([...state.undo, ...state.redo, ...pendingEntries.keys()])];
  }

  function persistPageId(): string | null {
    return state.undo.at(-1)?.after.pageId
      ?? state.redo.at(-1)?.before.pageId
      ?? hydratedPageId;
  }

  function cancelScheduledPersist(): boolean {
    if (!persistTimer) return false;
    clearTimeout(persistTimer);
    persistTimer = null;
    return true;
  }

  /** The recovery state of the current page as it stands now, or null when no page has history. */
  function captureRecovery(): { pageId: string; recovery: NotesUndoState } | null {
    const pageId = persistPageId();
    if (!pageId) return null;
    state = trimNotesUndoStateToByteLimit(state);
    // A later session has no record of the merge, so entries it refuses are not recovered.
    return {
      pageId,
      recovery: {
        undo: state.undo.filter((entry) => !isStale(entry)),
        redo: state.redo.filter((entry) => !isStale(entry)),
      },
    };
  }

  async function writeRecovery({ pageId, recovery }: { pageId: string; recovery: NotesUndoState }): Promise<void> {
    try {
      if (recovery.undo.length === 0 && recovery.redo.length === 0) {
        await clearNotesUndoState(pageId);
        return;
      }
      await saveNotesUndoState(pageId, serializeNotesUndoState(recovery));
    } catch (error) {
      console.warn("persist notes undo recovery state failed", error);
    }
  }

  async function persistNow(): Promise<void> {
    cancelScheduledPersist();
    const captured = captureRecovery();
    if (captured) await writeRecovery(captured);
  }

  /**
   * Saves history that is waiting for rest before it is lost: the page is left, the window is
   * hidden, or the controller is disposed. The state is captured at once, since leaving clears it,
   * and written after the block edits it refers to.
   */
  function persistScheduledNow(): Promise<void> {
    if (!cancelScheduledPersist()) return Promise.resolve();
    const captured = captureRecovery();
    if (!captured) return Promise.resolve();
    return context.flushPendingMutations().then(() => writeRecovery(captured))
      .catch((error: unknown) => console.warn("Notes history is waiting for unsaved edits", error));
  }

  function schedulePersist(): void {
    cancelScheduledPersist();
    persistTimer = setTimeout(() => {
      persistTimer = null;
      void context.flushPendingMutations().then(persistNow)
        .catch((error: unknown) => console.warn("Notes history is waiting for unsaved edits", error));
    }, NOTES_UNDO_PERSIST_IDLE_MS);
  }

  function persistWhenHidden(): void {
    if (document.visibilityState === "hidden") void persistScheduledNow();
  }
  const listensForHide = typeof document !== "undefined";
  if (listensForHide) document.addEventListener("visibilitychange", persistWhenHidden);

  async function hydrate(pageId: string | null): Promise<void> {
    const requestId = ++hydrateRequestId;
    hydratedPageId = pageId;
    const token = readToken();
    if (!pageId) {
      state = EMPTY_UNDO_STATE;
      return;
    }
    try {
      const stateJson = await loadNotesUndoState(pageId);
      if (requestId !== hydrateRequestId) return;
      state = stateJson
        ? trimNotesUndoStateToByteLimit(parseNotesUndoStateJson(stateJson))
        : EMPTY_UNDO_STATE;
      entryTokens.clear();
      for (const entry of [...state.undo, ...state.redo]) entryTokens.set(entry.id, token);
    } catch (error) {
      if (requestId !== hydrateRequestId) return;
      state = EMPTY_UNDO_STATE;
      await clearNotesUndoState(pageId).catch(() => undefined);
      console.warn("hydrate notes undo recovery state failed", error);
    }
  }

  function reset(pageId: string | null): void {
    // Opening another page saves the history of the one left. A reset of the same page starts a
    // new boundary, and closing a removed page has nothing to save.
    const leftPageId = persistPageId();
    if (pageId !== null && leftPageId !== null && leftPageId !== pageId) void persistScheduledNow();
    hydrateRequestId += 1;
    hydratedPageId = pageId;
    state = EMPTY_UNDO_STATE;
    pendingEntries.clear();
    entryTokens.clear();
  }

  function snapshot(
    focusBlockId: string | null,
    extraBlocks: readonly NotesBlock[] = [],
    focusSelection: NotesTextSelection | null = null,
  ): NotesUndoSnapshot | null {
    return withToken(createNotesUndoSnapshot(
      context.readSelectedPageId(),
      context.readTreeState(),
      focusBlockId,
      extraBlocks,
      focusSelection,
    ));
  }

  function snapshotBlocks(
    focusBlockId: string | null,
    blockIds: readonly string[],
    extraBlocks: readonly NotesBlock[] = [],
    focusSelection: NotesTextSelection | null = null,
    includeChildLists = true,
  ): NotesUndoSnapshot | null {
    return withToken(createNotesUndoSnapshotForBlocks(
      context.readSelectedPageId(),
      context.readTreeState(),
      focusBlockId,
      blockIds,
      extraBlocks,
      focusSelection,
      includeChildLists,
    ));
  }

  function record(options: Omit<NotesUndoRecordOptions, "id">): void {
    hydrateRequestId += 1;
    const open = state.undo.at(-1);
    // Typing after a merge starts its own entry, which can be undone, instead of growing one that cannot.
    if (open && open.groupKey !== null && isStale(open)) {
      state = { ...state, undo: [...state.undo.slice(0, -1), { ...open, groupKey: null }] };
    }
    const token = Math.min(...[options.before, options.after].map((snapshot) => (
      (snapshot ? snapshotTokens.get(snapshot) : undefined) ?? readToken()
    )));
    state = recordNotesUndoEntry(state, {
      ...options,
      id: crypto.randomUUID(),
    });
    const entry = state.undo.at(-1);
    if (entry) entryTokens.set(entry.id, Math.min(token, entryTokens.get(entry.id) ?? token));
    const retained = new Set(retainedEntries().map(({ id }) => id));
    for (const id of entryTokens.keys()) if (!retained.has(id)) entryTokens.delete(id);
    schedulePersist();
  }

  function applyEntry(entry: NotesUndoEntry, direction: "undo" | "redo"): void {
    if (isStale(entry)) {
      // Queued like the write it replaces, so the editor shows the changed-elsewhere notice and the local text stays.
      void context.enqueueEditorMutation(async () => { throw notesMergedSinceCaptureError(); })
        .catch((error: unknown) => console.warn(`notes ${direction} refusal failed`, error));
      return;
    }
    const target = direction === "undo" ? entry.before : entry.after;
    const source = direction === "undo" ? entry.after : entry.before;
    const operations = notesUndoSnapshotOperations(target, source);
    const anchorRevisions = new Map<string, string>();
    const expectedRevision = (id: string) => source.blocks.find((block) => block.id === id)?.edit_revision
      ?? target.blocks.find((block) => block.id === id)?.edit_revision
      ?? anchorRevisions.get(id)
      ?? context.readCanonicalRevision?.(id)
      ?? context.readTreeState().blocksById[id]?.edit_revision;
    const persist = operations.length === 0 ? async () => undefined : createNotesCompoundPersistence({
      readSelectedPageId: context.readSelectedPageId,
      blockById: (id) => context.readTreeState().blocksById[id],
      readBlocksById: () => context.readTreeState().blocksById,
      applyPostMutation: context.applyPostMutation,
      readCanonicalRevision: expectedRevision,
      reconcileCanonicalBlocks,
    }, direction, operations, [...target.blocks, ...source.blocks], () => notesUndoSnapshotOperations(target, source));
    context.applyLocalSnapshot(target, source);
    context.requestBlockFocus(target.focusBlockId, target.focusSelection);
    context.restoreDocumentSelection?.(target.pageId, target.documentSelection ?? null);
    pendingEntries.set(entry, (pendingEntries.get(entry) ?? 0) + 1);
    const releasePending = (): void => {
      const remaining = (pendingEntries.get(entry) ?? 1) - 1;
      if (remaining > 0) pendingEntries.set(entry, remaining);
      else pendingEntries.delete(entry);
    };
    let sent = false;
    const persistence = context.enqueueEditorMutation(async () => {
      const missing = notesEditReferences(notesUndoSnapshotOperations(target, source)).filter((id) => !expectedRevision(id));
      if (missing.length && context.loadUndoReferences) {
        for (const block of await context.loadUndoReferences(target.pageId, missing)) {
          if (block.edit_revision) anchorRevisions.set(block.id, block.edit_revision);
        }
      }
      try {
        // A request already sent is retried as it is: its revisions are from before any later merge.
        if (!sent && isStale(entry)) throw notesMergedSinceCaptureError();
        sent = true;
        await persist();
      } catch (error) {
        if (isNotesEditConflict(error)) releasePending();
        throw error;
      }
      releasePending();
    });
    mutationChain = persistence;
    void persistence
      .then(() => mutationChain === persistence ? persistNow() : undefined)
      .catch((error: unknown) => {
        console.warn(`notes ${direction} persistence failed`, error);
      });
  }

  /**
   * Refresh only concurrency tokens, retaining each historical payload for undo. A payload from before a merge keeps
   * its old token, because writing it on the merged revision would erase what the merge took.
   */
  function reconcileCanonicalBlocks(blocks: readonly NotesBlock[]): void {
    context.acknowledgeCanonicalBlocks?.(blocks);
    const revisions = new Map(blocks.map((block) => [block.id, block.edit_revision]));
    for (const entry of retainedEntries()) {
      const stale = mergedSubjects(entry);
      for (const snapshot of [entry.before, entry.after]) {
        for (const block of snapshot.blocks) {
          if (stale.has(block.id)) continue;
          const revision = revisions.get(block.id);
          if (revision) block.edit_revision = revision;
        }
      }
    }
    schedulePersist();
  }

  /** Complete only the historical boundaries associated with this committed native edit. */
  function reconcileCompoundUndo(result: NotesCompoundEditResult): void {
    const revisions = new Map(result.blocks.map((block) => [block.id, block.edit_revision]));
    const readRevision = (id: string) => revisions.get(id);
    for (const entry of retainedEntries()) {
      // The edit committed before the merge its result would hide, so the entry stays refused as it is.
      if (isStale(entry)) continue;
      if (entry.before.nativeEditId === result.operation_id) reconcileNotesUndoSnapshot(entry.before, result.before_blocks ?? [], result.before_placements ?? [], readRevision);
      if (entry.after.nativeEditId === result.operation_id) reconcileNotesUndoSnapshot(entry.after, result.blocks, result.placements, readRevision);
    }
    schedulePersist();
  }

  /** Attach canonical database identities without changing historical titles. */
  function reconcileDatabaseIdentity(database: NotesChildDatabaseBlock): void {
    const reconcile = (snapshot: NotesUndoSnapshot): void => {
      snapshot.blocks = snapshot.blocks.map((block) => block.id === database.id && block.type === "child_database"
        ? { ...block, child_database: { ...block.child_database,
          database_id: database.child_database.database_id,
          data_source_id: database.child_database.data_source_id,
          view_id: database.child_database.view_id,
        } } : block);
    };
    // Queued undo writes reference these internal snapshots until persistence finishes.
    for (const entry of retainedEntries()) {
      reconcile(entry.before);
      reconcile(entry.after);
    }
    schedulePersist();
  }

  async function undo(): Promise<boolean> {
    const entry = state.undo.at(-1);
    if (!entry) return false;
    state = {
      undo: state.undo.slice(0, -1),
      redo: stackWithLimit([...state.redo, entry]),
    };
    applyEntry(entry, "undo");
    return true;
  }

  async function redo(): Promise<boolean> {
    const entry = state.redo.at(-1);
    if (!entry) return false;
    state = {
      undo: stackWithLimit([...state.undo, entry]),
      redo: state.redo.slice(0, -1),
    };
    applyEntry(entry, "redo");
    return true;
  }

  return {
    persist: persistNow,
    dispose: () => {
      if (listensForHide) document.removeEventListener("visibilitychange", persistWhenHidden);
      void persistScheduledNow();
      hydrateRequestId += 1;
      pendingEntries.clear();
    },
    reset,
    hydrate,
    snapshot,
    snapshotBlocks,
    record,
    reconcileDatabaseIdentity,
    reconcileCanonicalBlocks,
    reconcileCompoundUndo,
    undo,
    redo,
    canUndo: () => state.undo.length > 0,
    canRedo: () => state.redo.length > 0,
  };
}
