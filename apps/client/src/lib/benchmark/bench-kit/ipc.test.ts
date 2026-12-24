// @vitest-environment jsdom

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { afterEach, describe, expect, it } from "vitest";
import { installCountingIpc, type CountingIpc } from "./ipc";

describe("installCountingIpc", () => {
  let ipc: CountingIpc | undefined;

  afterEach(() => {
    ipc?.dispose();
    ipc = undefined;
  });

  it("answers through handlers and counts calls per command in order", async () => {
    ipc = installCountingIpc({ ping: (args) => ({ echoed: args?.value }), other: () => 1 });
    await expect(invoke("ping", { value: 3 })).resolves.toEqual({ echoed: 3 });
    await invoke("ping", { value: 4 });
    await invoke("other");
    expect(ipc.calls()).toBe(3);
    expect(ipc.calls("ping")).toBe(2);
    expect(ipc.counts()).toEqual({ ping: 2, other: 1 });
    expect(ipc.log().map((call) => call.command)).toEqual(["ping", "ping", "other"]);
  });

  it("rejects and records commands without a handler, and a throwing handler rejects", async () => {
    ipc = installCountingIpc({
      broken: () => {
        throw new Error("nope");
      },
    });
    await expect(invoke("missing")).rejects.toThrow("no handler for missing");
    await expect(invoke("broken")).rejects.toThrow("nope");
    expect(ipc.unhandled()).toEqual(["missing"]);
    expect(ipc.calls()).toBe(2);
  });

  it("does not count event plugin traffic and delivers emitted events to real listeners", async () => {
    ipc = installCountingIpc();
    const payloads: unknown[] = [];
    const unlisten = await listen("bench-event", (event) => payloads.push(event.payload));
    await ipc.emit("bench-event", { n: 1 });
    unlisten();
    expect(payloads).toEqual([{ n: 1 }]);
    expect(ipc.calls()).toBe(0);
    expect(ipc.unhandled()).toEqual([]);
  });

  it("holds calls until released, so serial depth is the number of release rounds", async () => {
    ipc = installCountingIpc({ step: (args) => args?.index }, { hold: true });
    let done = false;
    const chain = (async () => {
      await invoke("step", { index: 1 });
      await Promise.all([invoke("step", { index: 2 }), invoke("step", { index: 3 })]);
      done = true;
    })();
    await Promise.resolve();
    let rounds = 0;
    while (!done && rounds < 10) {
      if ((await ipc.releasePending()) > 0) rounds += 1;
    }
    await chain;
    expect(rounds).toBe(2);
    expect(ipc.calls("step")).toBe(3);
    expect(ipc.pending()).toEqual([]);
  });

  it("reset forgets counts and keeps handlers", async () => {
    ipc = installCountingIpc({ ping: () => 1 });
    await invoke("ping");
    ipc.reset();
    expect(ipc.calls()).toBe(0);
    await expect(invoke("ping")).resolves.toBe(1);
  });
});
