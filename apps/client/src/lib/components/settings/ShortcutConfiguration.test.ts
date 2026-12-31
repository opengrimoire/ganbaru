// @vitest-environment jsdom
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { SystemShortcut } from "$lib/dictation/system-shortcut";

const { readMock, setMock } = vi.hoisted(() => ({ readMock: vi.fn(), setMock: vi.fn() }));
vi.mock("$lib/api/dictation-shortcut", () => ({ readDictationShortcut: readMock, setDictationShortcut: setMock }));

import ShortcutConfiguration from "./ShortcutConfiguration.svelte";

const suggested: SystemShortcut = { control: true, alt: true, shift: false, meta: false, key: "space" };
let host: HTMLElement;
let component: ReturnType<typeof mount> | null = null;

async function show(): Promise<void> {
  component = mount(ShortcutConfiguration, { target: host });
  await vi.waitFor(() => {
    flushSync();
    expect(host.textContent?.trim()).not.toBe("");
  });
}

function toggle(): HTMLElement {
  const found = host.querySelector<HTMLElement>("[role='switch']");
  if (!found) throw new Error("missing switch");
  return found;
}

function recorder(): HTMLButtonElement {
  const found = host.querySelector<HTMLButtonElement>("button:not([role='switch'])");
  if (!found) throw new Error("missing recorder");
  return found;
}

function press(init: KeyboardEventInit): void {
  window.dispatchEvent(new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init }));
  flushSync();
}

beforeEach(() => {
  readMock.mockReset().mockResolvedValue({ kind: "managed", shortcut: null });
  setMock.mockReset().mockResolvedValue("set");
  host = document.body.appendChild(document.createElement("div"));
});

afterEach(async () => {
  if (component) await unmount(component);
  component = null;
  document.body.innerHTML = "";
});

describe("ShortcutConfiguration", () => {
  it("turns on the suggested shortcut and off again", async () => {
    await show();
    expect(toggle().getAttribute("aria-checked")).toBe("false");
    toggle().click();
    expect(setMock).toHaveBeenLastCalledWith(suggested);
    await vi.waitFor(() => { flushSync(); expect(toggle().getAttribute("aria-checked")).toBe("true"); });
    toggle().click();
    expect(setMock).toHaveBeenLastCalledWith(null);
    await vi.waitFor(() => { flushSync(); expect(toggle().getAttribute("aria-checked")).toBe("false"); });
  });

  it("records the next usable key press", async () => {
    await show();
    recorder().click();
    flushSync();
    press({ key: "d", code: "KeyD" });
    press({ key: "Super", code: "MetaLeft" });
    expect(setMock).not.toHaveBeenCalled();
    press({ key: "d", code: "KeyD" });
    expect(setMock).toHaveBeenCalledWith({ control: false, alt: false, shift: false, meta: true, key: "d" });
    await vi.waitFor(() => { flushSync(); expect(toggle().getAttribute("aria-checked")).toBe("true"); });
    expect(recorder().getAttribute("aria-label")).toContain("Super + D");
  });

  it("leaves the shortcut as it was on Escape", async () => {
    await show();
    recorder().click();
    flushSync();
    press({ key: "Escape", code: "Escape" });
    press({ key: "d", code: "KeyD", ctrlKey: true });
    expect(setMock).not.toHaveBeenCalled();
  });

  it("names the shortcut something else uses and keeps the old one", async () => {
    setMock.mockResolvedValue("taken");
    await show();
    toggle().click();
    await vi.waitFor(() => {
      flushSync();
      expect(host.querySelector("[role='alert']")?.textContent).toContain("Ctrl + Alt + Space is already in use");
    });
    expect(toggle().getAttribute("aria-checked")).toBe("false");
  });

  it("offers another try when the desktop does not answer", async () => {
    readMock.mockRejectedValueOnce(new Error("gsettings"));
    await show();
    recorder().click();
    await vi.waitFor(() => { flushSync(); expect(host.querySelector("[role='switch']")).not.toBeNull(); });
  });

  it("shows the command where the desktop manages its own shortcuts", async () => {
    readMock.mockResolvedValue({ kind: "manual", command: "/usr/bin/ganbaru --dictate" });
    await show();
    expect(host.textContent).toContain("/usr/bin/ganbaru --dictate");
    expect(host.querySelector("[role='switch']")).toBeNull();
  });
});
