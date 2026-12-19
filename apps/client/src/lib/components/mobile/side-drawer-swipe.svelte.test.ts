// @vitest-environment jsdom

/**
 * Which drawer a swipe on the phone page reveals when a view keeps two at the same edge: the destination sidebar, which
 * swipes open, and the project sidebar, which only its button opens.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import SideDrawerSwipeHarness, { type HarnessDrawer } from "./SideDrawerSwipeHarness.test.svelte";

const PANEL_WIDTH = 300;
const STEP_MS = 16;

let mounted: ReturnType<typeof mount> | null = null;

/** Mounts the drawers in the given order, which is also the order they register in. */
function mountDrawers(drawers: HarnessDrawer[]): HarnessDrawer[] {
  const entries = $state(drawers);
  const target = document.body.appendChild(document.createElement("div"));
  mounted = mount(SideDrawerSwipeHarness, { target, props: { entries } });
  flushSync();
  return entries;
}

function sidebar(open = false): HarnessDrawer {
  return { label: "Notes", side: "start", swipeOpens: true, open };
}

function projectSidebar(open = false): HarnessDrawer {
  return { label: "Projects", side: "start", swipeOpens: false, open };
}

function pageOf(): HTMLElement {
  const page = document.querySelector<HTMLElement>("[data-mobile-drawer-page]");
  if (!page) throw new Error("The page is not mounted");
  return page;
}

function contentOf(label: string): HTMLElement {
  const content = document.querySelector<HTMLElement>(`[data-drawer="${label}"]`);
  if (!content) throw new Error(`The ${label} drawer is not mounted`);
  return content;
}

/** Drags one finger horizontally across `target` in small steps and lifts it. */
function swipe(target: HTMLElement, fromX: number, toX: number): void {
  const steps = 8;
  let time = 0;
  const send = (type: string, x: number | null): void => {
    const event = new Event(type, { bubbles: true, cancelable: true });
    Object.defineProperty(event, "touches", { value: x === null ? [] : [{ clientX: x, clientY: 200 }] });
    Object.defineProperty(event, "timeStamp", { value: time });
    time += STEP_MS;
    target.dispatchEvent(event);
  };
  send("touchstart", fromX);
  for (let step = 1; step <= steps; step += 1) send("touchmove", fromX + ((toX - fromX) * step) / steps);
  send("touchend", null);
  flushSync();
}

beforeEach(() => {
  vi.stubGlobal("matchMedia", (query: string) => ({ matches: query.includes("reduce"), media: query }));
  vi.spyOn(HTMLElement.prototype, "offsetWidth", "get").mockReturnValue(PANEL_WIDTH);
});

afterEach(() => {
  if (mounted) void unmount(mounted);
  mounted = null;
  document.body.replaceChildren();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe("side drawer swipes", () => {
  it("leaves a drawer that only its button opens shut under a swipe", () => {
    const [projects] = mountDrawers([projectSidebar()]);
    swipe(pageOf(), 20, 280);
    expect(projects.open).toBe(false);
  });

  it.each([
    ["before", () => [projectSidebar(), sidebar()]],
    ["after", () => [sidebar(), projectSidebar()]],
  ])("reveals the swipeable sidebar when the button drawer registers %s it", (_order, drawers) => {
    const entries = mountDrawers(drawers());
    swipe(pageOf(), 20, 280);
    expect(entries.filter((entry) => entry.open).map((entry) => entry.label)).toEqual(["Notes"]);
  });

  it("closes an open button drawer with a swipe back", () => {
    const [projects] = mountDrawers([projectSidebar(true)]);
    swipe(contentOf("Projects"), 280, 20);
    expect(projects.open).toBe(false);
  });

  it("closes an open button drawer with a tap on the pushed page", () => {
    const [projects] = mountDrawers([projectSidebar(true)]);
    document.querySelector<HTMLButtonElement>(".mobile-side-drawer-shade")?.click();
    flushSync();
    expect(projects.open).toBe(false);
  });

  it("closes the open sidebar when the button opens the project sidebar", () => {
    const [notes, projects] = mountDrawers([sidebar(true), projectSidebar()]);
    projects.open = true;
    flushSync();
    expect(notes.open).toBe(false);
    expect(projects.open).toBe(true);
  });
});
