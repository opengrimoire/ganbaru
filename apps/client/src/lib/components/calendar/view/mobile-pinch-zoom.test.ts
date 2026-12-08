// @vitest-environment jsdom

import { describe, expect, it, vi } from "vitest";
import { CALENDAR_ZOOM_HOUR_HEIGHTS } from "$lib/calendar/pinch-zoom";
import { CalendarPinchZoomController, type CalendarPinchZoomOptions } from "./mobile-pinch-zoom";

function scrollView(): HTMLElement {
  const view = document.createElement("div");
  Object.defineProperty(view, "clientHeight", { value: 600 });
  view.getBoundingClientRect = () => new DOMRect(0, 100, 400, 600);
  view.scrollTop = 0;
  document.body.append(view);
  return view;
}

function touches(...points: [number, number][]) {
  return points.map(([identifier, clientY]) => ({ identifier, clientY }));
}

function touchEvent(points: [number, number][]) {
  return { cancelable: true, preventDefault: vi.fn(), touches: touches(...points) };
}

function setup(overrides: Partial<CalendarPinchZoomOptions> = {}) {
  let time = 0;
  const view = scrollView();
  const frames: (() => void)[] = [];
  const zoom = {
    scrollContainer: view as HTMLElement | null,
    pinchStart: vi.fn((): number | null => 50),
    pinchMove: vi.fn(),
    pinchEnd: vi.fn(),
  };
  const onPinchStart = vi.fn();
  const controller = new CalendarPinchZoomController({
    canStart: () => true,
    onPinchStart,
    zoom,
    now: () => time,
    requestFrame: (callback) => frames.push(callback),
    cancelFrame: vi.fn(),
    ...overrides,
  });
  return {
    controller,
    view,
    zoom,
    onPinchStart,
    advance: (ms: number) => { time += ms; },
    flushFrames: () => frames.splice(0).forEach((frame) => frame()),
  };
}

describe("CalendarPinchZoomController", () => {
  it("starts on the second finger, holds scrolling, and lets other gestures go", () => {
    const { controller, view, onPinchStart } = setup();
    controller.handleTouchStart(touchEvent([[1, 300]]));
    expect(controller.pinching).toBe(false);
    const start = touchEvent([[1, 300], [2, 400]]);
    controller.handleTouchStart(start);
    expect(controller.pinching).toBe(true);
    expect(view.style.overflowY).toBe("hidden");
    expect(onPinchStart).toHaveBeenCalledOnce();
    expect(start.preventDefault).toHaveBeenCalled();
  });

  it("does not start when another gesture owns the touch", () => {
    const { controller, zoom } = setup({ canStart: () => false });
    controller.handleTouchStart(touchEvent([[1, 300], [2, 400]]));
    expect(controller.pinching).toBe(false);
    expect(zoom.pinchStart).not.toHaveBeenCalled();
  });

  it("grows the hours with the finger distance and keeps the time between the fingers", () => {
    const { controller, zoom, flushFrames } = setup();
    // Midpoint 250px below the view top at scrollTop 0 and 50px hours: 05:00.
    controller.handleTouchStart(touchEvent([[1, 300], [2, 400]]));
    controller.handleTouchMove(touchEvent([[1, 250], [2, 450]]));
    controller.handleTouchMove(touchEvent([[1, 200], [2, 500]]));
    flushFrames();
    expect(zoom.pinchMove).toHaveBeenCalledOnce();
    const [height, minute, anchor] = zoom.pinchMove.mock.calls[0];
    expect(height).toBe(150);
    expect(minute).toBe(300);
    expect(anchor.pointY).toBe(250);
  });

  it("settles on the nearest level when a finger lifts and blocks the tap it would make", () => {
    const { controller, zoom, advance, flushFrames, view } = setup();
    controller.handleTouchStart(touchEvent([[1, 300], [2, 400]]));
    advance(16);
    controller.handleTouchMove(touchEvent([[1, 290], [2, 410]]));
    flushFrames();
    advance(500);
    const lift = touchEvent([[2, 410]]);
    controller.handleTouchEnd(lift);
    expect(lift.preventDefault).toHaveBeenCalled();
    expect(controller.pinching).toBe(false);
    const [index] = zoom.pinchEnd.mock.calls[0];
    expect(CALENDAR_ZOOM_HOUR_HEIGHTS[index]).toBe(62.5);
    // The remaining finger cannot scroll until it lifts too.
    expect(view.style.overflowY).toBe("hidden");
    const move = touchEvent([[2, 380]]);
    controller.handleTouchMove(move);
    expect(move.preventDefault).toHaveBeenCalled();
    const last = touchEvent([]);
    controller.handleTouchEnd(last);
    expect(last.preventDefault).toHaveBeenCalled();
    expect(view.style.overflowY).toBe("");
  });

  it("carries a quick pinch on to the next level", () => {
    const { controller, zoom, advance } = setup();
    controller.handleTouchStart(touchEvent([[1, 300], [2, 400]]));
    advance(16);
    controller.handleTouchMove(touchEvent([[1, 297], [2, 403]]));
    advance(16);
    controller.handleTouchMove(touchEvent([[1, 294], [2, 406]]));
    controller.handleTouchEnd(touchEvent([]));
    const [index] = zoom.pinchEnd.mock.calls[0];
    expect(CALENDAR_ZOOM_HOUR_HEIGHTS[index]).toBe(62.5);
  });

  it("restores scrolling when reset mid-pinch", () => {
    const { controller, zoom, view } = setup();
    controller.handleTouchStart(touchEvent([[1, 300], [2, 400]]));
    controller.reset();
    expect(zoom.pinchEnd).toHaveBeenCalledOnce();
    expect(view.style.overflowY).toBe("");
  });

  it("leaves single-finger touches alone", () => {
    const { controller } = setup();
    const move = touchEvent([[1, 300]]);
    controller.handleTouchMove(move);
    controller.handleTouchEnd(touchEvent([]));
    expect(move.preventDefault).not.toHaveBeenCalled();
  });
});
