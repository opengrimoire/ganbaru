import { beforeEach, describe, expect, it, onTestFinished, vi } from "vitest";
import {
  applyBlockUpdate,
  blockConvertedToType,
  blockPlainText,
  blockWithText,
  createBlockWrite,
} from "$lib/notes/blocks/factory";
import type { NotesBlock, NotesBlockUpdate, NotesParent } from "$lib/notes/types";
import { createNotesBlockPersistence, NotesHeldEditError, type NotesBlockEditConflict } from "./persistence";

type NotesTextGroup = Record<string, unknown>;

const {
  updateNotesBlock, appendNotesBlockChildren, trashNotesBlock, recordNotesSetAsideEdit, mergeNotesBlockText,
} = vi.hoisted(() => ({
  mergeNotesBlockText: vi.fn(
    async (_base: NotesTextGroup, _local: NotesTextGroup, _canonical: NotesTextGroup): Promise<NotesTextGroup | null> => null,
  ),
  updateNotesBlock: vi.fn(),
  appendNotesBlockChildren: vi.fn(),
  trashNotesBlock: vi.fn(),
  recordNotesSetAsideEdit: vi.fn(async () => "snapshot"),
}));

vi.mock("$lib/api/notes", () => ({ updateNotesBlock, appendNotesBlockChildren, trashNotesBlock }));
vi.mock("$lib/api/notes/conflicts", () => ({ recordNotesSetAsideEdit, mergeNotesBlockText }));

beforeEach(() => {
  mergeNotesBlockText.mockReset().mockResolvedValue(null);
});

const refused = () => new Error(`Notes edit conflict: block ${blockId} changed; reload before retrying`);

/** Plain text of a block the test expects to exist. */
function presentText(block: NotesBlock | undefined): string {
  if (!block) throw new Error("expected a block");
  return blockPlainText(block);
}

/** A Notes block store with one block on an open page and a canonical copy another device changed. */
function conflictHarness(local: NotesBlock, canonical: NotesBlock | null) {
  let current: NotesBlock | undefined = local;
  let openPageId: string | null = pageId;
  const conflicts: Array<NotesBlockEditConflict | null> = [];
  const onCanonicalChanged = vi.fn();
  const readCanonicalBlock = vi.fn(async (_blockId: string, _pageId: string | null) => canonical);
  const persistence = createNotesBlockPersistence({
    beforeSave: async () => undefined,
    readBlock: () => current,
    replaceBlock: (block) => { current = block; },
    setLoadError: vi.fn(),
    readCanonicalBlock,
    currentPageId: () => openPageId,
    onBlockConflict: (_id, conflict) => conflicts.push(conflict),
    onCanonicalChanged,
    debounceMs: 250,
  });
  // A debounced save left by one test must not call the mocks of the next.
  onTestFinished(() => persistence.discardPendingEditorWrites());
  return {
    persistence,
    conflicts,
    onCanonicalChanged,
    readCanonicalBlock,
    read: () => current,
    write: (block: NotesBlock | undefined) => { current = block; },
    openPage: (id: string | null) => { openPageId = id; },
  };
}

const blockId = "00000000-0000-4000-8000-000000000001";
const pageId = "00000000-0000-4000-8000-000000000002";
const parent: NotesParent = { type: "page_id", page_id: pageId };

function paragraph(text: string): NotesBlock {
  const write = createBlockWrite(blockId, "paragraph", text);
  if (write.type !== "paragraph") throw new Error("expected paragraph write");
  return {
    object: "block",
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

describe("notes block persistence", () => {
  it.each([false, true])("releases committed dirtiness for absent blocks while preserving a later edit (%s)", async (laterEdit) => {
    let complete!: () => void;
    const nativeCommit = vi.fn(() => new Promise<void>((resolve) => { complete = resolve; }));
    const persistence = createNotesBlockPersistence({
      readBlock: () => undefined, beforeSave: async () => undefined,
      replaceBlock: vi.fn(), setLoadError: vi.fn(), debounceMs: 250,
    });
    persistence.markBlockLocallyChanged(blockId);
    const commit = persistence.enqueueEditorMutation(nativeCommit);
    await vi.waitFor(() => expect(nativeCommit).toHaveBeenCalledOnce());
    if (laterEdit) persistence.markBlockLocallyChanged(blockId);
    complete();
    await commit;
    expect(persistence.hasLocalChanges(blockId)).toBe(laterEdit);
  });

  it("does not restore a locally deleted block when an earlier save finishes", async () => {
    let current: NotesBlock | undefined = paragraph("");
    let finishSave!: (block: NotesBlock) => void;
    updateNotesBlock.mockReset().mockImplementation(() => new Promise<NotesBlock>((resolve) => {
      finishSave = resolve;
    }));
    const replaceBlock = vi.fn((block: NotesBlock) => { current = block; });
    const persistence = createNotesBlockPersistence({
      beforeSave: async () => undefined,
      readBlock: () => current,
      replaceBlock,
      setLoadError: () => undefined,
      debounceMs: 250,
    });

    const update = blockWithText(current, "Draft");
    persistence.localApplyBlockUpdate(blockId, update);
    const save = persistence.saveBlockNow(blockId, update);
    await vi.waitFor(() => expect(updateNotesBlock).toHaveBeenCalledOnce());
    current = undefined;
    finishSave(applyBlockUpdate(paragraph(""), update));
    await save;

    expect(current).toBeUndefined();
    expect(replaceBlock).toHaveBeenCalledOnce();
    expect(persistence.hasLocalChanges(blockId)).toBe(false);
  });

  it("serializes saves and ignores acknowledgements older than local text", async () => {
    updateNotesBlock.mockReset();
    let current = paragraph("");
    const requests: Array<{
      update: NotesBlockUpdate;
      resolve: (block: NotesBlock) => void;
    }> = [];
    updateNotesBlock.mockImplementation((_id: string, update: NotesBlockUpdate) =>
      new Promise<NotesBlock>((resolve) => {
        requests.push({ update, resolve });
      })
    );
    const persistence = createNotesBlockPersistence({
      beforeSave: () => Promise.resolve(),
      readBlock: () => current,
      replaceBlock: (block) => {
        current = block;
      },
      setLoadError: () => undefined,
      debounceMs: 250,
    });

    const firstUpdate = blockWithText(current, "a");
    persistence.localApplyBlockUpdate(blockId, firstUpdate);
    expect(persistence.hasLocalChanges(blockId)).toBe(true);
    const firstSave = persistence.saveBlockNow(blockId, firstUpdate);
    const secondUpdate = blockWithText(current, "ab");
    persistence.localApplyBlockUpdate(blockId, secondUpdate);
    const secondSave = persistence.saveBlockNow(blockId, secondUpdate);

    await vi.waitFor(() => expect(requests).toHaveLength(1));
    requests[0].resolve(applyBlockUpdate(paragraph(""), requests[0].update));
    await firstSave;
    expect(blockPlainText(current)).toBe("ab");

    await vi.waitFor(() => expect(requests).toHaveLength(2));
    requests[1].resolve(applyBlockUpdate(paragraph("a"), requests[1].update));
    await secondSave;
    expect(blockPlainText(current)).toBe("ab");
    expect(persistence.hasLocalChanges(blockId)).toBe(false);
  });
  it("retains failed writes and retries them before dependent operations", async () => {
    let current = paragraph("Draft");
    const error = vi.fn();
    const persistence = createNotesBlockPersistence({
      readBlock: () => current, beforeSave: async () => undefined,
      replaceBlock: (block) => { current = block; }, setLoadError: error, debounceMs: 250,
    });
    updateNotesBlock.mockReset().mockRejectedValueOnce(new Error("Disk unavailable"))
      .mockImplementation(async (_id: string, update: NotesBlockUpdate) => applyBlockUpdate(current, update));
    persistence.localApplyBlockUpdate(blockId, blockWithText(current, "Unsaved"));
    const first = persistence.saveBlockNow(blockId, blockWithText(current, "Unsaved"));
    const dependent = vi.fn(async () => undefined);
    const second = persistence.enqueueEditorMutation(dependent);
    await expect(first).rejects.toThrow("Disk unavailable");
    await expect(second).rejects.toThrow("Disk unavailable");
    expect(dependent).not.toHaveBeenCalled();
    expect(blockPlainText(current)).toBe("Unsaved");
    await persistence.retryEditorMutations();
    expect(updateNotesBlock).toHaveBeenCalledTimes(2);
    expect(dependent).toHaveBeenCalledOnce();
    expect(error).toHaveBeenLastCalledWith(null);
  });

  it("releases failed writes after their page is confirmed inactive", async () => {
    let current = paragraph("Draft");
    const error = vi.fn();
    const persistence = createNotesBlockPersistence({
      readBlock: () => current,
      beforeSave: async () => undefined,
      replaceBlock: (block) => { current = block; },
      setLoadError: error,
      debounceMs: 250,
    });
    updateNotesBlock.mockReset().mockRejectedValueOnce(new Error("notes page not found"))
      .mockImplementation(async (_id: string, update: NotesBlockUpdate) => applyBlockUpdate(current, update));
    const draft = blockWithText(current, "Unsaved");
    persistence.localApplyBlockUpdate(blockId, draft);
    await expect(persistence.saveBlockNow(blockId, draft)).rejects.toThrow("notes page not found");
    expect(persistence.hasLocalChanges(blockId)).toBe(true);

    persistence.discardPendingEditorWrites();
    expect(persistence.hasLocalChanges(blockId)).toBe(false);
    expect(error).toHaveBeenLastCalledWith(null);
    await expect(persistence.flushPendingBlockSaves()).resolves.toBeUndefined();
    await persistence.saveBlockNow(blockId, blockWithText(current, "Next page"));
    expect(updateNotesBlock).toHaveBeenCalledTimes(2);
  });

  it("ignores a removed page's late save failure after releasing its writes", async () => {
    let rejectSave!: (error: Error) => void;
    updateNotesBlock.mockReset().mockImplementation(() => new Promise<NotesBlock>((_resolve, reject) => {
      rejectSave = reject;
    }));
    let current = paragraph("Draft");
    const error = vi.fn();
    const persistence = createNotesBlockPersistence({
      readBlock: () => current,
      beforeSave: async () => undefined,
      replaceBlock: (block) => { current = block; },
      setLoadError: error,
      debounceMs: 250,
    });

    const save = persistence.saveBlockNow(blockId, blockWithText(current, "Unsaved"));
    await vi.waitFor(() => expect(updateNotesBlock).toHaveBeenCalledOnce());
    persistence.discardPendingEditorWrites();
    rejectSave(new Error("notes page not found"));
    await expect(save).rejects.toThrow("notes page not found");
    expect(error).toHaveBeenLastCalledWith(null);
    await expect(persistence.flushPendingBlockSaves()).resolves.toBeUndefined();
  });

  it("sends the content revision and abandons a refused edit instead of holding the queue", async () => {
    const current: NotesBlock = { ...paragraph("Base"), content_revision: "a".repeat(64) };
    updateNotesBlock.mockReset().mockRejectedValueOnce(new Error(`Notes edit conflict: block ${blockId} changed; reload before retrying`));
    const setLoadError = vi.fn();
    const onConflict = vi.fn();
    const onCommitted = vi.fn();
    const persistence = createNotesBlockPersistence({
      beforeSave: async () => undefined, readBlock: () => current, replaceBlock: vi.fn(),
      setLoadError, onConflict, onCommitted, debounceMs: 250,
    });
    const update = blockWithText(current, "Local");
    persistence.localApplyBlockUpdate(blockId, update);

    await expect(persistence.saveBlockNow(blockId, update)).resolves.toBeUndefined();

    expect(updateNotesBlock).toHaveBeenCalledWith(blockId, update, "a".repeat(64), { changesDatabases: true });
    expect(persistence.hasLocalChanges(blockId)).toBe(false);
    expect(onConflict).toHaveBeenCalledOnce();
    expect(onCommitted).not.toHaveBeenCalled();
    expect(setLoadError).not.toHaveBeenCalledWith(expect.any(String));
    const later = vi.fn(async () => undefined);
    await persistence.enqueueEditorMutation(later);
    expect(later).toHaveBeenCalledOnce();
    expect(onCommitted).toHaveBeenCalledOnce();
  });

  it("runs a canonical read after earlier writes without blocking later ones when it fails", async () => {
    const order: string[] = [];
    let finishWrite!: () => void;
    const persistence = createNotesBlockPersistence({
      beforeSave: async () => undefined, readBlock: () => undefined, replaceBlock: vi.fn(),
      setLoadError: vi.fn(), debounceMs: 250,
    });
    const write = persistence.enqueueEditorMutation(() => new Promise<void>((resolve) => {
      finishWrite = () => { order.push("write"); resolve(); };
    }));
    const read = persistence.runBetweenWrites(async () => {
      order.push("read");
      throw new Error("read failed");
    });
    const later = persistence.enqueueEditorMutation(async () => { order.push("later"); });
    await vi.waitFor(() => expect(finishWrite).toBeTypeOf("function"));
    finishWrite();

    await write;
    await expect(read).rejects.toThrow("read failed");
    await later;
    expect(order).toEqual(["write", "read", "later"]);
  });
});

describe("notes block persistence after a remote change", () => {
  const base = { ...paragraph("Base"), content_revision: "a".repeat(64) };

  it("replays the edit on canonical content whose kind changed and saves on its revision", async () => {
    const remote = applyBlockUpdate(base, blockConvertedToType(base, "heading_1"));
    const canonical = { ...remote, content_revision: "b".repeat(64) };
    updateNotesBlock.mockReset().mockRejectedValueOnce(refused())
      .mockImplementation(async (_id: string, update: NotesBlockUpdate) => applyBlockUpdate(canonical, update));
    const { persistence, conflicts, read } = conflictHarness(base, canonical);
    const draft = blockWithText(base, "Base typed");
    persistence.localApplyBlockUpdate(blockId, draft);

    await persistence.saveBlockNow(blockId, draft);

    expect(updateNotesBlock).toHaveBeenCalledTimes(2);
    const [, merged, revision] = updateNotesBlock.mock.calls[1] as [string, NotesBlockUpdate, string];
    expect(revision).toBe("b".repeat(64));
    expect(merged.type).toBe("heading_1");
    expect(read()?.type).toBe("heading_1");
    expect(presentText(read())).toBe("Base typed");
    expect(persistence.hasLocalChanges(blockId)).toBe(false);
    expect(conflicts).toEqual([]);
  });

  it("holds an edit whose text changed on both sides and keeps the draft until the user chooses", async () => {
    const canonical = { ...paragraph("Theirs"), content_revision: "b".repeat(64) };
    updateNotesBlock.mockReset().mockRejectedValueOnce(refused())
      .mockImplementation(async (_id: string, update: NotesBlockUpdate) => applyBlockUpdate(canonical, update));
    const { persistence, conflicts, read } = conflictHarness(base, canonical);
    const draft = blockWithText(base, "Mine");
    persistence.localApplyBlockUpdate(blockId, draft);

    await persistence.saveBlockNow(blockId, draft);
    await persistence.saveBlockNow(blockId, draft);

    expect(updateNotesBlock).toHaveBeenCalledOnce();
    expect(conflicts).toEqual([{ blockId, pageId, kind: "text", mine: draft, theirs: canonical }]);
    expect(persistence.readBlockConflict(blockId)?.kind).toBe("text");
    expect(persistence.hasLocalChanges(blockId)).toBe(true);
    expect(presentText(read())).toBe("Mine");

    await persistence.resolveBlockConflict(blockId, "mine");

    expect(updateNotesBlock).toHaveBeenLastCalledWith(blockId, expect.objectContaining({ type: "paragraph" }), "b".repeat(64), { changesDatabases: true });
    expect(presentText(read())).toBe("Mine");
    expect(conflicts.at(-1)).toBeNull();
    expect(persistence.readBlockConflict(blockId)).toBeUndefined();
    expect(persistence.hasLocalChanges(blockId)).toBe(false);
  });

  it("keeps both versions by inserting the draft as a new block after the canonical one", async () => {
    const canonical = { ...paragraph("Theirs"), content_revision: "b".repeat(64) };
    updateNotesBlock.mockReset().mockRejectedValueOnce(refused());
    appendNotesBlockChildren.mockReset().mockResolvedValue({ results: [] });
    const { persistence, onCanonicalChanged, read } = conflictHarness(base, canonical);
    const draft = blockWithText(base, "Mine");
    persistence.localApplyBlockUpdate(blockId, draft);
    await persistence.saveBlockNow(blockId, draft);

    await persistence.resolveBlockConflict(blockId, "both");

    const request = appendNotesBlockChildren.mock.calls[0]?.[0] as { parent: NotesParent; after: string; children: NotesBlock[] };
    expect(request.parent).toEqual(parent);
    expect(request.after).toBe(blockId);
    expect(request.children).toHaveLength(1);
    expect(request.children[0]?.id).not.toBe(blockId);
    expect(presentText(request.children[0])).toBe("Mine");
    expect(presentText(read())).toBe("Theirs");
    expect(onCanonicalChanged).toHaveBeenCalledOnce();
    expect(updateNotesBlock).toHaveBeenCalledOnce();
  });

  it("takes the canonical content when the user discards the draft", async () => {
    const canonical = { ...paragraph("Theirs"), content_revision: "b".repeat(64) };
    updateNotesBlock.mockReset().mockRejectedValueOnce(refused());
    const { persistence, read } = conflictHarness(base, canonical);
    const draft = blockWithText(base, "Mine");
    persistence.localApplyBlockUpdate(blockId, draft);
    await persistence.saveBlockNow(blockId, draft);

    recordNotesSetAsideEdit.mockClear();

    await persistence.resolveBlockConflict(blockId, "theirs");

    expect(recordNotesSetAsideEdit).toHaveBeenCalledWith(pageId, blockId, draft);
    expect(presentText(read())).toBe("Theirs");
    expect(persistence.hasLocalChanges(blockId)).toBe(false);
    expect(updateNotesBlock).toHaveBeenCalledOnce();
  });

  it("records the saved text a kept draft replaces in the page's history before writing", async () => {
    const canonical = { ...paragraph("Theirs"), content_revision: "b".repeat(64) };
    updateNotesBlock.mockReset().mockRejectedValueOnce(refused())
      .mockImplementation(async (_id: string, update: NotesBlockUpdate) => applyBlockUpdate(canonical, update));
    const { persistence } = conflictHarness(base, canonical);
    const draft = blockWithText(base, "Mine");
    persistence.localApplyBlockUpdate(blockId, draft);
    await persistence.saveBlockNow(blockId, draft);
    recordNotesSetAsideEdit.mockClear();

    await persistence.resolveBlockConflict(blockId, "mine");

    const [recordedPage, recordedBlock, recorded] = recordNotesSetAsideEdit.mock.calls[0] as unknown as [string, string, NotesBlockUpdate];
    expect([recordedPage, recordedBlock]).toEqual([pageId, blockId]);
    expect(notesText(recorded)).toBe("Theirs");
    expect(recordNotesSetAsideEdit.mock.invocationCallOrder[0]).toBeLessThan(updateNotesBlock.mock.invocationCallOrder.at(-1) ?? 0);
  });

  it("keeps the edit held when the discarded text cannot be recorded", async () => {
    const canonical = { ...paragraph("Theirs"), content_revision: "b".repeat(64) };
    updateNotesBlock.mockReset().mockRejectedValueOnce(refused());
    const { persistence, read } = conflictHarness(base, canonical);
    const draft = blockWithText(base, "Mine");
    persistence.localApplyBlockUpdate(blockId, draft);
    await persistence.saveBlockNow(blockId, draft);
    recordNotesSetAsideEdit.mockRejectedValueOnce(new Error("Disk unavailable"));

    await expect(persistence.resolveBlockConflict(blockId, "theirs")).rejects.toThrow("Disk unavailable");

    expect(persistence.readBlockConflict(blockId)).toBeDefined();
    expect(presentText(read())).toBe("Mine");
  });

  it("restores a block removed elsewhere when the user keeps the draft", async () => {
    updateNotesBlock.mockReset().mockRejectedValueOnce(refused())
      .mockImplementation(async (_id: string, update: NotesBlockUpdate) => applyBlockUpdate(base, update));
    trashNotesBlock.mockReset().mockResolvedValue({ ...base, content_revision: "c".repeat(64) });
    const { persistence, conflicts, onCanonicalChanged } = conflictHarness(base, null);
    const draft = blockWithText(base, "Mine");
    persistence.localApplyBlockUpdate(blockId, draft);
    await persistence.saveBlockNow(blockId, draft);
    expect(conflicts[0]?.kind).toBe("removed");

    await persistence.resolveBlockConflict(blockId, "mine");

    expect(trashNotesBlock).toHaveBeenCalledWith(blockId, false);
    expect(updateNotesBlock).toHaveBeenLastCalledWith(blockId, expect.anything(), "c".repeat(64), { changesDatabases: true });
    expect(onCanonicalChanged).toHaveBeenCalledOnce();
  });

  it("refuses to let the page go while an edit is held, and settles once the user chooses", async () => {
    const canonical = { ...paragraph("Theirs"), content_revision: "b".repeat(64) };
    updateNotesBlock.mockReset().mockRejectedValueOnce(refused());
    const { persistence } = conflictHarness(base, canonical);
    const draft = blockWithText(base, "Mine");
    persistence.localApplyBlockUpdate(blockId, draft);
    await persistence.saveBlockNow(blockId, draft);

    expect(() => persistence.assertNoHeldEdits()).toThrow(NotesHeldEditError);
    try {
      persistence.assertNoHeldEdits();
    } catch (error) {
      expect(error).toMatchObject({ blockIds: [blockId], pageIds: [pageId] });
    }

    await persistence.resolveBlockConflict(blockId, "theirs");

    expect(() => persistence.assertNoHeldEdits()).not.toThrow();
  });

  it("reads the canonical block from the page the edit was held on, not the page open now", async () => {
    const canonical = { ...paragraph("Theirs"), content_revision: "b".repeat(64) };
    updateNotesBlock.mockReset().mockRejectedValueOnce(refused())
      .mockImplementation(async (_id: string, update: NotesBlockUpdate) => applyBlockUpdate(canonical, update));
    trashNotesBlock.mockClear();
    const { persistence, readCanonicalBlock, openPage, write } = conflictHarness(base, canonical);
    const draft = blockWithText(base, "Mine");
    persistence.localApplyBlockUpdate(blockId, draft);
    await persistence.saveBlockNow(blockId, draft);
    openPage("00000000-0000-4000-8000-000000000003");
    write(undefined);

    await persistence.resolveBlockConflict(blockId, "mine");

    expect(readCanonicalBlock).toHaveBeenLastCalledWith(blockId, pageId);
    expect(trashNotesBlock).not.toHaveBeenCalled();
    expect(updateNotesBlock).toHaveBeenLastCalledWith(blockId, draft, "b".repeat(64), { changesDatabases: true });
  });

  it("holds typing made during a replay that clashes with the text the replay took", async () => {
    const canonical = { ...paragraph("Theirs"), content_revision: "b".repeat(64) };
    let finishReplay!: () => void;
    updateNotesBlock.mockReset().mockRejectedValueOnce(refused())
      .mockImplementationOnce(async (_id: string, update: NotesBlockUpdate) => {
        await new Promise<void>((resolve) => { finishReplay = resolve; });
        return applyBlockUpdate(canonical, update);
      });
    const { persistence, conflicts, read } = conflictHarness(base, canonical);
    const converted = blockConvertedToType(base, "heading_1");
    persistence.localApplyBlockUpdate(blockId, converted);
    const save = persistence.saveBlockNow(blockId, converted);
    await vi.waitFor(() => expect(updateNotesBlock).toHaveBeenCalledTimes(2));
    const typed = blockWithText(applyBlockUpdate(base, converted), "Base typed later");
    persistence.localApplyBlockUpdate(blockId, typed);
    persistence.scheduleBlockSave(blockId, typed);

    finishReplay();
    await save;
    await persistence.flushPendingBlockSaves();

    expect(updateNotesBlock).toHaveBeenCalledTimes(2);
    expect(conflicts.at(-1)).toMatchObject({ blockId, pageId, kind: "text" });
    expect(presentText(read())).toBe("Base typed later");
    expect(persistence.readBlockConflict(blockId)?.theirs).toMatchObject({ type: "heading_1" });
  });
});

describe("notes block persistence when both sides changed the text", () => {
  const base = { ...paragraph("one two"), content_revision: "a".repeat(64) };
  const canonical = { ...paragraph("one 2"), content_revision: "b".repeat(64) };

  /** A save of "1 two" that is refused, then replayed when `finishReplay` runs. */
  async function replaying() {
    let finishReplay!: () => void;
    updateNotesBlock.mockReset().mockRejectedValueOnce(refused())
      .mockImplementationOnce(async (_id: string, update: NotesBlockUpdate) => {
        await new Promise<void>((resolve) => { finishReplay = resolve; });
        return { ...applyBlockUpdate(canonical, update), content_revision: "c".repeat(64) };
      })
      .mockImplementation(async (_id: string, update: NotesBlockUpdate) => (
        { ...applyBlockUpdate(canonical, update), content_revision: "d".repeat(64) }
      ));
    mergeNotesBlockText.mockResolvedValueOnce(textGroup("1 2"));
    const harness = conflictHarness(base, canonical);
    const draft = blockWithText(base, "1 two");
    harness.persistence.localApplyBlockUpdate(blockId, draft);
    const save = harness.persistence.saveBlockNow(blockId, draft);
    await vi.waitFor(() => expect(updateNotesBlock).toHaveBeenCalledTimes(2));
    const type = (content: string) => {
      const update = blockWithText(base, content);
      harness.persistence.localApplyBlockUpdate(blockId, update);
      harness.persistence.scheduleBlockSave(blockId, update);
    };
    return { ...harness, save, type, finishReplay: () => finishReplay() };
  }

  it("saves the merged text on the canonical revision as an ordinary edit", async () => {
    updateNotesBlock.mockReset().mockRejectedValueOnce(refused())
      .mockImplementation(async (_id: string, update: NotesBlockUpdate) => applyBlockUpdate(canonical, update));
    mergeNotesBlockText.mockResolvedValueOnce(textGroup("1 2"));
    const { persistence, conflicts, read } = conflictHarness(base, canonical);
    const draft = blockWithText(base, "1 two");
    persistence.localApplyBlockUpdate(blockId, draft);

    await persistence.saveBlockNow(blockId, draft);

    expect(mergeNotesBlockText).toHaveBeenCalledWith(textGroup("one two"), textGroup("1 two"), textGroup("one 2"));
    expect(updateNotesBlock).toHaveBeenLastCalledWith(blockId, blockWithText(base, "1 2"), "b".repeat(64), { changesDatabases: true });
    expect(presentText(read())).toBe("1 2");
    expect(persistence.hasLocalChanges(blockId)).toBe(false);
    expect(conflicts).toEqual([]);
  });

  it("holds the edit when the merge fails", async () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => undefined);
    updateNotesBlock.mockReset().mockRejectedValueOnce(refused());
    mergeNotesBlockText.mockRejectedValueOnce(new Error("worker failed"));
    const { persistence, read } = conflictHarness(base, canonical);
    const draft = blockWithText(base, "1 two");
    persistence.localApplyBlockUpdate(blockId, draft);

    await persistence.saveBlockNow(blockId, draft);

    expect(persistence.readBlockConflict(blockId)).toMatchObject({ kind: "text", mine: draft, theirs: canonical });
    expect(presentText(read())).toBe("1 two");
    expect(warn).toHaveBeenCalledOnce();
    warn.mockRestore();
  });

  it("neither saves nor holds a merge whose page was discarded meanwhile", async () => {
    let finishMerge!: () => void;
    updateNotesBlock.mockReset().mockRejectedValueOnce(refused());
    mergeNotesBlockText.mockImplementationOnce(() => new Promise((resolve) => {
      finishMerge = () => resolve(null);
    }));
    const { persistence, conflicts } = conflictHarness(base, canonical);
    const draft = blockWithText(base, "1 two");
    persistence.localApplyBlockUpdate(blockId, draft);
    const save = persistence.saveBlockNow(blockId, draft);
    await vi.waitFor(() => expect(mergeNotesBlockText).toHaveBeenCalledOnce());

    persistence.discardPendingEditorWrites();
    finishMerge();
    await save;

    expect(updateNotesBlock).toHaveBeenCalledOnce();
    expect(conflicts).toEqual([]);
    expect(persistence.hasLocalChanges(blockId)).toBe(false);
  });

  it("merges again from the original base when the canonical content changes during the replay", async () => {
    const newer = { ...paragraph("one 2 three"), content_revision: "c".repeat(64) };
    updateNotesBlock.mockReset().mockRejectedValueOnce(refused()).mockRejectedValueOnce(refused())
      .mockImplementation(async (_id: string, update: NotesBlockUpdate) => applyBlockUpdate(newer, update));
    mergeNotesBlockText.mockResolvedValueOnce(textGroup("1 2")).mockResolvedValueOnce(textGroup("1 2 three"));
    const { persistence, read, readCanonicalBlock } = conflictHarness(base, newer);
    readCanonicalBlock.mockResolvedValueOnce(canonical);
    const draft = blockWithText(base, "1 two");
    persistence.localApplyBlockUpdate(blockId, draft);

    await persistence.saveBlockNow(blockId, draft);

    expect(mergeNotesBlockText).toHaveBeenLastCalledWith(textGroup("one two"), textGroup("1 two"), textGroup("one 2 three"));
    expect(updateNotesBlock).toHaveBeenLastCalledWith(blockId, blockWithText(base, "1 2 three"), "c".repeat(64), { changesDatabases: true });
    expect(presentText(read())).toBe("1 2 three");
  });

  it("holds the edit when the canonical content keeps changing", async () => {
    updateNotesBlock.mockReset().mockRejectedValue(refused());
    mergeNotesBlockText.mockResolvedValue(textGroup("1 2"));
    const { persistence, read } = conflictHarness(base, canonical);
    const draft = blockWithText(base, "1 two");
    persistence.localApplyBlockUpdate(blockId, draft);

    await persistence.saveBlockNow(blockId, draft);

    expect(persistence.readBlockConflict(blockId)).toMatchObject({ kind: "text", mine: draft });
    expect(presentText(read())).toBe("1 two");
  });

  it("merges typing made during the replay onto the text it saved", async () => {
    const { persistence, save, type, finishReplay, read } = await replaying();
    type("1 two more");
    mergeNotesBlockText.mockResolvedValueOnce(textGroup("1 2 more"));

    finishReplay();
    await save;

    expect(mergeNotesBlockText).toHaveBeenLastCalledWith(textGroup("1 two"), textGroup("1 two more"), textGroup("1 2"));
    expect(presentText(read())).toBe("1 2 more");

    await persistence.flushPendingBlockSaves();

    expect(updateNotesBlock).toHaveBeenLastCalledWith(blockId, blockWithText(base, "1 2 more"), "c".repeat(64), { changesDatabases: true });
    expect(persistence.hasLocalChanges(blockId)).toBe(false);
  });

  it("merges again when typing continues during the merge", async () => {
    const { save, type, finishReplay, read } = await replaying();
    type("1 two more");
    let finishMerge!: () => void;
    mergeNotesBlockText
      .mockImplementationOnce(() => new Promise((resolve) => {
        finishMerge = () => resolve(textGroup("1 2 more"));
      }))
      .mockResolvedValueOnce(textGroup("1 2 more words"));
    finishReplay();
    await vi.waitFor(() => expect(mergeNotesBlockText).toHaveBeenCalledTimes(2));

    type("1 two more words");
    finishMerge();
    await save;

    expect(mergeNotesBlockText).toHaveBeenLastCalledWith(textGroup("1 two"), textGroup("1 two more words"), textGroup("1 2"));
    expect(presentText(read())).toBe("1 2 more words");
  });

  it("sends the merged typing instead of a save queued before the replay finished", async () => {
    const { persistence, save, type, finishReplay, read } = await replaying();
    type("1 two more");
    const flushed = persistence.flushBlockSave(blockId);
    mergeNotesBlockText.mockResolvedValueOnce(textGroup("1 2 more"));

    finishReplay();
    await save;
    await flushed;

    expect(updateNotesBlock).toHaveBeenCalledTimes(3);
    expect(updateNotesBlock).toHaveBeenLastCalledWith(blockId, blockWithText(base, "1 2 more"), "c".repeat(64), { changesDatabases: true });
    expect(presentText(read())).toBe("1 2 more");
    expect(persistence.hasLocalChanges(blockId)).toBe(false);
  });

  it("never sends any of several saves queued before the replay finished", async () => {
    const { persistence, save, type, finishReplay, read } = await replaying();
    type("1 two more");
    const first = persistence.flushBlockSave(blockId);
    type("1 two more words");
    const second = persistence.flushBlockSave(blockId);
    mergeNotesBlockText.mockResolvedValue(textGroup("1 2 more words"));

    finishReplay();
    await Promise.all([save, first, second]);
    await persistence.flushPendingBlockSaves();

    expect(updateNotesBlock.mock.calls.slice(2).map(([, update]) => update))
      .toEqual([blockWithText(base, "1 2 more words")]);
    expect(presentText(read())).toBe("1 2 more words");
    expect(persistence.hasLocalChanges(blockId)).toBe(false);
  });

  it("sends typing and direct saves made after the block became clean on the merged text", async () => {
    const { persistence, save, type, finishReplay, read } = await replaying();
    finishReplay();
    await save;
    expect(persistence.hasLocalChanges(blockId)).toBe(false);

    await persistence.saveBlockNow(blockId, blockWithText(base, "1 2 direct"));
    type("1 2 direct typed");
    await persistence.flushPendingBlockSaves();

    expect(updateNotesBlock.mock.calls.slice(2).map(([, update]) => update))
      .toEqual([blockWithText(base, "1 2 direct"), blockWithText(base, "1 2 direct typed")]);
    expect(presentText(read())).toBe("1 2 direct typed");
  });

  it("retries a bounded number of times and holds the newest canonical content", async () => {
    updateNotesBlock.mockReset().mockRejectedValue(refused());
    mergeNotesBlockText.mockResolvedValue(textGroup("1 2"));
    const { persistence, readCanonicalBlock } = conflictHarness(base, canonical);
    const newest = { ...paragraph("one 2 newest"), content_revision: "d".repeat(64) };
    readCanonicalBlock.mockResolvedValueOnce(canonical).mockResolvedValueOnce(canonical).mockResolvedValueOnce(newest);
    const draft = blockWithText(base, "1 two");
    persistence.localApplyBlockUpdate(blockId, draft);

    await persistence.saveBlockNow(blockId, draft);

    expect(updateNotesBlock).toHaveBeenCalledTimes(4);
    expect(readCanonicalBlock).toHaveBeenCalledTimes(3);
    expect(persistence.readBlockConflict(blockId)).toMatchObject({ kind: "text", mine: draft, theirs: newest });
  });

  it("holds the edit as removed when the block is removed during a retry", async () => {
    updateNotesBlock.mockReset().mockRejectedValue(refused());
    mergeNotesBlockText.mockResolvedValueOnce(textGroup("1 2"));
    const { persistence, readCanonicalBlock } = conflictHarness(base, null);
    readCanonicalBlock.mockResolvedValueOnce(canonical);
    const draft = blockWithText(base, "1 two");
    persistence.localApplyBlockUpdate(blockId, draft);

    await persistence.saveBlockNow(blockId, draft);

    expect(updateNotesBlock).toHaveBeenCalledTimes(2);
    expect(persistence.readBlockConflict(blockId)).toMatchObject({ kind: "removed", mine: draft, theirs: null });
  });

  it("keeps the write for Retry when a retry fails for another reason", async () => {
    updateNotesBlock.mockReset().mockRejectedValueOnce(refused()).mockRejectedValueOnce(new Error("disk full"))
      .mockRejectedValueOnce(refused())
      .mockImplementation(async (_id: string, update: NotesBlockUpdate) => applyBlockUpdate(canonical, update));
    mergeNotesBlockText.mockResolvedValue(textGroup("1 2"));
    const { persistence, read, conflicts } = conflictHarness(base, canonical);
    const draft = blockWithText(base, "1 two");
    persistence.localApplyBlockUpdate(blockId, draft);

    await expect(persistence.saveBlockNow(blockId, draft)).rejects.toThrow("disk full");
    expect(presentText(read())).toBe("1 two");
    expect(persistence.hasLocalChanges(blockId)).toBe(true);

    await persistence.retryEditorMutations();

    expect(presentText(read())).toBe("1 2");
    expect(persistence.hasLocalChanges(blockId)).toBe(false);
    expect(conflicts).toEqual([]);
  });

  it.each(["first", "second"])("holds nothing when the page is discarded during the %s refusal", async (refusal) => {
    let refuse!: () => void;
    const pending = () => new Promise<NotesBlock>((_resolve, reject) => { refuse = () => reject(refused()); });
    updateNotesBlock.mockReset();
    if (refusal === "second") updateNotesBlock.mockRejectedValueOnce(refused());
    updateNotesBlock.mockImplementationOnce(pending);
    mergeNotesBlockText.mockResolvedValueOnce(refusal === "second" ? textGroup("1 2") : null);
    const { persistence, conflicts } = conflictHarness(base, canonical);
    const draft = blockWithText(base, "1 two");
    persistence.localApplyBlockUpdate(blockId, draft);
    const save = persistence.saveBlockNow(blockId, draft);
    await vi.waitFor(() => expect(updateNotesBlock).toHaveBeenCalledTimes(refusal === "second" ? 2 : 1));

    persistence.discardPendingEditorWrites();
    refuse();
    await save;

    expect(conflicts).toEqual([]);
    expect(persistence.hasLocalChanges(blockId)).toBe(false);
  });

  it("holds instead of merging when a structural edit that captured the block is queued", async () => {
    updateNotesBlock.mockReset().mockRejectedValue(refused());
    mergeNotesBlockText.mockResolvedValue(textGroup("1 2"));
    const { persistence, read } = conflictHarness(base, canonical);
    const draft = blockWithText(base, "1 two");
    persistence.localApplyBlockUpdate(blockId, draft);
    persistence.scheduleBlockSave(blockId, draft);
    persistence.localApplyBlockUpdate(blockId, blockWithText(base, "1"));
    const structural = vi.fn(async () => { throw refused(); });

    await persistence.enqueueEditorMutation(structural);

    expect(updateNotesBlock).toHaveBeenCalledOnce();
    expect(structural).toHaveBeenCalledOnce();
    expect(persistence.readBlockConflict(blockId)).toMatchObject({ kind: "text", mine: draft, theirs: canonical });
    expect(presentText(read())).toBe("1 two");
  });

  it("holds instead of merging when the structural edit is queued while the merge runs", async () => {
    let finishMerge!: () => void;
    updateNotesBlock.mockReset().mockRejectedValue(refused());
    mergeNotesBlockText.mockImplementationOnce(() => new Promise((resolve) => {
      finishMerge = () => resolve(textGroup("1 2"));
    }));
    const { persistence, read } = conflictHarness(base, canonical);
    const draft = blockWithText(base, "1 two");
    persistence.localApplyBlockUpdate(blockId, draft);
    const save = persistence.saveBlockNow(blockId, draft);
    await vi.waitFor(() => expect(mergeNotesBlockText).toHaveBeenCalledOnce());

    persistence.localApplyBlockUpdate(blockId, blockWithText(base, "1"));
    const structural = persistence.enqueueEditorMutation(async () => { throw refused(); });
    finishMerge();
    await Promise.all([save, structural]);

    expect(updateNotesBlock).toHaveBeenCalledOnce();
    expect(persistence.readBlockConflict(blockId)).toMatchObject({ mine: draft, theirs: canonical });
    expect(presentText(read())).toBe("1 two");
  });

  it("holds the edit when a structural edit is queued while the merged save is in flight", async () => {
    const { persistence, save, finishReplay, read } = await replaying();
    persistence.localApplyBlockUpdate(blockId, blockWithText(base, "1"));
    const structural = persistence.enqueueEditorMutation(async () => { throw refused(); });

    finishReplay();
    await Promise.all([save, structural]);
    await persistence.flushPendingBlockSaves();

    expect(updateNotesBlock).toHaveBeenCalledTimes(2);
    expect(persistence.readBlockConflict(blockId)?.mine).toEqual(blockWithText(base, "1 two"));
    expect(presentText(persistence.readBlockConflict(blockId)?.theirs ?? undefined)).toBe("1 2");
    expect(presentText(read())).toBe("1 two");
  });

  it("holds the edit when a structural edit is queued while later typing is merged", async () => {
    const { persistence, save, type, finishReplay, read } = await replaying();
    type("1 two more");
    let finishMerge!: () => void;
    mergeNotesBlockText.mockImplementationOnce(() => new Promise((resolve) => {
      finishMerge = () => resolve(textGroup("1 2 more"));
    }));
    finishReplay();
    await vi.waitFor(() => expect(mergeNotesBlockText).toHaveBeenCalledTimes(2));

    persistence.localApplyBlockUpdate(blockId, blockWithText(base, "1"));
    const structural = persistence.enqueueEditorMutation(async () => { throw refused(); });
    finishMerge();
    await Promise.all([save, structural]);

    expect(updateNotesBlock).toHaveBeenCalledTimes(2);
    expect(persistence.readBlockConflict(blockId)?.mine).toEqual(blockWithText(base, "1 two more"));
    expect(presentText(read())).toBe("1 two more");
  });

  it("holds typing queued for a block that a structural edit removed while its merge was in flight", async () => {
    const { persistence, save, type, finishReplay, write } = await replaying();
    type("1 two more");
    write(undefined);
    finishReplay();
    await save;
    await persistence.flushPendingBlockSaves();

    expect(updateNotesBlock).toHaveBeenCalledTimes(2);
    expect(persistence.readBlockConflict(blockId)?.mine).toEqual(blockWithText(base, "1 two more"));
  });
});

describe("notes block persistence while an edit is held", () => {
  const base = { ...paragraph("Base"), content_revision: "a".repeat(64) };
  const canonical = { ...paragraph("Theirs"), content_revision: "b".repeat(64) };

  async function held() {
    updateNotesBlock.mockReset().mockRejectedValueOnce(refused())
      .mockImplementation(async (_id: string, update: NotesBlockUpdate) => applyBlockUpdate(canonical, update));
    appendNotesBlockChildren.mockReset().mockResolvedValue({ results: [] });
    trashNotesBlock.mockReset();
    const harness = conflictHarness(base, canonical);
    const draft = blockWithText(base, "Mine");
    harness.persistence.localApplyBlockUpdate(blockId, draft);
    await harness.persistence.saveBlockNow(blockId, draft);
    expect(harness.persistence.readBlockConflict(blockId)).toBeDefined();
    return harness;
  }

  it("keeps typing made in a held block as the held text without saving it", async () => {
    const { persistence, conflicts, read } = await held();
    const later = blockWithText(base, "Mine and more");
    persistence.localApplyBlockUpdate(blockId, later);
    persistence.scheduleBlockSave(blockId, later);
    await persistence.flushPendingBlockSaves();

    expect(updateNotesBlock).toHaveBeenCalledOnce();
    expect(presentText(read())).toBe("Mine and more");
    expect(notesText(persistence.readBlockConflict(blockId)?.mine)).toBe("Mine and more");
    expect(notesText(conflicts.at(-1)?.mine)).toBe("Mine and more");
  });

  it("keeps a held block unsaved when a structural edit commits", async () => {
    const { persistence } = await held();
    await persistence.enqueueEditorMutation(async () => undefined);
    expect(persistence.hasLocalChanges(blockId)).toBe(true);
    expect(persistence.readBlockConflict(blockId)).toBeDefined();
  });

  it("lets a later choice settle a held edit after a failed choice", async () => {
    const { persistence, read } = await held();
    updateNotesBlock.mockRejectedValueOnce(new Error("Disk unavailable"));
    await expect(persistence.resolveBlockConflict(blockId, "mine")).rejects.toThrow("Disk unavailable");
    expect(persistence.readBlockConflict(blockId)).toBeDefined();

    await persistence.resolveBlockConflict(blockId, "theirs");

    expect(persistence.readBlockConflict(blockId)).toBeUndefined();
    expect(presentText(read())).toBe("Theirs");
    const later = vi.fn(async () => undefined);
    await persistence.enqueueEditorMutation(later);
    expect(later).toHaveBeenCalledOnce();
  });
});

/** The text group of a paragraph. */
function textGroup(content: string): NotesTextGroup {
  const block = paragraph(content);
  if (block.type !== "paragraph") throw new Error("expected paragraph");
  return { rich_text: block.paragraph.rich_text };
}

/** Plain text of a block update, or `null` when absent. */
function notesText(update: NotesBlockUpdate | undefined): string | null {
  return update ? blockPlainText(applyBlockUpdate(paragraph(""), update)) : null;
}
