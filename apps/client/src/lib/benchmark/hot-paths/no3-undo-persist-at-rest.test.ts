// @vitest-environment jsdom

/**
 * NO3 (M3, `interaction.md`): Notes undo history persists at rest, not mid-burst.
 *
 * Wires the real Notes editor modules the way the editor session does (tree projection, block persistence with the
 * product's 350 ms block-save debounce, the undo controller, and the rich-text block actions) and types for 60 s
 * under fake timers: words of five characters 120 ms apart, with a 400 ms pause after each word, as a person types
 * in bursts. The counting IPC mock answers block saves and undo persists, so every native write shows in its counts.
 *
 * Counted units over the 60 s:
 * - `undoPersists`: `notes_save_undo_state` calls. `record()` restarts a 250 ms timer on every keystroke
 *   (`undo.ts` `schedulePersist`), so each pause longer than 250 ms writes the whole serialized history once.
 * - `flushedBlockSaves`: `notes_update_block` calls sent by that persist, before the block's own 350 ms debounce.
 *   The persist awaits `flushPendingBlockSaves`, which sends every scheduled block save at once, so the block save
 *   rides the undo timer instead of its debounce.
 * - `blockSaves`: every `notes_update_block` call.
 * - `persistedBytes`: summed length of the persisted history JSON, reported only.
 *
 * At the pin, the 68 words give 68 undo persists, and all 68 block saves are flushed early by those persists. "Done
 * when" (typing for 60 s produces persists only at rest) expects one undo persist, after the 2 s idle that follows
 * the last word, and the block saves to fire from their own debounce: flip the assertion to `undoPersists: 1` and
 * `flushedBlockSaves: 0`, keeping `blockSaves: 68` (each 400 ms pause still exceeds the 350 ms block debounce).
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import { installCountingIpc, type CountingIpc, type IpcArgs } from "$lib/benchmark/bench-kit/ipc";
import { reportCount, reportTiming } from "$lib/benchmark/bench-kit/timer";
import { createNotesPageFixture, type NotesPageFixture } from "$lib/benchmark/bench-kit/fixtures/notes";
import { dbUrlHandlers } from "$lib/benchmark/bench-kit/fixtures/quick-notes";
import { blockPlainText } from "$lib/notes/blocks/factory";
import { createNotesRichTextBlockActions } from "$lib/stores/notes/block-actions/rich-text";
import { createNotesBlockPersistence } from "$lib/stores/notes/persistence";
import { NotesTreeProjectionController } from "$lib/stores/notes/tree-projection.svelte";
import { createNotesUndoController } from "$lib/stores/notes/undo";

/** The editor session's block-save debounce (`BLOCK_SAVE_DEBOUNCE_MS` in `editor-session.svelte.ts`). */
const BLOCK_SAVE_DEBOUNCE_MS = 350;
const TYPING_MS = 60_000;
const WORD_LENGTH = 5;
const KEY_INTERVAL_MS = 120;
/** Pause after the last key of a word, longer than both the 250 ms undo timer and the block-save debounce. */
const WORD_PAUSE_MS = 400;
/** Rest after typing; longer than the 2 s idle "Done when" names. */
const REST_MS = 3_000;
const WORD_MS = (WORD_LENGTH - 1) * KEY_INTERVAL_MS + WORD_PAUSE_MS;
const WORDS = Math.floor(TYPING_MS / WORD_MS);

interface TypingWork {
  undoPersists: number;
  blockSaves: number;
  flushedBlockSaves: number;
  persistedBytes: number;
}

interface NotesEditorHarness {
  type(character: string): Promise<void>;
  dispose(): void;
}

function argString(args: IpcArgs, key: string): string {
  const value = args?.[key];
  if (typeof value !== "string") throw new Error(`Notes bench IPC call has no ${key}`);
  return value;
}

/** The editor session's wiring of projection, persistence, undo, and rich-text actions for one open page. */
function openPage(fixture: NotesPageFixture, blockId: string, ipc: CountingIpc): NotesEditorHarness {
  const readSelectedPageId = (): string => fixture.pageId;
  const projection = new NotesTreeProjectionController({ readSelectedPageId });
  projection.setLoadedPage(fixture.loaded);
  ipc.handle("notes_update_block", (args) => {
    const saved = projection.blocksById[argString(args, "blockId")];
    if (!saved) throw new Error("Notes bench saved a block that is not loaded");
    return { value: saved, nextHistoryCheckpointAt: null };
  });
  const persistence = createNotesBlockPersistence({
    readBlock: (id) => projection.blocksById[id],
    beforeSave: async () => undefined,
    replaceBlock: (block) => projection.replaceBlock(block),
    setLoadError: () => undefined,
    currentPageId: readSelectedPageId,
    debounceMs: BLOCK_SAVE_DEBOUNCE_MS,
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
    readTreeState: () => projection.treeState(),
    loadPageTreeForUndo: async () => undefined,
    requestBlockFocus: () => undefined,
    flushPendingMutations: persistence.flushPendingBlockSaves,
    applyLocalSnapshot: (target, source) => projection.applyLocalUndoSnapshot(target, source),
  });
  undo.reset(fixture.pageId);
  const actions = createNotesRichTextBlockActions({
    readSelectedPageId,
    blockById: (id) => projection.blocksById[id],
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
    createUndoSnapshotForBlocks: undo.snapshotBlocks,
    recordUndo: undo.record,
  });

  return {
    async type(character) {
      const block = projection.blocksById[blockId];
      if (!block) throw new Error(`Notes bench block ${blockId} is not loaded`);
      const text = `${blockPlainText(block)}${character}`;
      await actions.updateBlockText(blockId, text, { start: text.length, end: text.length });
    },
    dispose() {
      undo.dispose();
      persistence.discardPendingEditorWrites();
    },
  };
}

/** Type {@link WORDS} words in bursts, then rest, counting the writes. Returns the work and the wall time. */
async function typeForAMinute(ipc: CountingIpc, fixture: NotesPageFixture): Promise<{ work: TypingWork; ms: number }> {
  const blockId = fixture.rootIds[Math.floor(fixture.rootIds.length / 2)];
  const editor = openPage(fixture, blockId, ipc);
  let undoPersists = 0;
  let persistedBytes = 0;
  let scheduledSaves = 0;
  let flushedBlockSaves = 0;
  ipc.handle("notes_save_undo_state", (args) => {
    undoPersists += 1;
    persistedBytes += argString(args, "stateJson").length;
    return null;
  });
  ipc.handle("notes_clear_undo_state", () => null);
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  const started = performance.now();
  try {
    for (let word = 0; word < WORDS; word += 1) {
      for (let key = 0; key < WORD_LENGTH; key += 1) {
        await editor.type(String.fromCharCode(97 + ((word + key) % 26)));
        scheduledSaves = ipc.calls("notes_update_block");
        const wait = key === WORD_LENGTH - 1 ? WORD_PAUSE_MS : KEY_INTERVAL_MS;
        // Advance to just before the block debounce would fire, so a save sent earlier is one the undo timer flushed.
        if (wait > BLOCK_SAVE_DEBOUNCE_MS) {
          await vi.advanceTimersByTimeAsync(BLOCK_SAVE_DEBOUNCE_MS - 1);
          flushedBlockSaves += ipc.calls("notes_update_block") - scheduledSaves;
          await vi.advanceTimersByTimeAsync(wait - BLOCK_SAVE_DEBOUNCE_MS + 1);
        } else {
          await vi.advanceTimersByTimeAsync(wait);
        }
      }
    }
    await vi.advanceTimersByTimeAsync(REST_MS);
    const ms = performance.now() - started;
    return {
      work: { undoPersists, blockSaves: ipc.calls("notes_update_block"), flushedBlockSaves, persistedBytes },
      ms,
    };
  } finally {
    vi.useRealTimers();
    editor.dispose();
  }
}

describe("NO3: Notes undo history persists at rest", () => {
  let ipc: CountingIpc;

  afterEach(() => {
    ipc.dispose();
  });

  it("writes the undo history after every pause in a minute of typing", async () => {
    ipc = installCountingIpc({ ...dbUrlHandlers });
    const fixture = createNotesPageFixture({ blockCount: 500 });
    const { work, ms } = await typeForAMinute(ipc, fixture);

    reportTiming({ label: "NO3 60 s of typing, 500-block page", medianMs: ms, samplesMs: [ms] }, { words: WORDS });
    reportCount("NO3 60 s of typing, 500-block page", { words: WORDS, ...work });
    expect(ipc.unhandled()).toEqual([]);
    expect(WORDS).toBe(68);
    // One persist per pause; each persist flushes the word's block save before the 350 ms debounce.
    expect({ ...work, persistedBytes: undefined }).toEqual({
      undoPersists: 68,
      blockSaves: 68,
      flushedBlockSaves: 68,
      persistedBytes: undefined,
    });
  });
});
