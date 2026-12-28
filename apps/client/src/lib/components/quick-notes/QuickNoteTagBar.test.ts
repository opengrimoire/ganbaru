// @vitest-environment jsdom

import { mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { QuickNoteTag } from "$lib/quick-notes/types";
import { lightTheme } from "$lib/themes";
import QuickNoteTagBar from "./QuickNoteTagBar.svelte";

const CHIP_WIDTH = 60;

function tag(id: string, name: string): QuickNoteTag {
  return { id, name, color: 2, background: null, orderKey: id, createdAt: "2026-12-20T10:00:00.000Z", updatedAt: "2026-12-20T10:00:00.000Z" };
}

describe("QuickNoteTagBar", () => {
  let component: ReturnType<typeof mount> | null = null;
  let rowWidth = 0;
  const onCreate = vi.fn((name: string) => Promise.resolve(tag("created", name)));

  beforeEach(() => {
    vi.stubGlobal("ResizeObserver", class {
      observe(): void {}
      unobserve(): void {}
      disconnect(): void {}
    });
    vi.stubGlobal("CSS", { escape: (value: string) => value });
    vi.spyOn(HTMLElement.prototype, "offsetWidth", "get").mockReturnValue(CHIP_WIDTH);
    vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockImplementation(() => rowWidth);
  });

  afterEach(async () => {
    if (component) await unmount(component);
    component = null;
    document.body.replaceChildren();
    onCreate.mockClear();
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  async function mountBar(width: number, tags = [tag("a", "Ideas"), tag("b", "Quotes"), tag("c", "Journal")]): Promise<void> {
    rowWidth = width;
    component = mount(QuickNoteTagBar, {
      target: document.body,
      props: {
        tags,
        selectedTagId: null,
        allSelected: true,
        theme: lightTheme,
        defaultColor: 0,
        defaultBackground: null,
        moving: false,
        onSelect: vi.fn(),
        onRename: vi.fn(),
        onColor: vi.fn(),
        onBackground: vi.fn(),
        onMove: vi.fn(),
        onDelete: vi.fn(),
        onDefaultColor: vi.fn(),
        onDefaultBackground: vi.fn(),
        onCreate,
      },
    });
    await tick();
    await tick();
  }

  function button(label: string): HTMLButtonElement | null {
    return [...document.querySelectorAll<HTMLButtonElement>("button")]
      .find((candidate) => candidate.getAttribute("aria-label") === label || candidate.textContent?.trim() === label) ?? null;
  }

  async function nameTag(name: string): Promise<void> {
    const field = await vi.waitFor(() => {
      const found = document.querySelector<HTMLInputElement>("form[data-quick-note-tag-creator] input");
      expect(found).not.toBeNull();
      return found;
    });
    if (!field) throw new Error("The name field is missing");
    field.value = name;
    field.dispatchEvent(new Event("input", { bubbles: true }));
    field.form?.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
  }

  it("adds a tag from the button after the last tag when every tag fits", async () => {
    await mountBar(1000);
    const add = button("Add tag");
    expect(add).not.toBeNull();
    const last = button("Journal");
    if (!add || !last) throw new Error("The row is missing a button");
    expect(last.compareDocumentPosition(add) & Node.DOCUMENT_POSITION_FOLLOWING).not.toBe(0);

    add.click();
    await nameTag("Trips");

    await vi.waitFor(() => expect(onCreate).toHaveBeenCalledWith("Trips", expect.any(Number), null));
    await vi.waitFor(() => expect(button("Add tag")).not.toBeNull());
  });

  it("keeps the add button after the list button however many tags do not fit", async () => {
    await mountBar(CHIP_WIDTH * 4, Array.from({ length: 30 }, (_, index) => tag(`t${index}`, `Tag ${index}`)));
    const more = document.querySelector<HTMLButtonElement>("button[aria-haspopup='dialog']");
    const add = button("Add tag");
    if (!more || !add) throw new Error("The row is missing a button");
    expect(more.compareDocumentPosition(add) & Node.DOCUMENT_POSITION_FOLLOWING).not.toBe(0);

    add.click();
    await nameTag("Trips");

    await vi.waitFor(() => expect(onCreate).toHaveBeenCalledWith("Trips", expect.any(Number), null));
  });

  it("adds a tag from the list of tags when some do not fit the row", async () => {
    await mountBar(CHIP_WIDTH * 3);
    document.querySelector<HTMLButtonElement>("button[aria-haspopup='dialog']")?.click();
    await vi.waitFor(() => expect(button("New tag")).not.toBeNull());

    button("New tag")?.click();
    await nameTag("Trips");

    await vi.waitFor(() => expect(onCreate).toHaveBeenCalledWith("Trips", expect.any(Number), null));
    await vi.waitFor(() => expect(button("New tag")).not.toBeNull());
  });

  it("leaves the list open when Escape cancels naming a tag in it", async () => {
    await mountBar(CHIP_WIDTH * 3);
    document.querySelector<HTMLButtonElement>("button[aria-haspopup='dialog']")?.click();
    await vi.waitFor(() => expect(button("New tag")).not.toBeNull());
    button("New tag")?.click();
    const field = await vi.waitFor(() => {
      const found = document.querySelector<HTMLInputElement>("form[data-quick-note-tag-creator] input");
      if (!found) throw new Error("The name field is missing");
      return found;
    });

    field.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    await vi.waitFor(() => expect(button("New tag")).not.toBeNull());
    expect(onCreate).not.toHaveBeenCalled();
  });
});
