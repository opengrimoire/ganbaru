import { createNotesCompoundTestAdapter } from "./compound-edits.test-helpers";
import type { NotesCompoundEdit } from "$lib/api/notes/compound-edits";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  blockPlainText,
  createBlockWrite,
} from "$lib/notes/blocks/factory";
import { buildNotesChildIdsByParent, type NotesTreeState } from "$lib/notes/blocks/tree";
import type { NotesTextSelection } from "$lib/notes/editor/selection";
import {
  createNotesUndoSnapshotForBlocks,
  type NotesUndoSnapshot,
} from "$lib/notes/history/undo-history";
import { notesUndoSnapshotOperations } from "$lib/notes/history/undo-operations";
import type { NotesBlock, NotesChildDatabaseBlock, NotesParent } from "$lib/notes/types";
import { createNotesUndoController, NOTES_UNDO_PERSIST_IDLE_MS } from "./undo";

const notesApi = vi.hoisted(() => ({
  clearNotesUndoState: vi.fn(async () => undefined),
  loadNotesUndoState: vi.fn(async () => null),
  moveNotesBlock: vi.fn(async () => undefined),
  saveNotesUndoState: vi.fn(async () => undefined),
  trashNotesBlock: vi.fn(async () => undefined),
  updateNotesBlock: vi.fn(async () => undefined),
}));

vi.mock("$lib/api/notes", () => notesApi);
let compoundAdapter = createNotesCompoundTestAdapter(notesApi);
vi.mock("$lib/api/notes/compound-edits", () => ({ applyNotesCompoundEdit: (request: NotesCompoundEdit) => compoundAdapter(request) }));

const blockId = "00000000-0000-4000-8000-000000000001";
const secondBlockId = "00000000-0000-4000-8000-000000000003";
const pageId = "00000000-0000-4000-8000-000000000002";
const parent: NotesParent = { type: "page_id", page_id: pageId };

function paragraph(text: string, id = blockId): NotesBlock {
  const write = createBlockWrite(id, "paragraph", text);
  if (write.type !== "paragraph") throw new Error("expected paragraph write");
  return {
    object: "block", edit_revision: "0".repeat(64),
    id: write.id,
    parent,
    created_time: "2026-07-10T12:00:00.000Z",
    last_edited_time: "2026-07-10T12:00:00.000Z",
    has_children: false,
    in_trash: false,
    archived: false,
    source_provider: null,
    source_object_id: null,
    source_last_edited_time: null,
    type: "paragraph",
    paragraph: write.paragraph,
  };
}

function tree(block: NotesBlock): NotesTreeState {
  return {
    blocksById: { [block.id]: block },
    childIdsByParentId: buildNotesChildIdsByParent([block]),
  };
}

function treeFromBlocks(blocks: readonly NotesBlock[]): NotesTreeState {
  return {
    blocksById: Object.fromEntries(blocks.map((block) => [block.id, block])),
    childIdsByParentId: buildNotesChildIdsByParent(blocks),
  };
}

describe("notes undo controller", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    compoundAdapter = createNotesCompoundTestAdapter(notesApi);
  });
  it("undoes one changed row without rewriting hundreds of unchanged siblings", async () => {
    const unchanged = Array.from({ length: 600 }, (_, index) => paragraph(`Unchanged ${index}`, `10000000-0000-4000-8000-${String(index).padStart(12, "0")}`));
    const beforeBlocks = [paragraph("Before"), ...unchanged];
    const afterBlocks = [paragraph("After"), ...unchanged];
    let currentTree = treeFromBlocks(afterBlocks);
    const requests: NotesCompoundEdit[] = [];
    const adapter = compoundAdapter;
    compoundAdapter = async (request) => { requests.push(request); return adapter(request); };
    let persisted = Promise.resolve();
    const controller = createNotesUndoController({
      applyPostMutation: () => undefined,
      enqueueEditorMutation: (mutation) => { persisted = mutation(); return persisted; },
      readSelectedPageId: () => pageId,
      readTreeState: () => currentTree,
      loadPageTreeForUndo: async () => undefined,
      requestBlockFocus: () => undefined,
      flushPendingMutations: async () => undefined,
      applyLocalSnapshot: (target) => { currentTree = treeFromBlocks(target.blocks); },
    });
    const ids = beforeBlocks.map((block) => block.id);
    controller.record({ kind: "update",
      before: createNotesUndoSnapshotForBlocks(pageId, treeFromBlocks(beforeBlocks), blockId, ids),
      after: createNotesUndoSnapshotForBlocks(pageId, currentTree, blockId, ids),
    });
    await controller.undo();
    await persisted;
    expect(requests).toHaveLength(1);
    expect(requests[0].operations).toEqual([{ type: "update", block_id: blockId, update: { type: "paragraph", paragraph: expect.objectContaining({ rich_text: expect.any(Array) }) } }]);
    expect(Object.keys(requests[0].expected_blocks)).toEqual([blockId]);
    expect(notesApi.moveNotesBlock).not.toHaveBeenCalled();
    controller.dispose();
  });
  it("reverses a move between pages with its historical reviewed revision", async () => {
    const destinationPage = "00000000-0000-4000-8000-000000000009";
    const original = paragraph("Moved");
    const moved = { ...original, parent: { type: "page_id" as const, page_id: destinationPage }, edit_revision: "2".repeat(64) };
    const snapshots = {
      before: { pageId, blocks: [original], childIdsByParentId: { [pageId]: [blockId] }, focusBlockId: blockId, focusSelection: null },
      after: { pageId, blocks: [moved], childIdsByParentId: { [destinationPage]: [blockId] }, focusBlockId: null, focusSelection: null },
    };
    let received: NotesCompoundEdit | undefined;
    let persisted = Promise.resolve();
    const adapter = compoundAdapter;
    compoundAdapter = async (request) => { received = request; return adapter(request); };
    const controller = createNotesUndoController({
      applyPostMutation: () => undefined,
      enqueueEditorMutation: (mutation) => { persisted = mutation(); return persisted; },
      readSelectedPageId: () => pageId, readTreeState: () => tree(moved),
      readCanonicalRevision: () => "9".repeat(64),
      loadPageTreeForUndo: async () => undefined, requestBlockFocus: () => undefined,
      flushPendingMutations: async () => undefined, applyLocalSnapshot: () => undefined,
    });
    controller.record({ kind: "move", ...snapshots });
    await controller.undo();
    await persisted;
    expect(received?.expected_blocks[blockId]).toBe("2".repeat(64));
    expect(received?.operations).toEqual([{ type: "move_between_pages", block_id: blockId, source_page_id: destinationPage, destination_page_id: pageId, request: { parent, after: null, before: null } }]);
    controller.dispose();
  });
  it("enriches queued undo from a hidden-child preimage even after a new edit clears redo", async () => {
    const childId = "00000000-0000-4000-8000-000000000004";
    const editId = "00000000-0000-4000-8000-000000000005";
    const source = paragraph("Source");
    const target = paragraph("Target", secondBlockId);
    const hidden = { ...paragraph("Hidden", childId), parent: { type: "block_id" as const, block_id: blockId } };
    const moved = { ...hidden, parent: { type: "block_id" as const, block_id: secondBlockId }, edit_revision: "2".repeat(64) };
    const before = createNotesUndoSnapshotForBlocks(pageId, treeFromBlocks([source, target]), blockId, [blockId, secondBlockId])!;
    const after = createNotesUndoSnapshotForBlocks(pageId, treeFromBlocks([target]), secondBlockId, [secondBlockId])!;
    before.nativeEditId = editId;
    after.nativeEditId = editId;
    const queued: Array<() => Promise<void>> = [];
    const requests: NotesCompoundEdit[] = [];
    const adapter = compoundAdapter;
    compoundAdapter = async (request) => { requests.push(request); return adapter(request); };
    const controller = createNotesUndoController({
      applyPostMutation: () => undefined,
      enqueueEditorMutation: (mutation) => { queued.push(mutation); return Promise.resolve(); },
      readSelectedPageId: () => pageId, readTreeState: () => treeFromBlocks([source, target]),
      loadPageTreeForUndo: async () => undefined, requestBlockFocus: () => undefined,
      flushPendingMutations: async () => undefined, applyLocalSnapshot: () => undefined,
    });
    controller.record({ kind: "delete", before, after });
    await controller.undo();
    controller.record({ kind: "typing", before: after, after: createNotesUndoSnapshotForBlocks(pageId, treeFromBlocks([paragraph("Typed", secondBlockId)]), secondBlockId, [secondBlockId]) });
    controller.reconcileCompoundUndo({ operation_id: editId, page_id: pageId, databases: [],
      before_blocks: [source, target, hidden], before_placements: [{ blockId: childId, parent: hidden.parent, after: null }],
      blocks: [{ ...source, in_trash: true, edit_revision: "2".repeat(64) }, target, moved],
      placements: [{ blockId: childId, parent: moved.parent, after: null }],
    });
    await queued[0]();
    expect(requests[0].expected_blocks[childId]).toBe("2".repeat(64));
    expect(requests[0].operations).toContainEqual({ type: "move", block_id: childId, request: { parent: hidden.parent, after: null, before: null } });
    expect(requests[0].operations).not.toContainEqual({ type: "trash", block_id: childId, in_trash: true });
    controller.dispose();
  });
  it("loads only a missing sibling anchor before replaying its historical placement", async () => {
    const moved = paragraph("Moved");
    const anchor = { ...paragraph("Unloaded anchor", secondBlockId), edit_revision: "2".repeat(64) };
    const before = { pageId, blocks: [moved], childIdsByParentId: { [pageId]: [blockId, secondBlockId] }, focusBlockId: blockId, focusSelection: null };
    const after = { ...before, childIdsByParentId: { [pageId]: [secondBlockId, blockId] } };
    const loadUndoReferences = vi.fn(async () => [anchor]);
    let request: NotesCompoundEdit | undefined;
    let persisted = Promise.resolve();
    const adapter = compoundAdapter;
    compoundAdapter = async (value) => { request = value; return adapter(value); };
    const controller = createNotesUndoController({
      loadUndoReferences, applyPostMutation: () => undefined,
      enqueueEditorMutation: (mutation) => { persisted = mutation(); return persisted; },
      readSelectedPageId: () => pageId, readTreeState: () => tree(moved),
      loadPageTreeForUndo: async () => undefined, requestBlockFocus: () => undefined,
      flushPendingMutations: async () => undefined, applyLocalSnapshot: () => undefined,
    });
    controller.record({ kind: "move", before, after });
    await controller.undo();
    await persisted;
    expect(loadUndoReferences).toHaveBeenCalledWith(pageId, [secondBlockId]);
    expect(request?.expected_blocks[secondBlockId]).toBe("2".repeat(64));
    controller.dispose();
  });
  it("removes internal table rows before converting their parent back to prose", async () => {
    const original = paragraph("Before");
    const table = { ...original, type: "table" as const, table: { table_width: 2, has_column_header: false, has_row_header: false } };
    const row = { ...paragraph("", secondBlockId), parent: { type: "block_id" as const, block_id: blockId }, type: "table_row" as const, table_row: { cells: [[], []] } };
    const requests: NotesCompoundEdit[] = [];
    const adapter = compoundAdapter;
    compoundAdapter = async (request) => { requests.push(request); return adapter(request); };
    let persisted = Promise.resolve();
    const controller = createNotesUndoController({
      applyPostMutation: () => undefined,
      enqueueEditorMutation: (mutation) => { persisted = mutation(); return persisted; },
      readSelectedPageId: () => pageId, readTreeState: () => treeFromBlocks([table, row]),
      loadPageTreeForUndo: async () => undefined, requestBlockFocus: () => undefined,
      flushPendingMutations: async () => undefined, applyLocalSnapshot: () => undefined,
    });
    controller.record({ kind: "convert",
      before: createNotesUndoSnapshotForBlocks(pageId, tree(original), blockId, [blockId]),
      after: createNotesUndoSnapshotForBlocks(pageId, treeFromBlocks([table, row]), blockId, [blockId, secondBlockId]),
    });
    await controller.undo();
    await persisted;
    expect(requests[0].operations.map((operation) => operation.type)).toEqual(["trash", "update"]);
    expect(requests[0].operations[0]).toEqual({ type: "trash", block_id: secondBlockId, in_trash: true });
    controller.dispose();
  });
  it("restores canonical database identities even when undo and redo were queued before creation finished", async () => {
    notesApi.updateNotesBlock.mockClear();
    const optimistic: NotesChildDatabaseBlock = { ...paragraph("", secondBlockId), type: "child_database", child_database: { title: "Historical title" } };
    const canonical: NotesChildDatabaseBlock = { ...optimistic, child_database: { title: "Saved title", database_id: secondBlockId, data_source_id: "source", view_id: "view" } };
    const before = createNotesUndoSnapshotForBlocks(pageId, treeFromBlocks([paragraph("")]), blockId, [blockId, secondBlockId]);
    const after = createNotesUndoSnapshotForBlocks(pageId, treeFromBlocks([paragraph(""), optimistic]), secondBlockId, [blockId, secondBlockId]);
    const queued: Array<() => Promise<void>> = [];
    const controller = createNotesUndoController({
      applyPostMutation: () => undefined,
      enqueueEditorMutation: (mutation) => { queued.push(mutation); return Promise.resolve(); },
      readSelectedPageId: () => pageId, readTreeState: () => treeFromBlocks([paragraph(""), optimistic]),
      loadPageTreeForUndo: async () => undefined, requestBlockFocus: () => undefined,
      flushPendingMutations: async () => undefined, applyLocalSnapshot: () => undefined,
    });
    controller.record({ kind: "paste", before, after });
    await controller.undo();
    await controller.redo();
    controller.reconcileDatabaseIdentity(canonical);
    for (const mutation of queued) await mutation();
    expect(notesApi.updateNotesBlock).toHaveBeenCalledWith(secondBlockId, {
      type: "child_database", child_database: { title: "Historical title", database_id: secondBlockId, data_source_id: "source", view_id: "view" },
    });
    controller.dispose();
  });
  describe("after a text merge", () => {
    /** A controller whose edit clock and merge cutoffs the test moves, recording each native request. */
    function merging() {
      let clock = 0;
      const cutoffs = new Map<string, number>();
      const blocks = new Map([[blockId, paragraph("one two")], [secondBlockId, paragraph("Second", secondBlockId)]]);
      const requests: NotesCompoundEdit[] = [];
      const refusals: unknown[] = [];
      const adapter = createNotesCompoundTestAdapter(notesApi);
      compoundAdapter = async (request) => { requests.push(request); return adapter(request); };
      let persisted = Promise.resolve();
      let gate: Promise<void> = Promise.resolve();
      const readTreeState = () => treeFromBlocks([...blocks.values()]);
      const controller = createNotesUndoController({
        applyPostMutation: () => undefined,
        enqueueEditorMutation: (mutation) => {
          persisted = gate.then(mutation).catch((error: unknown) => { refusals.push(error); });
          return persisted;
        },
        readSelectedPageId: () => pageId,
        readTreeState,
        captureToken: () => clock,
        mergedSince: (id, token) => token < (cutoffs.get(id) ?? 0),
        loadPageTreeForUndo: async () => undefined,
        requestBlockFocus: () => undefined,
        flushPendingMutations: async () => undefined,
        applyLocalSnapshot: (target, source) => {
          for (const operation of notesUndoSnapshotOperations(target, source)) {
            const block = operation.type === "update" ? target.blocks.find(({ id }) => id === operation.block_id) : undefined;
            if (block) blocks.set(block.id, block);
          }
        },
      });
      const ids = [blockId, secondBlockId];
      /** Records one typing entry over the given blocks. */
      const type = (texts: Record<string, string>, groupKey: string | null = null) => {
        const before = controller.snapshotBlocks(blockId, ids);
        clock += 1;
        for (const [id, content] of Object.entries(texts)) blocks.set(id, { ...paragraph(content, id), edit_revision: blocks.get(id)?.edit_revision });
        const after = controller.snapshotBlocks(blockId, ids);
        controller.record({ kind: "typing", before, after, groupKey });
      };
      const merge = (content: string) => {
        const merged = { ...paragraph(content), edit_revision: "9".repeat(64) };
        cutoffs.set(blockId, ++clock);
        controller.reconcileCanonicalBlocks([merged]);
        blocks.set(blockId, merged);
      };
      return {
        controller, requests, refusals, type, merge,
        text: (id = blockId) => { const block = blocks.get(id); return block ? blockPlainText(block) : undefined; },
        pause: () => { let release!: () => void; gate = new Promise((resolve) => { release = resolve; }); return () => release(); },
        settle: () => persisted,
      };
    }

    it("refuses an undo captured before the merge and its redo, keeping the entry on the stack", async () => {
      const h = merging();
      h.type({ [blockId]: "1 two" });
      h.merge("1 2");

      await h.controller.undo();
      await h.settle();
      expect(h.text()).toBe("1 2");
      expect(h.controller.canRedo()).toBe(true);
      await h.controller.redo();
      await h.settle();

      expect(h.requests).toEqual([]);
      expect(h.refusals.map(String)).toEqual(Array(2).fill(expect.stringContaining("Notes edit conflict:")));
      expect(h.text()).toBe("1 2");
      expect(h.controller.canUndo()).toBe(true);
      expect(h.controller.canRedo()).toBe(false);
      h.controller.dispose();
    });

    it("refuses a group whole when one of its blocks was merged", async () => {
      const h = merging();
      h.type({ [blockId]: "1 two", [secondBlockId]: "Second typed" });
      h.merge("1 2");

      await h.controller.undo();
      await h.settle();

      expect(h.requests).toEqual([]);
      expect(h.text(secondBlockId)).toBe("Second typed");
      h.controller.dispose();
    });

    it("undoes an entry that changed another block of the page", async () => {
      const h = merging();
      h.type({ [secondBlockId]: "Second typed" });
      h.merge("1 2");

      await h.controller.undo();
      await h.settle();

      expect(h.requests.map((request) => request.operations.map((operation) => "block_id" in operation && operation.block_id)))
        .toEqual([[secondBlockId]]);
      expect(h.text()).toBe("1 2");
      h.controller.dispose();
    });

    it("refuses an undo queued before the merge and applied after it", async () => {
      const h = merging();
      h.type({ [blockId]: "1 two" });
      const release = h.pause();
      await h.controller.undo();
      h.merge("1 2");
      release();
      await h.settle();

      expect(h.requests).toEqual([]);
      expect(h.refusals).toHaveLength(1);
      h.controller.dispose();
    });

    it("starts a new entry for typing after the merge instead of growing the one before it", async () => {
      const h = merging();
      h.type({ [blockId]: "1 two" }, "typing");
      h.merge("1 2");
      h.type({ [blockId]: "1 2 after" }, "typing");

      await h.controller.undo();
      await h.settle();

      expect(h.text()).toBe("1 2");
      expect(h.requests).toHaveLength(1);
      expect(h.controller.canUndo()).toBe(true);
      h.controller.dispose();
    });

    it("leaves refused entries out of the saved recovery state", async () => {
      const h = merging();
      h.type({ [blockId]: "1 two" });
      h.merge("1 2");
      h.type({ [secondBlockId]: "Second typed" });

      await h.controller.persist();

      const [, saved] = notesApi.saveNotesUndoState.mock.calls.at(-1) as unknown as [string, string];
      expect(saved).toContain("Second typed");
      expect(saved).not.toContain("1 two");
      h.controller.dispose();
    });
  });

  it("applies typing undo locally before background persistence", async () => {
    let currentTree = tree(paragraph("ab"));
    let locallyAppliedText: string | null = null;
    let requestedSelection: NotesTextSelection | null = null;
    const loadPageTreeForUndo = vi.fn(async () => undefined);
    const controller = createNotesUndoController({
      applyPostMutation: () => undefined,
      enqueueEditorMutation: async (mutation) => { await Promise.resolve(); await mutation(); },
      readSelectedPageId: () => pageId,
      readTreeState: () => currentTree,
      loadPageTreeForUndo,
      requestBlockFocus: (_blockId, selection) => {
        requestedSelection = selection ?? null;
      },
      flushPendingMutations: async () => undefined,
      applyLocalSnapshot: (target) => {
        const block = target.blocks[0];
        if (!block) throw new Error("expected local undo block");
        currentTree = tree(block);
        locallyAppliedText = blockPlainText(block);
      },
    });
    const before = createNotesUndoSnapshotForBlocks(
      pageId,
      tree(paragraph("a")),
      blockId,
      [blockId],
      [],
      { start: 1, end: 1 },
    );
    const after = createNotesUndoSnapshotForBlocks(
      pageId,
      currentTree,
      blockId,
      [blockId],
      [],
      { start: 2, end: 2 },
    );
    if (!before || !after) throw new Error("expected undo snapshots");
    controller.record({ kind: "typing", before, after, groupKey: `typing:${blockId}` });

    const result = controller.undo();

    expect(locallyAppliedText).toBe("a");
    expect(requestedSelection).toEqual({ start: 1, end: 1 });
    expect(controller.canUndo()).toBe(false);
    expect(controller.canRedo()).toBe(true);
    await expect(result).resolves.toBe(true);
    await vi.waitFor(() => expect(notesApi.updateNotesBlock).toHaveBeenCalledTimes(1));
    expect(loadPageTreeForUndo).toHaveBeenCalledTimes(0);

    await expect(controller.redo()).resolves.toBe(true);
    expect(locallyAppliedText).toBe("ab");
    expect(requestedSelection).toEqual({ start: 2, end: 2 });
  });

  it("removes and restores a row for Enter undo and redo", async () => {
    const first = paragraph("First");
    const second = paragraph("", secondBlockId);
    let currentTree = treeFromBlocks([first, second]);
    const applyLocalSnapshot = (
      target: NotesUndoSnapshot,
      source: NotesUndoSnapshot,
    ): void => {
      const targetIds = new Set(target.blocks.map((block) => block.id));
      const nextBlocks = { ...currentTree.blocksById };
      for (const block of source.blocks) {
        if (!targetIds.has(block.id)) delete nextBlocks[block.id];
      }
      for (const block of target.blocks) nextBlocks[block.id] = block;
      currentTree = treeFromBlocks(Object.values(nextBlocks));
    };
    const controller = createNotesUndoController({
      applyPostMutation: () => undefined,
      enqueueEditorMutation: async (mutation) => { await Promise.resolve(); await mutation(); },
      readSelectedPageId: () => pageId,
      readTreeState: () => currentTree,
      loadPageTreeForUndo: async () => undefined,
      requestBlockFocus: () => undefined,
      flushPendingMutations: async () => undefined,
      applyLocalSnapshot,
    });
    const before = createNotesUndoSnapshotForBlocks(
      pageId,
      treeFromBlocks([first]),
      blockId,
      [blockId],
    );
    const after = createNotesUndoSnapshotForBlocks(
      pageId,
      currentTree,
      secondBlockId,
      [blockId, secondBlockId],
    );
    if (!before || !after) throw new Error("expected Enter undo snapshots");
    controller.record({ kind: "create", before, after });

    await expect(controller.undo()).resolves.toBe(true);
    expect(Object.keys(currentTree.blocksById)).toEqual([blockId]);

    await expect(controller.redo()).resolves.toBe(true);
    expect(Object.keys(currentTree.blocksById)).toEqual([blockId, secondBlockId]);
  });

  it("reserves repeated undo and redo entries before background writes finish", async () => {
    let currentTree = tree(paragraph("abc"));
    const controller = createNotesUndoController({
      applyPostMutation: () => undefined,
      enqueueEditorMutation: async (mutation) => { await Promise.resolve(); await mutation(); },
      readSelectedPageId: () => pageId,
      readTreeState: () => currentTree,
      loadPageTreeForUndo: async () => undefined,
      requestBlockFocus: () => undefined,
      flushPendingMutations: async () => undefined,
      applyLocalSnapshot: (target) => {
        const block = target.blocks[0];
        if (!block) throw new Error("expected local history block");
        currentTree = tree(block);
      },
    });
    const snapshot = (text: string): NotesUndoSnapshot => {
      const value = createNotesUndoSnapshotForBlocks(
        pageId,
        tree(paragraph(text)),
        blockId,
        [blockId],
      );
      if (!value) throw new Error("expected history snapshot");
      return value;
    };
    controller.record({ kind: "update", before: snapshot("a"), after: snapshot("ab") });
    controller.record({ kind: "update", before: snapshot("ab"), after: snapshot("abc") });

    const firstUndo = controller.undo();
    const secondUndo = controller.undo();

    expect(blockPlainText(currentTree.blocksById[blockId])).toBe("a");
    await expect(Promise.all([firstUndo, secondUndo])).resolves.toEqual([true, true]);

    const firstRedo = controller.redo();
    const secondRedo = controller.redo();

    expect(blockPlainText(currentTree.blocksById[blockId])).toBe("abc");
    await expect(Promise.all([firstRedo, secondRedo])).resolves.toEqual([true, true]);
  });
  it("moves surviving children before trashing their previous parent during history replay", async () => {
    const childId = "00000000-0000-4000-8000-000000000004";
    const child = { ...paragraph("Child", childId), parent: { type: "block_id" as const, block_id: secondBlockId } };
    const restored: NotesUndoSnapshot = {
      pageId, blocks: [paragraph("First"), paragraph("Second", secondBlockId), child],
      childIdsByParentId: { [pageId]: [blockId, secondBlockId], [secondBlockId]: [childId] },
      focusBlockId: secondBlockId, focusSelection: null,
    };
    const merged: NotesUndoSnapshot = {
      pageId, blocks: [paragraph("FirstSecond"), { ...child, parent: { type: "block_id", block_id: blockId } }],
      childIdsByParentId: { [pageId]: [blockId], [blockId]: [childId] },
      focusBlockId: blockId, focusSelection: null,
    };
    const events: string[] = [];
    notesApi.moveNotesBlock.mockImplementation(async (...args: unknown[]) => { events.push(`move:${args[0]}`); });
    notesApi.trashNotesBlock.mockImplementation(async (...args: unknown[]) => { events.push(`trash:${args[0]}`); });
    let persisted = Promise.resolve();
    const controller = createNotesUndoController({
      applyPostMutation: () => undefined,
      enqueueEditorMutation: (mutation) => { persisted = mutation(); return persisted; },
      readSelectedPageId: () => pageId, readTreeState: () => treeFromBlocks(restored.blocks),
      loadPageTreeForUndo: async () => undefined, requestBlockFocus: () => undefined,
      flushPendingMutations: async () => undefined, applyLocalSnapshot: () => undefined,
    });
    controller.record({ kind: "update", before: merged, after: restored });
    await controller.undo();
    await persisted;
    expect(events.indexOf(`move:${childId}`)).toBeGreaterThanOrEqual(0);
    expect(events.indexOf(`move:${childId}`)).toBeLessThan(events.indexOf(`trash:${secondBlockId}`));
  });

});

describe("notes undo persistence", () => {
  const otherPageId = "00000000-0000-4000-8000-000000000004";

  /** A controller over one paragraph whose `type` records one typing entry per call. */
  function typingController() {
    let text = "";
    let selectedPageId: string | null = pageId;
    const flushPendingMutations = vi.fn(async () => undefined);
    const controller = createNotesUndoController({
      applyPostMutation: () => undefined,
      enqueueEditorMutation: async (mutation) => mutation(),
      readSelectedPageId: () => selectedPageId,
      readTreeState: () => tree(paragraph(text)),
      loadPageTreeForUndo: async () => undefined,
      requestBlockFocus: () => undefined,
      flushPendingMutations,
      applyLocalSnapshot: () => undefined,
    });
    const type = (key: string) => {
      const before = controller.snapshotBlocks(blockId, [blockId]);
      text += key;
      const after = controller.snapshotBlocks(blockId, [blockId]);
      if (!before || !after) throw new Error("expected undo snapshots");
      controller.record({ kind: "typing", before, after, groupKey: null });
    };
    const open = (id: string) => {
      selectedPageId = id;
      controller.reset(id);
    };
    return { controller, type, open, flushPendingMutations };
  }

  const saves = () => notesApi.saveNotesUndoState.mock.calls as unknown as [string, string][];

  beforeEach(() => {
    vi.clearAllMocks();
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("saves a minute of typing once, at rest", async () => {
    const { controller, type } = typingController();
    for (let elapsed = 0; elapsed < 60_000; elapsed += 300) {
      type("a");
      await vi.advanceTimersByTimeAsync(300);
    }
    expect(saves()).toHaveLength(0);

    await vi.advanceTimersByTimeAsync(NOTES_UNDO_PERSIST_IDLE_MS);

    expect(saves()).toHaveLength(1);
    expect(saves()[0]?.[0]).toBe(pageId);
    controller.dispose();
  });

  it("saves the history of the page left before opening another", async () => {
    const { controller, type, open, flushPendingMutations } = typingController();
    type("a");
    open(otherPageId);
    await vi.advanceTimersByTimeAsync(0);

    expect(flushPendingMutations).toHaveBeenCalled();
    expect(saves()).toHaveLength(1);
    expect(saves()[0]?.[0]).toBe(pageId);
    expect(JSON.parse(saves()[0]?.[1] ?? "{}").undo).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(NOTES_UNDO_PERSIST_IDLE_MS);
    expect(saves()).toHaveLength(1);
    controller.dispose();
  });

  it("saves pending history when the window is hidden", async () => {
    const page = Object.assign(new EventTarget(), { visibilityState: "visible" });
    vi.stubGlobal("document", page);
    const { controller, type } = typingController();
    type("a");
    page.visibilityState = "hidden";
    page.dispatchEvent(new Event("visibilitychange"));
    await vi.advanceTimersByTimeAsync(0);

    expect(saves()).toHaveLength(1);
    controller.dispose();
    type("b");
    page.dispatchEvent(new Event("visibilitychange"));
    await vi.advanceTimersByTimeAsync(0);
    expect(saves()).toHaveLength(1);
  });

  it("saves pending history when the editor closes", async () => {
    const { controller, type } = typingController();
    type("a");
    await controller.persist();

    expect(saves()).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(NOTES_UNDO_PERSIST_IDLE_MS);
    expect(saves()).toHaveLength(1);

    type("b");
    controller.dispose();
    await vi.advanceTimersByTimeAsync(0);
    expect(saves()).toHaveLength(2);
    expect(JSON.parse(saves()[1]?.[1] ?? "{}").undo).toHaveLength(2);
  });
});
