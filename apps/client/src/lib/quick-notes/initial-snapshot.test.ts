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
  patchQuickNotesInitialSnapshot,
  preloadQuickNotesInitialSnapshot,
  readQuickNotesInitialSnapshot,
  readQuickNotesViewWindow,
  resetQuickNotesInitialSnapshot,
} = await import("./initial-snapshot");
const { appearancePatch, remindersPatch } = await import("./note-patches");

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

describe("Quick notes resident view patches", () => {
  const COLORS = { blue: 1, red: 2, green: 3 } as const;

  /** A note with only the fields a view patch reads. */
  function noteOf(id: string, color: keyof typeof COLORS, tagId: string | null): QuickNote {
    const fields: Partial<QuickNote> = { id, color: COLORS[color], tagId };
    return fields as QuickNote;
  }

  function colorOf(collection: "active" | "archive" | "trash", tagId: string | null = null): (number | undefined)[] | undefined {
    return readQuickNotesViewWindow(collection, tagId)?.notes.map((note) => note.color);
  }

  beforeEach(() => {
    const notes = [noteOf("a", "blue", "tag-a"), noteOf("b", "red", null)];
    cacheQuickNotesViewWindow("active", null, { notes, nextCursor: "all-cursor" });
    cacheQuickNotesViewWindow("active", "tag-a", { notes: [notes[0]], nextCursor: null });
    cacheQuickNotesViewWindow("archive", null, { notes, nextCursor: null });
  });

  it("applies a change that keeps notes in place to every view without a read", async () => {
    patchQuickNotesInitialSnapshot(appearancePatch([noteOf("a", "green", "tag-a")], false));
    await vi.advanceTimersByTimeAsync(QUICK_NOTES_SNAPSHOT_REFRESH_QUIET_MS * 2);

    expect(colorOf("active")).toEqual([COLORS.green, COLORS.red]);
    expect(readQuickNotesViewWindow("active", null)?.nextCursor).toBe("all-cursor");
    expect(colorOf("active", "tag-a")).toEqual([COLORS.green]);
    expect(api.listCalls).toBe(0);
  });

  it("drops Archive after a change to the last change time, which orders it", () => {
    patchQuickNotesInitialSnapshot(appearancePatch([noteOf("b", "green", null)], false));

    expect(readQuickNotesViewWindow("archive", null)).toBeNull();
  });

  it("drops tag views after a tag change but keeps the All view", () => {
    patchQuickNotesInitialSnapshot(appearancePatch([noteOf("b", "green", "tag-a")], true));

    expect(readQuickNotesViewWindow("active", "tag-a")).toBeNull();
    expect(colorOf("active")).toEqual([COLORS.blue, COLORS.green]);
  });

  it("keeps Archive and tag views through a reminder change, which leaves the note unchanged", () => {
    patchQuickNotesInitialSnapshot(remindersPatch("a", [3, 4]));

    expect(readQuickNotesViewWindow("archive", null)?.notes[0].reminders).toEqual([3, 4]);
    expect(readQuickNotesViewWindow("active", "tag-a")?.notes[0].reminders).toEqual([3, 4]);
  });

  it("keeps a read that started before the change from landing", async () => {
    resetQuickNotesInitialSnapshot();
    api.notes = ["stale"];
    const read = preloadQuickNotesInitialSnapshot();
    patchQuickNotesInitialSnapshot(remindersPatch("a", [1]));
    api.notes = ["fresh"];
    await read;

    expect(shownIds()).toEqual(["fresh"]);
  });
});
