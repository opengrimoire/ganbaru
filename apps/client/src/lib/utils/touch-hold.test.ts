import { afterEach, describe, expect, it, vi } from "vitest";
import {
  TOUCH_LONG_PRESS_MS,
  TouchHoldArbiter,
  touchHoldScrollGuard,
  touchMovedBeyondSlop,
  touchSwipeDirection,
} from "./touch-hold";

function pointerEvent(
  type: string,
  pointerId: number,
  clientX: number,
  clientY: number,
): PointerEvent {
  const event = new Event(type);
  Object.defineProperties(event, {
    pointerId: { value: pointerId },
    clientX: { value: clientX },
    clientY: { value: clientY },
  });
  return event as PointerEvent;
}

function installWindowEventTarget(): EventTarget {
  const eventTarget = new EventTarget();
  vi.stubGlobal("window", {
    addEventListener: eventTarget.addEventListener.bind(eventTarget),
    removeEventListener: eventTarget.removeEventListener.bind(eventTarget),
    setTimeout: globalThis.setTimeout.bind(globalThis),
    clearTimeout: globalThis.clearTimeout.bind(globalThis),
  });
  return eventTarget;
}

describe("touch hold arbitration", () => {
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("keeps small pointer drift below touch slop", () => {
    expect(touchMovedBeyondSlop(6, 6)).toBe(false);
    expect(touchMovedBeyondSlop(11, 0)).toBe(true);
  });

  it("reads a swipe along its dominant axis", () => {
    expect(touchSwipeDirection(-60, 10)).toBe("left");
    expect(touchSwipeDirection(60, -10)).toBe("right");
    expect(touchSwipeDirection(5, -50)).toBe("up");
    expect(touchSwipeDirection(-5, 50)).toBe("down");
  });

  it("ignores short and diagonal strokes", () => {
    expect(touchSwipeDirection(-30, 0)).toBeNull();
    expect(touchSwipeDirection(50, 45)).toBeNull();
  });

  it("activates a stationary hold and owns later touch movement", () => {
    vi.useFakeTimers();
    const eventTarget = installWindowEventTarget();
    const activate = vi.fn();
    const onTap = vi.fn();
    const arbiter = new TouchHoldArbiter();

    arbiter.begin(pointerEvent("pointerdown", 3, 20, 30), activate, { onTap });
    vi.advanceTimersByTime(TOUCH_LONG_PRESS_MS - 1);
    expect(activate).not.toHaveBeenCalled();
    vi.advanceTimersByTime(1);
    expect(activate).toHaveBeenCalledOnce();
    expect(arbiter.editingActive).toBe(true);

    const touchMove = new Event("touchmove", { cancelable: true });
    eventTarget.dispatchEvent(touchMove);
    expect(touchMove.defaultPrevented).toBe(true);
    eventTarget.dispatchEvent(pointerEvent("pointerup", 3, 20, 30));
    expect(onTap).not.toHaveBeenCalled();
    arbiter.finish();
  });

  it("recognizes a stationary release before the hold as a tap", () => {
    vi.useFakeTimers();
    const eventTarget = installWindowEventTarget();
    const activate = vi.fn();
    const onTap = vi.fn();
    const arbiter = new TouchHoldArbiter();

    arbiter.begin(pointerEvent("pointerdown", 5, 20, 30), activate, { onTap });
    eventTarget.dispatchEvent(pointerEvent("pointerup", 5, 22, 34));
    vi.advanceTimersByTime(TOUCH_LONG_PRESS_MS);

    expect(onTap).toHaveBeenCalledOnce();
    expect(activate).not.toHaveBeenCalled();
    expect(arbiter.editingActive).toBe(false);
  });

  it("keeps the long-press context menu closed until the touch ends", () => {
    vi.useFakeTimers();
    const eventTarget = installWindowEventTarget();
    const arbiter = new TouchHoldArbiter();

    arbiter.begin(pointerEvent("pointerdown", 6, 20, 30), vi.fn());
    const pendingMenu = new Event("contextmenu", { cancelable: true });
    eventTarget.dispatchEvent(pendingMenu);
    expect(pendingMenu.defaultPrevented).toBe(true);

    vi.advanceTimersByTime(TOUCH_LONG_PRESS_MS);
    const activeMenu = new Event("contextmenu", { cancelable: true });
    eventTarget.dispatchEvent(activeMenu);
    expect(activeMenu.defaultPrevented).toBe(true);

    arbiter.finish();
    const laterMenu = new Event("contextmenu", { cancelable: true });
    eventTarget.dispatchEvent(laterMenu);
    expect(laterMenu.defaultPrevented).toBe(false);
  });

  it("cancels a pending hold once movement crosses touch slop", () => {
    vi.useFakeTimers();
    const eventTarget = installWindowEventTarget();
    const activate = vi.fn();
    const onTap = vi.fn();
    const arbiter = new TouchHoldArbiter();

    arbiter.begin(pointerEvent("pointerdown", 4, 20, 30), activate, { onTap });
    eventTarget.dispatchEvent(pointerEvent("pointermove", 4, 31, 30));
    eventTarget.dispatchEvent(pointerEvent("pointerup", 4, 31, 30));
    vi.advanceTimersByTime(TOUCH_LONG_PRESS_MS);

    expect(activate).not.toHaveBeenCalled();
    expect(onTap).not.toHaveBeenCalled();
    expect(arbiter.editingActive).toBe(false);
  });

  it("lets a guarded surface stop scrolling only while a hold is active", () => {
    vi.useFakeTimers();
    installWindowEventTarget();
    const surface = new EventTarget() as HTMLElement;
    const detach = touchHoldScrollGuard(surface);
    const arbiter = new TouchHoldArbiter();

    const idleMove = new Event("touchmove", { cancelable: true });
    surface.dispatchEvent(idleMove);
    expect(idleMove.defaultPrevented).toBe(false);

    arbiter.begin(pointerEvent("pointerdown", 7, 20, 30), vi.fn());
    const pendingMove = new Event("touchmove", { cancelable: true });
    surface.dispatchEvent(pendingMove);
    expect(pendingMove.defaultPrevented).toBe(false);

    vi.advanceTimersByTime(TOUCH_LONG_PRESS_MS);
    const activeMove = new Event("touchmove", { cancelable: true });
    surface.dispatchEvent(activeMove);
    expect(activeMove.defaultPrevented).toBe(true);

    arbiter.finish();
    arbiter.finish();
    const laterMove = new Event("touchmove", { cancelable: true });
    surface.dispatchEvent(laterMove);
    expect(laterMove.defaultPrevented).toBe(false);
    if (typeof detach === "function") detach();
  });

  it("stops scrolling from a touch whose pressed element the hold removed from the page", () => {
    vi.useFakeTimers();
    installWindowEventTarget();
    // Touch events keep targeting the pressed element after it leaves the page, so they never reach `window`.
    const pressed = new EventTarget();
    const down = pointerEvent("pointerdown", 7, 20, 30);
    pressed.dispatchEvent(down);
    const arbiter = new TouchHoldArbiter();
    arbiter.begin(down, vi.fn());

    const pendingMove = new Event("touchmove", { cancelable: true });
    pressed.dispatchEvent(pendingMove);
    expect(pendingMove.defaultPrevented).toBe(false);

    vi.advanceTimersByTime(TOUCH_LONG_PRESS_MS);
    const activeMove = new Event("touchmove", { cancelable: true });
    pressed.dispatchEvent(activeMove);
    expect(activeMove.defaultPrevented).toBe(true);

    arbiter.finish();
    const laterMove = new Event("touchmove", { cancelable: true });
    pressed.dispatchEvent(laterMove);
    expect(laterMove.defaultPrevented).toBe(false);
  });
});
