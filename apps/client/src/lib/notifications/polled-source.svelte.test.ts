import { afterEach, describe, expect, it, vi } from "vitest";
import { PolledSource } from "./polled-source.svelte";

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (cause: unknown) => void;
  const promise = new Promise<T>((accept, refuse) => {
    resolve = accept;
    reject = refuse;
  });
  return { promise, resolve, reject };
}

afterEach(() => vi.restoreAllMocks());

describe("PolledSource", () => {
  it("turns refreshes during a read into one more read", async () => {
    const first = deferred<number>();
    const read = vi.fn<() => Promise<number>>().mockReturnValueOnce(first.promise).mockResolvedValue(2);
    const source = new PolledSource("numbers", read);
    const running = source.refresh();
    void source.refresh();
    void source.refresh();
    expect(read).toHaveBeenCalledTimes(1);
    first.resolve(1);
    await running;
    expect(read).toHaveBeenCalledTimes(2);
    expect(source.value).toBe(2);
    expect(source.phase).toBe("ready");
  });

  it("recovers from a failed read and keeps the list it had", async () => {
    vi.spyOn(console, "warn").mockImplementation(() => undefined);
    const read = vi.fn<() => Promise<number>>()
      .mockResolvedValueOnce(1)
      .mockRejectedValueOnce(new Error("offline"))
      .mockResolvedValueOnce(3);
    const source = new PolledSource("numbers", read);
    await source.refresh();
    await source.refresh();
    expect([source.phase, source.value]).toEqual(["failed", 1]);
    await source.refresh();
    expect([source.phase, source.value]).toEqual(["ready", 3]);
  });

  it("never shows a list read before a reset", async () => {
    const old = deferred<string>();
    const read = vi.fn<() => Promise<string>>().mockReturnValueOnce(old.promise).mockResolvedValueOnce("new vault");
    const source = new PolledSource("names", read);
    const running = source.refresh();
    source.reset();
    await source.refresh();
    old.resolve("old vault");
    await running;
    expect(source.value).toBe("new vault");
  });
});
