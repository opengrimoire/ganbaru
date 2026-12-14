// @vitest-environment jsdom

import { mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { deleteQuickNotePermanently, getQuickNote, listQuickNotes, listQuickNoteTags, setQuickNotePinned } from "$lib/api/quick-notes";
import { invalidateQuickNotesInitialSnapshot } from "$lib/quick-notes/initial-snapshot";
import type { QuickNote } from "$lib/quick-notes/types";
import { isAppKeyboardIsolated } from "$lib/modal-focus";
import QuickNotesPanel from "./QuickNotesPanel.svelte";

vi.mock("$lib/api/quick-notes", async (importOriginal) => ({
  ...await importOriginal<typeof import("$lib/api/quick-notes")>(),
  getQuickNote: vi.fn(),
  listQuickNotes: vi.fn(),
  listQuickNoteTags: vi.fn(),
  setQuickNotePinned: vi.fn(),
  deleteQuickNotePermanently: vi.fn(),
}));

vi.mock("$lib/quick-notes/window-sync", async (importOriginal) => ({
  ...await importOriginal<typeof import("$lib/quick-notes/window-sync")>(),
  listenForQuickNotesChanges: () => Promise.resolve(() => undefined),
}));

const note: QuickNote = {
  id: "note-a",
  title: "Groceries",
  bodyPlainText: "Milk",
  runs: [],
  previewTruncated: false,
  images: [],
  recordings: [],
  color: 0,
  background: null,
  tagId: null,
  pinned: false,
  archived: false,
  trashedAt: null,
  revision: 1,
  createdAt: "2026-11-20T10:00:00.000Z",
  updatedAt: "2026-11-20T10:00:00.000Z",
  hasConflict: false,
  checklist: [],
  checklistSize: 0,
  checklistChecked: 0,
  reminders: [],
};

describe("QuickNotesPanel", () => {
  let target: HTMLDivElement | null = null;
  let component: ReturnType<typeof mount> | null = null;

  beforeEach(() => {
    // The panel keeps the last read view resident between mounts, so each test starts from its own mocks.
    invalidateQuickNotesInitialSnapshot();
    vi.stubGlobal("ResizeObserver", class {
      observe(): void {}
      unobserve(): void {}
      disconnect(): void {}
    });
    vi.stubGlobal("IntersectionObserver", class {
      observe(): void {}
      unobserve(): void {}
      disconnect(): void {}
    });
  });

  afterEach(async () => {
    if (component) await unmount(component);
    target?.remove();
    component = null;
    target = null;
    vi.resetAllMocks();
    vi.unstubAllGlobals();
  });

  function buttonWithText(text: string): HTMLButtonElement | null {
    return [...document.querySelectorAll<HTMLButtonElement>("button")]
      .find((button) => button.textContent?.includes(text)) ?? null;
  }

  it("keeps a new note editor open when a note opened earlier finishes reading", async () => {
    vi.mocked(listQuickNoteTags).mockResolvedValue([]);
    vi.mocked(listQuickNotes).mockResolvedValue({ notes: [note], nextCursor: null });
    let finishRead: (read: QuickNote) => void = () => undefined;
    vi.mocked(getQuickNote).mockImplementation(() => new Promise<QuickNote>((resolve) => { finishRead = resolve; }));
    target = document.createElement("div");
    document.body.append(target);
    component = mount(QuickNotesPanel, { target, props: { onClose: vi.fn() } });

    await vi.waitFor(() => expect(buttonWithText("Groceries")).not.toBeNull());
    buttonWithText("Groceries")?.click();
    expect(getQuickNote).toHaveBeenCalledOnce();
    buttonWithText("New quick note (")?.click();
    await vi.waitFor(() => expect(document.querySelector('[role="dialog"][aria-label="New quick note"]')).not.toBeNull());

    finishRead(note);
    await tick();
    await tick();

    expect(document.querySelector('[role="dialog"][aria-label="New quick note"]')).not.toBeNull();
    expect(document.querySelector('[role="dialog"][aria-label="Edit quick note"]')).toBeNull();
  });

  it("shows as a region in a tab, where Escape and tab shortcuts stay with the app and the new note shortcut works", async () => {
    vi.mocked(listQuickNoteTags).mockResolvedValue([]);
    vi.mocked(listQuickNotes).mockResolvedValue({ notes: [note], nextCursor: null });
    target = document.createElement("div");
    document.body.append(target);
    const onClose = vi.fn();
    const app = vi.fn();
    component = mount(QuickNotesPanel, { target, props: { presentation: "tab", onClose } });
    await vi.waitFor(() => expect(buttonWithText("Groceries")).not.toBeNull());
    window.addEventListener("keydown", app, true);

    expect(target.querySelector("[role='region']")).not.toBeNull();
    expect(target.querySelector("[aria-modal]")).toBeNull();
    expect(isAppKeyboardIsolated()).toBe(false);

    document.body.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    document.body.dispatchEvent(new KeyboardEvent("keydown", { key: "1", altKey: true, bubbles: true, cancelable: true }));
    expect(onClose).not.toHaveBeenCalled();
    expect(app).toHaveBeenCalledTimes(2);

    document.body.dispatchEvent(new KeyboardEvent("keydown", { key: "n", ctrlKey: true, bubbles: true, cancelable: true }));
    await vi.waitFor(() => expect(document.querySelector('[role="dialog"][aria-label="New quick note"]')).not.toBeNull());
    expect(app).toHaveBeenCalledTimes(2);
    expect(isAppKeyboardIsolated()).toBe(true);
    window.removeEventListener("keydown", app, true);
  });

  describe("selection", () => {
    const second: QuickNote = { ...note, id: "note-b", title: "Errands", revision: 4 };

    beforeEach(() => {
      // jsdom has no Web Animations, which the selection bar's transition uses.
      Element.prototype.animate = vi.fn(() => ({ cancel: vi.fn(), finished: Promise.resolve(), onfinish: null } as unknown as Animation));
    });

    async function mountWith(notes: readonly QuickNote[]): Promise<void> {
      vi.mocked(listQuickNoteTags).mockResolvedValue([]);
      vi.mocked(listQuickNotes).mockResolvedValue({ notes: [...notes], nextCursor: null });
      target = document.createElement("div");
      document.body.append(target);
      component = mount(QuickNotesPanel, { target, props: { onClose: vi.fn() } });
      await vi.waitFor(() => expect(notes.every((current) => card(current.id) !== null)).toBe(true));
    }

    function card(noteId: string): HTMLElement | null {
      return document.querySelector<HTMLElement>(`[data-quick-note-id="${noteId}"]`);
    }

    function selectCircle(noteId: string): HTMLButtonElement | null {
      return card(noteId)?.querySelector<HTMLButtonElement>(".quick-note-select") ?? null;
    }

    function selectionCount(): string | null {
      return document.querySelector('[data-quick-note-selection-bar] [role="status"]')?.getAttribute("title") ?? null;
    }

    function barButton(label: string): HTMLButtonElement | null {
      return document.querySelector<HTMLButtonElement>(`[data-quick-note-selection-bar] button[aria-label="${label}"]`);
    }

    function press(element: Element, at: { x: number; y: number }, release: { x: number; y: number }): void {
      element.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, clientX: at.x, clientY: at.y, pointerType: "mouse" }));
      element.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true, clientX: release.x, clientY: release.y }));
    }

    it("toggles cards in and out of the selection instead of opening them", async () => {
      await mountWith([note, second]);

      selectCircle(note.id)?.click();
      await tick();
      expect(selectionCount()).toBe("1 note selected");

      press(card(second.id)!, { x: 10, y: 10 }, { x: 10, y: 10 });
      await tick();
      expect(selectionCount()).toBe("2 notes selected");

      press(card(note.id)!, { x: 10, y: 10 }, { x: 10, y: 10 });
      await tick();
      expect(selectionCount()).toBe("1 note selected");
      expect(getQuickNote).not.toHaveBeenCalled();
    });

    it("leaves the selection alone when a press ends as a drag", async () => {
      await mountWith([note, second]);
      selectCircle(note.id)?.click();
      await tick();

      press(card(second.id)!, { x: 10, y: 10 }, { x: 80, y: 60 });
      await tick();

      expect(selectionCount()).toBe("1 note selected");
      expect(card(second.id)?.querySelector('.quick-note-select[aria-pressed="true"]')).toBeNull();
    });

    it("pins every selected note from the bar", async () => {
      await mountWith([note, second]);
      vi.mocked(setQuickNotePinned).mockImplementation((request) => Promise.resolve({ ...note, id: request.id, pinned: true }));
      selectCircle(note.id)?.click();
      selectCircle(second.id)?.click();
      await tick();

      barButton("Pin 2 notes")?.click();

      await vi.waitFor(() => expect(setQuickNotePinned).toHaveBeenCalledTimes(2));
      expect(setQuickNotePinned).toHaveBeenCalledWith({ id: note.id, expectedRevision: note.revision }, true);
      expect(setQuickNotePinned).toHaveBeenCalledWith({ id: second.id, expectedRevision: second.revision }, true);
    });

    it("keeps notes past the first page selected after an action reloads the view", async () => {
      vi.mocked(listQuickNoteTags).mockResolvedValue([]);
      vi.mocked(listQuickNotes).mockImplementation((_collection, _search, _tag, cursor) => Promise.resolve(
        cursor === null ? { notes: [note], nextCursor: "page-2" } : { notes: [second], nextCursor: null },
      ));
      vi.mocked(setQuickNotePinned).mockImplementation((request) => Promise.resolve({ ...second, id: request.id, pinned: true }));
      target = document.createElement("div");
      document.body.append(target);
      component = mount(QuickNotesPanel, { target, props: { onClose: vi.fn() } });
      await vi.waitFor(() => expect(card(note.id)).not.toBeNull());
      selectCircle(note.id)?.click();
      await tick();

      barButton("Select all notes in this view")?.click();
      await vi.waitFor(() => expect(selectionCount()).toBe("2 notes selected"));

      barButton("Pin 2 notes")?.click();
      await vi.waitFor(() => expect(setQuickNotePinned).toHaveBeenCalledTimes(2));
      await vi.waitFor(() => expect(vi.mocked(listQuickNotes).mock.calls.length).toBeGreaterThanOrEqual(4));
      await tick();
      expect(selectionCount()).toBe("2 notes selected");
    });

    it("selects nothing when a page of the view fails to load", async () => {
      vi.mocked(listQuickNoteTags).mockResolvedValue([]);
      vi.mocked(listQuickNotes).mockImplementation((_collection, _search, _tag, cursor) => (
        cursor === null ? Promise.resolve({ notes: [note], nextCursor: "page-2" }) : Promise.reject(new Error("offline"))
      ));
      target = document.createElement("div");
      document.body.append(target);
      component = mount(QuickNotesPanel, { target, props: { onClose: vi.fn() } });
      await vi.waitFor(() => expect(card(note.id)).not.toBeNull());
      selectCircle(note.id)?.click();
      await tick();

      barButton("Select all notes in this view")?.click();
      await vi.waitFor(() => expect(vi.mocked(listQuickNotes).mock.calls.some((call) => call[3] === "page-2")).toBe(true));
      await tick();
      await tick();

      expect(selectionCount()).toBe("1 note selected");
    });
    it("permanently deletes exactly the selected notes in Trash after confirming", async () => {
      const trashed = { ...note, trashedAt: "2026-11-21T10:00:00.000Z" };
      const third: QuickNote = { ...trashed, id: "note-c", title: "Receipts" };
      vi.mocked(listQuickNoteTags).mockResolvedValue([]);
      vi.mocked(listQuickNotes).mockImplementation((collection) => Promise.resolve(
        collection === "trash"
          ? { notes: [trashed, { ...second, trashedAt: trashed.trashedAt }, third], nextCursor: null }
          : { notes: [], nextCursor: null },
      ));
      vi.mocked(deleteQuickNotePermanently).mockResolvedValue();
      target = document.createElement("div");
      document.body.append(target);
      component = mount(QuickNotesPanel, { target, props: { onClose: vi.fn() } });
      await vi.waitFor(() => expect(document.querySelector('button[aria-label="Trash"]')).not.toBeNull());
      document.querySelector<HTMLButtonElement>('button[aria-label="Trash"]')?.click();
      await vi.waitFor(() => expect(card(third.id)).not.toBeNull());

      selectCircle(note.id)?.click();
      selectCircle(second.id)?.click();
      await tick();
      barButton("Delete 2 notes permanently")?.click();
      await vi.waitFor(() => expect(document.body.textContent).toContain("Delete 2 quick notes permanently?"));
      expect(deleteQuickNotePermanently).not.toHaveBeenCalled();
      buttonWithText("Delete permanently")?.click();

      await vi.waitFor(() => expect(deleteQuickNotePermanently).toHaveBeenCalledTimes(2));
      expect(vi.mocked(deleteQuickNotePermanently).mock.calls.map(([id]) => id)).toEqual([note.id, second.id]);
    });
  });

  it("picks a tag view with Alt and a digit even while typing, where a bare digit types", async () => {
    vi.mocked(listQuickNoteTags).mockResolvedValue([
      { id: "tag-1", name: "Trip", color: 2, background: null, orderKey: "a", createdAt: note.createdAt, updatedAt: note.updatedAt },
    ]);
    vi.mocked(listQuickNotes).mockResolvedValue({ notes: [note], nextCursor: null });
    target = document.createElement("div");
    document.body.append(target);
    component = mount(QuickNotesPanel, { target, props: { onClose: vi.fn() } });
    await vi.waitFor(() => expect(buttonWithText("Trip")).not.toBeNull());
    const field = document.createElement("input");
    document.querySelector("[role='dialog'][aria-modal='true']")?.append(field);
    field.focus();

    const bare = new KeyboardEvent("keydown", { key: "2", code: "Digit2", bubbles: true, cancelable: true });
    field.dispatchEvent(bare);
    await tick();
    expect(bare.defaultPrevented).toBe(false);
    expect(vi.mocked(listQuickNotes).mock.calls.some((call) => call[2] === "tag-1")).toBe(false);

    const withAlt = new KeyboardEvent("keydown", { key: "2", code: "Digit2", altKey: true, bubbles: true, cancelable: true });
    field.dispatchEvent(withAlt);
    await vi.waitFor(() => expect(vi.mocked(listQuickNotes).mock.calls.some((call) => call[2] === "tag-1")).toBe(true));
    expect(withAlt.defaultPrevented).toBe(true);
  });

  it.each([
    { name: "the new item shortcut", shiftKey: false },
    { name: "an extra Shift on the new item shortcut", shiftKey: true },
  ])("opens a new note with $name, even from the search field", async ({ shiftKey }) => {
    vi.mocked(listQuickNoteTags).mockResolvedValue([]);
    vi.mocked(listQuickNotes).mockResolvedValue({ notes: [note], nextCursor: null });
    target = document.createElement("div");
    document.body.append(target);
    component = mount(QuickNotesPanel, { target, props: { onClose: vi.fn() } });
    await vi.waitFor(() => expect(buttonWithText("New quick note (Ctrl + N)")).not.toBeNull());
    const field = document.createElement("input");
    document.querySelector("[role='dialog'][aria-modal='true']")?.append(field);
    field.focus();

    const shortcut = new KeyboardEvent("keydown", { key: shiftKey ? "N" : "n", code: "KeyN", ctrlKey: true, shiftKey, bubbles: true, cancelable: true });
    field.dispatchEvent(shortcut);

    await vi.waitFor(() => expect(document.querySelector('[role="dialog"][aria-label="New quick note"]')).not.toBeNull());
    expect(shortcut.defaultPrevented).toBe(true);

    // The shifted key stays in the panel while the note is open, so it opens no notifications over it.
    const appShortcut = vi.fn();
    window.addEventListener("keydown", appShortcut, { capture: true });
    const editor = document.querySelector('[role="dialog"][aria-label="New quick note"]');
    editor?.dispatchEvent(new KeyboardEvent("keydown", { key: "N", code: "KeyN", ctrlKey: true, shiftKey: true, bubbles: true, cancelable: true }));
    window.removeEventListener("keydown", appShortcut, { capture: true });
    expect(appShortcut).not.toHaveBeenCalled();
  });
});
