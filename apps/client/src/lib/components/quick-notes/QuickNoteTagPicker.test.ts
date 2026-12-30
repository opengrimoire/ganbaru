// @vitest-environment jsdom

import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { EventColor } from "$lib/calendar/types";
import { EVENT_COLOR_OPTIONS } from "$lib/calendar/utils";
import { QUICK_NOTE_BACKGROUNDS, type QuickNoteTag, type QuickNoteTagLook } from "$lib/quick-notes/types";
import { lightTheme } from "$lib/themes";
import QuickNoteTagPicker from "./QuickNoteTagPicker.svelte";

// Only the phone tests open the create dialog, so the whole file uses its phone variant.
vi.mock("$lib/components/quick-notes/QuickNoteTagCreateDialog.svelte", () =>
  import("$lib/components/quick-notes/QuickNoteTagCreateDialog.mobile.svelte"));

const existingTag: QuickNoteTag = {
  id: "work",
  name: "Work",
  color: 2,
  background: null,
  orderKey: "a",
  createdAt: "2026-01-01T00:00:00Z",
  updatedAt: "2026-01-01T00:00:00Z",
};

class NoopResizeObserver {
  observe(): void {}
  unobserve(): void {}
  disconnect(): void {}
}

describe("QuickNoteTagPicker", () => {
  let target: HTMLDivElement | undefined;
  let component: ReturnType<typeof mount> | undefined;

  beforeEach(() => {
    vi.stubGlobal("ResizeObserver", NoopResizeObserver);
  });

  afterEach(async () => {
    vi.unstubAllGlobals();
    if (component) await unmount(component);
    target?.remove();
    target = undefined;
    component = undefined;
    document.body.innerHTML = "";
  });

  function mountPicker(props: {
    onSelect: (tagId: string | null) => void;
    onCreate: (name: string, color: EventColor, background: QuickNoteTag["background"]) => Promise<QuickNoteTag>;
    onPreview?: (look: QuickNoteTagLook | null) => void;
    mobileLayout?: boolean;
  }): HTMLDivElement {
    const host = document.createElement("div");
    document.body.append(host);
    target = host;
    component = mount(QuickNoteTagPicker, {
      target: host,
      props: { tagId: null, tags: [existingTag], theme: lightTheme, defaultColor: 0, ...props },
    });
    flushSync();
    return host;
  }

  function buttonWithText(text: string): HTMLButtonElement | undefined {
    return [...document.querySelectorAll<HTMLButtonElement>("button")].find((button) => button.textContent.includes(text));
  }

  async function startCreating(host: HTMLElement, name: string): Promise<void> {
    host.querySelector<HTMLButtonElement>("button")?.click();
    await vi.waitFor(() => expect(buttonWithText("New tag")).toBeDefined());
    buttonWithText("New tag")?.click();
    await vi.waitFor(() => expect(document.querySelector("form input")).not.toBeNull());
    const input = document.querySelector<HTMLInputElement>("form input");
    if (!input) throw new Error("Missing tag name input");
    input.value = name;
    input.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    document.querySelector("form")?.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
    flushSync();
  }

  it("opens for its shortcut, picks with the arrows, and gives the keyboard back", async () => {
    const onSelect = vi.fn();
    const field = document.createElement("input");
    document.body.append(field);
    mountPicker({ onSelect, onCreate: vi.fn() });
    field.focus();

    const picker = component as unknown as { openFromShortcut: () => void };
    picker.openFromShortcut();
    await vi.waitFor(() => expect(document.activeElement).toBe(buttonWithText("No tag")));

    const press = (key: string): void => {
      document.activeElement?.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));
    };
    press("ArrowDown");
    expect(document.activeElement).toBe(buttonWithText("Work"));
    press("ArrowDown");
    expect(document.activeElement).toBe(buttonWithText("New tag"));
    press("ArrowUp");
    (document.activeElement as HTMLButtonElement).click();

    expect(onSelect).toHaveBeenCalledWith("work");
    await vi.waitFor(() => expect(document.activeElement).toBe(field));
  });

  it("on phones, names a new tag in a dialog above the sheet, which Escape closes first", async () => {
    const host = mountPicker({ onSelect: vi.fn(), onCreate: vi.fn(), mobileLayout: true });
    host.querySelector<HTMLButtonElement>("button")?.click();
    await vi.waitFor(() => expect(buttonWithText("New tag")).toBeDefined());
    buttonWithText("New tag")?.click();
    await vi.waitFor(() => expect(document.querySelector("[role='dialog'][aria-label='New tag'] form input")).not.toBeNull());
    expect(document.querySelector(".bottom-sheet form")).toBeNull();

    document.querySelector("form input")?.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    flushSync();

    expect(document.querySelector("form")).toBeNull();
    expect(document.querySelector(".bottom-sheet")).not.toBeNull();

    document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    flushSync();

    expect(document.querySelector(".bottom-sheet")).toBeNull();
  });

  it("on phones, assigns the tag created in the dialog and closes the sheet", async () => {
    const onSelect = vi.fn();
    const created: QuickNoteTag = { ...existingTag, id: "home", name: "Home" };
    const host = mountPicker({ onSelect, onCreate: vi.fn(async () => created), mobileLayout: true });

    await startCreating(host, "Home");

    await vi.waitFor(() => expect(onSelect).toHaveBeenCalledWith("home"));
    await vi.waitFor(() => expect(document.querySelector("[role='dialog']")).toBeNull());
  });

  it("assigns a created tag while the picker stays open", async () => {
    const onSelect = vi.fn();
    const created: QuickNoteTag = { ...existingTag, id: "home", name: "Home" };
    const host = mountPicker({ onSelect, onCreate: vi.fn(async () => created) });

    await startCreating(host, "Home");

    await vi.waitFor(() => expect(onSelect).toHaveBeenCalledWith("home"));
    expect(onSelect).toHaveBeenCalledOnce();
  });

  it("keeps the color panel of a new tag separate and open until the tag is saved", async () => {
    const onCreate = vi.fn(async (name: string, color: EventColor) => ({ ...existingTag, id: "home", name, color }));
    const host = mountPicker({ onSelect: vi.fn(), onCreate });
    host.querySelector<HTMLButtonElement>("button")?.click();
    await vi.waitFor(() => expect(buttonWithText("New tag")).toBeDefined());
    buttonWithText("New tag")?.click();
    await vi.waitFor(() => expect(document.querySelector("form input")).not.toBeNull());
    const panel = (): Element | null => document.querySelector("[role='dialog'][aria-label='Tag color and background']");
    expect(panel()).toBeNull();

    document.querySelector<HTMLButtonElement>("form button[aria-label='Tag color and background']")?.click();
    await vi.waitFor(() => expect(panel()).not.toBeNull());
    expect(panel()?.closest("form")).toBeNull();
    panel()?.querySelector<HTMLButtonElement>("[data-color-index='4']")?.click();
    flushSync();
    expect(panel()).not.toBeNull();
    const input = document.querySelector<HTMLInputElement>("form input");
    if (!input) throw new Error("Missing tag name input");
    expect(document.activeElement).toBe(input);

    input.value = "Home";
    input.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    expect(panel()).not.toBeNull();
    document.querySelector("form")?.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));

    await vi.waitFor(() => expect(document.querySelector("[role='dialog']")).toBeNull());
    expect(onCreate).toHaveBeenCalledWith("Home", EVENT_COLOR_OPTIONS[4], null);
  });

  it("closes the color panel, then the name, then the picker with Escape", async () => {
    const host = mountPicker({ onSelect: vi.fn(), onCreate: vi.fn() });
    host.querySelector<HTMLButtonElement>("button")?.click();
    await vi.waitFor(() => expect(buttonWithText("New tag")).toBeDefined());
    buttonWithText("New tag")?.click();
    await vi.waitFor(() => expect(document.querySelector("form input")).not.toBeNull());
    document.querySelector<HTMLButtonElement>("form button[aria-haspopup]")?.click();
    await vi.waitFor(() => expect(document.querySelectorAll("[role='dialog']")).toHaveLength(2));
    const escape = (): void => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
      flushSync();
    };

    escape();
    expect(document.querySelectorAll("[role='dialog']")).toHaveLength(1);
    expect(document.querySelector("form")).not.toBeNull();
    escape();
    expect(document.querySelector("form")).toBeNull();
    expect(document.querySelector("[role='dialog']")).not.toBeNull();
    escape();
    expect(document.querySelector("[role='dialog']")).toBeNull();
  });

  it("previews the look of a new tag until its creation is canceled", async () => {
    const onPreview = vi.fn();
    const host = mountPicker({ onSelect: vi.fn(), onCreate: vi.fn(), onPreview });
    host.querySelector<HTMLButtonElement>("button")?.click();
    await vi.waitFor(() => expect(buttonWithText("New tag")).toBeDefined());
    expect(onPreview).not.toHaveBeenCalled();

    buttonWithText("New tag")?.click();
    await vi.waitFor(() => expect(document.querySelector("form input")).not.toBeNull());
    expect(onPreview).toHaveBeenLastCalledWith({ color: expect.any(Number), background: null });

    document.querySelector<HTMLButtonElement>("form button[aria-haspopup]")?.click();
    await vi.waitFor(() => expect(document.querySelector("[data-color-index='4']")).not.toBeNull());
    document.querySelector<HTMLButtonElement>("[data-color-index='4']")?.click();
    document.querySelector<HTMLButtonElement>("[data-background-index='1']")?.click();
    flushSync();
    expect(onPreview).toHaveBeenLastCalledWith({ color: EVENT_COLOR_OPTIONS[4], background: QUICK_NOTE_BACKGROUNDS[0] });

    document.querySelector<HTMLDivElement>("div.fixed.inset-0")?.click();
    flushSync();
    expect(onPreview).toHaveBeenLastCalledWith(null);
  });

  it("does not override a tag chosen while the new tag was still saving", async () => {
    const onSelect = vi.fn();
    let resolveCreate: (tag: QuickNoteTag) => void = () => {};
    const onCreate = vi.fn(() => new Promise<QuickNoteTag>((resolve) => { resolveCreate = resolve; }));
    const host = mountPicker({ onSelect, onCreate });

    await startCreating(host, "Home");
    expect(onCreate).toHaveBeenCalledOnce();
    buttonWithText("Work")?.click();
    expect(onSelect).toHaveBeenCalledWith("work");

    resolveCreate({ ...existingTag, id: "home", name: "Home" });
    await new Promise((resolve) => setTimeout(resolve, 0));

    expect(onSelect).toHaveBeenCalledOnce();
  });

  it("leaves a created tag unassigned when the picker was dismissed while saving", async () => {
    const onSelect = vi.fn();
    let resolveCreate: (tag: QuickNoteTag) => void = () => {};
    const onCreate = vi.fn(() => new Promise<QuickNoteTag>((resolve) => { resolveCreate = resolve; }));
    const host = mountPicker({ onSelect, onCreate });

    await startCreating(host, "Home");
    document.querySelector<HTMLDivElement>("div.fixed.inset-0")?.click();
    flushSync();
    expect(document.querySelector("[role='dialog']")).toBeNull();

    resolveCreate({ ...existingTag, id: "home", name: "Home" });
    await new Promise((resolve) => setTimeout(resolve, 0));

    expect(onSelect).not.toHaveBeenCalled();
  });
});
