// @vitest-environment jsdom

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { trackOutsideScroll } from "./outside-scroll";

describe("trackOutsideScroll", () => {
  const onUserScroll = vi.fn();
  const onLayoutScroll = vi.fn();
  let page: HTMLElement;
  let menu: HTMLElement;
  let stop: () => void;

  beforeEach(() => {
    page = document.body.appendChild(document.createElement("div"));
    menu = document.body.appendChild(document.createElement("div"));
    stop = trackOutsideScroll({ isInside: (node) => menu.contains(node), onUserScroll, onLayoutScroll });
  });

  afterEach(() => {
    stop();
    document.body.replaceChildren();
    vi.clearAllMocks();
  });

  it.each(["wheel", "touchmove"])("reports a scroll after a %s outside as the person's", (gesture) => {
    page.dispatchEvent(new Event(gesture, { bubbles: true }));
    page.dispatchEvent(new Event("scroll"));
    expect(onUserScroll).toHaveBeenCalledOnce();
    expect(onLayoutScroll).not.toHaveBeenCalled();
  });

  it("reports a scroll with no gesture outside as the layout's, even after one inside", () => {
    menu.dispatchEvent(new Event("touchmove", { bubbles: true }));
    page.dispatchEvent(new Event("scroll"));
    expect(onLayoutScroll).toHaveBeenCalledOnce();
    expect(onUserScroll).not.toHaveBeenCalled();
  });

  it("ignores the surface's own scrolling, and everything once stopped", () => {
    menu.dispatchEvent(new Event("scroll"));
    stop();
    page.dispatchEvent(new Event("scroll"));
    expect(onLayoutScroll).not.toHaveBeenCalled();
    expect(onUserScroll).not.toHaveBeenCalled();
  });
});
