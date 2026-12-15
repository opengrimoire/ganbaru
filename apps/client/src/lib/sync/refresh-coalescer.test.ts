import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { REFRESH_COALESCE_MS, coalesceRefresh } from "./refresh-coalescer";

beforeEach(() => {
  vi.useFakeTimers();
});

afterEach(() => {
  vi.useRealTimers();
});

describe("coalesceRefresh", () => {
  it("refreshes a single notice at once and nothing after it", async () => {
    const refresh = vi.fn(async () => undefined);
    const notice = coalesceRefresh(refresh, () => undefined);

    notice();
    expect(refresh).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(REFRESH_COALESCE_MS * 4);
    expect(refresh).toHaveBeenCalledTimes(1);
  });

  it("folds a burst of 50 notices into the first refresh at once and one trailing refresh", async () => {
    const refresh = vi.fn(async () => undefined);
    const notice = coalesceRefresh(refresh, () => undefined);

    for (let index = 0; index < 50; index += 1) notice();
    expect(refresh).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(REFRESH_COALESCE_MS - 1);
    expect(refresh).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(REFRESH_COALESCE_MS * 4);
    expect(refresh).toHaveBeenCalledTimes(2);
  });

  it("folds notices spread over the quiet window into one trailing refresh", async () => {
    const refresh = vi.fn(async () => undefined);
    const notice = coalesceRefresh(refresh, () => undefined);

    notice();
    for (let index = 0; index < 49; index += 1) {
      await vi.advanceTimersByTimeAsync(4);
      notice();
    }
    await vi.advanceTimersByTimeAsync(REFRESH_COALESCE_MS * 4);
    expect(refresh).toHaveBeenCalledTimes(2);
  });

  it("follows a notice that arrives while a refresh runs with a refresh after that one ends", async () => {
    let release = (): void => undefined;
    const refresh = vi.fn(() => new Promise<void>((resolve) => {
      release = resolve;
    }));
    const notice = coalesceRefresh(refresh, () => undefined);

    notice();
    await vi.advanceTimersByTimeAsync(REFRESH_COALESCE_MS * 4);
    notice();
    expect(refresh).toHaveBeenCalledTimes(1);
    release();
    await vi.advanceTimersByTimeAsync(REFRESH_COALESCE_MS);
    expect(refresh).toHaveBeenCalledTimes(2);
  });

  it("refreshes at once again after a quiet window without notices", async () => {
    const refresh = vi.fn(async () => undefined);
    const notice = coalesceRefresh(refresh, () => undefined);

    notice();
    await vi.advanceTimersByTimeAsync(REFRESH_COALESCE_MS);
    notice();
    expect(refresh).toHaveBeenCalledTimes(2);
  });

  it("reports a failed refresh and still refreshes later notices", async () => {
    const errors: unknown[] = [];
    const refresh = vi.fn()
      .mockImplementationOnce(() => Promise.reject(new Error("read failed")))
      .mockImplementationOnce(() => {
        throw new Error("threw");
      })
      .mockImplementation(() => undefined);
    const notice = coalesceRefresh(refresh, (error) => errors.push(error));

    notice();
    notice();
    await vi.advanceTimersByTimeAsync(REFRESH_COALESCE_MS);
    await vi.advanceTimersByTimeAsync(REFRESH_COALESCE_MS);
    notice();
    expect(refresh).toHaveBeenCalledTimes(3);
    expect(errors.map((error) => (error as Error).message)).toEqual(["read failed", "threw"]);
  });
});
