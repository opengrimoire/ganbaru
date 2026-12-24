import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { SyncState } from "$lib/api/sync";
import { createPassWaiters } from "./pass-waiter";

const START_MS = 1_000;
const LIMIT_MS = 10_000;

describe("createPassWaiters", () => {
  let current: SyncState = "idle";

  beforeEach(() => {
    vi.useFakeTimers();
    current = "idle";
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("resolves with the state the requested pass ends in", async () => {
    const waiters = createPassWaiters(START_MS, LIMIT_MS);
    const ended = waiters.wait(() => current);
    waiters.observe("syncing");
    vi.advanceTimersByTime(START_MS * 3);
    waiters.observe("offline");
    await expect(ended).resolves.toBe("offline");
  });

  it("ignores a status that arrives before the pass starts", async () => {
    const waiters = createPassWaiters(START_MS, LIMIT_MS);
    let result: SyncState | null = null;
    void waiters.wait(() => current).then((state) => { result = state; });
    waiters.observe("idle");
    await Promise.resolve();
    expect(result).toBeNull();
    waiters.observe("syncing");
    waiters.observe("idle");
    await vi.waitFor(() => expect(result).toBe("idle"));
  });

  it("answers with the current state when no pass starts", async () => {
    const waiters = createPassWaiters(START_MS, LIMIT_MS);
    const ended = waiters.wait(() => current);
    current = "error";
    vi.advanceTimersByTime(START_MS);
    await expect(ended).resolves.toBe("error");
  });

  it("stops waiting for a pass that never ends", async () => {
    const waiters = createPassWaiters(START_MS, LIMIT_MS);
    const ended = waiters.wait(() => current);
    waiters.observe("syncing");
    current = "syncing";
    vi.advanceTimersByTime(LIMIT_MS);
    await expect(ended).resolves.toBe("syncing");
  });

  it("settles every request at once", async () => {
    const waiters = createPassWaiters(START_MS, LIMIT_MS);
    const first = waiters.wait(() => current);
    const second = waiters.wait(() => current);
    waiters.settleAll("off");
    await expect(Promise.all([first, second])).resolves.toEqual(["off", "off"]);
  });
});
