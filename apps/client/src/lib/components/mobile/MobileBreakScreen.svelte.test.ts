// @vitest-environment jsdom

import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { pomodoroBlockedScreenPalette } from "$lib/pomodoro/blocked-screen";
import type { BreakScreenView } from "$lib/pomodoro/break-screen";
import type { FocusIntent } from "$lib/pomodoro/native-focus";
import MobileBreakScreen from "./MobileBreakScreen.svelte";

const COUNTDOWN: BreakScreenView = {
  kind: "countdown", phase: "short_break", remainingSeconds: 90, canExtend: true, endTaps: 3,
};

describe("phone break screen", () => {
  let shell: HTMLElement;
  let field: HTMLInputElement;
  let screen: ReturnType<typeof mount> | null = null;
  let view = $state<BreakScreenView>(COUNTDOWN);
  const onIntent = vi.fn<(intent: FocusIntent) => Promise<void>>();

  function open(initial: BreakScreenView): void {
    view = initial;
    screen = mount(MobileBreakScreen, { target: shell, props: { get view() { return view; }, onIntent } });
    flushSync();
  }

  function dialog(): HTMLElement {
    const element = document.querySelector<HTMLElement>("[role='dialog']");
    if (!element) throw new Error("The break screen is not mounted");
    return element;
  }

  function button(label: string): HTMLButtonElement {
    const found = [...dialog().querySelectorAll("button")].find((entry) => entry.textContent?.includes(label));
    if (!found) throw new Error(`No button ${label}`);
    return found;
  }

  async function settle(): Promise<void> {
    await new Promise((resolve) => setTimeout(resolve, 0));
    await tick();
  }

  beforeEach(() => {
    onIntent.mockReset().mockResolvedValue(undefined);
    shell = document.body.appendChild(document.createElement("div"));
    field = shell.appendChild(document.createElement("input"));
  });

  afterEach(async () => {
    if (screen) await unmount(screen);
    screen = null;
    document.body.replaceChildren();
    vi.restoreAllMocks();
  });

  it("ends the break only after the required taps, and sends it once", async () => {
    open(COUNTDOWN);
    button("End break").click();
    button("End break").click();
    flushSync();
    expect(button("End break").textContent).toContain("2 of 3");
    expect(onIntent).not.toHaveBeenCalled();
    button("End break").click();
    button("End break").click();
    await settle();
    expect(onIntent.mock.calls).toEqual([[{ kind: "skip_break" }]]);
  });

  it("extends by a minute and starts the taps over", async () => {
    open(COUNTDOWN);
    button("End break").click();
    button("Extend break").click();
    await settle();
    expect(onIntent.mock.calls).toEqual([[{ kind: "extend_break", seconds: 60 }]]);
    expect(button("End break").textContent).toContain("0 of 3");
  });

  it("reports a rejected action and lets the user try again", async () => {
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    onIntent.mockRejectedValueOnce(new Error("rejected"));
    open(COUNTDOWN);
    button("Extend break").click();
    await settle();
    expect(dialog().querySelector("[role='alert']")).not.toBeNull();
    button("Extend break").click();
    await settle();
    expect(onIntent).toHaveBeenCalledTimes(2);
    expect(dialog().querySelector("[role='alert']")).toBeNull();
  });

  it("offers only the return to focus once the break ends", async () => {
    open(COUNTDOWN);
    button("End break").focus();
    view = { kind: "finished" };
    flushSync();
    expect(dialog().querySelectorAll("button")).toHaveLength(1);
    expect(dialog().querySelector("[role='timer']")).toBeNull();
    expect(document.activeElement).toBe(dialog());
    button("Return to focus").click();
    await settle();
    expect(onIntent.mock.calls).toEqual([[{ kind: "advance" }]]);
  });

  it("wears the colors of the desktop break screen in both states", () => {
    const color = (name: string): string => dialog().style.getPropertyValue(name);
    open(COUNTDOWN);
    const countdown = pomodoroBlockedScreenPalette("break_countdown");
    expect(dialog().querySelector("[role='timer']")?.textContent).toBe("01:30");
    expect([color("--break-bg"), color("--break-main")]).toEqual([countdown.background, countdown.mainText]);
    expect(button("End break").className).toBe(button("Extend break").className);
    view = { kind: "finished" };
    flushSync();
    const finished = pomodoroBlockedScreenPalette("break_finished");
    expect([color("--break-bg"), color("--break-main")]).toEqual([finished.background, finished.mainText]);
  });

  it("keeps focus on the screen when the last extension takes its button away", () => {
    open(COUNTDOWN);
    button("Extend break").focus();
    view = { ...COUNTDOWN, canExtend: false };
    flushSync();
    expect(document.activeElement).toBe(dialog());
  });

  it("leaves out the controls the settings disable", () => {
    open({ ...COUNTDOWN, canExtend: false, endTaps: null });
    expect(dialog().querySelectorAll("button")).toHaveLength(0);
  });

  it("keeps everything under it out of reach until it closes, late surfaces included", async () => {
    const alreadyInert = document.body.appendChild(document.createElement("div"));
    alreadyInert.setAttribute("inert", "");
    field.focus();
    open(COUNTDOWN);
    const late = document.body.appendChild(document.createElement("div"));
    await settle();
    expect(document.activeElement).toBe(dialog());
    expect(shell.hasAttribute("inert")).toBe(true);
    expect(late.hasAttribute("inert")).toBe(true);
    expect(dialog().hasAttribute("inert")).toBe(false);

    shell.removeAttribute("inert");
    await settle();
    expect(shell.hasAttribute("inert")).toBe(true);

    if (screen) await unmount(screen);
    screen = null;
    expect(shell.hasAttribute("inert")).toBe(false);
    expect(late.hasAttribute("inert")).toBe(false);
    expect(alreadyInert.hasAttribute("inert")).toBe(true);
    expect(shell.contains(field)).toBe(true);
  });
});
