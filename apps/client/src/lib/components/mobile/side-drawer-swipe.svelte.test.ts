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

  it("leaves a swipe over the search results page to the results", () => {
    const [notes] = mountDrawers([sidebar()]);
    const results = pageOf().appendChild(document.createElement("div"));
    results.dataset.mobileSearchPage = "";
    swipe(results.appendChild(document.createElement("div")), 20, 280);
    expect(notes.open).toBe(false);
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

  describe("over a wide view", () => {
    /** Adds a horizontal scroller to the page, such as the task table, resting at `left`. */
    function wideView(left: number): HTMLElement {
      const view = pageOf().appendChild(document.createElement("div"));
      view.style.overflowX = "auto";
      view.style.setProperty("touch-action", "auto");
      Object.defineProperty(view, "clientWidth", { value: 300 });
      Object.defineProperty(view, "scrollWidth", { value: 900 });
      view.scrollLeft = left;
      return view;
    }

    function scrollAt(view: HTMLElement, left: number, time: number): void {
      view.scrollLeft = left;
      const event = new Event("scroll");
      Object.defineProperty(event, "timeStamp", { value: time });
      view.dispatchEvent(event);
    }

    it("opens the sidebar from the far left and leaves the swipe to a scrolled view", () => {
      const [entry] = mountDrawers([sidebar()]);
      const view = wideView(120);
      swipe(view, 20, 280);
      expect(entry.open).toBe(false);
      view.scrollLeft = 0;
      swipe(view, 20, 280);
      expect(entry.open).toBe(true);
    });

    it.each([
      ["keeps the sidebar shut just after the view scrolled back to the far left", -100, false],
      ["opens the sidebar once the view has rested at the far left", -1000, true],
    ])("%s", (_name, reachedEdgeAt, open) => {
      const [entry] = mountDrawers([sidebar()]);
      const view = wideView(120);
      scrollAt(view, 60, reachedEdgeAt - 50);
      scrollAt(view, 0, reachedEdgeAt);
      swipe(view, 20, 280);
      expect(entry.open).toBe(open);
    });

    it("ignores vertical scrolling of a view at the far left", () => {
      const [entry] = mountDrawers([sidebar()]);
      const view = wideView(0);
      scrollAt(view, 0, -10);
      swipe(view, 20, 280);
      expect(entry.open).toBe(true);
    });
  });
});
