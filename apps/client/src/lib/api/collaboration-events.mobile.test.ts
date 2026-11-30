// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { notifyCollaborationChanged, onCollaborationChanged } from "./collaboration-events.mobile";

function setVisibility(state: DocumentVisibilityState): void {
  Object.defineProperty(document, "visibilityState", { configurable: true, get: () => state });
}

describe("mobile collaboration change listener", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    setVisibility("visible");
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("shares one timer among subscribers and calls each while the app is visible", async () => {
    const first = vi.fn();
    const second = vi.fn();
    const stopFirst = await onCollaborationChanged(first);
    const stopSecond = await onCollaborationChanged(second);
    expect(vi.getTimerCount()).toBe(1);

    vi.advanceTimersByTime(15_000);
    expect(first).toHaveBeenCalledTimes(1);
    expect(second).toHaveBeenCalledTimes(1);

    stopFirst();
    stopSecond();
  });

  it("skips hidden ticks and calls subscribers again when the app becomes visible", async () => {
    const handler = vi.fn();
    const stop = await onCollaborationChanged(handler);

    setVisibility("hidden");
    vi.advanceTimersByTime(15_000);
    document.dispatchEvent(new Event("visibilitychange"));
    expect(handler).not.toHaveBeenCalled();

    setVisibility("visible");
    document.dispatchEvent(new Event("visibilitychange"));
    expect(handler).toHaveBeenCalledTimes(1);

    stop();
  });

  it("ends the timer with the last subscriber and ignores a repeated stop", async () => {
    const kept = vi.fn();
    const dropped = vi.fn();
    const stopKept = await onCollaborationChanged(kept);
    const stopDropped = await onCollaborationChanged(dropped);

    stopDropped();
    stopDropped();
    vi.advanceTimersByTime(15_000);
    expect(dropped).not.toHaveBeenCalled();
    expect(kept).toHaveBeenCalledTimes(1);
    expect(vi.getTimerCount()).toBe(1);

    stopKept();
    expect(vi.getTimerCount()).toBe(0);
    document.dispatchEvent(new Event("visibilitychange"));
    expect(kept).toHaveBeenCalledTimes(1);
  });

  it("calls every subscriber after a local change without waiting for the timer", async () => {
    const handler = vi.fn();
    const stop = await onCollaborationChanged(handler);

    notifyCollaborationChanged();
    expect(handler).not.toHaveBeenCalled();
    await Promise.resolve();
    expect(handler).toHaveBeenCalledTimes(1);

    stop();
    notifyCollaborationChanged();
    await Promise.resolve();
    expect(handler).toHaveBeenCalledTimes(1);
  });

  it("keeps a handler subscribed twice as two subscriptions", async () => {
    const handler = vi.fn();
    const stopOne = await onCollaborationChanged(handler);
    const stopTwo = await onCollaborationChanged(handler);

    stopOne();
    vi.advanceTimersByTime(15_000);
    expect(handler).toHaveBeenCalledTimes(1);

    stopTwo();
  });
});
