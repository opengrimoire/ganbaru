import { describe, expect, it, vi } from "vitest";
import type { InvitationNotice } from "$lib/api/collaboration";
import { createNoticeClaimRunner } from "./notice-claims";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));

function notice(id: string): InvitationNotice {
  return { id, title: "Plan", inviterName: "Ana", scopeKind: "project" };
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

async function settle(): Promise<void> {
  for (let i = 0; i < 10; i += 1) await Promise.resolve();
}

describe("createNoticeClaimRunner", () => {
  it("shows every claimed notice in order", async () => {
    const shown: string[] = [];
    const runner = createNoticeClaimRunner({
      claim: async () => [notice("a"), notice("b")],
      show: async (value) => { shown.push(value.id); },
      onError: vi.fn(),
    });
    runner.request();
    await settle();
    expect(shown).toEqual(["a", "b"]);
    expect(runner.state).toEqual({ phase: "idle" });
  });

  it("never overlaps claims and runs one more for any number of requests made meanwhile", async () => {
    const first = deferred<InvitationNotice[]>();
    const claim = vi.fn<() => Promise<InvitationNotice[]>>()
      .mockReturnValueOnce(first.promise)
      .mockResolvedValue([]);
    const runner = createNoticeClaimRunner({ claim, show: async () => {}, onError: vi.fn() });
    runner.request();
    runner.request();
    runner.request();
    expect(claim).toHaveBeenCalledTimes(1);
    first.resolve([]);
    await settle();
    expect(claim).toHaveBeenCalledTimes(2);
    expect(runner.state).toEqual({ phase: "idle" });
  });

  it("keeps showing after one notice fails and reports the failure", async () => {
    const onError = vi.fn();
    const shown: string[] = [];
    const runner = createNoticeClaimRunner({
      claim: async () => [notice("a"), notice("b")],
      show: async (value) => {
        if (value.id === "a") throw new Error("no daemon");
        shown.push(value.id);
      },
      onError,
    });
    runner.request();
    await settle();
    expect(shown).toEqual(["b"]);
    expect(onError).toHaveBeenCalledTimes(1);
  });

  it("stops for good when the platform has no invitation notifications", async () => {
    const claim = vi.fn().mockRejectedValue({ code: "desktop_only", message: "desktop only" });
    const onError = vi.fn();
    const runner = createNoticeClaimRunner({ claim, show: async () => {}, onError });
    runner.request();
    await settle();
    runner.request();
    await settle();
    expect(claim).toHaveBeenCalledTimes(1);
    expect(onError).not.toHaveBeenCalled();
    expect(runner.state).toEqual({ phase: "stopped" });
  });

  it("claims again after a transient failure", async () => {
    const claim = vi.fn().mockRejectedValueOnce({ code: "failed", message: "busy" }).mockResolvedValue([notice("a")]);
    const show = vi.fn().mockResolvedValue(undefined);
    const runner = createNoticeClaimRunner({ claim, show, onError: vi.fn() });
    runner.request();
    await settle();
    runner.request();
    await settle();
    expect(show).toHaveBeenCalledTimes(1);
  });

  it("shows nothing a claim returns after it is disposed", async () => {
    const pending = deferred<InvitationNotice[]>();
    const show = vi.fn();
    const runner = createNoticeClaimRunner({ claim: () => pending.promise, show, onError: vi.fn() });
    runner.request();
    runner.dispose();
    pending.resolve([notice("a")]);
    await settle();
    expect(show).not.toHaveBeenCalled();
  });
});
