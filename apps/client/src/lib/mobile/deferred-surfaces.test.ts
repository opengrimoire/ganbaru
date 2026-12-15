import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  DeferredSurfaceQueue,
  SCROLL_QUIET_MS,
  watchInteractionHolds,
  type IdleScheduler,
} from "./deferred-surfaces";

type Surface = "projects" | "settings" | "notes" | "chat";

/** An idle scheduler the test runs by hand, one idle period per call. */
function manualIdle(): IdleScheduler & { pending(): number; runOne(): void } {
  const queue: (() => void)[] = [];
  return {
    request(work) {
      queue.push(work);
      return () => {
        const index = queue.indexOf(work);
        if (index >= 0) queue.splice(index, 1);
      };
    },
    pending: () => queue.length,
    runOne() {
      const work = queue.shift();
      if (!work) throw new Error("no idle work is waiting");
      work();
    },
  };
}

/** Loads that finish after `delayMs` of fake time, recording when each one started. */
function timedLoads(delayMs: number) {
  const ready = new Set<Surface>();
  const started: Surface[] = [];
  const load = vi.fn((surface: Surface) => {
    started.push(surface);
    return new Promise<void>((resolve) => {
      setTimeout(() => {
        ready.add(surface);
        resolve();
      }, delayMs);
    });
  });
  return { ready, started, load, isReady: (surface: Surface) => ready.has(surface) };
}

describe("DeferredSurfaceQueue", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("prepares one surface per idle period, the restored one first, and reports when all are done", async () => {
    const idle = manualIdle();
    const loads = timedLoads(10);
    const drained = vi.fn();
    const queue = new DeferredSurfaceQueue<Surface>({ ...loads, idle, onDrained: drained });

    queue.start(["chat", "projects", "settings", "chat"]);
    expect(loads.started).toEqual([]);

    idle.runOne();
    expect(loads.started).toEqual(["chat"]);
    expect(idle.pending()).toBe(0);
    await vi.advanceTimersByTimeAsync(10);

    idle.runOne();
    await vi.advanceTimersByTimeAsync(10);
    idle.runOne();
    await vi.advanceTimersByTimeAsync(10);
    expect(loads.started).toEqual(["chat", "projects", "settings"]);
    expect(drained).not.toHaveBeenCalled();

    idle.runOne();
    expect(drained).toHaveBeenCalledOnce();
    expect(idle.pending()).toBe(0);
  });

  it("starts no import or load while a pointer is down or a scroll runs, and resumes after both end", async () => {
    const idle = manualIdle();
    const loads = timedLoads(10);
    const queue = new DeferredSurfaceQueue<Surface>({ ...loads, idle });
    const target = new EventTarget();
    const stop = watchInteractionHolds(target, queue);

    queue.start(["projects", "settings"]);
    target.dispatchEvent(new Event("pointerdown"));
    expect(idle.pending()).toBe(0);
    target.dispatchEvent(new Event("scroll"));
    target.dispatchEvent(new Event("pointercancel"));
    await vi.advanceTimersByTimeAsync(SCROLL_QUIET_MS - 1);
    target.dispatchEvent(new Event("scroll"));
    await vi.advanceTimersByTimeAsync(SCROLL_QUIET_MS - 1);
    expect(idle.pending()).toBe(0);
    expect(loads.load).not.toHaveBeenCalled();

    await vi.advanceTimersByTimeAsync(1);
    expect(queue.held).toBe(false);
    idle.runOne();
    expect(loads.started).toEqual(["projects"]);

    target.dispatchEvent(new Event("pointerdown"));
    await vi.advanceTimersByTimeAsync(10);
    expect(idle.pending()).toBe(0);
    expect(loads.started).toEqual(["projects"]);
    target.dispatchEvent(new Event("pointerup"));
    idle.runOne();
    expect(loads.started).toEqual(["projects", "settings"]);
    stop();
  });

  it("prepares a tapped surface at once while held and shares that load with the background order", async () => {
    const idle = manualIdle();
    const loads = timedLoads(10);
    const queue = new DeferredSurfaceQueue<Surface>({ ...loads, idle });
    queue.start(["projects", "notes"]);
    queue.hold("pointer");

    const tapped = queue.prepare("notes");
    expect(queue.prepare("notes")).toBe(tapped);
    expect(loads.started).toEqual(["notes"]);
    await vi.advanceTimersByTimeAsync(10);
    await tapped;
    expect(loads.isReady("notes")).toBe(true);

    queue.release("pointer");
    idle.runOne();
    await vi.advanceTimersByTimeAsync(10);
    idle.runOne();
    expect(loads.started).toEqual(["notes", "projects"]);
  });

  it.each([0, 300, 1_000])("a tap %i ms after start finds every place complete when its wait ends", async (tapAtMs) => {
    const idle = manualIdle();
    const loads = timedLoads(120);
    const queue = new DeferredSurfaceQueue<Surface>({ ...loads, idle });
    queue.start(["projects", "settings", "notes", "chat"]);
    const idleTicks = setInterval(() => {
      if (idle.pending() > 0) idle.runOne();
    }, 50);

    await vi.advanceTimersByTimeAsync(tapAtMs);
    for (const surface of ["projects", "settings", "notes", "chat"] as const) {
      const wait = queue.prepare(surface);
      await vi.advanceTimersByTimeAsync(120);
      await wait;
      expect(loads.isReady(surface)).toBe(true);
    }
    expect(new Set(loads.started).size).toBe(loads.started.length);
    clearInterval(idleTicks);
  });

  it("reports a failed load and lets a later request try again", async () => {
    const idle = manualIdle();
    let attempts = 0;
    const failed = vi.fn();
    const queue = new DeferredSurfaceQueue<Surface>({
      load: () => (++attempts === 1 ? Promise.reject(new Error("offline")) : Promise.resolve()),
      isReady: () => false,
      idle,
      onFailed: failed,
    });

    await queue.prepare("chat");
    expect(failed).toHaveBeenCalledWith("chat", expect.any(Error));
    await queue.prepare("chat");
    expect(attempts).toBe(2);
  });

  it("stops scheduling idle work once disposed", () => {
    const idle = manualIdle();
    const loads = timedLoads(10);
    const queue = new DeferredSurfaceQueue<Surface>({ ...loads, idle });
    queue.start(["projects"]);
    expect(idle.pending()).toBe(1);
    queue.dispose();
    expect(idle.pending()).toBe(0);
    queue.release("pointer");
    expect(idle.pending()).toBe(0);
  });
});
