// @vitest-environment jsdom

import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import QuickNoteReminderPicker from "./QuickNoteReminderPicker.svelte";

class NoopResizeObserver {
  observe(): void {}
  unobserve(): void {}
  disconnect(): void {}
}

const CUSTOM_DIALOG = "[role='dialog'][aria-label='Custom']";

describe("QuickNoteReminderPicker", () => {
  let component: ReturnType<typeof mount> | undefined;

  beforeEach(() => {
    vi.stubGlobal("ResizeObserver", NoopResizeObserver);
    // jsdom has no scrolling, which the time list uses to center its time.
    HTMLElement.prototype.scrollIntoView = () => undefined;
  });

  afterEach(async () => {
    vi.unstubAllGlobals();
    vi.useRealTimers();
    vi.restoreAllMocks();
    if (component) await unmount(component);
    component = undefined;
    document.body.innerHTML = "";
  });

  function buttonWithText(text: string): HTMLButtonElement | undefined {
    return [...document.querySelectorAll<HTMLButtonElement>("button")].find((button) => button.textContent.includes(text));
  }

  async function openCustom(mobileLayout: boolean, onAdd = vi.fn()): Promise<void> {
    const host = document.createElement("div");
    document.body.append(host);
    component = mount(QuickNoteReminderPicker, { target: host, props: { reminders: [], onAdd, onRemove: vi.fn(), mobileLayout } });
    flushSync();
    host.querySelector<HTMLButtonElement>("button")?.click();
    await vi.waitFor(() => expect(buttonWithText("Custom")).toBeDefined());
    buttonWithText("Custom")?.click();
    await vi.waitFor(() => expect(document.querySelector("[data-picker-grid]")).not.toBeNull());
  }

  it("on phones, picks a custom time in a dialog above the sheet, which Escape closes first", async () => {
    await openCustom(true);
    expect(document.querySelector(`${CUSTOM_DIALOG} [data-picker-grid]`)).not.toBeNull();
    expect(document.querySelector(".bottom-sheet [data-picker-grid]")).toBeNull();

    document.querySelector(CUSTOM_DIALOG)?.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    flushSync();

    expect(document.querySelector(CUSTOM_DIALOG)).toBeNull();
    expect(document.querySelector(".bottom-sheet")).not.toBeNull();
  });

  it("on phones, adds the custom time and returns to the sheet", async () => {
    const onAdd = vi.fn();
    await openCustom(true, onAdd);
    buttonWithText("Add reminder")?.click();
    flushSync();

    expect(onAdd).toHaveBeenCalledOnce();
    expect(document.querySelector(CUSTOM_DIALOG)).toBeNull();
    expect(document.querySelector(".bottom-sheet")).not.toBeNull();
  });

  it("on desktop, picks a custom time inside the floating panel from a time list beside the calendar", async () => {
    vi.useFakeTimers({ now: new Date(2026, 10, 20, 9, 10), toFake: ["Date"] });
    const onAdd = vi.fn();
    await openCustom(false, onAdd);
    expect(document.querySelector(CUSTOM_DIALOG)).toBeNull();
    expect(document.querySelectorAll("[role='dialog']")).toHaveLength(1);

    document.querySelector<HTMLButtonElement>("[data-time='15:30']")?.click();
    document.querySelector<HTMLButtonElement>("[data-date='2026-11-24']")?.click();
    buttonWithText("Add reminder")?.click();
    flushSync();

    expect(onAdd).toHaveBeenCalledExactlyOnceWith(new Date(2026, 10, 24, 15, 30).getTime());
    await vi.waitFor(() => expect(buttonWithText("Tomorrow")).toBeDefined());
  });

  it("moves the selected time as soon as the mouse presses another one, before the release", async () => {
    vi.useFakeTimers({ now: new Date(2026, 10, 20, 9, 10), toFake: ["Date"] });
    const onAdd = vi.fn();
    await openCustom(false, onAdd);
    const selectedTimes = (): (string | null)[] =>
      [...document.querySelectorAll("[data-time].bg-accent")].map((slot) => slot.getAttribute("data-time"));
    expect(selectedTimes()).not.toContain("15:30");

    const press = new MouseEvent("pointerdown", { bubbles: true, button: 0 });
    Object.defineProperty(press, "pointerType", { value: "mouse" });
    document.querySelector("[data-time='15:30']")?.dispatchEvent(press);
    flushSync();

    expect(selectedTimes()).toEqual(["15:30"]);
    expect(onAdd).not.toHaveBeenCalled();
  });

  it("goes back to the choices without adding a reminder", async () => {
    const onAdd = vi.fn();
    await openCustom(false, onAdd);
    buttonWithText("Return")?.click();
    await vi.waitFor(() => expect(buttonWithText("Tomorrow")).toBeDefined());

    expect(document.querySelector("[data-picker-grid]")).toBeNull();
    expect(onAdd).not.toHaveBeenCalled();
  });

  it("sets a custom time with the keyboard alone, from the day to the time to the reminder", async () => {
    vi.useFakeTimers({ now: new Date(2026, 10, 20, 9, 10), toFake: ["Date"] });
    const onAdd = vi.fn();
    const press = async (key: string): Promise<void> => {
      document.activeElement?.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));
      flushSync();
      await tick();
    };
    await openCustom(false, onAdd);
    await vi.waitFor(() => expect(document.activeElement?.hasAttribute("data-date")).toBe(true));
    const start = document.activeElement?.getAttribute("data-date") ?? "";

    await press("ArrowDown");
    const day = document.activeElement?.getAttribute("data-date") ?? "";
    expect(day > start).toBe(true);
    await press("Enter");
    const slot = document.activeElement?.getAttribute("data-time");
    expect(slot).toMatch(/^\d\d:\d\d$/);
    expect(onAdd).not.toHaveBeenCalled();
    await press("ArrowDown");
    const time = document.activeElement?.getAttribute("data-time") ?? "";
    expect(time).not.toBe(slot);
    await press("Enter");

    expect(onAdd).toHaveBeenCalledExactlyOnceWith(new Date(`${day}T${time}:00`).getTime());
    expect(document.querySelector("[data-picker-grid]")).toBeNull();
  });

  it("adds the highlighted day when the keyboard leaves the calendar without Enter", async () => {
    vi.useFakeTimers({ now: new Date(2026, 10, 20, 9, 10), toFake: ["Date"] });
    const onAdd = vi.fn();
    await openCustom(false, onAdd);
    await vi.waitFor(() => expect(document.activeElement?.hasAttribute("data-date")).toBe(true));
    const start = document.activeElement?.getAttribute("data-date");
    document.activeElement?.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true, cancelable: true }));
    await vi.waitFor(() => expect(document.activeElement?.getAttribute("data-date")).not.toBe(start));
    const day = document.activeElement?.getAttribute("data-date") ?? "";
    document.querySelector<HTMLButtonElement>("[data-time='15:30']")?.click();
    expect(onAdd).not.toHaveBeenCalled();
    buttonWithText("Add reminder")?.click();

    expect(onAdd).toHaveBeenCalledExactlyOnceWith(new Date(`${day}T15:30:00`).getTime());
  });

  it("sets a quick choice from the keyboard and gives the keyboard back when its shortcut opened it", async () => {
    const onAdd = vi.fn();
    const text = document.createElement("input");
    const host = document.createElement("div");
    document.body.append(text, host);
    const picker = mount(QuickNoteReminderPicker, { target: host, props: { reminders: [], onAdd, onRemove: vi.fn() } });
    component = picker;
    flushSync();
    text.focus();
    const focus = vi.spyOn(HTMLElement.prototype, "focus");

    picker.openFromShortcut();
    await vi.waitFor(() => expect(document.activeElement?.closest("[role='dialog']")).not.toBeNull());
    document.activeElement?.dispatchEvent(new KeyboardEvent("keydown", { key: "End", bubbles: true, cancelable: true }));
    expect(document.activeElement).toBe(buttonWithText("Custom"));
    document.activeElement?.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowUp", bubbles: true, cancelable: true }));
    expect(document.activeElement).toBe(buttonWithText("Next week"));
    expect(focus.mock.calls.every(([options]) => options?.focusVisible === true)).toBe(true);

    (document.activeElement as HTMLButtonElement).click();
    await vi.waitFor(() => expect(document.activeElement).toBe(text));
    expect(onAdd).toHaveBeenCalledOnce();
    expect(document.querySelector("[role='dialog']")).toBeNull();
  });

  it("stays open after a quick choice when its button opened it, so several can be set", async () => {
    const onAdd = vi.fn();
    const host = document.createElement("div");
    document.body.append(host);
    component = mount(QuickNoteReminderPicker, { target: host, props: { reminders: [], onAdd, onRemove: vi.fn() } });
    flushSync();
    host.querySelector<HTMLButtonElement>("button")?.click();
    await vi.waitFor(() => expect(buttonWithText("Tomorrow")).toBeDefined());
    buttonWithText("Tomorrow")?.click();
    buttonWithText("Next week")?.click();
    flushSync();

    expect(onAdd).toHaveBeenCalledTimes(2);
    expect(document.querySelector("[role='dialog']")).not.toBeNull();
  });
});
