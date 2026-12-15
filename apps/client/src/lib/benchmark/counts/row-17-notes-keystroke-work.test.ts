// @vitest-environment jsdom

/**
 * Row 17: work one Notes keystroke does on a 5,000-block page and on a 50-block page.
 *
 * Wires the real Notes editor modules the way the editor session does: the tree projection holds the loaded page,
 * block persistence applies and debounces the edit, the undo controller captures the before and after snapshots, and
 * the rich-text block actions run `updateBlockText`, the call the editor makes for each typed character. The counting
 * IPC mock answers only the database URL and the undo history write a closed page makes, so any other native call
 * shows up as unhandled.
 *
 * Counted units, per keystroke:
 * - `blocksByIdEntriesCopied`: block entries the tree projection copies by reference into its new `blocksById`.
 * - `parentListsRead` and `childIdsRead`: entries the undo snapshots read from the tree's child lists to find the
 *   lists that hold the edited block.
 * - `snapshotChildIdsCopied`: child IDs the two undo snapshots copy.
 *
 * Before NO4, a keystroke on the 5,000-block outline copied 4,999 block entries and read 2,002 parent lists and 10,002
 * child IDs (49, 22, and 102 on the 50-block outline). Now it copies none and reads 2 lists and 10 IDs on both. A
 * page without nesting still reads and copies its whole sibling list.
 */
import { afterEach, describe, expect, it } from "vitest";
import { installCountingIpc, settle, type CountingIpc } from "$lib/benchmark/bench-kit/ipc";
import { medianTime, reportCount, reportTiming } from "$lib/benchmark/bench-kit/timer";
import { countReads, createWorkCounter, sharedEntries, type WorkCounter } from "$lib/benchmark/bench-kit/work";
import { createNotesPageFixture, type NotesPageFixture } from "$lib/benchmark/bench-kit/fixtures/notes";
import { dbUrlHandlers } from "$lib/benchmark/bench-kit/fixtures/quick-notes";
import { blockPlainText } from "$lib/notes/blocks/factory";
import type { NotesTreeState } from "$lib/notes/blocks/tree";
import type { NotesUndoSnapshot } from "$lib/notes/history/undo-history";
import { createNotesRichTextBlockActions } from "$lib/stores/notes/block-actions/rich-text";
import { createNotesBlockPersistence } from "$lib/stores/notes/persistence";
import { NotesTreeProjectionController } from "$lib/stores/notes/tree-projection.svelte";
import { createNotesUndoController } from "$lib/stores/notes/undo";

const LARGE_PAGE = 5_000;
const SMALL_PAGE = 50;
/** Long enough that no debounced block save fires during a bench; a bench types for well under the undo idle delay. */
const SAVE_DEBOUNCE_MS = 600_000;
/** Closing a page writes its undo history; nothing else may reach the native side. */
const closeHandlers = { ...dbUrlHandlers, notes_save_undo_state: () => null };
/** Pages each test opens and closes. */
const PAGES_PER_TEST = 2;

interface KeystrokeWork {
  blocksByIdEntriesCopied: number;
  parentListsRead: number;
  childIdsRead: number;
  snapshotChildIdsCopied: number;
  undoSnapshots: number;
}

interface NotesEditorHarness {
  type(blockId: string, character: string): Promise<void>;
  /** Run one keystroke while counting the work it does. */
  measure(blockId: string, character: string): Promise<KeystrokeWork>;
  dispose(): void;
}

function countedTree(state: NotesTreeState, counter: WorkCounter): NotesTreeState {
  return {
    blocksById: state.blocksById,
    childIdsByParentId: countReads(state.childIdsByParentId, "parentLists", counter, {
      wrap: (value) => (Array.isArray(value) ? countReads(value, "childIds", counter) : value),
    }),
  };
}

function snapshotChildIds(snapshot: NotesUndoSnapshot | null): number {
  if (!snapshot) return 0;
  return Object.values(snapshot.childIdsByParentId).reduce((total, ids) => total + ids.length, 0);
}

/** The editor session's wiring of projection, persistence, undo, and rich-text actions for one open page. */
function openPage(fixture: NotesPageFixture): NotesEditorHarness {
  const readSelectedPageId = (): string => fixture.pageId;
  const counter = createWorkCounter();
  let counting = false;
  let snapshots: (NotesUndoSnapshot | null)[] = [];

  const projection = new NotesTreeProjectionController({ readSelectedPageId });
  projection.setLoadedPage(fixture.loaded);
  const persistence = createNotesBlockPersistence({
    readBlock: (blockId) => projection.blocksById[blockId],
    beforeSave: async () => undefined,
    replaceBlock: (block) => projection.replaceBlock(block),
    setLoadError: () => undefined,
    currentPageId: readSelectedPageId,
    debounceMs: SAVE_DEBOUNCE_MS,
  });
  projection.setLocalChangeMarker(persistence.markBlockLocallyChanged);
  const applyPostMutation = projection.applyPostMutation.bind(projection);
  const undo = createNotesUndoController({
    readCanonicalRevision: persistence.readCanonicalRevision,
    captureToken: persistence.captureToken,
    mergedSince: persistence.mergedSince,
    acknowledgeCanonicalBlocks: persistence.acknowledgeCanonicalBlocks,
    applyPostMutation,
    enqueueEditorMutation: persistence.enqueueEditorMutation,
    readSelectedPageId,
    readTreeState: () => (counting ? countedTree(projection.treeState(), counter) : projection.treeState()),
    loadPageTreeForUndo: async () => undefined,
    requestBlockFocus: () => undefined,
    flushPendingMutations: persistence.flushPendingBlockSaves,
    applyLocalSnapshot: (target, source) => projection.applyLocalUndoSnapshot(target, source),
  });
  undo.reset(fixture.pageId);
  const actions = createNotesRichTextBlockActions({
    readSelectedPageId,
    blockById: (blockId) => projection.blocksById[blockId],
    applyPostMutation,
    readBlocksById: () => projection.blocksById,
    readCanonicalRevision: persistence.readCanonicalRevision,
    captureToken: persistence.captureToken,
    mergedSince: persistence.mergedSince,
    reconcileCanonicalBlocks: undo.reconcileCanonicalBlocks,
    reconcileCompoundUndo: undo.reconcileCompoundUndo,
    enqueueEditorMutation: persistence.enqueueEditorMutation,
    localApplyBlockUpdate: persistence.localApplyBlockUpdate,
    scheduleBlockSave: persistence.scheduleBlockSave,
    saveBlockNow: persistence.saveBlockNow,
    flushBlockSave: persistence.flushBlockSave,
    refreshOpenLinks: async () => undefined,
    hasPendingOptimisticWrite: () => false,
    createUndoSnapshot: undo.snapshot,
    createUndoSnapshotForBlocks: (focusBlockId, blockIds, extraBlocks, focusSelection) => {
      const snapshot = undo.snapshotBlocks(focusBlockId, blockIds, extraBlocks, focusSelection);
      if (counting) snapshots.push(snapshot);
      return snapshot;
    },
    recordUndo: undo.record,
  });

  async function type(blockId: string, character: string): Promise<void> {
    const block = projection.blocksById[blockId];
    if (!block) throw new Error(`Notes bench block ${blockId} is not loaded`);
    const text = `${blockPlainText(block)}${character}`;
    await actions.updateBlockText(blockId, text, { start: text.length, end: text.length });
  }

  return {
    type,
    async measure(blockId, character) {
      counter.reset();
      snapshots = [];
      const before = projection.blocksById;
      counting = true;
      try {
        await type(blockId, character);
      } finally {
        counting = false;
      }
      return {
        blocksByIdEntriesCopied: sharedEntries(before, projection.blocksById),
        parentListsRead: counter.get("parentLists"),
        childIdsRead: counter.get("childIds"),
        snapshotChildIdsCopied: snapshots.reduce((total, snapshot) => total + snapshotChildIds(snapshot), 0),
        undoSnapshots: snapshots.length,
      };
    },
    dispose() {
      undo.dispose();
      persistence.discardPendingEditorWrites();
    },
  };
}

/** A child paragraph in the middle section, so the scan for its list stops neither first nor last. */
function middleChildId(fixture: NotesPageFixture): string {
  const rootId = fixture.rootIds[Math.floor(fixture.rootIds.length / 2)];
  const child = fixture.blocks.find((block) => block.parent.type === "block_id" && block.parent.block_id === rootId);
  if (!child) throw new Error("Notes bench section has no child paragraph");
  return child.id;
}

/** The root paragraph in the middle of a page without nesting. */
function middleRootId(fixture: NotesPageFixture): string {
  return fixture.rootIds[Math.floor(fixture.rootIds.length / 2)];
}

async function measurePage(
  label: string,
  fixture: NotesPageFixture,
  pickBlock: (fixture: NotesPageFixture) => string,
): Promise<KeystrokeWork> {
  const editor = openPage(fixture);
  const blockId = pickBlock(fixture);
  try {
    const work = await editor.measure(blockId, "a");
    const timing = await medianTime(label, (index) => editor.type(blockId, String.fromCharCode(98 + (index % 20))), {
      runs: 15,
      warmup: 3,
    });
    reportTiming(timing, { blocks: fixture.blocks.length });
    reportCount(label, { blocks: fixture.blocks.length, parents: fixture.parentCount, ...work });
    return work;
  } finally {
    editor.dispose();
  }
}

describe("row 17: Notes keystroke work", () => {
  let ipc: CountingIpc;

  afterEach(async () => {
    await settle();
    // Keystrokes reach no native command; each closed page writes its undo history once.
    expect(ipc.calls("notes_save_undo_state")).toBe(PAGES_PER_TEST);
    expect(ipc.calls()).toBe(
      ipc.calls("notes_save_undo_state") + ipc.calls("read_benchmark_state") + ipc.calls("select_database_target"),
    );
    expect(ipc.unhandled()).toEqual([]);
    ipc.dispose();
  });

  it("copies and scans the same work on an outline of sections at any page size", async () => {
    ipc = installCountingIpc(closeHandlers);
    const large = await measurePage(
      "row 17 keystroke, 5000-block outline",
      createNotesPageFixture({ blockCount: LARGE_PAGE }),
      middleChildId,
    );
    const small = await measurePage(
      "row 17 keystroke, 50-block outline",
      createNotesPageFixture({ blockCount: SMALL_PAGE }),
      middleChildId,
    );

    // The projection updates the edited block in place, and each snapshot reads only the edited block's section.
    const constant = {
      blocksByIdEntriesCopied: 0,
      parentListsRead: 2,
      childIdsRead: 10,
      snapshotChildIdsCopied: 8,
      undoSnapshots: 2,
    };
    expect(large).toEqual(constant);
    expect(small).toEqual(constant);
  });

  it("copies the whole sibling list into both undo snapshots on a page without nesting", async () => {
    ipc = installCountingIpc(closeHandlers);
    const large = await measurePage(
      "row 17 keystroke, 5000-block flat page",
      createNotesPageFixture({ blockCount: LARGE_PAGE, childrenPerRoot: 0 }),
      middleRootId,
    );
    const small = await measurePage(
      "row 17 keystroke, 50-block flat page",
      createNotesPageFixture({ blockCount: SMALL_PAGE, childrenPerRoot: 0 }),
      middleRootId,
    );

    reportCount("row 17 flat ratio 5000/50", {
      childIdsRead: (large.childIdsRead / small.childIdsRead).toFixed(2),
      snapshotChildIdsCopied: (large.snapshotChildIdsCopied / small.snapshotChildIdsCopied).toFixed(2),
    });
    // Each snapshot reads the page list up to the edited block, then copies all of it.
    expect(large).toEqual({
      blocksByIdEntriesCopied: 0,
      parentListsRead: 2,
      childIdsRead: 15_002,
      snapshotChildIdsCopied: 10_000,
      undoSnapshots: 2,
    });
    expect(small).toEqual({
      blocksByIdEntriesCopied: 0,
      parentListsRead: 2,
      childIdsRead: 152,
      snapshotChildIdsCopied: 100,
      undoSnapshots: 2,
    });
    expect(large.snapshotChildIdsCopied / small.snapshotChildIdsCopied).toBe(100);
  });
});
