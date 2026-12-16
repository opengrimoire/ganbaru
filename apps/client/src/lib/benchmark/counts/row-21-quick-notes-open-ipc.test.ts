// @vitest-environment jsdom

/**
 * Row 21: IPC calls awaited before Quick notes opens after an edit.
 *
 * The title bar's `openQuickNotes` shows the panel only after `preloadQuickNotesInitialSnapshot()` resolves; nothing
 * else it awaits touches IPC. This bench mounts the real panel, pins one note there, closes it, and then runs that
 * same preload in hold mode, counting the calls the open waits on and how many serial round trips they take. The
 * title bar itself is not mounted, because its open path awaits exactly this function.
 *
 * The edit is a pin, which publishes the change and so invalidates the startup snapshot. A text edit saved from the
 * note editor does not publish by itself, so this count covers changes that go through `applyMutation`.
 */
import { mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { installCountingIpc, settle, type CountingIpc } from "$lib/benchmark/bench-kit/ipc";
import { reportCount } from "$lib/benchmark/bench-kit/timer";
import {
  createQuickNotesFixture,
  dbUrlHandlers,
  syncNoticeHandlers,
  createVaultConfigHandlers,
} from "$lib/benchmark/bench-kit/fixtures/quick-notes";
import QuickNotesPanel from "$lib/components/quick-notes/QuickNotesPanel.svelte";
import {
  invalidateQuickNotesInitialSnapshot,
  preloadQuickNotesInitialSnapshot,
  readQuickNotesInitialSnapshot,
} from "$lib/quick-notes/initial-snapshot";
import { flushConfig } from "$lib/vault/config";

vi.mock("$lib/components/quick-notes/QuickNotesMasonry.svelte", async () => ({
  default: (await import("./QuickNotesMasonryStub.test.svelte")).default,
}));

const NOTE_COUNT = 600;
/** Notes the first page of `listQuickNotes` holds. */
const LIST_PAGE_SIZE = 60;
/** Upper bound on release rounds, so a preload that never resolves fails instead of spinning. */
const MAX_ROUNDS = 20;

/** Stand-in for browser observers jsdom lacks; the panel only needs them to exist. */
class InertObserver {
  observe(): void {}
  unobserve(): void {}
  disconnect(): void {}
}

function cards(): number {
  return document.querySelectorAll("[data-quick-note-id]").length;
}

/** Result of releasing held calls round by round until a promise settles. */
interface HeldRun {
  /** Release rounds that had at least one held call, which is the serial round trip count. */
  rounds: number;
  /** Calls released in each round. */
  perRound: number[];
}

/**
 * Releases every held call, round by round, until `done` settles.
 *
 * @param ipc A counting mock installed in hold mode.
 * @param done The promise the caller waits on.
 */
async function releaseUntilSettled(ipc: CountingIpc, done: Promise<unknown>): Promise<HeldRun> {
  let settled = false;
  void done.then(() => { settled = true; }, () => { settled = true; });
  await settle();
  const perRound: number[] = [];
  while (!settled) {
    if (perRound.length >= MAX_ROUNDS) throw new Error("held IPC run did not settle");
    const released = await ipc.releasePending();
    if (released === 0 && !settled) throw new Error("held IPC run stalled with nothing to release");
    perRound.push(released);
  }
  return { rounds: perRound.length, perRound };
}

describe("row 21: Quick notes open after an edit", () => {
  let ipc: CountingIpc | null = null;
  let target: HTMLDivElement;
  let component: ReturnType<typeof mount> | null = null;

  beforeEach(() => {
    invalidateQuickNotesInitialSnapshot();
    vi.stubGlobal("ResizeObserver", InertObserver);
    vi.stubGlobal("IntersectionObserver", InertObserver);
    target = document.createElement("div");
    document.body.append(target);
  });

  afterEach(async () => {
    if (component) await unmount(component);
    component = null;
    target.remove();
    ipc?.dispose();
    ipc = null;
    vi.unstubAllGlobals();
  });

  it("waits on the tags read and the first page read after one pin", async () => {
    const fixture = createQuickNotesFixture({ count: NOTE_COUNT });
    const handlers = { ...dbUrlHandlers, ...syncNoticeHandlers, ...createVaultConfigHandlers(), ...fixture.handlers };
    const live = installCountingIpc(handlers);
    ipc = live;
    await flushConfig();
    live.reset();

    component = mount(QuickNotesPanel, { target, props: { onClose: () => undefined } });
    await vi.waitFor(() => expect(cards()).toBe(LIST_PAGE_SIZE));
    await settle();
    // Before any edit the panel's first read leaves a resident snapshot, so an open would wait on nothing.
    expect(readQuickNotesInitialSnapshot()).not.toBeNull();

    const pin = document.querySelector<HTMLButtonElement>('[data-quick-note-id] button[aria-label="Pin note"]');
    expect(pin).not.toBeNull();
    const editedId = pin?.closest<HTMLElement>("[data-quick-note-id]")?.dataset.quickNoteId;
    const edited = fixture.notes.find((note) => note.id === editedId);
    expect(edited?.pinned).toBe(false);
    live.reset();
    pin?.click();
    await vi.waitFor(() => expect(live.calls("quick_notes_set_pinned")).toBe(1));
    await settle(10);
    expect(edited?.pinned).toBe(true);
    expect(live.unhandled()).toEqual([]);

    await unmount(component);
    component = null;
    await settle();
    expect(live.unhandled()).toEqual([]);
    live.dispose();

    // The reload after the pin recached the All window, but the tag cache stays empty, so there is no snapshot.
    expect(readQuickNotesInitialSnapshot()).toBeNull();

    const held = installCountingIpc(handlers, { hold: true });
    ipc = held;
    const open = preloadQuickNotesInitialSnapshot();
    const run = await releaseUntilSettled(held, open);
    const snapshot = await open;

    reportCount("row 21 quick notes open IPC after an edit", {
      awaitedCalls: held.calls(),
      serialRounds: run.rounds,
      perRound: run.perRound.join("+"),
    });

    expect(held.unhandled()).toEqual([]);
    expect(snapshot.window.notes).toHaveLength(LIST_PAGE_SIZE);
    expect(snapshot.tags).toHaveLength(fixture.tags.length);
    expect(held.counts()).toEqual({ quick_notes_list_tags: 1, quick_notes_list: 1 });
    expect(held.calls()).toBe(2);
    expect(run.perRound).toEqual([2]);
  });
});
