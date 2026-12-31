import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { holdForRead } from "./held-read";

describe("holdForRead", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("gives the value of a read that answers within the limit and leaves no timer behind", async () => {
    const held = holdForRead(Promise.resolve("page"), 250);

    await expect(held).resolves.toEqual({ arrived: true, value: "page" });
    expect(vi.getTimerCount()).toBe(0);
  });

  it("stops waiting at the limit while the read goes on", async () => {
    let finish: (value: string) => void = () => undefined;
    const read = new Promise<string>((resolve) => {
      finish = resolve;
    });
    const held = holdForRead(read, 250);

    await vi.advanceTimersByTimeAsync(249);
    let settled = false;
    void held.then(() => {
      settled = true;
    });
    await Promise.resolve();
    expect(settled).toBe(false);

    await vi.advanceTimersByTimeAsync(1);
    await expect(held).resolves.toEqual({ arrived: false });

    finish("page");
    await expect(read).resolves.toBe("page");
  });

  it("ends the hold of a failed read at once and leaves the failure to the caller", async () => {
    const read = Promise.reject(new Error("unreadable"));
    const held = holdForRead(read, 250);

    await expect(held).resolves.toEqual({ arrived: false });
    expect(vi.getTimerCount()).toBe(0);
    await expect(read).rejects.toThrow("unreadable");
  });
});
