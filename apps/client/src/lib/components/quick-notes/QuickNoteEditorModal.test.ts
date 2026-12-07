// @vitest-environment jsdom

import { flushSync, mount, unmount, type ComponentProps } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createQuickNote, getQuickNote, QuickNoteWriteError, updateQuickNote } from "$lib/api/quick-notes";
import type { QuickNote } from "$lib/quick-notes/types";
import { lightTheme } from "$lib/themes";
import QuickNoteEditorModal from "./QuickNoteEditorModal.svelte";

vi.mock("$lib/api/quick-notes", async (importOriginal) => ({
  ...await importOriginal<typeof import("$lib/api/quick-notes")>(),
  createQuickNote: vi.fn(),
  getQuickNote: vi.fn(),
  updateQuickNote: vi.fn(),
}));

vi.mock("$lib/quick-notes/window-sync", async (importOriginal) => ({
  ...await importOriginal<typeof import("$lib/quick-notes/window-sync")>(),
  listenForQuickNotesChanges: () => Promise.resolve(() => undefined),
  publishQuickNotesChanged: () => undefined,
}));

const note: QuickNote = {
  id: "note-a",
  title: "Groceries",
  bodyPlainText: "",
  runs: [],
  previewTruncated: false,
  images: [],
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
};

let target: HTMLDivElement;
let component: ReturnType<typeof mount> | undefined;

function titleInput(): HTMLInputElement {
  const input = target.querySelector<HTMLInputElement>('input[aria-label="Title"]')
    ?? target.querySelector<HTMLInputElement>("input[type='text']");
  if (!input) throw new Error("No title input");
  return input;
}

function typeTitle(value: string): void {
  const input = titleInput();
  input.value = value;
  input.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
}

function buttonWithLabel(label: string): HTMLButtonElement {
  const button = document.querySelector<HTMLButtonElement>(`button[aria-label="${label}"]`);
  if (!button) throw new Error(`No button labeled ${label}`);
  return button;
}

function body(): HTMLElement {
  const element = target.querySelector<HTMLElement>("[role='textbox']");
  if (!element) throw new Error("No body");
  return element;
}

function mountEditor(props: Partial<ComponentProps<typeof QuickNoteEditorModal>> = {}): void {
  component = mount(QuickNoteEditorModal, {
    target,
    props: {
      note,
      tags: [],
      defaultTagId: null,
      defaultColor: 0,
      untaggedColor: 0,
      onCreateTag: () => Promise.reject(new Error("unused")),
      theme: lightTheme,
      onClose: () => undefined,
      onSaved: () => undefined,
      onArchive: () => undefined,
      onUnarchive: () => undefined,
      onTrash: () => undefined,
      onRestore: () => undefined,
      onDelete: () => undefined,
      ...props,
    },
  });
  flushSync();
}

function buttonWithText(text: string): HTMLButtonElement {
  const button = [...document.querySelectorAll<HTMLButtonElement>("button")]
    .find((entry) => entry.textContent?.trim() === text);
  if (!button) throw new Error(`No button ${text}`);
  return button;
}

beforeEach(() => {
  vi.useFakeTimers();
  vi.stubGlobal("ResizeObserver", class { observe(): void {} unobserve(): void {} disconnect(): void {} });
  vi.stubGlobal("matchMedia", (query: string) => ({ matches: false, media: query, addEventListener: () => undefined, removeEventListener: () => undefined }));
  target = document.createElement("div");
  document.body.append(target);
});

afterEach(() => {
  if (component) unmount(component);
  component = undefined;
  target.remove();
  document.body.replaceChildren();
  vi.resetAllMocks();
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

describe("QuickNoteEditorModal", () => {
  it("keeps an edit typed while a conflict reload reads the note", async () => {
    const remote: QuickNote = { ...note, title: "Remote title", revision: 2 };
    vi.mocked(updateQuickNote).mockRejectedValue(new QuickNoteWriteError("revision_conflict", "conflict"));
    vi.mocked(getQuickNote).mockResolvedValue(remote);
    component = mount(QuickNoteEditorModal, {
      target,
      props: {
        note,
        tags: [],
        defaultTagId: null,
        defaultColor: 0,
        untaggedColor: 0,
        onCreateTag: () => Promise.reject(new Error("unused")),
        theme: lightTheme,
        onClose: () => undefined,
        onSaved: () => undefined,
        onArchive: () => undefined,
        onUnarchive: () => undefined,
        onTrash: () => undefined,
        onRestore: () => undefined,
        onDelete: () => undefined,
      },
    });
    flushSync();

    typeTitle("Local title");
    // Closing saves at once and keeps the editor open on the conflict.
    buttonWithText("Close").click();
    await vi.advanceTimersByTimeAsync(0);
    flushSync();
    expect(buttonWithText("Reload")).toBeTruthy();

    let finishReload: (read: QuickNote) => void = () => undefined;
    vi.mocked(getQuickNote).mockImplementation(() => new Promise<QuickNote>((resolve) => { finishReload = resolve; }));
    buttonWithText("Reload").click();
    typeTitle("Typed during reload");

    finishReload(remote);
    await Promise.resolve();
    await Promise.resolve();
    flushSync();
    expect(titleInput().value).toBe("Typed during reload");
  });

  it("reports a failed conflict reload and keeps the edits and the conflict actions", async () => {
    vi.spyOn(console, "warn").mockImplementation(() => undefined);
    vi.mocked(updateQuickNote).mockRejectedValue(new QuickNoteWriteError("revision_conflict", "conflict"));
    vi.mocked(getQuickNote).mockRejectedValue(new Error("rebase read failed"));
    component = mount(QuickNoteEditorModal, {
      target,
      props: {
        note,
        tags: [],
        defaultTagId: null,
        defaultColor: 0,
        untaggedColor: 0,
        onCreateTag: () => Promise.reject(new Error("unused")),
        theme: lightTheme,
        onClose: () => undefined,
        onSaved: () => undefined,
        onArchive: () => undefined,
        onUnarchive: () => undefined,
        onTrash: () => undefined,
        onRestore: () => undefined,
        onDelete: () => undefined,
      },
    });
    flushSync();

    typeTitle("Local title");
    buttonWithText("Close").click();
    await vi.advanceTimersByTimeAsync(0);
    flushSync();

    let failReload: (error: Error) => void = () => undefined;
    vi.mocked(getQuickNote).mockImplementation(() => new Promise<QuickNote>((_resolve, reject) => { failReload = reject; }));
    buttonWithText("Reload").click();
    flushSync();
    expect(buttonWithText("Reload").disabled).toBe(true);

    failReload(new Error("read failed"));
    await vi.advanceTimersByTimeAsync(0);
    flushSync();
    expect(target.textContent).toContain("The note could not be reloaded");
    expect(buttonWithText("Reload").disabled).toBe(false);
    expect(buttonWithText("Save as copy")).toBeTruthy();
    expect(titleInput().value).toBe("Local title");
  });

  it("makes a copy from the more actions menu after saving the original, then keeps editing the copy", async () => {
    vi.mocked(updateQuickNote).mockImplementation((input) => Promise.resolve({ ...note, title: input.title, revision: 2 }));
    vi.mocked(createQuickNote).mockImplementation((input) => Promise.resolve({ ...note, id: input.id, title: input.title, revision: 1 }));
    mountEditor({ note: { ...note, pinned: true } });

    typeTitle("Packing list");
    buttonWithLabel("More note actions").click();
    flushSync();
    expect(document.querySelector("[role='menu']")?.textContent).toContain("Edited");
    buttonWithText("Make a copy").click();
    await vi.advanceTimersByTimeAsync(0);
    flushSync();

    expect(updateQuickNote).toHaveBeenCalledWith(expect.objectContaining({ id: note.id, title: "Packing list" }));
    const copy = vi.mocked(createQuickNote).mock.calls[0]?.[0];
    expect(copy).toMatchObject({ title: "Packing list", pinned: false });
    expect(copy?.id).not.toBe(note.id);
    expect(target.textContent).toContain("Now editing the copy");
    expect(document.querySelector("[role='menu']")).toBeNull();

    typeTitle("Packing list for the trip");
    expect(target.textContent).not.toContain("Now editing the copy");
  });

  it("closes from the back arrow on phones instead of a footer button", async () => {
    const onClose = vi.fn();
    mountEditor({ mobileLayout: true, onClose });

    expect([...target.querySelectorAll("button")].some((button) => button.textContent?.trim() === "Close")).toBe(false);
    buttonWithLabel("Close").click();
    await vi.advanceTimersByTimeAsync(0);
    expect(onClose).toHaveBeenCalledOnce();
  });

  it("offers text formatting on phones only while the body has focus, and closes it when focus leaves", () => {
    mountEditor({ mobileLayout: true });
    const toggle = buttonWithLabel("Text formatting");
    expect(toggle.disabled).toBe(true);

    body().focus();
    flushSync();
    expect(toggle.disabled).toBe(false);
    toggle.click();
    flushSync();
    expect(buttonWithLabel("Bold")).toBeTruthy();
    expect(target.querySelector("button[aria-label='Add images']")).toBeNull();

    titleInput().focus();
    flushSync();
    expect(target.querySelector("button[aria-label='Bold']")).toBeNull();
    expect(buttonWithLabel("Text formatting").disabled).toBe(true);
  });

  it("shows restore and permanent deletion for a note in Trash, without editing tools", () => {
    const onRestore = vi.fn();
    mountEditor({ note: { ...note, trashedAt: "2026-11-21T10:00:00.000Z" }, mobileLayout: true, onRestore });

    expect(target.querySelector("button[aria-label='Text formatting']")).toBeNull();
    expect(target.querySelector("button[aria-label='More note actions']")).toBeNull();
    expect(buttonWithLabel("Delete note permanently")).toBeTruthy();
    buttonWithLabel("Restore note").click();
    expect(onRestore).toHaveBeenCalledOnce();
  });
});
