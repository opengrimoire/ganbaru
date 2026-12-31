// @vitest-environment jsdom

import { flushSync, mount, unmount, type ComponentProps } from "svelte";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { createQuickNote, getQuickNote, QuickNoteWriteError, updateQuickNote } from "$lib/api/quick-notes";
import { startDictation, transcribeRecording } from "$lib/api/dictation";
import { DictationError, type DictationMessage, type DictationWord } from "$lib/dictation/types";
import type { Drawing } from "$lib/quick-notes/drawing";
import { getDictation } from "$lib/stores/dictation.svelte";
import { QUICK_NOTE_IMAGE_LIMIT, type QuickNote, type QuickNoteImage, type QuickNoteRecording } from "$lib/quick-notes/types";
import { lightTheme } from "$lib/themes";
import QuickNoteEditorModal from "./QuickNoteEditorModal.svelte";

vi.mock("$lib/api/quick-notes", async (importOriginal) => ({
  ...await importOriginal<typeof import("$lib/api/quick-notes")>(),
  createQuickNote: vi.fn(),
  getQuickNote: vi.fn(),
  updateQuickNote: vi.fn(),
  saveQuickNoteChecklist: vi.fn(async (_noteId: string, _base: unknown, items: unknown) => items),
}));

vi.mock("$lib/api/dictation", () => ({ startDictation: vi.fn(), transcribeRecording: vi.fn() }));

const { readDrawing } = vi.hoisted(() => ({ readDrawing: vi.fn() }));

vi.mock("$lib/quick-notes/drawing-probe", () => ({
  createQuickNoteDrawingProbe: () => ({ read: readDrawing }),
}));

vi.mock("$lib/quick-notes/image-cache", async (importOriginal) => ({
  ...await importOriginal<typeof import("$lib/quick-notes/image-cache")>(),
  quickNoteImageCache: () => ({
    subscribe: (_image: unknown, _variant: unknown, listener: (state: { status: "loading" }) => void) => {
      listener({ status: "loading" });
      return () => undefined;
    },
    blob: () => Promise.reject(new Error("unused")),
    retryFailed: () => undefined,
  }),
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

  it("copies the body as edited, without the title, from the more actions menu", async () => {
    const writeText = vi.fn(() => Promise.resolve());
    Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText } });
    mountEditor({ note: { ...note, runs: [{ content: "Bring the charger", bold: true, italic: false, underline: false }] } });

    buttonWithLabel("More note actions").click();
    flushSync();
    buttonWithText("Copy text").click();
    await vi.advanceTimersByTimeAsync(0);
    flushSync();

    expect(writeText).toHaveBeenCalledWith("Bring the charger");
    expect(target.textContent).toContain("Text copied");
  });

  it("makes a copy from the more actions menu after saving the original, then keeps editing the copy", async () => {
    vi.mocked(updateQuickNote).mockImplementation((input) => Promise.resolve({ ...note, title: input.title, revision: 2 }));
    vi.mocked(createQuickNote).mockImplementation((input) => Promise.resolve({ ...note, id: input.id, title: input.title, revision: 1 }));
    mountEditor({ note: { ...note, pinned: true } });

    typeTitle("Packing list");
    buttonWithLabel("More note actions").click();
    flushSync();
    expect(document.querySelector("[role='menu']")?.textContent).toContain("Edited");
    buttonWithText("Duplicate").click();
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

  it("opens the desktop formatting panel, turns the caret's line into a heading, and closes the panel before the note on Escape", async () => {
    const onClose = vi.fn();
    vi.mocked(updateQuickNote).mockImplementation((write) => Promise.resolve({ ...note, ...write, revision: 2 }));
    mountEditor({ note: { ...note, bodyPlainText: "Title", runs: [{ content: "Title", bold: false, italic: false, underline: false }] }, onClose });
    expect(document.querySelector("[role='toolbar']")).toBeNull();

    const textNode = document.createTreeWalker(body(), NodeFilter.SHOW_TEXT).nextNode();
    if (!textNode) throw new Error("No body text");
    body().focus();
    document.getSelection()?.collapse(textNode, 2);
    buttonWithLabel("Text formatting").click();
    flushSync();
    expect(buttonWithLabel("Text formatting").getAttribute("aria-expanded")).toBe("true");
    for (const label of ["Heading 1", "Heading 2", "Normal text", "Bold", "Italic", "Underline", "Clear formatting"]) {
      expect(buttonWithLabel(label)).toBeTruthy();
    }

    buttonWithLabel("Heading 1").click();
    await vi.advanceTimersByTimeAsync(0);
    flushSync();
    expect(buttonWithLabel("Heading 1").getAttribute("aria-pressed")).toBe("true");
    expect(body().querySelector("[data-heading='1']")).toBeTruthy();

    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    flushSync();
    expect(document.querySelector("[role='toolbar']")).toBeNull();
    expect(onClose).not.toHaveBeenCalled();
  });

  it("runs its shortcuts while the title or the body is being edited, and leaves the text keys to them", async () => {
    mountEditor();
    const press = (key: string, modifiers: KeyboardEventInit = { ctrlKey: true }): KeyboardEvent => {
      const event = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...modifiers });
      titleInput().dispatchEvent(event);
      flushSync();
      return event;
    };
    titleInput().focus();

    press("p");
    expect(buttonWithLabel("Unpin note").title).toBe("Unpin note (Ctrl + P)");

    press("t");
    await vi.advanceTimersByTimeAsync(0);
    expect(document.activeElement?.textContent).toContain("No tag");
    document.activeElement?.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    await vi.advanceTimersByTimeAsync(0);
    expect(document.activeElement).toBe(titleInput());

    press("r");
    await vi.advanceTimersByTimeAsync(0);
    expect(document.activeElement?.closest("[role='dialog']")?.getAttribute("aria-label")).toBe("Remind me");
    document.activeElement?.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    await vi.advanceTimersByTimeAsync(0);
    expect(document.activeElement).toBe(titleInput());

    expect(press("a").defaultPrevented).toBe(false);
    expect(press("c").defaultPrevented).toBe(false);
    expect(press("Delete", {}).defaultPrevented).toBe(false);
    expect(press("d").defaultPrevented).toBe(true);
  });

  it("restores or deletes a note in Trash with the shortcuts that archive or trash another", () => {
    const onRestore = vi.fn();
    const onDelete = vi.fn();
    mountEditor({ note: { ...note, trashedAt: "2026-11-21T10:00:00.000Z" }, onRestore, onDelete });

    window.dispatchEvent(new KeyboardEvent("keydown", { key: "d", ctrlKey: true, cancelable: true }));
    expect(onRestore).toHaveBeenCalledOnce();
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Delete", ctrlKey: true, shiftKey: true, cancelable: true }));
    expect(onDelete).toHaveBeenCalledOnce();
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

  it("shows the look of a tag while it is created, and the note's own again once that is canceled", async () => {
    mountEditor();
    const surface = (): string => target.querySelector<HTMLElement>("[style*='--quick-editor-bg']")?.style.getPropertyValue("--quick-editor-bg") ?? "";
    const own = surface();
    expect(own).not.toBe("");

    buttonWithLabel("Note tag").click();
    await vi.advanceTimersByTimeAsync(0);
    buttonWithText("New tag").click();
    await vi.advanceTimersByTimeAsync(0);
    flushSync();
    expect(surface()).not.toBe(own);

    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    flushSync();
    expect(surface()).toBe(own);
    await vi.advanceTimersByTimeAsync(5_000);
    expect(updateQuickNote).not.toHaveBeenCalled();
  });

  describe("drawings", () => {
    const drawing: Drawing = {
      height: 800,
      strokes: [{ id: "stroke-0", brush: "pen", color: "#202124", size: 4, points: [{ x: 10, y: 10 }] }],
    };

    function pngImage(sha256: string): QuickNoteImage {
      return { sha256, contentType: "image/png", byteSize: 100, width: 1600, height: 1280 };
    }

    function drawingEditor(): HTMLElement | null {
      return document.querySelector<HTMLElement>("[role='dialog'][aria-label='Drawing']");
    }

    async function settle(): Promise<void> {
      for (let round = 0; round < 5; round += 1) {
        await vi.advanceTimersByTimeAsync(0);
        flushSync();
      }
    }

    // The modal loads the viewer and the drawing editor lazily; loading them once here keeps each test's import immediate.
    beforeAll(async () => {
      await Promise.all([import("./QuickNoteImageViewer.svelte"), import("./QuickNoteDrawingEditor.svelte")]);
    });

    beforeEach(() => {
      readDrawing.mockImplementation(async (image: QuickNoteImage) => image.sha256 === "drawing" ? drawing : null);
    });

    it("opens a drawing image in the drawing editor and a plain image in the viewer", async () => {
      mountEditor({ note: { ...note, images: [pngImage("drawing"), pngImage("photo")] } });

      buttonWithLabel("Open image 1 of 2").click();
      await settle();
      expect(drawingEditor()).not.toBeNull();
      expect(document.querySelector("[aria-label='Image viewer']")).toBeNull();

      buttonWithLabel("Save drawing and go back").click();
      await settle();
      expect(drawingEditor()).toBeNull();
      expect(document.querySelectorAll("[data-quick-note-image-index]")).toHaveLength(2);

      buttonWithLabel("Open image 2 of 2").click();
      await settle();
      expect(drawingEditor()).toBeNull();
      expect(document.querySelector("[role='dialog'][aria-label='Image viewer']")).not.toBeNull();
    });

    it("opens every image of a note in Trash in the viewer", async () => {
      mountEditor({ note: { ...note, trashedAt: "2026-11-21T10:00:00.000Z", images: [pngImage("drawing")] } });

      buttonWithLabel("Open image 1 of 1").click();
      await settle();
      expect(readDrawing).not.toHaveBeenCalled();
      expect(drawingEditor()).toBeNull();
      expect(document.querySelector("[role='dialog'][aria-label='Image viewer']")).not.toBeNull();
    });

    it("removes a deleted drawing from the note with Undo", async () => {
      mountEditor({ note: { ...note, images: [pngImage("drawing")] } });
      buttonWithLabel("Open image 1 of 1").click();
      await settle();

      buttonWithLabel("More drawing options").click();
      flushSync();
      buttonWithText("Delete drawing").click();
      await settle();
      expect(drawingEditor()).toBeNull();
      expect(document.querySelector("[data-quick-note-image-index]")).toBeNull();
      expect(document.body.textContent).toContain("Image removed");
    });

    it("closes the drawing editor with Escape and leaves the note open", async () => {
      const onClose = vi.fn();
      mountEditor({ note: { ...note, images: [pngImage("drawing")] }, onClose });
      buttonWithLabel("Open image 1 of 1").click();
      await settle();
      expect(drawingEditor()).not.toBeNull();

      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
      await settle();
      expect(drawingEditor()).toBeNull();
      expect(onClose).not.toHaveBeenCalled();
      expect(document.querySelectorAll("[data-quick-note-image-index]")).toHaveLength(1);
    });

    it("starts a drawing from the desktop footer and adds nothing when left empty", async () => {
      mountEditor();
      buttonWithLabel("Add drawing").click();
      await settle();
      expect(drawingEditor()).not.toBeNull();

      buttonWithLabel("Save drawing and go back").click();
      await settle();
      expect(drawingEditor()).toBeNull();
      expect(document.querySelector("[data-quick-note-image-index]")).toBeNull();
    });

    it("shows the image limit instead of a new drawing when the note is full", async () => {
      const images = Array.from({ length: QUICK_NOTE_IMAGE_LIMIT }, (_, index) => pngImage(`image-${index}`));
      mountEditor({ note: { ...note, images } });
      buttonWithLabel("Add drawing").click();
      await settle();
      expect(drawingEditor()).toBeNull();
      expect(document.body.textContent).toContain(`A note can have up to ${QUICK_NOTE_IMAGE_LIMIT} images`);
    });

    it("starts a drawing from the phone's add sheet", async () => {
      mountEditor({ mobileLayout: true });
      buttonWithLabel("Add to note").click();
      flushSync();
      buttonWithText("Drawing").click();
      await settle();
      expect(drawingEditor()).not.toBeNull();
    });
  });
});

describe("QuickNoteEditorModal voice", () => {
  beforeEach(() => vi.stubGlobal("CSS", { escape: (value: string) => value }));

  const recording: QuickNoteRecording = { sha256: "b".repeat(64), contentType: "audio/ogg", byteSize: 20, durationMs: 4_000 };

  function words(...texts: string[]): DictationWord[] {
    return texts.map((text, index) => ({ text, join: false, start: index * 0.4, end: index * 0.4 + 0.3 }));
  }

  async function settle(): Promise<void> {
    await vi.advanceTimersByTimeAsync(0);
    flushSync();
  }

  async function transcribe(): Promise<void> {
    buttonWithLabel("Transcribe recording").click();
    await settle();
  }

  it("adds the text of a recording to the body and keeps the audio", async () => {
    vi.mocked(updateQuickNote).mockResolvedValue({ ...note, revision: 2 });
    vi.mocked(transcribeRecording).mockResolvedValue(words("Comprar", "pan."));
    mountEditor({ note: { ...note, recordings: [recording], runs: [{ content: "Hoy", bold: false, italic: false, underline: false }] } });
    await transcribe();
    expect(vi.mocked(transcribeRecording).mock.calls[0]?.slice(0, 2)).toEqual([recording, ["en", "es", "it", "pt"]]);
    expect(body().textContent?.replaceAll("\n", "|")).toContain("Comprar pan.");
    expect(buttonWithLabel("Play recording")).toBeTruthy();
    buttonWithLabel("Undo editing").click();
    await settle();
    expect(body().textContent).not.toContain("Comprar");
  });

  it("adds the text of a recording to a checklist as an item", async () => {
    vi.mocked(transcribeRecording).mockResolvedValue(words("Pan."));
    mountEditor({ note: { ...note, recordings: [recording], checklist: [{ id: "a", text: "Leche", checked: false }] } });
    await transcribe();
    expect([...document.querySelectorAll<HTMLTextAreaElement>("[data-checklist-item] textarea")].map((item) => item.value)).toEqual(["Leche", "Pan."]);
  });

  it("stops a transcription, and offers another try after a failure", async () => {
    vi.spyOn(console, "warn").mockImplementation(() => undefined);
    let signal: AbortSignal | undefined;
    vi.mocked(transcribeRecording).mockImplementationOnce((_recording, _languages, _progress, control) => {
      signal = control;
      return new Promise(() => undefined);
    });
    mountEditor({ note: { ...note, recordings: [recording] } });
    await transcribe();
    buttonWithLabel("Stop transcribing").click();
    flushSync();
    expect(signal?.aborted).toBe(true);

    vi.mocked(transcribeRecording).mockRejectedValueOnce(new DictationError("failed", "broken"));
    await transcribe();
    expect(target.textContent).toContain("This recording could not be transcribed");
    vi.mocked(transcribeRecording).mockResolvedValueOnce(words("Hola."));
    buttonWithLabel("Retry").click();
    await settle();
    expect(body().textContent).toContain("Hola.");
  });

  it("dictates into a new item of a checklist and stops on Escape before the note closes", async () => {
    let send: (message: DictationMessage) => void = () => undefined;
    vi.mocked(startDictation).mockImplementation(async (_languages, _web, onMessage) => {
      send = onMessage;
      return { setLanguage: async () => undefined, finish: async () => { onMessage({ kind: "finished" }); }, cancel: () => undefined };
    });
    const onClose = vi.fn();
    mountEditor({ onClose, note: { ...note, checklist: [{ id: "a", text: "Milk", checked: true }] } });
    if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
    buttonWithLabel("Dictate").click();
    await settle();
    await vi.advanceTimersByTimeAsync(300);
    flushSync();
    expect(getDictation().phase.kind).toBe("listening");
    const items = [...document.querySelectorAll<HTMLTextAreaElement>("[data-checklist-item] textarea")];
    expect(items.map((item) => item.value).sort()).toEqual(["", "Milk"]);
    expect(document.activeElement).toBe(items.find((item) => item.value === ""));

    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    await vi.advanceTimersByTimeAsync(300);
    expect(getDictation().phase.kind).toBe("idle");
    expect(onClose).not.toHaveBeenCalled();
    send({ kind: "level", level: 0 });
  });

  it("keeps the footer buttons in place while it dictates, with the pill above them", async () => {
    vi.mocked(startDictation).mockImplementation(async (_languages, _web, onMessage) => ({
      setLanguage: async () => undefined,
      finish: async () => { onMessage({ kind: "finished" }); },
      cancel: () => undefined,
    }));
    mountEditor({ note });
    const footer = document.querySelector("footer");
    const buttons = [...footer?.querySelectorAll("button") ?? []];
    const microphone = buttonWithLabel("Dictate");
    expect(buttons).toContain(microphone);
    microphone.click();
    await settle();
    await vi.advanceTimersByTimeAsync(300);
    flushSync();

    expect(getDictation().phase.kind).toBe("listening");
    expect([...footer?.querySelectorAll("button") ?? []]).toEqual(buttons);
    expect(microphone.getAttribute("aria-pressed")).toBe("true");
    const pill = document.querySelector("[role='group'][data-dictation-control]");
    expect(pill).not.toBeNull();
    expect(footer?.contains(pill)).toBe(false);

    microphone.click();
    await vi.advanceTimersByTimeAsync(300);
    flushSync();
    expect(getDictation().phase.kind).toBe("idle");
    expect(document.querySelector("[role='group'][data-dictation-control]")).toBeNull();
  });
});
