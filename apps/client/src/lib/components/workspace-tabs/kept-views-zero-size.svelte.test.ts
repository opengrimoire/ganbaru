// @vitest-environment jsdom

/**
 * A kept pane reads zero sizes while hidden, as a `display: none` box does, and loses its scroll positions, as WebKitGTK
 * drops them. The real Calendar week view must come back at the same scroll position and with the same column labels,
 * so switching back shows no jump and no flash.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { CalendarEvent } from "$lib/calendar/types";
import { installCountingIpc, type CountingIpc } from "$lib/benchmark/bench-kit/ipc";
import { createVaultConfigHandlers } from "$lib/benchmark/bench-kit/fixtures/quick-notes";
import type { WorkspaceShownPane } from "$lib/workspace-tabs/shown-panes";
import { darkTheme } from "$lib/themes/definitions";
import KeptViewsHarness from "./KeptViewsHarness.test.svelte";

const START = new Date(2026, 11, 14, 10, 0, 0);
const SHOWN_HEIGHT = 40;
const SHOWN_WIDTH = 800;
const VIEWPORT_HEIGHT = 600;
const CONTENT_HEIGHT = 2_000;

function pane(view: WorkspaceShownPane["view"]): WorkspaceShownPane {
  return { tabId: "tab-a", view, scope: "primary", inProject: false };
}

/** Whether the element is inside a hidden pane, which has no box. */
function hasNoBox(element: Element): boolean {
  return element.closest(".hidden") !== null;
}

const observers = new Set<StubResizeObserver>();

/** A resize observer the test fires by hand, as the browser does when a pane hides or shows. */
class StubResizeObserver {
  readonly targets = new Set<Element>();
  constructor(private readonly callback: ResizeObserverCallback) {
    observers.add(this);
  }
  observe(target: Element): void {
    this.targets.add(target);
  }
  unobserve(target: Element): void {
    this.targets.delete(target);
  }
  disconnect(): void {
    this.targets.clear();
    observers.delete(this);
  }
}

/** Delivers one resize to every observed element with the size its box has now; a box that went away loses its scroll. */
function fireResize(): void {
  for (const element of document.querySelectorAll(".hidden *")) scrollTops.delete(element);
  for (const observer of [...observers]) {
    const entries = [...observer.targets].map((target) => {
      const height = hasNoBox(target) ? 0 : SHOWN_HEIGHT;
      const width = hasNoBox(target) ? 0 : SHOWN_WIDTH;
      const box = [{ blockSize: height, inlineSize: width }];
      return { target, contentRect: { height, width }, borderBoxSize: box, contentBoxSize: box };
    });
    if (entries.length === 0) continue;
    const callback = (observer as unknown as { callback: ResizeObserverCallback }).callback;
    callback(entries as unknown as ResizeObserverEntry[], observer as unknown as ResizeObserver);
  }
  flushSync();
}

const scrollTops = new WeakMap<Element, number>();
const overridden = ["offsetHeight", "clientHeight", "scrollHeight", "scrollTop"] as const;
const originals = new Map<string, PropertyDescriptor | undefined>();

/** Gives elements the sizes and scroll behavior of a browser box, which a hidden pane loses. */
function installBoxes(): void {
  for (const name of overridden) originals.set(name, Object.getOwnPropertyDescriptor(HTMLElement.prototype, name));
  const size = (value: number) => ({
    configurable: true,
    get(this: HTMLElement) {
      return hasNoBox(this) ? 0 : value;
    },
  });
  Object.defineProperty(HTMLElement.prototype, "offsetHeight", size(SHOWN_HEIGHT));
  Object.defineProperty(HTMLElement.prototype, "clientHeight", size(VIEWPORT_HEIGHT));
  Object.defineProperty(HTMLElement.prototype, "scrollHeight", size(CONTENT_HEIGHT));
  Object.defineProperty(HTMLElement.prototype, "scrollTop", {
    configurable: true,
    get(this: HTMLElement) {
      return hasNoBox(this) ? 0 : (scrollTops.get(this) ?? 0);
    },
    set(this: HTMLElement, value: number) {
      // A box that is not rendered ignores scroll writes.
      if (hasNoBox(this)) return;
      scrollTops.set(this, Math.max(0, Math.min(value, CONTENT_HEIGHT - VIEWPORT_HEIGHT)));
    },
  });
}

function restoreBoxes(): void {
  for (const name of overridden) {
    const original = originals.get(name);
    if (original) Object.defineProperty(HTMLElement.prototype, name, original);
    else Reflect.deleteProperty(HTMLElement.prototype, name);
  }
}

function allDayEvent(day: Date): CalendarEvent {
  const date = `${day.getFullYear()}-${String(day.getMonth() + 1).padStart(2, "0")}-${String(day.getDate()).padStart(2, "0")}`;
  return {
    id: "all-day", title: "Trip", start: `${date} 00:00`, end: `${date} 00:00`, timezone: "UTC", calendarId: "personal",
    allDay: true,
  };
}

describe("a kept Calendar week view", () => {
  let ipc: CountingIpc | undefined;
  let destroy: (() => void) | undefined;

  beforeEach(() => {
    vi.stubGlobal("__GANBARU_BUILD_PLATFORM__", "linux");
    vi.stubGlobal("ResizeObserver", StubResizeObserver);
    vi.stubGlobal("requestAnimationFrame", (callback: FrameRequestCallback) => setTimeout(() => callback(0), 0));
    vi.stubGlobal("cancelAnimationFrame", (handle: number) => clearTimeout(handle));
    installBoxes();
    ipc = installCountingIpc(createVaultConfigHandlers());
  });

  afterEach(() => {
    destroy?.();
    destroy = undefined;
    restoreBoxes();
    observers.clear();
    ipc?.dispose();
    ipc = undefined;
    vi.unstubAllGlobals();
  });

  it("comes back at the same scroll position and labels after hiding with zero sizes", async () => {
    const monday = new Date(START.getFullYear(), START.getMonth(), START.getDate() - ((START.getDay() + 6) % 7));
    const days = Array.from({ length: 7 }, (_, index) => new Date(monday.getFullYear(), monday.getMonth(), monday.getDate() + index));
    const event = allDayEvent(days[2]);
    const shell = $state({ panes: [pane("calendar")] });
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
          anchorDate: START, days, events: [event], positionedTimedEventsByDay: new Map(),
          positionedAllDayEvents: [{ event, row: 0, startCol: 2, spanCols: 1 }],
          theme: darkTheme, onEventClick: () => {}, onEventUpdate: () => {}, onEventCreate: () => {},
        },
      },
    });
    destroy = () => {
      unmount(component);
      target.remove();
    };
    const settle = async (): Promise<void> => {
      for (let round = 0; round < 5; round += 1) await new Promise((resolve) => setTimeout(resolve, 0));
      flushSync();
    };
    await settle();
    fireResize();
    await settle();

    const scroller = target.querySelector<HTMLElement>("[data-calendar-scroll-container]");
    if (!scroller) throw new Error("the week view has no scroll container");
    scroller.scrollTop = 500;
    scroller.dispatchEvent(new Event("scroll"));
    await settle();
    const headerText = (): string => target.querySelector("[data-calendar-scroll-container]")?.parentElement?.textContent ?? "";
    const shownHeader = headerText();

    shell.panes = [pane("projects")];
    flushSync();
    fireResize();
    await settle();
    expect(scroller.closest("[data-workspace-pane]")?.classList.contains("hidden")).toBe(true);

    shell.panes = [pane("calendar")];
    flushSync();
    fireResize();
    await settle();

    expect(target.querySelector("[data-calendar-scroll-container]")).toBe(scroller);
    expect(scroller.scrollTop).toBe(500);
    expect(headerText()).toBe(shownHeader);
  });
});
