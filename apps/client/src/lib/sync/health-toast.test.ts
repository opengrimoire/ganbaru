import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { NO_SYNC_VERSION_PROBLEMS, OFF_SYNC_STATUS, type SyncStatusView } from "$lib/api/sync";
import {
  createSyncHealthToastController,
  SYNC_HEALTH_QUIET_MS,
  SYNC_HEALTH_SETTLE_MS,
  syncHealth,
  syncUnreachableDevices,
  type SyncHealth,
  type SyncHealthToast,
} from "./health-toast";

const IN_SYNC: SyncHealth = { kind: "inSync" };
const UNREACHABLE: SyncHealth = { kind: "problem", problem: "unreachable" };
const PAUSED: SyncHealth = { kind: "problem", problem: "paused" };

function status(overrides: Partial<SyncStatusView>): SyncStatusView {
  return { ...OFF_SYNC_STATUS, state: "idle", role: "client", lastExchangeAtMs: 1_000, ...overrides };
}

describe("syncHealth", () => {
  it("is off before the status loads and while the vault does not sync", () => {
    expect(syncHealth(status({}), false)).toEqual({ kind: "off" });
    expect(syncHealth(OFF_SYNC_STATUS, true)).toEqual({ kind: "off" });
  });

  it("waits for a pass to end before judging reachability", () => {
    expect(syncHealth(status({ state: "syncing", anchorUnreachableSinceMs: 500 }), true)).toEqual({ kind: "pending" });
  });

  it("needs a past exchange before it calls sync healthy", () => {
    expect(syncHealth(status({ lastExchangeAtMs: null }), true)).toEqual({ kind: "pending" });
    expect(syncHealth(status({}), true)).toEqual(IN_SYNC);
  });

  it("reports an offline device, a failing service, and an anchor that stopped answering", () => {
    expect(syncHealth(status({ state: "offline" }), true)).toEqual(UNREACHABLE);
    expect(syncHealth(status({ state: "error" }), true)).toEqual(UNREACHABLE);
    expect(syncHealth(status({ anchorUnreachableSinceMs: 500 }), true)).toEqual(UNREACHABLE);
  });

  it("reports one device that stopped answering while another still syncs, but not one unheard since start", () => {
    const build = (deviceId: string, reachable: boolean | null) => ({
      device: { deviceId, deviceLabel: deviceId, ownDevice: false },
      appVersion: "1.0.0",
      platform: "desktop" as const,
      observedAtMs: 500,
      reachable,
    });
    const builds = (...devices: ReturnType<typeof build>[]) => ({ ...OFF_SYNC_STATUS.builds, devices });
    const oneDown = status({ builds: builds(build("laptop", false), build("server", true)) });
    expect(syncHealth(oneDown, true)).toEqual({ kind: "problem", problem: "deviceUnreachable" });
    expect(syncUnreachableDevices(oneDown).map((device) => device.deviceId)).toEqual(["laptop"]);
    expect(syncHealth(status({ builds: builds(build("laptop", null), build("server", true)) }), true)).toEqual(IN_SYNC);
    expect(syncHealth(status({ builds: builds(build("laptop", false)) }), true)).toEqual(UNREACHABLE);
  });

  it("puts a pause and a version gap before reachability, even during a pass", () => {
    expect(syncHealth(status({ paused: true, state: "offline" }), true)).toEqual(PAUSED);
    const versions = { ...NO_SYNC_VERSION_PROBLEMS, serverNeedsUpdate: true };
    expect(syncHealth(status({ state: "syncing", versions }), true)).toEqual({ kind: "problem", problem: "updateNeeded" });
  });
});

describe("createSyncHealthToastController", () => {
  let now = 0;
  let shown: SyncHealthToast[] = [];

  function controller() {
    return createSyncHealthToastController((toast) => shown.push(toast), {
      now: () => now,
      set: (callback, delayMs) => setTimeout(callback, delayMs),
      clear: (handle) => clearTimeout(handle),
    });
  }

  function advance(ms: number): void {
    now += ms;
    vi.advanceTimersByTime(ms);
  }

  beforeEach(() => {
    vi.useFakeTimers();
    now = 0;
    shown = [];
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("ignores a stale problem that the first pass of the episode clears", () => {
    const toasts = controller();
    toasts.foreground();
    toasts.observe(UNREACHABLE);
    advance(SYNC_HEALTH_SETTLE_MS / 2);
    toasts.observe(IN_SYNC);
    advance(SYNC_HEALTH_SETTLE_MS);
    expect(shown).toEqual([]);
  });

  it("warns once per episode about a problem that outlasts the settle time", () => {
    const toasts = controller();
    toasts.foreground();
    toasts.observe(UNREACHABLE);
    advance(SYNC_HEALTH_SETTLE_MS);
    toasts.observe({ kind: "pending" });
    toasts.observe(UNREACHABLE);
    expect(shown).toEqual([{ id: 1, kind: "warning", problem: "unreachable" }]);
  });

  it("warns about a problem that appears later in the episode", () => {
    const toasts = controller();
    toasts.foreground();
    toasts.observe(IN_SYNC);
    advance(SYNC_HEALTH_SETTLE_MS * 3);
    toasts.observe(UNREACHABLE);
    expect(shown.map((toast) => toast.kind)).toEqual(["warning"]);
  });

  it("confirms the recovery once, in the same episode or a later one", () => {
    const toasts = controller();
    toasts.foreground();
    toasts.observe(UNREACHABLE);
    advance(SYNC_HEALTH_SETTLE_MS);
    toasts.background();
    toasts.foreground();
    toasts.observe(IN_SYNC);
    advance(SYNC_HEALTH_SETTLE_MS);
    toasts.observe(IN_SYNC);
    expect(shown.map((toast) => [toast.kind, toast.problem])).toEqual([["warning", "unreachable"], ["recovered", "unreachable"]]);
  });

  it("names the latest problem when another replaced the one it warned about", () => {
    const toasts = controller();
    toasts.foreground();
    toasts.observe(PAUSED);
    advance(SYNC_HEALTH_SETTLE_MS);
    toasts.observe(UNREACHABLE);
    toasts.observe(IN_SYNC);
    expect(shown.map((toast) => [toast.kind, toast.problem])).toEqual([["warning", "paused"], ["recovered", "unreachable"]]);
  });

  it("does not repeat the same warning within the quiet period, but still confirms the recovery", () => {
    const toasts = controller();
    toasts.foreground();
    toasts.observe(UNREACHABLE);
    advance(SYNC_HEALTH_SETTLE_MS);
    toasts.background();
    toasts.foreground();
    advance(SYNC_HEALTH_SETTLE_MS);
    expect(shown).toHaveLength(1);
    toasts.background();
    advance(SYNC_HEALTH_QUIET_MS);
    toasts.foreground();
    advance(SYNC_HEALTH_SETTLE_MS);
    toasts.observe(IN_SYNC);
    expect(shown.map((toast) => toast.kind)).toEqual(["warning", "warning", "recovered"]);
  });

  it("warns again in the same episode when a problem returns after a confirmed recovery", () => {
    const toasts = controller();
    toasts.foreground();
    toasts.observe(UNREACHABLE);
    advance(SYNC_HEALTH_SETTLE_MS);
    toasts.observe(IN_SYNC);
    toasts.observe(UNREACHABLE);
    expect(shown.map((toast) => toast.kind)).toEqual(["warning", "recovered", "warning"]);
  });

  it("forgets a warned problem once the vault stops syncing", () => {
    const toasts = controller();
    toasts.foreground();
    toasts.observe(UNREACHABLE);
    advance(SYNC_HEALTH_SETTLE_MS);
    toasts.observe({ kind: "off" });
    toasts.observe(IN_SYNC);
    expect(shown.map((toast) => toast.kind)).toEqual(["warning"]);
  });

  it("does not judge in the background or after an episode ended before it settled", () => {
    const toasts = controller();
    toasts.observe(UNREACHABLE);
    toasts.foreground();
    advance(SYNC_HEALTH_SETTLE_MS / 2);
    toasts.background();
    advance(SYNC_HEALTH_SETTLE_MS);
    toasts.observe(UNREACHABLE);
    expect(shown).toEqual([]);
  });
});
