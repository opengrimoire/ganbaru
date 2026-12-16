// @vitest-environment jsdom

/**
 * NO5 (M3, `interaction.md`): a Notes mutation refreshes only the database views that show it.
 *
 * Saves typed text in a page through the real `updateNotesBlock` with the effects the editor session names for a
 * block save (`notesBlockSaveChangesDatabases`), while three database views next to it are mounted. Each view is
 * hosted the way the database views wire it (`NotesDatabaseBoardView.svelte` and its siblings): an effect reads
 * `notesDatabaseSession.revision` and loads its resource through `notesDatabaseSession.load`, which reuses the cached
 * rows only while the generation is unchanged. The loader counts as one database read.
 *
 * Counted units over 20 typed-word saves:
 * - `invalidations`: reruns of the `notesDatabaseSession.revision` read, bumped by `publishNotesDatabaseChange`.
 * - `databaseReads`: loader calls, one per mounted view per invalidation.
 *
 * Before NO5, every Notes mutation invalidated every view: 20 saves gave 20 invalidations and 60 database reads in
 * any page. Typing in an ordinary page now gives none; typing in a database row still reloads the views, since they
 * show the row's last edited time. Not covered: the mention notification listing `App.svelte` reruns after each
 * block save, which needs the App shell.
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
import { notesBlockSaveChangesDatabases } from "$lib/notes/database/change-scope";
import type { NotesBlock, NotesDatabaseView, NotesPage } from "$lib/notes/types";

const SAVES = 20;
const MOUNTED_VIEWS = 3;

interface MountedViews {
  invalidations: () => number;
  databaseReads: () => number;
  dispose: () => void;
}

let mounts = 0;

/**
 * Host `count` database views that reload on the session revision, as the view components do. Each mount uses its own
 * data sources, so no cached rows carry over from an earlier mount.
 */
function mountDatabaseViews(count: number): MountedViews {
  let reads = 0;
  let runs = 0;
  mounts += 1;
  const mount = mounts;
  const loader = async (): Promise<NotesDatabaseView[]> => {
    reads += 1;
    return [];
  };
  const dispose = $effect.root(() => {
    for (let view = 0; view < count; view += 1) {
      const resource = databaseResource("views", `data-source-${mount}-${view}`);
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

/** Save typed text `SAVES` times as the editor session does, and count the database work next to it. */
async function typeNextToDatabaseViews(page: NotesPage, block: NotesBlock, label: string) {
  const views = mountDatabaseViews(MOUNTED_VIEWS);
  const save = async () => {
    await updateNotesBlock(block.id, blockUpdateFromBlock(block), undefined, {
      changesDatabases: notesBlockSaveChangesDatabases(block, page),
    });
    flushSync();
    await settle();
  };
  try {
    await settle();
    const initialReads = views.databaseReads();
    expect(initialReads).toBe(MOUNTED_VIEWS);
    for (let index = 0; index < SAVES; index += 1) await save();
    const work = {
      invalidations: views.invalidations(),
      databaseReads: views.databaseReads() - initialReads,
    };
    const timing = await medianTime(`NO5 one text save with 3 database views, ${label}`, save, { runs: 15, warmup: 3 });
    reportTiming(timing, { views: MOUNTED_VIEWS });
    reportCount(`NO5 20 text saves with 3 database views, ${label}`, { saves: SAVES, views: MOUNTED_VIEWS, ...work });
    return work;
  } finally {
    views.dispose();
  }
}

describe("NO5: Notes database reads after typing", () => {
  let ipc: CountingIpc;

  afterEach(async () => {
    await settle();
    ipc.dispose();
  });

  it("leaves mounted database views loaded while typing in an ordinary page", async () => {
    const fixture = createNotesPageFixture({ blockCount: 50 });
    const block = fixture.blocks[1];
    ipc = installCountingIpc({
      ...dbUrlHandlers,
      notes_update_block: () => ({ value: block, nextHistoryCheckpointAt: null }),
    });
    const work = await typeNextToDatabaseViews(fixture.loaded.page, block, "ordinary page");

    expect(ipc.unhandled()).toEqual([]);
    expect(work).toEqual({ invalidations: 0, databaseReads: 0 });
  });

  it("reloads mounted database views while typing in a database row, whose last edited time they show", async () => {
    const fixture = createNotesPageFixture({ blockCount: 50 });
    const block = fixture.blocks[1];
    const rowPage: NotesPage = { ...fixture.loaded.page, parent: { type: "data_source_id", data_source_id: "data-source-0" } };
    ipc = installCountingIpc({
      ...dbUrlHandlers,
      notes_update_block: () => ({ value: block, nextHistoryCheckpointAt: null }),
    });
    const work = await typeNextToDatabaseViews(rowPage, block, "database row");

    expect(ipc.unhandled()).toEqual([]);
    expect(work).toEqual({ invalidations: SAVES, databaseReads: SAVES * MOUNTED_VIEWS });
  });
});
