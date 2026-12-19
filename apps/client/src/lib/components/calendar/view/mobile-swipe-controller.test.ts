import { describe, expect, it, vi } from "vitest";
import { CalendarMobileSwipeController, type CalendarMobileSwipeControllerOptions } from "./mobile-swipe-controller";

type Listener = (event: unknown) => void;

function setup(overrides: Partial<CalendarMobileSwipeControllerOptions> = {}) {
  const listeners = new Map<string, Listener>();
  const target = {
    addEventListener: vi.fn((type: string, listener: Listener) => listeners.set(type, listener)),
    removeEventListener: vi.fn((type: string, listener: Listener) => {
      if (listeners.get(type) === listener) listeners.delete(type);
    }),
  };
  let time = 0;
  const callbacks = {
    onSwipeStart: vi.fn(),
    onSwipeMove: vi.fn(),
    onSwipeRelease: vi.fn(),
    onSwipeAbort: vi.fn(),
  };
  const controller = new CalendarMobileSwipeController({
    canStart: () => true,
    ...callbacks,
    target: target as unknown as CalendarMobileSwipeControllerOptions["target"],
    now: () => time,
    ...overrides,
  });
  return {
    controller,
    listeners,
    ...callbacks,
    advance(ms: number) {
      time += ms;
    },
  };
}

function pointer(clientX: number, clientY = 0, overrides: Partial<PointerEvent> = {}) {
  return {
    type: "pointermove",
    pointerId: 1,
    pointerType: "touch",
    isPrimary: true,
    button: 0,
    clientX,
    clientY,
    preventDefault: vi.fn(),
    ...overrides,
  };
}

function click() {
  return { preventDefault: vi.fn(), stopImmediatePropagation: vi.fn() };
}

describe("CalendarMobileSwipeController", () => {
  it("tracks only primary touch pointers the view allows", () => {
    const blocked = setup({ canStart: () => false });
    blocked.controller.handleStart(pointer(100));
    expect(blocked.listeners.size).toBe(0);

    const mouse = setup();
    mouse.controller.handleStart(pointer(100, 0, { pointerType: "mouse" }));
    mouse.controller.handleStart(pointer(100, 0, { isPrimary: false }));
    expect(mouse.listeners.size).toBe(0);

    const touch = setup();
    touch.controller.handleStart(pointer(100));
    expect([...touch.listeners.keys()].sort()).toEqual(["pointercancel", "pointermove", "pointerup"]);
  });

  it("gives up on a vertical drag without moving the view or swallowing the click", () => {
    const { controller, listeners, onSwipeStart, onSwipeRelease } = setup();
    controller.handleStart(pointer(100, 100));
    const move = pointer(102, 160);
    controller.handleMove(move);
    expect(move.preventDefault).not.toHaveBeenCalled();
    expect(listeners.size).toBe(0);
    controller.handleEnd(pointer(102, 160));
    expect(onSwipeStart).not.toHaveBeenCalled();
    expect(onSwipeRelease).not.toHaveBeenCalled();
    const event = click();
    controller.handleClick(event);
    expect(event.preventDefault).not.toHaveBeenCalled();
  });

  it("follows the finger once the touch reads as horizontal", () => {
    const { controller, onSwipeStart, onSwipeMove, advance } = setup();
    controller.handleStart(pointer(300));
    advance(16);
    controller.handleMove(pointer(296));
    expect(onSwipeStart).not.toHaveBeenCalled();
    advance(16);
    const move = pointer(280);
    controller.handleMove(move);
    expect(onSwipeStart).toHaveBeenCalledOnce();
    expect(onSwipeMove).toHaveBeenLastCalledWith(-20);
    expect(move.preventDefault).toHaveBeenCalled();
    advance(16);
    controller.handleMove(pointer(150));
    expect(onSwipeMove).toHaveBeenLastCalledWith(-150);
  });

  it("reports the travel and recent speed on release and swallows the click that ends it", () => {
    const { controller, listeners, onSwipeRelease, advance } = setup();
    controller.handleStart(pointer(300));
    for (const x of [280, 240, 200, 160]) {
      advance(20);
      controller.handleMove(pointer(x));
    }
    controller.handleEnd(pointer(160));
    expect(listeners.size).toBe(0);
    const release = onSwipeRelease.mock.calls[0][0];
    expect(release.deltaX).toBe(-140);
    expect(release.velocityX).toBeCloseTo(-140 / 80);
    const first = click();
    controller.handleClick(first);
    expect(first.preventDefault).toHaveBeenCalled();
    expect(first.stopImmediatePropagation).toHaveBeenCalled();
    const second = click();
    controller.handleClick(second);
    expect(second.preventDefault).not.toHaveBeenCalled();
  });

  it("reads no speed from a finger that rested before lifting", () => {
    const { controller, onSwipeRelease, advance } = setup();
    controller.handleStart(pointer(300));
    advance(20);
    controller.handleMove(pointer(200));
    advance(400);
    controller.handleEnd(pointer(200));
    expect(onSwipeRelease).toHaveBeenCalledWith({ deltaX: -100, velocityX: 0 });
  });

  it("returns a horizontal swipe the browser takes over instead of turning the page", () => {
    const { controller, onSwipeAbort, onSwipeRelease, advance } = setup();
    controller.handleStart(pointer(100));
    advance(20);
    controller.handleMove(pointer(140));
    controller.handleEnd(pointer(140, 0, { type: "pointercancel" }));
    expect(onSwipeRelease).not.toHaveBeenCalled();
    expect(onSwipeAbort).toHaveBeenCalledOnce();
  });

  it("holds back native scrolling for a swipe and for slanted movement before the axis is decided", () => {
    const { controller } = setup();
    const touchMove = () => ({ cancelable: true, preventDefault: vi.fn() });
    controller.handleStart(pointer(100, 100));
    controller.handleMove(pointer(106, 104));
    const undecided = touchMove();
    controller.handleTouchMove(undecided);
    expect(undecided.preventDefault).toHaveBeenCalledOnce();
    controller.handleMove(pointer(130, 115));
    const swiping = touchMove();
    controller.handleTouchMove(swiping);
    expect(swiping.preventDefault).toHaveBeenCalledOnce();
  });

  it("lets a vertical touch scroll natively", () => {
    const { controller } = setup();
    const touchMove = () => ({ cancelable: true, preventDefault: vi.fn() });
    controller.handleStart(pointer(100, 100));
    controller.handleMove(pointer(104, 106));
    const leaningVertical = touchMove();
    controller.handleTouchMove(leaningVertical);
    controller.handleMove(pointer(110, 140));
    const scrolling = touchMove();
    controller.handleTouchMove(scrolling);
    expect(leaningVertical.preventDefault).not.toHaveBeenCalled();
    expect(scrolling.preventDefault).not.toHaveBeenCalled();
  });

  it("reports a press and waits to claim a horizontal touch until the view can take a swipe", () => {
    let ready = false;
    const onPress = vi.fn();
    const { controller, onSwipeStart, onSwipeMove } = setup({ canClaim: () => ready, onPress });
    controller.handleStart(pointer(100));
    expect(onPress).toHaveBeenCalledOnce();
    controller.handleMove(pointer(130));
    expect(onSwipeStart).not.toHaveBeenCalled();
    const held = { cancelable: true, preventDefault: vi.fn() };
    controller.handleTouchMove(held);
    expect(held.preventDefault).toHaveBeenCalledOnce();
    ready = true;
    controller.handleMove(pointer(150));
    expect(onSwipeStart).toHaveBeenCalledOnce();
    expect(onSwipeMove).toHaveBeenCalledWith(50);
  });

  it("ignores another pointer while one is tracked", () => {
    const { controller, onSwipeMove, onSwipeRelease, advance } = setup();
    controller.handleStart(pointer(300));
    advance(40);
    controller.handleMove(pointer(100, 0, { pointerId: 2 }));
    controller.handleEnd(pointer(100, 0, { pointerId: 2 }));
    expect(onSwipeMove).not.toHaveBeenCalled();
    expect(onSwipeRelease).not.toHaveBeenCalled();
  });

  it("drops a touch that never picked an axis without aborting a swipe", () => {
    const { controller, listeners, onSwipeAbort, onSwipeRelease } = setup();
    controller.handleStart(pointer(100));
    controller.handleEnd(pointer(100));
    expect(listeners.size).toBe(0);
    expect(onSwipeRelease).not.toHaveBeenCalled();
    controller.handleStart(pointer(100));
    controller.reset();
    expect(onSwipeAbort).not.toHaveBeenCalled();
  });

  it("aborts a horizontal swipe on reset", () => {
    const { controller, listeners, onSwipeAbort, onSwipeRelease, advance } = setup();
    controller.handleStart(pointer(300));
    advance(20);
    controller.handleMove(pointer(200));
    controller.reset();
    expect(onSwipeAbort).toHaveBeenCalledOnce();
    expect(listeners.size).toBe(0);
    controller.handleEnd(pointer(200));
    expect(onSwipeRelease).not.toHaveBeenCalled();
  });

  it("swallows one click on request", () => {
    const { controller } = setup();
    controller.suppressNextClick();
    const event = click();
    controller.handleClick(event);
    expect(event.stopImmediatePropagation).toHaveBeenCalled();
  });
});
