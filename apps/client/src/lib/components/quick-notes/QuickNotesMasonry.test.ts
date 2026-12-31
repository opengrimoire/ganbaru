// @vitest-environment jsdom

import { mount, tick, unmount } from "svelte";
import { createSubscriber } from "svelte/reactivity";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { QuickNote } from "$lib/quick-notes/types";
import { darkTheme } from "$lib/themes";
import QuickNotesMasonry from "./QuickNotesMasonry.svelte";

function quickNote(id: string): QuickNote {
  return {
    id,
    title: id,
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
}

const noop = (): void => undefined;

describe("QuickNotesMasonry reordering", () => {
  let target: HTMLDivElement;
  let component: ReturnType<typeof mount>;
  const onReorder = vi.fn<(orderedIds: readonly string[], noteId: string, position: number) => void>();

  beforeEach(async () => {
    vi.stubGlobal("ResizeObserver", class {
      observe(): void {}
      unobserve(): void {}
      disconnect(): void {}
    });
    vi.stubGlobal("matchMedia", () => ({ matches: false }));
    HTMLElement.prototype.setPointerCapture = noop;
    HTMLElement.prototype.hasPointerCapture = () => false;
    // The panel shows a reorder at once by handing the notes back in their new order.
    let notes = [quickNote("a"), quickNote("b")];
    let publish = noop;
    const trackNotes = createSubscriber((update) => { publish = update; });
    onReorder.mockImplementation((orderedIds) => {
      notes = orderedIds.map(quickNote);
      publish();
    });
    target = document.createElement("div");
    document.body.append(target);
    component = mount(QuickNotesMasonry, {
      target,
      props: {
        get notes() { trackNotes(); return notes; },
        collection: "active",
        animateLayout: true,
        reorderable: true,
        theme: darkTheme,
        tags: [],
        untaggedColor: 0,
        onOpen: noop,
        onPin: noop,
        onColor: noop,
        onBackground: noop,
        onTag: noop,
        onCreateTag: () => Promise.reject(new Error("This test creates no tags.")),
        onAddReminder: noop,
        onRemoveReminder: noop,
        onArchive: noop,
        onUnarchive: noop,
        onTrash: noop,
        onCopyText: () => Promise.resolve(true),
        onRestore: noop,
        onDelete: noop,
        onReorder,
      },
    });
    await tick();
    await tick();
  });

  afterEach(async () => {
    await unmount(component);
    target.remove();
    vi.unstubAllGlobals();
    vi.resetAllMocks();
  });

  function card(id: string): HTMLElement {
    const element = target.querySelector<HTMLElement>(`[data-quick-note-id="${id}"]`);
    if (!element) throw new Error(`Card ${id} is missing`);
    return element;
  }

  function elementIds(): (string | undefined)[] {
    return [...target.querySelectorAll<HTMLElement>("[data-quick-note-id]")].map((element) => element.dataset.quickNoteId);
  }

  function pointer(type: string, clientY: number): PointerEvent {
    return new PointerEvent(type, { bubbles: true, cancelable: true, isPrimary: true, pointerId: 1, pointerType: "mouse", button: 0, buttons: 1, clientX: 10, clientY });
  }

  // Moving a card's element cuts off its running transition, which made the other card jump in one direction only.
  it.each([
    { dragged: "a", offset: 132 },
    { dragged: "b", offset: 0 },
  ])("moves no card element while $dragged is dragged past the other card", async ({ dragged, offset }) => {
    const other = dragged === "a" ? "b" : "a";
    const list = target.querySelector<HTMLElement>("[role='list']")!;
    const placeBefore = card(other).style.transform;
    const moves: MutationRecord[] = [];
    const observer = new MutationObserver((records) => moves.push(...records));
    observer.observe(list, { childList: true });

    // Cards measure as zero in jsdom, so a card is dragged by its offset from the list's top.
    card(dragged).dispatchEvent(pointer("pointerdown", 0));
    card(dragged).dispatchEvent(pointer("pointermove", 6));
    card(dragged).dispatchEvent(pointer("pointermove", offset));
    await vi.waitFor(() => expect(card(other).style.transform).not.toBe(placeBefore));
    card(dragged).dispatchEvent(pointer("pointerup", offset));
    await tick();

    expect(onReorder).toHaveBeenCalledWith(["b", "a"], dragged, dragged === "a" ? 1 : 0);
    moves.push(...observer.takeRecords());
    expect(moves).toEqual([]);
    observer.disconnect();
  });

  it("shows the look of a tag on its card while the tag is created, and the note's own once that is canceled", async () => {
    const surface = (id: string): string =>
      card(id).querySelector<HTMLElement>(".quick-note-card")?.style.getPropertyValue("--quick-card-bg") ?? "";
    const own = surface("a");
    expect(own).not.toBe("");

    card("a").querySelector<HTMLButtonElement>("button[aria-label='Note tag']")?.click();
    await tick();
    [...document.querySelectorAll<HTMLButtonElement>("button")].find((button) => button.textContent.includes("New tag"))?.click();
    await tick();
    expect(surface("a")).not.toBe(own);
    expect(surface("b")).toBe(own);

    document.querySelector<HTMLDivElement>("div.fixed.inset-0")?.click();
    await tick();
    expect(surface("a")).toBe(own);
  });

  it("puts the elements in the visual order once the cards rest, and keeps the focus", async () => {
    const button = card("a").querySelector<HTMLButtonElement>("button")!;
    button.focus();
    button.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", altKey: true, bubbles: true }));
    await tick();
    expect(card("b").style.transform).toBe("translate(0px, 0px)");
    expect(elementIds()).toEqual(["a", "b"]);

    await vi.waitFor(() => expect(elementIds()).toEqual(["b", "a"]));
    expect(document.activeElement).toBe(button);
  });
});
