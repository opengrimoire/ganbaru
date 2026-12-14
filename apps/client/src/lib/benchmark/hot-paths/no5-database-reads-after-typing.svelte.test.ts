// @vitest-environment jsdom

/**
 * NO5 (M3, `interaction.md`): a Notes mutation refreshes only the database views that show it.
 *
 * Saves typed text in a page through the real `updateNotesBlock` (the call block persistence makes when a block's
 * debounced save fires), while three database views next to it are mounted. Each view is hosted the way the database
 * views wire it (`NotesDatabaseBoardView.svelte` and its siblings): an effect reads `notesDatabaseSession.revision`
 * and loads its resource through `notesDatabaseSession.load`, which reuses the cached rows only while the generation
 * is unchanged. The loader counts as one database read.
 *
 * Counted units over 20 typed-word saves:
 * - `invalidations`: reruns of the `notesDatabaseSession.revision` read. `invokeNotesMutation` calls
 *   `publishNotesDatabaseChange` after every Notes mutation, which bumps the generation, so every text save
 *   invalidates every view.
 * - `databaseReads`: loader calls, one per mounted view per save.
 *
 * At the pin, 20 saves give 20 invalidations and 60 database reads. "Done when" (typing in a page next to a database
 * view causes zero database reads) expects both to be 0: flip the assertion to `{ invalidations: 0, databaseReads: 0 }`.
 * Not covered: the mention notification listing `App.svelte` reruns on the same signal, which needs the App shell.
 */
import { flushSync } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import { installCountingIpc, settle, type CountingIpc } from "$lib/benchmark/bench-kit/ipc";
import { medianTime, reportCount, reportTiming } from "$lib/benchmark/bench-kit/timer";
import { createNotesPageFixture } from "$lib/benchmark/bench-kit/fixtures/notes";
import { dbUrlHandlers } from "$lib/benchmark/bench-kit/fixtures/quick-notes";
import { updateNotesBlock } from "$lib/api/notes";
import { blockUpdateFromBlock } from "$lib/notes/blocks/updates";
import { databaseResource, notesDatabaseSession } from "$lib/notes/database/session.svelte";
import type { NotesDatabaseView } from "$lib/notes/types";

const SAVES = 20;
const MOUNTED_VIEWS = 3;

interface MountedViews {
  invalidations: () => number;
  databaseReads: () => number;
  dispose: () => void;
}

/** Host `count` database views that reload on the session revision, as the view components do. */
function mountDatabaseViews(count: number): MountedViews {
  let reads = 0;
  let runs = 0;
  const loader = async (): Promise<NotesDatabaseView[]> => {
    reads += 1;
    return [];
  };
  const dispose = $effect.root(() => {
    for (let view = 0; view < count; view += 1) {
      const resource = databaseResource("views", `data-source-${view}`);
      $effect(() => {
        notesDatabaseSession.revision;
        if (view === 0) runs += 1;
        void notesDatabaseSession.load(resource, loader);
      });
    }
  });
  flushSync();
  return {
    invalidations: () => runs - 1,
    databaseReads: () => reads,
    dispose,
  };
}

describe("NO5: Notes database reads after typing", () => {
  let ipc: CountingIpc;

  afterEach(async () => {
    await settle();
    ipc.dispose();
  });

  it("reloads every mounted database view after every text save", async () => {
    const fixture = createNotesPageFixture({ blockCount: 50 });
    const block = fixture.blocks[1];
    ipc = installCountingIpc({
      ...dbUrlHandlers,
      notes_update_block: () => ({ value: block, nextHistoryCheckpointAt: null }),
    });
    const views = mountDatabaseViews(MOUNTED_VIEWS);
    try {
      await settle();
      const initialReads = views.databaseReads();
      expect(initialReads).toBe(MOUNTED_VIEWS);

      for (let save = 0; save < SAVES; save += 1) {
        await updateNotesBlock(block.id, blockUpdateFromBlock(block));
        flushSync();
        await settle();
      }
      const work = {
        invalidations: views.invalidations(),
        databaseReads: views.databaseReads() - initialReads,
      };
      const timing = await medianTime("NO5 one text save with 3 database views", async () => {
        await updateNotesBlock(block.id, blockUpdateFromBlock(block));
        flushSync();
        await settle(1);
      }, { runs: 15, warmup: 3 });
      reportTiming(timing, { views: MOUNTED_VIEWS });
      reportCount("NO5 20 text saves with 3 database views", { saves: SAVES, views: MOUNTED_VIEWS, ...work });

      expect(ipc.unhandled()).toEqual([]);
      expect(work).toEqual({ invalidations: SAVES, databaseReads: SAVES * MOUNTED_VIEWS });
    } finally {
      views.dispose();
    }
  });
});
