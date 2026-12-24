import { describe, expect, it, vi } from "vitest";
import { isDatabaseBusyError, loadRetryingBusy, type DatabaseBusyError } from "./busy-retry";

const busy: DatabaseBusyError = { kind: "databaseBusy", message: "read portable preferences: pool timed out" };

/** A read that fails with each of `failures` in turn, then returns `value`. */
function failingThen<T>(failures: unknown[], value: T) {
  const queue = [...failures];
  return vi.fn(async () => {
    if (queue.length > 0) throw queue.shift();
    return value;
  });
}

describe("isDatabaseBusyError", () => {
  it("accepts only the typed busy error, never busy text", () => {
    expect(isDatabaseBusyError(busy)).toBe(true);
    expect(isDatabaseBusyError("database is locked")).toBe(false);
    expect(isDatabaseBusyError(new Error("pool timed out while waiting for an open connection"))).toBe(false);
    expect(isDatabaseBusyError({ kind: "databaseBusy" })).toBe(false);
    expect(isDatabaseBusyError({ kind: "other", message: "x" })).toBe(false);
    expect(isDatabaseBusyError(null)).toBe(false);
  });
});

describe("loadRetryingBusy", () => {
  it("retries a busy database that recovers without showing the error", async () => {
    const load = failingThen([busy], "config");
    const waitForRetry = vi.fn(async () => undefined);

    await expect(loadRetryingBusy(load, waitForRetry)).resolves.toBe("config");
    expect(load).toHaveBeenCalledTimes(2);
    expect(waitForRetry).not.toHaveBeenCalled();
  });

  it("shows a database that stays busy and retries each time the user asks", async () => {
    const load = failingThen([busy, busy, busy], "config");
    const shown: DatabaseBusyError[] = [];
    const waitForRetry = vi.fn(async (error: DatabaseBusyError) => {
      shown.push(error);
    });

    await expect(loadRetryingBusy(load, waitForRetry)).resolves.toBe("config");
    expect(load).toHaveBeenCalledTimes(4);
    expect(shown).toEqual([busy, busy]);
  });

  it("does not resolve while the user has not asked to retry a database that stays busy", async () => {
    const load = vi.fn(async () => {
      throw busy;
    });
    const waitForRetry = vi.fn(() => new Promise<void>(() => undefined));
    let settled = false;
    void loadRetryingBusy(load, waitForRetry).finally(() => {
      settled = true;
    });
    await vi.waitFor(() => expect(waitForRetry).toHaveBeenCalledTimes(1));

    expect(load).toHaveBeenCalledTimes(2);
    expect(settled).toBe(false);
  });

  it.each([
    ["a missing vault", "vault folder is missing"],
    ["a moved vault", "vault.json does not match the selected folder"],
    ["an unreadable vault", "read portable preferences: file is not a database"],
    ["an error object", new Error("vault preferences are unavailable")],
  ])("throws %s at once without a retry", async (_name, failure) => {
    const load = failingThen([failure], "config");
    const waitForRetry = vi.fn(async () => undefined);

    await expect(loadRetryingBusy(load, waitForRetry)).rejects.toBe(failure);
    expect(load).toHaveBeenCalledTimes(1);
    expect(waitForRetry).not.toHaveBeenCalled();
  });
});
