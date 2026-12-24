// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const sync = vi.hoisted(() => ({
  listeners: new Set<() => void>(),
  unlisten: vi.fn(),
}));

vi.mock("$lib/api/sync", () => ({
  listenSyncCollaboration: vi.fn((onChange: () => void) => {
    sync.listeners.add(onChange);
    return Promise.resolve(() => {
      sync.listeners.delete(onChange);
      sync.unlisten();
    });
  }),
}));

import { listenSyncCollaboration } from "$lib/api/sync";
import { notifyCollaborationChanged, onCollaborationChanged } from "./collaboration-events.mobile";

function setVisibility(state: DocumentVisibilityState): void {
  Object.defineProperty(document, "visibilityState", { configurable: true, get: () => state });
}

function sendNotice(): void {
  for (const listener of [...sync.listeners]) listener();
}

async function settle(): Promise<void> {
  await Promise.resolve();
  await Promise.resolve();
}

describe("mobile collaboration change listener", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    setVisibility("visible");
    sync.listeners.clear();
    sync.unlisten.mockClear();
    vi.mocked(listenSyncCollaboration).mockClear();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("keeps no timer and calls nobody while nothing changes", async () => {
    const handler = vi.fn();
    const stop = await onCollaborationChanged(handler);
    expect(vi.getTimerCount()).toBe(0);

    vi.advanceTimersByTime(60 * 60 * 1000);
    expect(handler).not.toHaveBeenCalled();

    stop();
  });

  it("shares one sync notice subscription and calls each subscriber on a notice", async () => {
    const first = vi.fn();
    const second = vi.fn();
    const stopFirst = await onCollaborationChanged(first);
    const stopSecond = await onCollaborationChanged(second);
    expect(listenSyncCollaboration).toHaveBeenCalledTimes(1);

    sendNotice();
    expect(first).toHaveBeenCalledTimes(1);
    expect(second).toHaveBeenCalledTimes(1);

    stopFirst();
    stopSecond();
  });

  it("calls subscribers when the app becomes visible but not when it hides", async () => {
    const handler = vi.fn();
    const stop = await onCollaborationChanged(handler);

    setVisibility("hidden");
    document.dispatchEvent(new Event("visibilitychange"));
    expect(handler).not.toHaveBeenCalled();

    setVisibility("visible");
    document.dispatchEvent(new Event("visibilitychange"));
    expect(handler).toHaveBeenCalledTimes(1);

    stop();
  });

  it("ends the subscription with the last subscriber and ignores a repeated stop", async () => {
    const kept = vi.fn();
    const dropped = vi.fn();
    const stopKept = await onCollaborationChanged(kept);
    const stopDropped = await onCollaborationChanged(dropped);

    stopDropped();
    stopDropped();
    sendNotice();
    expect(dropped).not.toHaveBeenCalled();
    expect(kept).toHaveBeenCalledTimes(1);
    await settle();
    expect(sync.unlisten).not.toHaveBeenCalled();

    stopKept();
    await settle();
    expect(sync.unlisten).toHaveBeenCalledTimes(1);
    document.dispatchEvent(new Event("visibilitychange"));
    expect(kept).toHaveBeenCalledTimes(1);
  });

  it("calls every subscriber after a local change", async () => {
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
    sendNotice();
    expect(handler).toHaveBeenCalledTimes(1);

    stopTwo();
  });
});
