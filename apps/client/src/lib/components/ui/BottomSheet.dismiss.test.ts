// @vitest-environment jsdom

import { createRawSnippet, flushSync, mount, tick, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import BottomSheet from "./BottomSheet.svelte";

const SHEET_HEIGHT = 400;

function touchEvent(type: string, y: number, time: number): Event {
  const event = new Event(type, { bubbles: true, cancelable: true });
  const touches = type === "touchend" ? [] : [{ clientX: 100, clientY: y }];
  Object.defineProperty(event, "touches", { value: touches });
  Object.defineProperty(event, "timeStamp", { value: time });
  return event;
}

/** Drag a finger from `from` through `path`, one sample every `stepMs`, on `element`, then lift it. */
function swipe(element: Element, from: number, path: readonly number[], stepMs: number): void {
  let time = 1000;
  element.dispatchEvent(touchEvent("touchstart", from, time));
  for (const y of path) {
    time += stepMs;
    element.dispatchEvent(touchEvent("touchmove", y, time));
  }
  flushSync();
  element.dispatchEvent(touchEvent("touchend", path.at(-1) ?? from, time));
  flushSync();
}

describe("BottomSheet pull to close", () => {
  let target: HTMLElement | undefined;
  let component: ReturnType<typeof mount> | undefined;

  afterEach(async () => {
    if (component) await unmount(component);
    target?.remove();
    component = undefined;
    target = undefined;
  });

  async function openSheet(onClose: () => void, body = "<p>Rows</p>"): Promise<HTMLElement> {
    target = document.createElement("div");
    document.body.append(target);
    component = mount(BottomSheet, {
      target,
      props: { label: "Actions", onClose, children: createRawSnippet(() => ({ render: () => `<div>${body}</div>` })) },
    });
    await tick();
    const sheet = document.querySelector<HTMLElement>("[role='dialog'][aria-label='Actions']");
    if (!sheet) throw new Error("sheet did not open");
    Object.defineProperty(sheet, "offsetHeight", { value: SHEET_HEIGHT });
    return sheet;
  }

  it("follows a pull from its content and closes from where the finger let go", async () => {
    const onClose = vi.fn();
    const sheet = await openSheet(onClose);
    const row = sheet.querySelector("p");
    if (!row) throw new Error("missing row");

    swipe(row, 100, [120, 160, 220, 280, 340], 40);

    expect(onClose).toHaveBeenCalledOnce();
    expect(sheet.style.transform).toBe("translate3d(0, 220px, 0)");
  });

  it("lets touches through to the page while it slides away", async () => {
    // Svelte runs a zero-length animation before the exit itself, which never finishes here and so keeps the sheet drawn.
    const delays: Array<{ onfinish: (() => void) | null }> = [];
    const animate = (_keyframes: Keyframe[], options: KeyframeAnimationOptions) => {
      const animation = { cancel: () => undefined, currentTime: 0, onfinish: null, effect: null };
      if (options.duration === 0) delays.push(animation);
      return animation;
    };
    Object.defineProperty(Element.prototype, "animate", { configurable: true, value: animate });
    try {
      const sheet = await openSheet(vi.fn());
      const frame = sheet.closest<HTMLElement>(".bottom-sheet-frame");
      if (!component || !frame) throw new Error("missing sheet frame");
      expect(frame.style.pointerEvents).toBe("");

      delays.length = 0;
      void unmount(component, { outro: true });
      component = undefined;
      await tick();
      for (const delay of delays) delay.onfinish?.();

      expect(frame.isConnected).toBe(true);
      expect(frame.style.pointerEvents).toBe("none");
    } finally {
      document.querySelector(".bottom-sheet-frame")?.remove();
      Reflect.deleteProperty(Element.prototype, "animate");
    }
  });

  it("slides back up after a short slow pull", async () => {
    const onClose = vi.fn();
    const sheet = await openSheet(onClose);

    swipe(sheet, 100, [115, 130, 140, 150], 60);

    expect(onClose).not.toHaveBeenCalled();
    expect(sheet.style.transform).toBe("");
  });

  it("closes on a short fast flick", async () => {
    const onClose = vi.fn();
    const sheet = await openSheet(onClose);

    swipe(sheet, 100, [115, 150, 190], 16);

    expect(onClose).toHaveBeenCalledOnce();
  });

  it("leaves a pull to scrolled content, which scrolls back to its top first", async () => {
    const onClose = vi.fn();
    const sheet = await openSheet(onClose, `<div data-scroller style="overflow-y: auto"><p>Rows</p></div>`);
    const scroller = sheet.querySelector<HTMLElement>("[data-scroller]");
    const row = scroller?.querySelector("p");
    if (!scroller || !row) throw new Error("missing scroller");
    Object.defineProperty(scroller, "scrollHeight", { value: 800 });
    Object.defineProperty(scroller, "clientHeight", { value: 300 });
    scroller.scrollTop = 120;

    swipe(row, 100, [120, 200, 300], 40);

    expect(onClose).not.toHaveBeenCalled();
    expect(sheet.style.transform).toBe("");
  });
});
