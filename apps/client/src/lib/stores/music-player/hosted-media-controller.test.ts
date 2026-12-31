import { describe, expect, it, vi } from "vitest";
import { createMusicHostedMediaController } from "./hosted-media-controller";

interface Deferred<Value> { promise: Promise<Value>; resolve(value: Value): void; reject(error: unknown): void }

function deferred<Value>(): Deferred<Value> {
  let resolve: (value: Value) => void = () => undefined;
  let reject: (error: unknown) => void = () => undefined;
  const promise = new Promise<Value>((onResolve, onReject) => { resolve = onResolve; reject = onReject; });
  return { promise, resolve, reject };
}

async function settle(): Promise<void> {
  for (let turn = 0; turn < 10; turn += 1) await Promise.resolve();
}

describe("Music hosted media controller", () => {
  it("keeps a registration in flight out of every release", async () => {
    const urls: string[] = [];
    const retain = vi.fn(async () => undefined);
    const controller = createMusicHostedMediaController({ currentUrls: () => urls, retain, firstGeneration: 10 });
    const slow = deferred<string>();
    const slowGenerations: number[] = [];

    const slowHost = controller.host((generation) => { slowGenerations.push(generation); return slow.promise; }, (url) => { urls.push(url); });
    await controller.host(async () => "http://media/fast", (url) => { urls.push(url); });
    await settle();

    expect(slowGenerations).toEqual([11]);
    expect(retain).toHaveBeenLastCalledWith(["http://media/fast"], 10);

    slow.resolve("http://media/slow");
    await slowHost;
    await settle();
    expect(retain).toHaveBeenLastCalledWith(["http://media/fast", "http://media/slow"], 12);
  });

  it("releases what the presentation shows when the release runs, not when it was asked", async () => {
    let urls = ["http://media/old"];
    const first = deferred<undefined>();
    const calls: string[][] = [];
    const retain = vi.fn(async (mediaUrls: string[]) => { calls.push(mediaUrls); if (calls.length === 1) await first.promise; });
    const controller = createMusicHostedMediaController({ currentUrls: () => [...urls], retain, firstGeneration: 1 });

    controller.syncRetention();
    await settle();
    controller.syncRetention();
    controller.syncRetention();
    urls = ["http://media/new"];
    first.resolve(undefined);
    await settle();

    expect(calls).toEqual([["http://media/old"], ["http://media/new"]]);
  });

  it("keeps held media hosted beside the presentation until it is released", async () => {
    let urls = ["http://media/song"];
    const retain = vi.fn(async () => undefined);
    const controller = createMusicHostedMediaController({ currentUrls: () => urls, retain, firstGeneration: 1 });

    const held = await controller.hold(async () => "http://media/video");
    expect(held.url).toBe("http://media/video");
    urls = ["http://media/next"];
    controller.syncRetention();
    await settle();
    expect(retain).toHaveBeenLastCalledWith(["http://media/next", "http://media/video"], 2);

    held.release();
    held.release();
    await settle();
    expect(retain).toHaveBeenLastCalledWith(["http://media/next"], 2);
  });

  it("releases again after a failed registration and a failed release", async () => {
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    const retain = vi.fn(async () => undefined).mockRejectedValueOnce(new Error("busy"));
    const controller = createMusicHostedMediaController({ currentUrls: () => [], retain, firstGeneration: 1 });

    await expect(controller.host(async () => { throw new Error("missing"); }, () => undefined)).rejects.toThrow("missing");
    await settle();
    controller.syncRetention();
    await settle();

    expect(retain).toHaveBeenCalledTimes(2);
    expect(retain).toHaveBeenLastCalledWith([], 2);
    vi.restoreAllMocks();
  });
});
