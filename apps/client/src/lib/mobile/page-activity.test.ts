// @vitest-environment jsdom

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { watchPageActivity } from "./page-activity";

const REST_MS = 300;

describe("watchPageActivity", () => {
  let page: HTMLDivElement;
  let scroller: HTMLDivElement;
  let stop: () => void;
  const onSettle = vi.fn();

  beforeEach(() => {
    vi.useFakeTimers();
    onSettle.mockClear();
    page = document.createElement("div");
    scroller = document.createElement("div");
    page.append(scroller);
    stop = watchPageActivity(page, REST_MS, onSettle);
  });

  afterEach(() => {
    stop();
    vi.useRealTimers();
  });

  it("settles once after a touch and the scrolling it leaves behind", () => {
    scroller.dispatchEvent(new Event("touchend", { bubbles: true }));
    for (let step = 0; step < 5; step += 1) {
      vi.advanceTimersByTime(REST_MS - 50);
      scroller.dispatchEvent(new Event("scroll"));
    }
    expect(onSettle).not.toHaveBeenCalled();

    vi.advanceTimersByTime(REST_MS);
    expect(onSettle).toHaveBeenCalledOnce();
  });

  it("settles after typing", () => {
    scroller.dispatchEvent(new Event("input", { bubbles: true }));
    vi.advanceTimersByTime(REST_MS);
    expect(onSettle).toHaveBeenCalledOnce();
  });

  it("ignores scrolling nobody started", () => {
    scroller.dispatchEvent(new Event("scroll"));
    vi.advanceTimersByTime(REST_MS * 2);
    expect(onSettle).not.toHaveBeenCalled();
  });

  it("drops a pending settle once it stops", () => {
    scroller.dispatchEvent(new Event("touchend", { bubbles: true }));
    stop();
    vi.advanceTimersByTime(REST_MS * 2);
    expect(onSettle).not.toHaveBeenCalled();
  });
});
