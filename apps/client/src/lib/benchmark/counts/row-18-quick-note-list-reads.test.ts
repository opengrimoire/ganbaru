// @vitest-environment jsdom

/**
 * Row 18: list reads after editing one Quick note with 600 notes loaded.
 *
 * Mounts the real Quick notes panel over the counting IPC mock, loads every page through its Load more button the way
 * a user scrolling to the end does, pins one note, and counts the `quick_notes_list` calls the reload after that one
 * write makes. The card layout is replaced by a bench stub so 600 cards do not dominate the run time; the panel's
 * load, mutation, and reload code is the real one.
 *
 * The edit is a pin, which can move the note, so the panel reads the view again: the first page, which is the window it
 * caches, then the rest in one request. A color, tag, or reminder change and a text edit that keep every note in place
 * patch the loaded notes and read nothing.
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
import { invalidateQuickNotesInitialSnapshot } from "$lib/quick-notes/initial-snapshot";
import { flushConfig } from "$lib/vault/config";

vi.mock("$lib/components/quick-notes/QuickNotesMasonry.svelte", async () => ({
  default: (await import("./QuickNotesMasonryStub.test.svelte")).default,
}));

const NOTE_COUNT = 600;
/** Page size `listQuickNotes` sends with every request. */
const LIST_PAGE_SIZE = 60;
/** Generous bound for mounting and paging through 600 notes in jsdom. */
const BENCH_TIMEOUT_MS = 20_000;

/** Stand-in for browser observers jsdom lacks; the panel only needs them to exist. */
class InertObserver {
  observe(): void {}
  unobserve(): void {}
  disconnect(): void {}
}

function cards(): number {
  return document.querySelectorAll("[data-quick-note-id]").length;
}

function loadMoreButton(): HTMLButtonElement | null {
  return [...document.querySelectorAll<HTMLButtonElement>("button")]
    .find((button) => button.textContent?.trim() === "Load more quick notes") ?? null;
}

/** Cursor each `quick_notes_list` call sent, in call order. */
function listCursors(ipc: CountingIpc): unknown[] {
  return ipc.log()
    .filter((call) => call.command === "quick_notes_list")
    .map((call) => {
      const request = call.args?.request;
      return typeof request === "object" && request !== null ? (request as Record<string, unknown>).cursor : undefined;
    });
}

describe("row 18: Quick notes list reads after one edit", () => {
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

  it("reads the loaded notes again in two requests after pinning one note", async () => {
    const fixture = createQuickNotesFixture({ count: NOTE_COUNT });
    const counting = installCountingIpc({ ...dbUrlHandlers, ...syncNoticeHandlers, ...createVaultConfigHandlers(), ...fixture.handlers });
    ipc = counting;
    await flushConfig();
    counting.reset();
    component = mount(QuickNotesPanel, { target, props: { onClose: () => undefined } });

    await vi.waitFor(() => expect(cards()).toBe(LIST_PAGE_SIZE));
    const pages = fixture.activePageCount(LIST_PAGE_SIZE);
    for (let page = 1; page < pages; page += 1) {
      const button = loadMoreButton();
      expect(button).not.toBeNull();
      button?.click();
      await vi.waitFor(() => expect(cards()).toBe(Math.min(NOTE_COUNT, (page + 1) * LIST_PAGE_SIZE)));
    }
    await settle();

    expect(cards()).toBe(NOTE_COUNT);
    expect(loadMoreButton()).toBeNull();
    expect(counting.unhandled()).toEqual([]);

    const edited = fixture.notes.find((note) => !note.pinned);
    expect(edited).toBeDefined();
    const pin = document.querySelector<HTMLButtonElement>(`[data-quick-note-id="${edited?.id}"] button[aria-label="Pin note"]`);
    expect(pin).not.toBeNull();

    counting.reset();
    pin?.click();
    await vi.waitFor(() => expect(counting.calls("quick_notes_set_pinned")).toBe(1));
    await vi.waitFor(() => expect(counting.calls("quick_notes_list")).toBeGreaterThan(0));
    await settle(10);

    const listReads = counting.calls("quick_notes_list");
    reportCount("row 18 quick note list reads after one edit", {
      loadedNotes: NOTE_COUNT,
      pageSize: LIST_PAGE_SIZE,
      listReads,
      totalCalls: counting.calls(),
    });

    expect(counting.unhandled()).toEqual([]);
    expect(edited?.pinned).toBe(true);
    expect(cards()).toBe(NOTE_COUNT);
    // The reload reads the first page, then every other loaded note in one request.
    expect(listCursors(counting)[0]).toBeNull();
    expect(counting.counts()).toEqual({ quick_notes_set_pinned: 1, quick_notes_list: 2 });
    expect(listReads).toBe(2);
  }, BENCH_TIMEOUT_MS);
});
