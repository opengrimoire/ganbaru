// @vitest-environment jsdom

import { flushSync, mount, unmount } from "svelte";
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
  });

  afterEach(async () => {
    vi.unstubAllGlobals();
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

  it("on desktop, picks a custom time inside the floating panel", async () => {
    await openCustom(false);
    expect(document.querySelector(CUSTOM_DIALOG)).toBeNull();
    expect(document.querySelectorAll("[role='dialog']")).toHaveLength(1);
  });
});
