import { afterEach, describe, expect, it, vi } from "vitest";
import { CalendarSwipePager } from "./mobile-swipe-pager.svelte";

const VIEW_WIDTH = 400;
const DAYS_WIDTH = 350;

function slideElement(offsetWidth = DAYS_WIDTH): HTMLElement {
  return { offsetWidth, style: { transform: "", transition: "", willChange: "" } } as unknown as HTMLElement;
}

function setup() {
  vi.useFakeTimers();
  let resolveNavigation: (() => void) | null = null;
  const navigate = vi.fn(() => new Promise<void>((resolve) => {
    resolveNavigation = resolve;
  }));
  const afterRender = vi.fn(() => Promise.resolve());
  const pager = new CalendarSwipePager({
    getViewportWidth: () => VIEW_WIDTH,
    navigate,
    afterRender,
    reducedMotion: () => false,
  });
  const live = slideElement();
  const detachLive = pager.slide("live")(live);
  return {
    pager,
    live,
    navigate,
    afterRender,
    detachLive,
    finishNavigation: () => resolveNavigation?.(),
  };
}

describe("CalendarSwipePager", () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it("moves the day area with the finger without passing a whole period", () => {
    const { pager, live } = setup();
    pager.start();
    expect(pager.peeking).toBe(true);
    pager.move(-120);
    expect(live.style.transform).toBe("translate3d(-120px, 0, 0)");
    expect(live.style.transition).toBe("");
    pager.move(-900);
    expect(live.style.transform).toBe(`translate3d(${-DAYS_WIDTH}px, 0, 0)`);
  });

  it("travels the width of the day area rather than the whole view", () => {
    const { pager, live } = setup();
    pager.start();
    pager.move(900);
    expect(live.style.transform).toBe(`translate3d(${DAYS_WIDTH}px, 0, 0)`);
  });

  it("brings the neighbor in beside the live days", () => {
    const { pager } = setup();
    const forward = slideElement();
    const back = slideElement();
    pager.start();
    pager.slide("forward")(forward);
    pager.slide("back")(back);
    pager.move(-100);
    expect(forward.style.transform).toBe(`translate3d(${DAYS_WIDTH - 100}px, 0, 0)`);
    expect(back.style.transform).toBe(`translate3d(${-DAYS_WIDTH - 100}px, 0, 0)`);
  });

  it("falls back to the view width when no live day area can be measured", () => {
    const { pager, live, detachLive } = setup();
    (detachLive as () => void)();
    const unmeasured = slideElement(0);
    pager.slide("live")(unmeasured);
    pager.start();
    pager.move(-900);
    expect(unmeasured.style.transform).toBe(`translate3d(${-VIEW_WIDTH}px, 0, 0)`);
    expect(live.style.transform).toBe("");
  });

  it("returns to the current period when the release does not carry the neighbor far enough", async () => {
    const { pager, live, navigate } = setup();
    pager.start();
    pager.move(-150);
    pager.release({ deltaX: -150, velocityX: 0 });
    expect(pager.phase.kind).toBe("settling");
    expect(live.style.transform).toBe("translate3d(0px, 0, 0)");
    expect(live.style.transition).toContain("transform");
    await vi.runAllTimersAsync();
    expect(navigate).not.toHaveBeenCalled();
    expect(pager.idle).toBe(true);
    expect(live.style.transform).toBe("");
    expect(live.style.willChange).toBe("");
  });

  it("glides to the neighbor, navigates, and resets the view once the new period renders", async () => {
    const { pager, live, navigate, afterRender, finishNavigation } = setup();
    pager.start();
    pager.move(-200);
    pager.release({ deltaX: -200, velocityX: -0.1 });
    expect(live.style.transform).toBe(`translate3d(${-DAYS_WIDTH}px, 0, 0)`);
    await vi.runAllTimersAsync();
    expect(navigate).toHaveBeenCalledWith("forward");
    expect(pager.phase.kind).toBe("committing");
    expect(live.style.transform).toBe(`translate3d(${-DAYS_WIDTH}px, 0, 0)`);
    finishNavigation();
    await vi.runAllTimersAsync();
    expect(afterRender).toHaveBeenCalledOnce();
    expect(pager.idle).toBe(true);
    expect(live.style.transform).toBe("");
    expect(live.style.transition).toBe("");
  });

  it("turns the page on a short fling", async () => {
    const { pager, navigate } = setup();
    pager.start();
    pager.move(60);
    pager.release({ deltaX: 60, velocityX: 1 });
    await vi.runAllTimersAsync();
    expect(navigate).toHaveBeenCalledWith("back");
  });

  it("returns to the current period on abort and ignores moves after it", async () => {
    const { pager, live, navigate } = setup();
    pager.start();
    pager.move(-300);
    pager.abort();
    pager.move(-50);
    expect(live.style.transform).toBe("translate3d(0px, 0, 0)");
    await vi.runAllTimersAsync();
    expect(navigate).not.toHaveBeenCalled();
    expect(pager.idle).toBe(true);
  });

  it("ends a glide toward the neighbor at once when a finger lands, and still turns the page", async () => {
    const { pager, live, navigate, finishNavigation } = setup();
    pager.start();
    pager.move(-200);
    pager.release({ deltaX: -200, velocityX: -0.1 });
    pager.hurry();
    expect(live.style.transition).toBe("");
    expect(live.style.transform).toBe(`translate3d(${-DAYS_WIDTH}px, 0, 0)`);
    expect(navigate).toHaveBeenCalledWith("forward");
    expect(pager.phase.kind).toBe("committing");
    finishNavigation();
    await vi.runAllTimersAsync();
    expect(navigate).toHaveBeenCalledOnce();
    expect(pager.idle).toBe(true);
  });

  it("ends a glide back to the current period at once when a finger lands", () => {
    const { pager, live, navigate } = setup();
    pager.start();
    pager.move(-80);
    pager.release({ deltaX: -80, velocityX: 0 });
    pager.hurry();
    expect(navigate).not.toHaveBeenCalled();
    expect(pager.idle).toBe(true);
    expect(live.style.transform).toBe("");
  });

  it("leaves a swipe alone when a finger lands while it is not gliding", () => {
    const { pager, live } = setup();
    pager.hurry();
    expect(pager.idle).toBe(true);
    pager.start();
    pager.move(-50);
    pager.hurry();
    expect(pager.phase).toEqual({ kind: "dragging", offset: -50 });
    expect(live.style.transform).toBe("translate3d(-50px, 0, 0)");
  });

  it("drops a running settle on destroy without navigating", async () => {
    const { pager, live, navigate } = setup();
    pager.start();
    pager.move(-300);
    pager.release({ deltaX: -300, velocityX: 0 });
    pager.destroy();
    await vi.runAllTimersAsync();
    expect(navigate).not.toHaveBeenCalled();
    expect(pager.idle).toBe(true);
    expect(live.style.transform).toBe("");
  });

  it("clears a slide's styles when it is detached", () => {
    const { pager, live, detachLive } = setup();
    pager.start();
    pager.move(-80);
    (detachLive as () => void)();
    expect(live.style.transform).toBe("");
    expect(live.style.willChange).toBe("");
  });
});
