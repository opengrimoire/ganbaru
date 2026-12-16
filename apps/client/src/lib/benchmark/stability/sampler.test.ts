// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { probeSurface } from "./sampler";

/** A frame source that, like a hidden main window, draws its first frame only once the shell is mounted. */
function drawFramesOnlyAfter(isReady: () => boolean): void {
  let waiting: FrameRequestCallback[] = [];
  const drawWhenReady = (): void => {
    if (!isReady()) {
      setTimeout(drawWhenReady, 0);
      return;
    }
    const callbacks = waiting;
    waiting = [];
    for (const callback of callbacks) callback(0);
  };
  vi.stubGlobal("requestAnimationFrame", (callback: FrameRequestCallback) => {
    waiting.push(callback);
    if (waiting.length === 1) setTimeout(drawWhenReady, 0);
    return waiting.length;
  });
  vi.stubGlobal(
    "ResizeObserver",
    class {
      readonly #callback: () => void;
      constructor(callback: () => void) {
        this.#callback = callback;
      }
      observe(): void {
        queueMicrotask(this.#callback);
      }
      disconnect(): void {}
    },
  );
}

function mountShell(): void {
  const shell = document.createElement("div");
  shell.className = "app-shell";
  shell.append(document.createElement("main"), document.createElement("nav"));
  document.body.append(shell);
}

describe("probeSurface", () => {
  beforeEach(() => {
    Object.defineProperty(document, "getAnimations", { configurable: true, value: () => [] });
    vi.spyOn(Element.prototype, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 100, 50));
  });

  afterEach(() => {
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
    document.body.replaceChildren();
  });

  it("measures a launch whose first frame already shows the shell when the boxes before are read at once", async () => {
    drawFramesOnlyAfter(() => document.querySelector(".app-shell") !== null);
    const measurement = probeSurface(".app-shell", () => {}, { readBeforeNow: true });
    setTimeout(mountShell, 0);
    await expect(measurement).resolves.toMatchObject({
      framesToShow: 0,
      elementsInFirstFrame: 3,
      appeared: 0,
      settled: true,
    });
  });

  it("finds nothing new in that launch when the boxes before are read in the next frame", async () => {
    drawFramesOnlyAfter(() => document.querySelector(".app-shell") !== null);
    const measurement = probeSurface(".app-shell", () => {});
    setTimeout(mountShell, 0);
    await expect(measurement).rejects.toThrow("nothing new was drawn in .app-shell");
  });
});
