import { afterEach, describe, expect, it, vi } from "vitest";
import { CalendarSwipePager } from "./mobile-swipe-pager.svelte";

const WIDTH = 400;

function setup() {
  vi.useFakeTimers();
  let resolveNavigation: (() => void) | null = null;
  const navigate = vi.fn(() => new Promise<void>((resolve) => {
    resolveNavigation = resolve;
  }));
  const afterRender = vi.fn(() => Promise.resolve());
  const pager = new CalendarSwipePager({
    getViewportWidth: () => WIDTH,
    navigate,
    afterRender,
    reducedMotion: () => false,
  });
  const track = { style: { transform: "", transition: "" } } as unknown as HTMLElement;
  const detach = pager.attachTrack(track);
  return {
    pager,
    track,
    navigate,
    afterRender,
    detach,
    finishNavigation: () => resolveNavigation?.(),
  };
}

describe("CalendarSwipePager", () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it("moves the view with the finger without passing a whole period", () => {
    const { pager, track } = setup();
    pager.start();
    expect(pager.peeking).toBe(true);
    pager.move(-120);
    expect(track.style.transform).toBe("translate3d(-120px, 0, 0)");
    expect(track.style.transition).toBe("");
    pager.move(-900);
    expect(track.style.transform).toBe(`translate3d(${-WIDTH}px, 0, 0)`);
  });

  it("returns to the current period when the release does not carry the neighbor far enough", async () => {
    const { pager, track, navigate } = setup();
    pager.start();
    pager.move(-150);
    pager.release({ deltaX: -150, velocityX: 0 });
    expect(pager.phase.kind).toBe("settling");
    expect(track.style.transform).toBe("translate3d(0px, 0, 0)");
    expect(track.style.transition).toContain("transform");
    await vi.runAllTimersAsync();
    expect(navigate).not.toHaveBeenCalled();
    expect(pager.idle).toBe(true);
    expect(track.style.transform).toBe("");
  });

  it("glides to the neighbor, navigates, and resets the view once the new period renders", async () => {
    const { pager, track, navigate, afterRender, finishNavigation } = setup();
    pager.start();
    pager.move(-260);
    pager.release({ deltaX: -260, velocityX: -0.1 });
    expect(track.style.transform).toBe(`translate3d(${-WIDTH}px, 0, 0)`);
    await vi.runAllTimersAsync();
    expect(navigate).toHaveBeenCalledWith("forward");
    expect(pager.phase.kind).toBe("committing");
    expect(track.style.transform).toBe(`translate3d(${-WIDTH}px, 0, 0)`);
    finishNavigation();
    await vi.runAllTimersAsync();
    expect(afterRender).toHaveBeenCalledOnce();
    expect(pager.idle).toBe(true);
    expect(track.style.transform).toBe("");
    expect(track.style.transition).toBe("");
  });

  it("turns the page on a short fling", async () => {
    const { pager, navigate } = setup();
    pager.start();
    pager.move(80);
    pager.release({ deltaX: 80, velocityX: 1 });
    await vi.runAllTimersAsync();
    expect(navigate).toHaveBeenCalledWith("back");
  });

  it("returns to the current period on abort and ignores moves after it", async () => {
    const { pager, track, navigate } = setup();
    pager.start();
    pager.move(-300);
    pager.abort();
    pager.move(-50);
    expect(track.style.transform).toBe("translate3d(0px, 0, 0)");
    await vi.runAllTimersAsync();
    expect(navigate).not.toHaveBeenCalled();
    expect(pager.idle).toBe(true);
  });

  it("drops a running settle on destroy without navigating", async () => {
    const { pager, track, navigate } = setup();
    pager.start();
    pager.move(-300);
    pager.release({ deltaX: -300, velocityX: 0 });
    pager.destroy();
    await vi.runAllTimersAsync();
    expect(navigate).not.toHaveBeenCalled();
    expect(pager.idle).toBe(true);
    expect(track.style.transform).toBe("");
  });
});
