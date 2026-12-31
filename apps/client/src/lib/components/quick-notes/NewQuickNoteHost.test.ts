// @vitest-environment jsdom

import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { archiveQuickNote, createQuickNote, listQuickNotes, listQuickNoteTags, unarchiveQuickNote } from "$lib/api/quick-notes";
import type { QuickNote } from "$lib/quick-notes/types";
import NewQuickNoteHost from "./NewQuickNoteHost.svelte";

vi.mock("$lib/api/quick-notes", async (importOriginal) => ({
  ...await importOriginal<typeof import("$lib/api/quick-notes")>(),
  archiveQuickNote: vi.fn(),
  createQuickNote: vi.fn(),
  listQuickNotes: vi.fn(),
  listQuickNoteTags: vi.fn(),
  unarchiveQuickNote: vi.fn(),
}));

vi.mock("$lib/quick-notes/window-sync", async (importOriginal) => ({
  ...await importOriginal<typeof import("$lib/quick-notes/window-sync")>(),
  listenForQuickNotesChanges: () => Promise.resolve(() => undefined),
  publishQuickNotesChanged: () => undefined,
}));

function noteWith(id: string, title: string, revision = 1): QuickNote {
  return {
    id, title, bodyPlainText: "", runs: [], previewTruncated: false, images: [], recordings: [], color: 0,
    background: null, tagId: null, pinned: false, archived: false, trashedAt: null, revision,
    createdAt: "2026-12-27T10:00:00.000Z", updatedAt: "2026-12-27T10:00:00.000Z", hasConflict: false,
    checklist: [], checklistSize: 0, checklistChecked: 0, reminders: [],
  };
}

let component: ReturnType<typeof mount> | undefined;
const shown = { open: true };

function editor(): HTMLElement | null {
  return document.querySelector<HTMLElement>('[role="dialog"][aria-label="New quick note"]');
}

function typeTitle(text: string): void {
  const input = editor()?.querySelector<HTMLInputElement>("input[type='text'], input[aria-label='Title']");
  if (!input) throw new Error("No title input");
  input.value = text;
  input.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
}

function press(init: KeyboardEventInit): KeyboardEvent {
  const event = new KeyboardEvent("keydown", { ...init, bubbles: true, cancelable: true });
  editor()?.dispatchEvent(event);
  return event;
}

beforeEach(() => {
  vi.mocked(listQuickNoteTags).mockResolvedValue([]);
  vi.mocked(listQuickNotes).mockResolvedValue({ notes: [], nextCursor: null });
  vi.mocked(createQuickNote).mockImplementation((request) => Promise.resolve(noteWith(request.id, request.title)));
  shown.open = true;
  component = mount(NewQuickNoteHost, {
    target: document.body,
    props: { get open() { return shown.open; }, set open(next: boolean) { shown.open = next; } },
  });
  flushSync();
});

afterEach(async () => {
  if (component) await unmount(component);
  component = undefined;
  document.body.replaceChildren();
  vi.clearAllMocks();
});

describe("NewQuickNoteHost", () => {
  it("shows only the editor of a new note, whose Escape closes it without reaching the app", async () => {
    const behind = vi.fn();
    window.addEventListener("keydown", behind, { capture: true });
    expect(editor()).not.toBeNull();
    expect(document.querySelectorAll('[role="dialog"]')).toHaveLength(1);

    expect(press({ key: "Escape" }).defaultPrevented).toBe(true);
    window.removeEventListener("keydown", behind, { capture: true });

    await vi.waitFor(() => expect(shown.open).toBe(false));
    expect(behind).not.toHaveBeenCalled();
    expect(createQuickNote).not.toHaveBeenCalled();
  });

  it("saves the note and starts an empty one when the shortcut is pressed again", async () => {
    const first = editor();
    press({ key: "q", ctrlKey: true });
    await Promise.resolve();
    flushSync();
    expect(editor()).toBe(first);

    typeTitle("Milk");
    press({ key: "q", ctrlKey: true });

    await vi.waitFor(() => {
      expect(editor()).not.toBeNull();
      expect(editor()).not.toBe(first);
    });
    expect(createQuickNote).toHaveBeenCalledOnce();
    expect(createQuickNote).toHaveBeenCalledWith(expect.objectContaining({ title: "Milk" }));
    expect(editor()?.querySelector<HTMLInputElement>("input")?.value).toBe("");
  });

  it("keeps the note open when it cannot be saved", async () => {
    vi.mocked(createQuickNote).mockRejectedValue(new Error("disk full"));
    const first = editor();
    typeTitle("Milk");
    press({ key: "q", ctrlKey: true });
    await vi.waitFor(() => expect(createQuickNote).toHaveBeenCalled());
    await new Promise((resolve) => setTimeout(resolve, 0));
    flushSync();
    expect(editor()).toBe(first);
    vi.mocked(createQuickNote).mockImplementation((request) => Promise.resolve(noteWith(request.id, request.title)));
  });

  it.each(["button", "shortcut"])("closes when the note is archived and offers to undo it with the %s", async (way) => {
    vi.mocked(archiveQuickNote).mockImplementation((request) => Promise.resolve(noteWith(request.id, "Milk", 2)));
    vi.mocked(unarchiveQuickNote).mockImplementation((request) => Promise.resolve(noteWith(request.id, "Milk", 3)));
    typeTitle("Milk");
    editor()?.querySelector<HTMLButtonElement>("button[aria-label='Archive note']")?.click();

    await vi.waitFor(() => expect(document.querySelector("[role='status']")?.textContent).toContain("Quick note archived"));
    expect(shown.open).toBe(false);
    const undo = [...document.querySelectorAll<HTMLButtonElement>("[role='status'] button")].find((button) => button.textContent?.trim() === "Undo");
    if (way === "button") undo?.click();
    else document.body.dispatchEvent(new KeyboardEvent("keydown", { key: "z", ctrlKey: true, bubbles: true, cancelable: true }));
    flushSync();
    expect(unarchiveQuickNote).toHaveBeenCalledWith(expect.objectContaining({ expectedRevision: 2 }));
    expect(document.querySelector("[role='status']")).toBeNull();
  });

  it("saves the last edits when it is closed from outside", async () => {
    typeTitle("Milk");
    if (component) await unmount(component);
    component = undefined;
    await vi.waitFor(() => expect(createQuickNote).toHaveBeenCalledWith(expect.objectContaining({ title: "Milk" })));
  });
});
