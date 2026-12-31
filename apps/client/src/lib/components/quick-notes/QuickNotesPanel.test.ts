// @vitest-environment jsdom

import { mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { archiveQuickNote, deleteQuickNotePermanently, getQuickNote, listQuickNotes, listQuickNoteTags, setQuickNotePinned, trashQuickNote } from "$lib/api/quick-notes";
import { invalidateQuickNotesInitialSnapshot } from "$lib/quick-notes/initial-snapshot";
import type { QuickNote } from "$lib/quick-notes/types";
import QuickNotesPanel from "./QuickNotesPanel.svelte";

vi.mock("$lib/api/quick-notes", async (importOriginal) => ({
  ...await importOriginal<typeof import("$lib/api/quick-notes")>(),
  getQuickNote: vi.fn(),
  archiveQuickNote: vi.fn(),
  trashQuickNote: vi.fn(),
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

    describe("from the keyboard", () => {
      const third: QuickNote = { ...note, id: "note-c", title: "Ideas", revision: 5 };

      beforeEach(() => {
        Element.prototype.scrollTo = vi.fn();
        vi.mocked(getQuickNote).mockResolvedValue(note);
        vi.mocked(archiveQuickNote).mockImplementation((request) => Promise.resolve({ ...note, id: request.id, archived: true }));
        vi.mocked(trashQuickNote).mockImplementation((request) => Promise.resolve({ ...note, id: request.id, trashedAt: note.updatedAt }));
      });

      function selectedIds(): string[] {
        return [...document.querySelectorAll<HTMLElement>("[data-quick-note-id]")]
          .filter((element) => element.querySelector('.quick-note-select[aria-pressed="true"]') !== null)
          .map((element) => element.dataset.quickNoteId ?? "");
      }

      async function key(name: string, modifiers: KeyboardEventInit = {}): Promise<KeyboardEvent> {
        const event = new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true, ...modifiers });
        (document.activeElement ?? document.body).dispatchEvent(event);
        await tick();
        return event;
      }

      it("selects the first note and then moves from note to note", async () => {
        await mountWith([note, second, third]);

        await key("ArrowDown");
        expect(selectedIds()).toEqual([note.id]);
        expect(document.activeElement).toBe(card(note.id));

        await key("ArrowDown");
        expect(selectedIds()).toEqual([second.id]);
        await key("ArrowUp");
        expect(selectedIds()).toEqual([note.id]);
      });

      it("widens and narrows the selection with Shift", async () => {
        await mountWith([note, second, third]);
        await key("ArrowDown");

        await key("ArrowDown", { shiftKey: true });
        await key("ArrowDown", { shiftKey: true });
        expect(selectedIds()).toEqual([note.id, second.id, third.id]);

        await key("ArrowUp", { shiftKey: true });
        expect(selectedIds()).toEqual([note.id, second.id]);
      });

      it("opens the selected note only while it is the only one", async () => {
        await mountWith([note, second]);
        await key("ArrowDown");
        await key("ArrowDown", { shiftKey: true });
        await key("Enter");
        expect(getQuickNote).not.toHaveBeenCalled();

        await key("ArrowUp");
        await key("Enter");
        expect(getQuickNote).toHaveBeenCalledWith(note.id);
      });

      it("selects every note, and does not clear them when pressed again", async () => {
        await mountWith([note, second]);

        await key("a", { ctrlKey: true });
        await vi.waitFor(() => expect(selectionCount()).toBe("2 notes selected"));
        await key("a", { ctrlKey: true });
        expect(selectionCount()).toBe("2 notes selected");
      });

      it("archives and trashes the selected notes", async () => {
        await mountWith([note, second]);
        await key("ArrowDown");
        await key("d", { ctrlKey: true });
        await vi.waitFor(() => expect(archiveQuickNote).toHaveBeenCalledWith(expect.objectContaining({ id: note.id })));

        selectCircle(second.id)?.click();
        await tick();
        await key("Delete");
        await vi.waitFor(() => expect(trashQuickNote).toHaveBeenCalledWith(expect.objectContaining({ id: second.id })));
      });

      it("leaves the keys of the search to its text, except down, which enters the results", async () => {
        await mountWith([note, second]);
        await key("f", { ctrlKey: true });
        const search = document.activeElement;
        expect(search).toBeInstanceOf(HTMLInputElement);

        expect((await key("a", { ctrlKey: true })).defaultPrevented).toBe(false);
        expect((await key("ArrowLeft")).defaultPrevented).toBe(false);
        expect(selectedIds()).toEqual([]);

        await key("ArrowDown");
        expect(selectedIds()).toEqual([note.id]);
      });

      it("shows the shortcuts in the bar", async () => {
        await mountWith([note]);
        await key("ArrowDown");

        expect(barButton("Archive note")?.title).toBe("Archive note (Ctrl + D)");
      });

      it("continues from a note that a right click selected", async () => {
        await mountWith([note, second, third]);

        const event = new MouseEvent("contextmenu", { bubbles: true, cancelable: true });
        card(second.id)?.dispatchEvent(event);
        await tick();
        expect(event.defaultPrevented).toBe(true);
        expect(selectedIds()).toEqual([second.id]);

        await key("ArrowDown");
        expect(selectedIds()).toEqual([third.id]);
      });
    });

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

    it("copies the whole text of every selected note and keeps the selection", async () => {
      const writeText = vi.fn(() => Promise.resolve());
      Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText } });
      const run = (content: string): QuickNote["runs"][number] => ({ content, bold: false, italic: false, underline: false });
      const shortened = { ...second, runs: [run("Long")], previewTruncated: true };
      vi.mocked(getQuickNote).mockImplementation((id) => Promise.resolve(id === second.id
        ? { ...second, runs: [run("Long text in full")] }
        : { ...note, runs: [run("Milk")] }));
      await mountWith([{ ...note, runs: [run("Milk")] }, shortened]);
      selectCircle(note.id)?.click();
      selectCircle(second.id)?.click();
      await tick();

      barButton("Copy text")?.click();

      await vi.waitFor(() => expect(writeText).toHaveBeenCalledWith("Milk\n\nLong text in full"));
      await vi.waitFor(() => expect(barButton("Text copied")).not.toBeNull());
      expect(selectionCount()).toBe("2 notes selected");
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

  it("starts a search with the keys typed in the panel, and gives the field the room of the other buttons", async () => {
    vi.mocked(listQuickNoteTags).mockResolvedValue([]);
    vi.mocked(listQuickNotes).mockResolvedValue({ notes: [note], nextCursor: null });
    target = document.createElement("div");
    document.body.append(target);
    const onClose = vi.fn();
    component = mount(QuickNotesPanel, { target, props: { onClose } });
    await vi.waitFor(() => expect(buttonWithText("Groceries")).not.toBeNull());
    const field = (): HTMLInputElement | null => document.querySelector("input[type='search']");
    const button = (label: string): Element | null => document.querySelector(`button[aria-label="${label}"]`);
    const press = (init: KeyboardEventInit): KeyboardEvent => {
      const event = new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });
      (document.activeElement ?? document.body).dispatchEvent(event);
      return event;
    };
    expect(button("Search quick notes")?.getAttribute("title")).toBe("Search (Ctrl + F, but you can write right away)");

    press({ key: " " });
    expect(field()).toBeNull();
    expect(press({ key: "m" }).defaultPrevented).toBe(true);
    expect(field()?.value).toBe("m");
    expect(document.activeElement).toBe(field());
    // The field types the rest itself.
    expect(press({ key: "i" }).defaultPrevented).toBe(false);
    await vi.waitFor(() => expect(vi.mocked(listQuickNotes).mock.calls.some((call) => call.includes("m"))).toBe(true));
    for (const label of ["Archived quick notes", "Trash", "Close"]) expect(button(label)).toBeNull();

    press({ key: "Escape" });
    await vi.waitFor(() => expect(button("Close")).not.toBeNull());
    expect(field()).toBeNull();
    expect(onClose).not.toHaveBeenCalled();

    expect(press({ key: "f", ctrlKey: true }).defaultPrevented).toBe(true);
    expect(field()?.value).toBe("");
    expect(document.activeElement).toBe(field());
  });

  it("opens a new note with its shortcut, even from the search field and over an open note", async () => {
    vi.mocked(listQuickNoteTags).mockResolvedValue([]);
    vi.mocked(getQuickNote).mockResolvedValue(note);
    vi.mocked(listQuickNotes).mockResolvedValue({ notes: [note], nextCursor: null });
    target = document.createElement("div");
    document.body.append(target);
    component = mount(QuickNotesPanel, { target, props: { onClose: vi.fn() } });
    await vi.waitFor(() => expect(buttonWithText("New quick note (Ctrl + Q)")).not.toBeNull());
    const field = document.createElement("input");
    document.querySelector("[role='dialog'][aria-modal='true']")?.append(field);
    field.focus();

    const press = (from: Element | null): KeyboardEvent => {
      const shortcut = new KeyboardEvent("keydown", { key: "q", code: "KeyQ", ctrlKey: true, bubbles: true, cancelable: true });
      from?.dispatchEvent(shortcut);
      return shortcut;
    };
    const dialog = (label: string): Element | null => document.querySelector(`[role="dialog"][aria-label="${label}"]`);
    // The panel keeps the shortcut, so the title bar opens no second editor.
    const appShortcut = vi.fn();
    window.addEventListener("keydown", appShortcut, { capture: true });
    expect(press(field).defaultPrevented).toBe(true);
    await vi.waitFor(() => expect(dialog("New quick note")).not.toBeNull());

    dialog("New quick note")?.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    await vi.waitFor(() => expect(dialog("New quick note")).toBeNull());
    buttonWithText("Groceries")?.click();
    await vi.waitFor(() => expect(dialog("Edit quick note")).not.toBeNull());
    appShortcut.mockClear();
    press(dialog("Edit quick note"));
    window.removeEventListener("keydown", appShortcut, { capture: true });
    await vi.waitFor(() => expect(dialog("New quick note")).not.toBeNull());
    expect(dialog("Edit quick note")).toBeNull();
    expect(appShortcut).not.toHaveBeenCalled();
  });
});
