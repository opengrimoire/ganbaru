// @vitest-environment jsdom

/**
 * A main view kept mounted and hidden runs no timers: the real Calendar week view, whose now-line ticks once a second,
 * goes quiet while a kept pane hides it and resumes in the same instance when the pane shows again.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { installCountingIpc, type CountingIpc } from "$lib/benchmark/bench-kit/ipc";
import { createVaultConfigHandlers } from "$lib/benchmark/bench-kit/fixtures/quick-notes";
import { reportCount } from "$lib/benchmark/bench-kit/timer";
import type { WorkspaceShownPane } from "$lib/workspace-tabs/shown-panes";
import { darkTheme } from "$lib/themes/definitions";
import { flushConfig } from "$lib/vault/config";
import KeptViewsHarness from "./KeptViewsHarness.test.svelte";

/** Simulated time per visibility state, one second at a time; the now-line clock has nothing hourly in it. */
const SAMPLE_MS = 10 * 60 * 1_000;
/** Mid-morning, so the simulated hour stays inside one day. */
const START = new Date(2026, 11, 14, 10, 0, 0);

function pane(view: WorkspaceShownPane["view"]): WorkspaceShownPane {
  return { tabId: "tab-a", view, scope: "primary", inProject: false };
}

async function settleFake(): Promise<void> {
  for (let round = 0; round < 5; round += 1) await vi.advanceTimersByTimeAsync(0);
  flushSync();
}

/** Mounts the harness showing `initial`, with every view kept. */
function mountHarness(initial: WorkspaceShownPane) {
  const shell = $state({ panes: [initial] });
  const monday = new Date(START.getFullYear(), START.getMonth(), START.getDate() - ((START.getDay() + 6) % 7));
  const days = Array.from({ length: 7 }, (_, index) => new Date(monday.getFullYear(), monday.getMonth(), monday.getDate() + index));
  const target = document.createElement("div");
  document.body.append(target);
  const component = mount(KeptViewsHarness, {
    target,
    props: {
      get panes() {
        return shell.panes;
      },
      keptViewLimit: 3,
      week: {
        anchorDate: START, days, events: [], positionedTimedEventsByDay: new Map(), positionedAllDayEvents: [],
        theme: darkTheme, onEventClick: () => {}, onEventUpdate: () => {}, onEventCreate: () => {},
      },
    },
  });
  return {
    target,
    show(next: WorkspaceShownPane) {
      shell.panes = [next];
      flushSync();
    },
    destroy() {
      unmount(component);
      target.remove();
    },
  };
}

/** Advances the sample a second at a time and returns how many seconds changed the DOM. */
function domWritesInSample(target: HTMLElement): number {
  const observer = new MutationObserver(() => {});
  observer.observe(target, { subtree: true, attributes: true, characterData: true, childList: true });
  let writes = 0;
  for (let second = 0; second < SAMPLE_MS / 1_000; second += 1) {
    vi.advanceTimersByTime(1_000);
    flushSync();
    if (observer.takeRecords().length > 0) writes += 1;
  }
  observer.disconnect();
  return writes;
}

describe("kept main views", () => {
  let ipc: CountingIpc | undefined;
  let destroy: (() => void) | undefined;

  afterEach(async () => {
    destroy?.();
    destroy = undefined;
    if (vi.isFakeTimers()) await settleFake();
    vi.useRealTimers();
    ipc?.dispose();
    ipc = undefined;
    vi.unstubAllGlobals();
  });

  it("run zero timers while hidden and resume in the same instance when shown", async () => {
    vi.stubGlobal("__GANBARU_BUILD_PLATFORM__", "linux");
    vi.useFakeTimers({ now: START, toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval", "Date"] });
    vi.stubGlobal("requestAnimationFrame", (callback: FrameRequestCallback) => setTimeout(() => callback(0), 16));
    vi.stubGlobal("cancelAnimationFrame", (handle: number) => clearTimeout(handle));
    vi.stubGlobal("ResizeObserver", class {
      observe(): void {}
      unobserve(): void {}
      disconnect(): void {}
    });
    ipc = installCountingIpc(createVaultConfigHandlers());

    // The baseline is the same shell with no Calendar ever mounted.
    const empty = mountHarness(pane("projects"));
    await settleFake();
    await flushConfig();
    await settleFake();
    const baselineTimers = vi.getTimerCount();
    empty.destroy();
    await settleFake();

    const shell = mountHarness(pane("calendar"));
    destroy = shell.destroy;
    await settleFake();
    const grid = shell.target.querySelector("[data-day-column-shell]");
    expect(grid).not.toBeNull();
    expect(vi.getTimerCount()).toBeGreaterThan(baselineTimers);

    shell.show(pane("projects"));
    await settleFake();
    expect(shell.target.querySelector("[data-day-column-shell]")).toBe(grid);
    const hiddenTimers = vi.getTimerCount();
    const hiddenWrites = domWritesInSample(shell.target);

    shell.show(pane("calendar"));
    await settleFake();
    const shownWrites = domWritesInSample(shell.target);

    reportCount("SH2b kept view timers per ten idle minutes", { baselineTimers, hiddenTimers, hiddenWrites, shownWrites });
    expect(hiddenTimers).toBe(baselineTimers);
    expect(hiddenWrites).toBe(0);
    expect(shell.target.querySelector("[data-day-column-shell]")).toBe(grid);
    expect(shownWrites).toBeGreaterThan(0);
  }, 60_000);
});
