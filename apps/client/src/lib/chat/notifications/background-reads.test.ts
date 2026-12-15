import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { chatChangeKey, chatReadClaim, CoalescedRead } from "./background-reads";

const INTERVAL_MS = 250;
const READ_MS = 10;

describe("CoalescedRead", () => {
  let reads = 0;
  let scope: string | null = "vault:one";

  function reader(): CoalescedRead<number> {
    return new CoalescedRead(
      () => {
        reads += 1;
        const value = reads;
        return new Promise((resolve) => setTimeout(() => resolve(value), READ_MS));
      },
      () => scope,
      INTERVAL_MS,
    );
  }

  beforeEach(() => {
    vi.useFakeTimers();
    reads = 0;
    scope = "vault:one";
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("gives every reader of one change the read that started after it", async () => {
    const shared = reader();
    const key = chatChangeKey({ threadId: "thread:one", sequence: 7 });
    const first = shared.request(chatReadClaim(key, "desktop-notifications"));
    const second = shared.request(chatReadClaim(key, "notice-notifications"));
    expect(second).toBe(first);
    await vi.advanceTimersByTimeAsync(READ_MS);
    // A reader that hears of the change after the read settled still takes it.
    await expect(shared.request(chatReadClaim(key, "chat-store"))).resolves.toBe(1);
    expect(reads).toBe(1);
  });

  it("reads again when a reader hears a key it already took, since a row write repeats its thread's key", async () => {
    const shared = reader();
    const key = chatChangeKey({ threadId: "thread:one", sequence: 7 });
    const first = shared.request(chatReadClaim(key, "chat-store"));
    await vi.advanceTimersByTimeAsync(READ_MS);
    const repeated = shared.request(chatReadClaim(key, "chat-store"));
    expect(repeated).not.toBe(first);
    // The other reader of the repeated notice shares the newer read rather than the one it already covers.
    const otherReader = shared.request(chatReadClaim(key, "desktop-notifications"));
    const otherAgain = shared.request(chatReadClaim(key, "desktop-notifications"));
    expect(otherAgain).toBe(repeated);
    await vi.advanceTimersByTimeAsync(INTERVAL_MS + READ_MS);
    await expect(repeated).resolves.toBe(2);
    await expect(otherReader).resolves.toBe(1);
    expect(reads).toBe(2);
  });

  it("reads at once, then folds the rest of a burst into one trailing read after the interval", async () => {
    const shared = reader();
    const results: Promise<number>[] = [];
    for (let sequence = 1; sequence <= 20; sequence += 1) {
      const key = chatChangeKey({ threadId: "thread:one", sequence });
      results.push(shared.request(chatReadClaim(key, "desktop-notifications")));
      await vi.advanceTimersByTimeAsync(5);
    }
    expect(reads).toBe(1);
    await vi.advanceTimersByTimeAsync(INTERVAL_MS);
    expect(reads).toBe(2);
    const values = await Promise.all(results);
    expect(values[0]).toBe(1);
    expect(new Set(values.slice(1))).toEqual(new Set([2]));
    // Keys folded into the trailing read are covered by it for the window's other readers.
    const last = chatChangeKey({ threadId: "thread:one", sequence: 20 });
    await expect(shared.request(chatReadClaim(last, "chat-store"))).resolves.toBe(2);
    expect(reads).toBe(2);
  });

  it("starts a request with no change at once when the list is idle past the interval", async () => {
    const shared = reader();
    await vi.advanceTimersByTimeAsync(0);
    const first = shared.request();
    await vi.advanceTimersByTimeAsync(INTERVAL_MS);
    const second = shared.request();
    expect(reads).toBe(2);
    await vi.advanceTimersByTimeAsync(READ_MS);
    await expect(first).resolves.toBe(1);
    await expect(second).resolves.toBe(2);
  });

  it("never shares a read across a vault change and keeps its result from subscribers", async () => {
    const shared = reader();
    const observed: number[] = [];
    const stop = shared.subscribe((value) => observed.push(value));
    const key = chatChangeKey({ threadId: "thread:one", sequence: 1 });
    void shared.request(chatReadClaim(key, "desktop-notifications"));
    scope = "vault:two";
    const afterSwitch = shared.request(chatReadClaim(key, "chat-store"));
    await vi.advanceTimersByTimeAsync(INTERVAL_MS + READ_MS * 2);
    await expect(afterSwitch).resolves.toBe(2);
    expect(observed).toEqual([2]);
    stop();
  });

  it("rejects every reader of a failed read and reads again for the next change", async () => {
    let fail = true;
    const shared = new CoalescedRead<string>(
      () => (fail ? Promise.reject(new Error("Database is busy")) : Promise.resolve("read")),
      () => null,
      0,
    );
    await expect(shared.request(chatReadClaim("thread:one:1", "chat-store"))).rejects.toThrow("Database is busy");
    fail = false;
    await expect(shared.request(chatReadClaim("thread:one:2", "chat-store"))).resolves.toBe("read");
  });
});
