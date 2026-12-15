import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { QuickNote, QuickNotesWindow } from "./types";

const api = vi.hoisted(() => ({
  notes: [] as string[],
  listCalls: 0,
  tagCalls: 0,
}));

vi.mock("$lib/api/quick-notes", () => ({
  listQuickNotes: async (): Promise<QuickNotesWindow> => {
    api.listCalls += 1;
    return { notes: api.notes.map((id) => ({ id }) as QuickNote), nextCursor: null };
  },
  listQuickNoteTags: async () => {
    api.tagCalls += 1;
    return [];
  },
}));

const {
  QUICK_NOTES_SNAPSHOT_REFRESH_QUIET_MS,
  cacheQuickNotesViewWindow,
  invalidateQuickNotesInitialSnapshot,
  preloadQuickNotesInitialSnapshot,
  readQuickNotesInitialSnapshot,
  readQuickNotesViewWindow,
  resetQuickNotesInitialSnapshot,
} = await import("./initial-snapshot");

function shownIds(): string[] | undefined {
  return readQuickNotesInitialSnapshot()?.window.notes.map((note) => note.id);
}

beforeEach(() => {
  vi.useFakeTimers();
  api.notes = [];
  api.listCalls = 0;
  api.tagCalls = 0;
});

afterEach(() => {
  resetQuickNotesInitialSnapshot();
  vi.useRealTimers();
});

describe("Quick notes resident view cache", () => {
  it("keeps collection and tag windows isolated", () => {
    cacheQuickNotesViewWindow("active", "tag-a", { notes: [], nextCursor: "tag-cursor" });
    cacheQuickNotesViewWindow("archive", null, { notes: [], nextCursor: "archive-cursor" });

    expect(readQuickNotesViewWindow("active", "tag-a")?.nextCursor).toBe("tag-cursor");
    expect(readQuickNotesViewWindow("active", "tag-b")).toBeNull();
    expect(readQuickNotesViewWindow("archive", null)?.nextCursor).toBe("archive-cursor");
  });

  it("returns copies and clears every view on invalidation", () => {
    const source = { notes: [], nextCursor: "cursor" };
    cacheQuickNotesViewWindow("trash", null, source);
    const first = readQuickNotesViewWindow("trash", null);
    const second = readQuickNotesViewWindow("trash", null);

    expect(first).toEqual(source);
    expect(first).not.toBe(second);
    invalidateQuickNotesInitialSnapshot();
    expect(readQuickNotesViewWindow("trash", null)).toBeNull();
  });
});

describe("Quick notes snapshot refresh after a change", () => {
  it("never offers a note deleted on this device, and offers the current list once changes go quiet", async () => {
    api.notes = ["kept", "deleted"];
    await preloadQuickNotesInitialSnapshot();
    expect(shownIds()).toEqual(["kept", "deleted"]);

    api.notes = ["kept"];
    invalidateQuickNotesInitialSnapshot();
    expect(readQuickNotesInitialSnapshot()).toBeNull();
    await vi.advanceTimersByTimeAsync(QUICK_NOTES_SNAPSHOT_REFRESH_QUIET_MS);

    expect(shownIds()).toEqual(["kept"]);
  });

  it("never opens without a note just written on this device", async () => {
    api.notes = ["older"];
    await preloadQuickNotesInitialSnapshot();

    api.notes = ["written", "older"];
    invalidateQuickNotesInitialSnapshot();
    expect(readQuickNotesInitialSnapshot()).toBeNull();
    await vi.advanceTimersByTimeAsync(QUICK_NOTES_SNAPSHOT_REFRESH_QUIET_MS);

    expect(shownIds()).toEqual(["written", "older"]);
  });

  it("reads once per burst of changes, so an open after the burst awaits no read", async () => {
    await preloadQuickNotesInitialSnapshot();
    api.listCalls = 0;
    api.tagCalls = 0;

    for (let edit = 0; edit < 5; edit += 1) {
      invalidateQuickNotesInitialSnapshot();
      await vi.advanceTimersByTimeAsync(QUICK_NOTES_SNAPSHOT_REFRESH_QUIET_MS / 2);
    }
    await vi.advanceTimersByTimeAsync(QUICK_NOTES_SNAPSHOT_REFRESH_QUIET_MS);
    expect({ listCalls: api.listCalls, tagCalls: api.tagCalls }).toEqual({ listCalls: 1, tagCalls: 1 });

    await preloadQuickNotesInitialSnapshot();
    expect({ listCalls: api.listCalls, tagCalls: api.tagCalls }).toEqual({ listCalls: 1, tagCalls: 1 });
  });

  it("reads nothing in a window that never held the All view", async () => {
    invalidateQuickNotesInitialSnapshot();
    await vi.advanceTimersByTimeAsync(QUICK_NOTES_SNAPSHOT_REFRESH_QUIET_MS * 2);

    expect(api.listCalls).toBe(0);
  });
});
