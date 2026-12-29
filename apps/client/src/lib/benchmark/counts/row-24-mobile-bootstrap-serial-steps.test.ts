// @vitest-environment jsdom

/**
 * Row 24: awaited steps in series before the Android bootstrap requests the shell module.
 *
 * Runs the real `main-mobile.ts` bootstrap for an onboarded device with an existing vault against the counting IPC
 * mock in hold mode. Each release of held calls is one IPC round trip the bootstrap waits for; each dynamic import
 * it awaits is recorded by a pass-through module mock. The shell module is replaced by a stub so the bench sees the
 * moment it is requested. The device language is English, whose catalog is bundled, so no catalog import is awaited.
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import { installCountingIpc, settle, type CountingIpc, type IpcHandler } from "../bench-kit/ipc";
import { reportCount } from "../bench-kit/timer";

/** Ordered record of the IPC rounds and module requests the bootstrap went through. */
const timeline = vi.hoisted(() => {
  // Builds run with the Android platform injected, so the platform profile resolves as it does on the device.
  (globalThis as Record<string, unknown>).__GANBARU_BUILD_PLATFORM__ = "android";
  return { events: [] as string[] };
});

vi.mock("../../../MobileApp.svelte", () => {
  timeline.events.push("import:MobileApp");
  return { default: () => undefined };
});
vi.mock("$lib/components/calendar/CalendarView.svelte", () => {
  timeline.events.push("import:CalendarView");
  return { default: () => undefined };
});
vi.mock("$lib/stores/viewport.svelte", async (importOriginal) => {
  timeline.events.push("import:viewport");
  return importOriginal();
});
vi.mock("$lib/scheduling/mobile-background-execution", async (importOriginal) => {
  timeline.events.push("import:mobile-background-execution");
  return importOriginal();
});
vi.mock("$lib/sync/add-device-onboarding", async (importOriginal) => {
  timeline.events.push("import:add-device-onboarding");
  return importOriginal();
});
vi.mock("$lib/vault/welcome-tour", async (importOriginal) => {
  timeline.events.push("import:welcome-tour");
  return importOriginal();
});
vi.mock("$lib/vault/new-vault-defaults-runtime", () => {
  timeline.events.push("import:new-vault-defaults-runtime");
  return { createPendingNewVaultDefaults: async () => undefined };
});

const VAULT_ID = "bench-vault";

/**
 * Subscriptions the bootstrap starts without awaiting them. A round holding only these does not block the bootstrap,
 * so it is released without being counted.
 */
const FIRE_AND_FORGET_COMMANDS = new Set(["sync_subscribe"]);

/** Answers for every command the bootstrap of an onboarded device with an existing vault issues. */
function bootstrapHandlers(): Record<string, IpcHandler> {
  return {
    vault_active_info: () => ({
      path: "/bench/vault",
      databasePath: "/bench/vault/ganbaru.sqlite",
      vaultId: VAULT_ID,
      displayName: "Bench",
      created: false,
    }),
    vault_read_config: () => JSON.stringify({}),
    read_benchmark_state: () => null,
    select_database_target: () => "sqlite:ganbaru.sqlite",
    themes_load_all: () => [],
    themes_load_dismissals: () => [],
    sync_subscribe: () => null,
  };
}

/** Lets module loading and timers advance between release rounds. */
async function idle(): Promise<void> {
  await new Promise((resolve) => setTimeout(resolve, 2));
  await settle();
}

describe("row 24: Android bootstrap order", () => {
  let ipc: CountingIpc | undefined;

  afterEach(async () => {
    // Empties the page while the frame stub is installed, so the scroll fades see no mutation at teardown.
    document.body.replaceChildren();
    await settle();
    ipc?.dispose();
    ipc = undefined;
    window.localStorage.clear();
  });

  it("requests the shell after one IPC round and keeps the order of the startup side effects", async () => {
    window.localStorage.setItem("ganbaru.mobile-focus-onboarding.v1", "complete");
    window.localStorage.setItem(`ganbaru.add-device-onboarding.v1:${VAULT_ID}`, "complete");
    // The bootstrap installs scroll fades that schedule an animation frame on every DOM change, and jsdom has none.
    vi.stubGlobal("requestAnimationFrame", (callback: FrameRequestCallback) => setTimeout(() => callback(0), 0));
    vi.stubGlobal("cancelAnimationFrame", (handle: number) => clearTimeout(handle));
    document.body.innerHTML = '<div id="app"></div>';
    ipc = installCountingIpc(bootstrapHandlers(), { hold: true });

    const bootstrap = await import("../../../main-mobile");
    const failures: unknown[] = [];
    let settled = false;
    void bootstrap.default
      .catch((error: unknown) => failures.push(error))
      .finally(() => {
        settled = true;
      });
    const blockingRounds: string[][] = [];
    const deadline = performance.now() + 5_000;
    while (!settled && performance.now() < deadline) {
      await idle();
      const commands = ipc.pending().map((call) => call.command);
      if (commands.length === 0) continue;
      const blocking = commands.some((command) => !FIRE_AND_FORGET_COMMANDS.has(command));
      timeline.events.push(`${blocking ? "ipc" : "background-ipc"}:${commands.join("+")}`);
      if (blocking) blockingRounds.push(commands);
      await ipc.releasePending();
    }

    expect(settled, "the bootstrap never finished").toBe(true);
    const shellIndex = timeline.events.indexOf("import:MobileApp");
    expect(shellIndex, "the bootstrap never requested the shell module").toBeGreaterThan(0);
    expect(failures).toEqual([]);
    expect(ipc.unhandled()).toEqual([]);
    const before = timeline.events.slice(0, shellIndex);
    const roundsBefore = before.filter((event) => event.startsWith("ipc:"));
    const awaitedImports = before.filter((event) => event.startsWith("import:"));

    reportCount("row 24 Android bootstrap steps before the shell request", {
      serialSteps: roundsBefore.length + awaitedImports.length,
      ipcRounds: roundsBefore.length,
      awaitedImports: awaitedImports.length,
      order: timeline.events.join(" > "),
    });
    // The Calendar view is requested with the shell, before the vault's language and themes are read.
    expect(timeline.events.indexOf("import:CalendarView")).toBeLessThan(
      timeline.events.indexOf("ipc:sync_subscribe+read_benchmark_state"),
    );
    // The config shares the round trip of the active vault, and language and themes are still applied in the same
    // order before the shell mounts.
    expect(blockingRounds).toEqual([
      ["vault_active_info", "vault_read_config"],
      ["sync_subscribe", "read_benchmark_state"],
      ["select_database_target"],
      ["themes_load_all", "themes_load_dismissals"],
    ]);
    // Modules of the shell read the config cache while they are evaluated, so the shell waits for the config.
    expect(roundsBefore).toEqual(["ipc:vault_active_info+vault_read_config"]);
    expect(awaitedImports).toEqual(["import:viewport"]);
  });
});
