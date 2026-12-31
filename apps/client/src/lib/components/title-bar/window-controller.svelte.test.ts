// @vitest-environment jsdom

import { flushSync } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  createTitleBarWindowController,
  type TitleBarWindowControllerContext,
} from "./window-controller.svelte";

type CommandHandler = () => unknown;

const native = vi.hoisted(() => ({
  calls: [] as string[],
  handlers: new Map<string, () => unknown>(),
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: async (command: string) => {
    native.calls.push(command);
    return native.handlers.get(command)?.() ?? null;
  },
}));

type CloseRequestListener = (event: { preventDefault: () => void }) => void;

interface Harness {
  controller: ReturnType<typeof createTitleBarWindowController>;
  context: TitleBarWindowControllerContext;
  /** Send a close request of the desktop shell and report whether the page kept the window open. */
  shellAsksToClose: () => boolean;
}

const cleanups: Array<() => void> = [];

function respond(command: string, handler: CommandHandler): void {
  native.handlers.set(command, handler);
}

/** A promise that the test settles by hand. */
function deferred<T>(): { promise: Promise<T>; resolve: (value: T) => void } {
  let resolve: (value: T) => void = () => undefined;
  const promise = new Promise<T>((settle) => { resolve = settle; });
  return { promise, resolve };
}

async function settled(): Promise<void> {
  for (let turn = 0; turn < 10; turn += 1) await Promise.resolve();
}

function createHarness(overrides: Partial<TitleBarWindowControllerContext> = {}): Harness {
  let listener: CloseRequestListener | undefined;
  const window = {
    isMaximized: async () => false,
    onResized: async () => () => undefined,
    onCloseRequested: async (handler: CloseRequestListener) => {
      listener = handler;
      return () => { listener = undefined; };
    },
  };
  const context: TitleBarWindowControllerContext = {
    window: window as unknown as TitleBarWindowControllerContext["window"],
    otherOpenWindows: vi.fn(async () => 0),
    releaseWindow: vi.fn(),
    dismissWindow: vi.fn(async () => undefined),
    benchmarkLocked: () => false,
    resetConfirmationOpen: () => false,
    requestCloseConfirmation: vi.fn(),
    closeConfirmation: vi.fn(),
    ensureBenchmarkOverlay: vi.fn(async () => undefined),
    beforeClose: vi.fn(async () => undefined),
    themeEditOpen: () => false,
    cancelThemeEdit: vi.fn(async () => undefined),
    reportError: vi.fn(),
    ...overrides,
  };
  let controller: ReturnType<typeof createTitleBarWindowController> | undefined;
  cleanups.push($effect.root(() => { controller = createTitleBarWindowController(context); }));
  flushSync();
  if (!controller) throw new Error("the controller was not created");
  return {
    controller,
    context,
    shellAsksToClose: () => {
      if (!listener) throw new Error("the page does not listen for close requests");
      const preventDefault = vi.fn();
      listener({ preventDefault });
      return preventDefault.mock.calls.length > 0;
    },
  };
}

beforeEach(() => {
  native.calls.length = 0;
  native.handlers.clear();
});

afterEach(() => {
  for (const cleanup of cleanups.splice(0)) cleanup();
});

describe("close with the app controls", () => {
  it("asks before quitting when the last window closes", async () => {
    const harness = createHarness();
    await settled();
    await harness.controller.requestClose();
    expect(harness.context.requestCloseConfirmation).toHaveBeenCalledOnce();
    expect(harness.context.beforeClose).not.toHaveBeenCalled();
    expect(native.calls).not.toContain("force_quit");
  });

  it("closes only this window while another one is open", async () => {
    const harness = createHarness({ otherOpenWindows: async () => 1 });
    await settled();
    await harness.controller.requestClose();
    expect(harness.context.requestCloseConfirmation).not.toHaveBeenCalled();
    expect(harness.context.beforeClose).toHaveBeenCalledOnce();
    expect(harness.context.releaseWindow).toHaveBeenCalledOnce();
    expect(harness.context.dismissWindow).toHaveBeenCalledOnce();
  });

  it("quits after the confirmation once the pending edits are saved", async () => {
    const harness = createHarness();
    await settled();
    await harness.controller.confirmClose();
    expect(harness.context.beforeClose).toHaveBeenCalledOnce();
    expect(native.calls).toContain("force_quit");
  });
});

describe("close requests of the desktop shell", () => {
  it("quits without the dialog, after native code heard the page and the edits are saved", async () => {
    respond("complete_close_request", () => "quit");
    const harness = createHarness();
    await settled();
    expect(harness.shellAsksToClose()).toBe(true);
    await settled();
    expect(harness.context.requestCloseConfirmation).not.toHaveBeenCalled();
    expect(harness.context.beforeClose).toHaveBeenCalledOnce();
    const answered = native.calls.filter((command) => command !== "read_benchmark_state");
    expect(answered).toEqual(["acknowledge_close_request", "complete_close_request", "force_quit"]);
    expect(harness.context.dismissWindow).not.toHaveBeenCalled();
  });

  it("closes only this window when native code says another one stays", async () => {
    respond("complete_close_request", () => "dismiss");
    const harness = createHarness();
    await settled();
    harness.shellAsksToClose();
    await settled();
    expect(harness.context.releaseWindow).toHaveBeenCalledOnce();
    expect(harness.context.dismissWindow).toHaveBeenCalledOnce();
    expect(native.calls).not.toContain("force_quit");
  });

  it("does nothing when native code holds no request for the window", async () => {
    const harness = createHarness();
    await settled();
    harness.shellAsksToClose();
    await settled();
    expect(native.calls).toContain("complete_close_request");
    expect(native.calls).not.toContain("force_quit");
    expect(harness.context.dismissWindow).not.toHaveBeenCalled();
  });

  it("keeps the window when its pending edits cannot be saved", async () => {
    const failure = new Error("held edit");
    const harness = createHarness({ beforeClose: async () => { throw failure; } });
    await settled();
    harness.shellAsksToClose();
    await settled();
    expect(native.calls).toContain("decline_close_request");
    expect(native.calls).not.toContain("complete_close_request");
    expect(native.calls).not.toContain("force_quit");
    expect(harness.context.reportError).toHaveBeenCalledWith(expect.any(String), failure);
  });

  it("keeps the window while a reset waits for its confirmation", async () => {
    const harness = createHarness({ resetConfirmationOpen: () => true });
    await settled();
    harness.shellAsksToClose();
    await settled();
    expect(native.calls).toEqual(["acknowledge_close_request", "decline_close_request"]);
    expect(harness.context.beforeClose).not.toHaveBeenCalled();
  });

  it("keeps the window and shows the benchmark while one runs", async () => {
    respond("read_benchmark_state", () => "running");
    const harness = createHarness();
    await settled();
    harness.shellAsksToClose();
    await settled();
    expect(harness.context.ensureBenchmarkOverlay).toHaveBeenCalledOnce();
    expect(native.calls).toContain("decline_close_request");
    expect(native.calls).not.toContain("complete_close_request");
  });

  it("acknowledges a repeated request without saving twice", async () => {
    const saving = deferred<void>();
    respond("complete_close_request", () => "quit");
    const harness = createHarness({ beforeClose: vi.fn(() => saving.promise) });
    await settled();
    harness.shellAsksToClose();
    await settled();
    harness.shellAsksToClose();
    await settled();
    expect(native.calls.filter((command) => command === "acknowledge_close_request")).toHaveLength(2);
    expect(harness.context.beforeClose).toHaveBeenCalledOnce();
    saving.resolve();
    await settled();
    expect(native.calls.filter((command) => command === "complete_close_request")).toHaveLength(1);
    expect(native.calls.filter((command) => command === "force_quit")).toHaveLength(1);
  });

  it("answers a later request after the earlier one ended", async () => {
    const harness = createHarness({ resetConfirmationOpen: () => true });
    await settled();
    harness.shellAsksToClose();
    await settled();
    harness.shellAsksToClose();
    await settled();
    expect(native.calls.filter((command) => command === "decline_close_request")).toHaveLength(2);
  });
});
