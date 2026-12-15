// @vitest-environment jsdom

/**
 * Row 28: IPC calls when Android returns the app to the foreground with nothing changed.
 *
 * Mounts the real `MobileApp.svelte` shell against the counting IPC mock, waits for startup to settle, and then has
 * the app leave and return the way Android does: `visibilitychange` to hidden, then `visibilitychange` to visible
 * followed by a window `focus`. The first return settles anything startup left behind; the second is counted. The
 * native notification queues remember what was scheduled, so a return with nothing changed finds them in sync.
 *
 * The shell warms up Projects, Settings, Notifications, Quick notes, Notes, Chat, and Music one after another in the
 * background, at the speed their modules load. The bench parks that warm-up at its first surface, so the count is the
 * shell's own return work and does not depend on how far the warm-up got; what those surfaces add is not in it.
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import { Temporal } from "@js-temporal/polyfill";
import { mount, unmount } from "svelte";
import { installCountingIpc, settle, type CountingIpc, type IpcHandler } from "../bench-kit/ipc";
import { nativeCalendarWindowFixtureFromArgs } from "../bench-kit/fixtures/calendar";
import { reportCount } from "../bench-kit/timer";
import { DEFAULT_DISTRACTIONS_CONFIG } from "$lib/distractions/rules";
import { setActiveVaultIdentity } from "$lib/vault/active-vault";

vi.hoisted(() => {
  // Builds run with the Android platform injected, so the shell takes its Android paths.
  (globalThis as Record<string, unknown>).__GANBARU_BUILD_PLATFORM__ = "android";
});

// A module that never finishes loading parks the background warm-up at Projects, its first surface.
vi.mock("$lib/components/projects/ProjectsView.svelte", () => new Promise<never>(() => {}));

const VAULT_ID = "bench-vault";

/** Native notification queues that keep what the app scheduled, as Android does between returns. */
interface NativeQueues {
  calendar: Map<number, unknown>;
  quickNotes: Map<string, unknown>;
}

function readRecordArray(args: unknown, key: string): Record<string, unknown>[] {
  const value = typeof args === "object" && args !== null ? (args as Record<string, unknown>)[key] : undefined;
  if (!Array.isArray(value)) throw new Error(`bench IPC expected an array in ${key}`);
  return value.filter((item): item is Record<string, unknown> => typeof item === "object" && item !== null);
}

function readIdArray(args: unknown): unknown[] {
  const value = typeof args === "object" && args !== null ? (args as Record<string, unknown>).ids : undefined;
  if (!Array.isArray(value)) throw new Error("bench IPC expected ids");
  return value;
}

/** Answers for every command the shell issues at startup and on a return to the foreground. */
function shellHandlers(queues: NativeQueues): Record<string, IpcHandler> {
  return {
    vault_read_config: () => JSON.stringify({}),
    vault_patch_config: () => null,
    vault_database_rollbacks: () => ({ restorable: [], unreadable: [] }),
    read_benchmark_state: () => null,
    select_database_target: () => "sqlite:ganbaru.sqlite",
    sync_subscribe: () => null,
    sync_set_foreground: () => null,
    focus_subscribe: () => null,
    focus_snapshot: () => ({ vaultId: VAULT_ID, vaultGeneration: 1, snapshot: null, error: null }),
    focus_renew_subscription: () => ({ vaultId: VAULT_ID, vaultGeneration: 1, snapshot: null, error: null }),
    focus_unsubscribe: () => null,
    "plugin:webview|set_webview_zoom": () => null,
    calendar_list_calendars: () => [],
    calendar_load_native_window: (args) => nativeCalendarWindowFixtureFromArgs(args),
    calendar_load_native_focus_window: (args) => nativeCalendarWindowFixtureFromArgs(args),
    calendar_load_native_notification_window: (args) => nativeCalendarWindowFixtureFromArgs(args),
    "plugin:notification|is_permission_granted": () => true,
    mobile_notification_ensure_calendar_channel: () => null,
    "plugin:ganbaru-mobile-notifications|pendingCalendarNotifications": () => [...queues.calendar.values()],
    "plugin:ganbaru-mobile-notifications|cancelCalendarNotifications": (args) => {
      for (const id of readIdArray(args)) if (typeof id === "number") queues.calendar.delete(id);
      return null;
    },
    "plugin:ganbaru-mobile-notifications|scheduleCalendarNotifications": (args) => {
      for (const notification of readRecordArray(args, "notifications")) {
        if (typeof notification.id === "number") queues.calendar.set(notification.id, notification);
      }
      return null;
    },
    "plugin:ganbaru-mobile-notifications|takeCalendarNotificationAction": () => null,
    mobile_notification_ensure_quick_note_channel: () => null,
    "plugin:ganbaru-mobile-notifications|pendingQuickNoteReminders": () => [...queues.quickNotes.values()],
    "plugin:ganbaru-mobile-notifications|cancelQuickNoteReminders": (args) => {
      for (const id of readIdArray(args)) if (typeof id === "string") queues.quickNotes.delete(id);
      return null;
    },
    "plugin:ganbaru-mobile-notifications|scheduleQuickNoteReminders": (args) => {
      for (const reminder of readRecordArray(args, "reminders")) {
        if (typeof reminder.id === "string") queues.quickNotes.set(reminder.id, reminder);
      }
      return null;
    },
    "plugin:ganbaru-mobile-notifications|takeQuickNoteReminderAction": () => null,
    focus_notification_copy: () => null,
    "plugin:ganbaru-mobile-notifications|reconcilePomodoroSchedule": () => null,
    quick_notes_upcoming_reminders: () => [],
    distractions_rules_load: () => DEFAULT_DISTRACTIONS_CONFIG,
    quick_notes_purge_expired_trash: () => ({ purged: 0, nextPurgeAt: null }),
    calendar_conflicts: () => ({ conflicts: [] }),
    sync_suggested_device_name: () => "Bench phone",
    sync_pairing_status: () => ({
      deviceId: "bench-device", enrolled: false, serverSync: false, devices: [], peerDeviceId: null,
      peerLabel: null, coordinatorEndpoint: null, vaultId: VAULT_ID, revokedByCoordinator: false,
      replicaReady: false, canInvite: false, untouchedStarterVault: false, identityLost: false,
    }),
    sync_status: () => ({
      state: "off", role: null, paused: false, lastExchangeAtMs: null, lastError: null, lastErrorCode: null,
      pendingLocalChanges: 0, waiting: 0, held: { newerFormat: 0, newerManifest: 0, invalid: 0 }, conflicts: [],
      recovery: [], clockAheadDevices: [], uncountedDevices: [], deviceAcknowledgements: [], connection: null,
      degraded: [], unconfirmed: 0, oldestUnconfirmedAtMs: null, displacedVersions: 0,
      anchorUnreachableSinceMs: null, relay: null,
      versions: { thisDevice: [], olderDevices: [], serverNeedsUpdate: false, relayNeedsUpdate: false },
      builds: { thisDevice: null, devices: [], relay: null },
    }),
    distractions_mobile_update_copy: () => null,
    distractions_mobile_load_usage_projection: () => emptyUsageProjection(),
    "plugin:ganbaru-mobile-distractions|takeNotificationAction": () => ({ target: null }),
  };
}

/** The usage projection of a device with no usage limits, for the current UTC day. */
function emptyUsageProjection(): Record<string, unknown> {
  const today = Temporal.Now.plainDateISO("UTC");
  return {
    vaultId: VAULT_ID,
    localDate: today.toString(),
    weekStartLocalDate: today.subtract({ days: today.dayOfWeek - 1 }).toString(),
    updatedAt: `${today.toString()}T00:00:00.000Z`,
    totals: [],
    foregroundStatus: {
      available: false, appName: null, processName: null, processId: null, matchNames: [], reason: null,
    },
  };
}

/** Controls what `document.visibilityState` reports, since jsdom keeps its own value fixed. */
function controlVisibility(): (state: DocumentVisibilityState) => void {
  let current: DocumentVisibilityState = "visible";
  Object.defineProperty(document, "visibilityState", { configurable: true, get: () => current });
  Object.defineProperty(document, "hidden", { configurable: true, get: () => current === "hidden" });
  return (state) => {
    current = state;
  };
}

/** Lets work that spans timers and module loads finish: waits until no IPC call arrives for a quiet period. */
async function waitForQuiet(ipc: CountingIpc, quietMs = 300, limitMs = 8_000): Promise<void> {
  const deadline = performance.now() + limitMs;
  let seen = -1;
  let quietSince = performance.now();
  while (performance.now() < deadline) {
    await new Promise((resolve) => setTimeout(resolve, 10));
    await settle();
    const count = ipc.log().length;
    if (count !== seen) {
      seen = count;
      quietSince = performance.now();
    } else if (performance.now() - quietSince >= quietMs) {
      return;
    }
  }
  throw new Error("bench IPC never went quiet");
}

/** Waits until the shell has issued `command`, which marks a startup phase that has no other observable signal. */
async function waitForCommand(ipc: CountingIpc, command: string, limitMs: number): Promise<void> {
  const deadline = performance.now() + limitMs;
  while (!ipc.log().some((call) => call.command === command)) {
    if (performance.now() >= deadline) {
      throw new Error(`bench shell never issued ${command}; seen ${JSON.stringify(ipc.counts())}`);
    }
    await new Promise((resolve) => setTimeout(resolve, 10));
    await settle();
  }
}

describe("row 28: Android return to the foreground", () => {
  let ipc: CountingIpc | undefined;
  let app: ReturnType<typeof mount> | undefined;

  afterEach(async () => {
    if (app) await unmount(app);
    app = undefined;
    document.body.replaceChildren();
    await settle();
    ipc?.dispose();
    ipc = undefined;
    setActiveVaultIdentity(null);
    vi.unstubAllGlobals();
  });

  it("issues nineteen IPC calls on a return with nothing changed", async () => {
    // The shell installs scroll fades, frame waits, and resize observers, which jsdom does not provide.
    vi.stubGlobal("requestAnimationFrame", (callback: FrameRequestCallback) => setTimeout(() => callback(0), 0));
    vi.stubGlobal("cancelAnimationFrame", (handle: number) => clearTimeout(handle));
    vi.stubGlobal("ResizeObserver", class {
      observe(): void {}
      unobserve(): void {}
      disconnect(): void {}
    });
    // Periodic polls (such as the five second sync pairing poll) would land in the counted window by wall-clock chance,
    // so intervals of a second or more are registered but never fire; the count is the return alone.
    const realSetInterval = window.setInterval.bind(window);
    let frozenIntervals = 0;
    vi.stubGlobal("setInterval", (handler: TimerHandler, delay?: number, ...rest: unknown[]) => {
      if ((delay ?? 0) < 1_000) return realSetInterval(handler, delay, ...rest);
      frozenIntervals += 1;
      return realSetInterval(() => {}, 2_147_483_647);
    });
    const setVisibility = controlVisibility();
    const queues: NativeQueues = { calendar: new Map(), quickNotes: new Map() };
    const counting = installCountingIpc(shellHandlers(queues));
    ipc = counting;
    const { mockWindows } = await import("@tauri-apps/api/mocks");
    mockWindows("main");
    document.body.innerHTML = '<div id="app"></div>';

    // The Android bootstrap activates the vault identity before it imports the shell.
    setActiveVaultIdentity(VAULT_ID);
    const { default: MobileApp } = await import("../../../MobileApp.svelte");
    app = mount(MobileApp, { target: document.getElementById("app")! });
    // The startup notification reconcile runs only after the shell reports its backend ready.
    await waitForCommand(counting, "quick_notes_upcoming_reminders", 20_000);
    await waitForQuiet(counting, 600, 15_000);
    const startup = counting.counts();
    const unhandled = [...counting.unhandled()];

    // Startup reached the ready shell and filled the native queue, so a return has something to compare against.
    expect(startup["calendar_load_native_window"]).toBeGreaterThan(0);
    expect(startup["plugin:ganbaru-mobile-notifications|scheduleCalendarNotifications"]).toBe(1);
    const scheduledAtStartup = queues.calendar.size;
    expect(scheduledAtStartup).toBeGreaterThan(0);
    expect(frozenIntervals).toBeGreaterThan(0);

    /** Leaves and returns the way Android does; only the return is left in the log. */
    const returnToForeground = async (): Promise<void> => {
      setVisibility("hidden");
      document.dispatchEvent(new Event("visibilitychange"));
      await waitForQuiet(counting);
      unhandled.push(...counting.unhandled());
      counting.reset();
      setVisibility("visible");
      document.dispatchEvent(new Event("visibilitychange"));
      window.dispatchEvent(new Event("focus"));
      await waitForQuiet(counting);
      unhandled.push(...counting.unhandled());
    };
    await returnToForeground();
    const firstReturn = counting.log().map((call) => call.command);
    await returnToForeground();
    const calls = counting.log().map((call) => call.command);
    reportCount("row 28 Android resume IPC calls", { calls: calls.length, commands: calls.join(", ") });

    expect(unhandled).toEqual([]);
    // Nothing changed, so the return schedules and cancels nothing and the queue keeps what startup scheduled.
    expect(queues.calendar.size).toBe(scheduledAtStartup);
    // Both events fire. The in-flight guard folds them into one notification and distractions sequence, while the
    // Quick notes trash purge runs once per event, and the sync devices control reads its pairing status once on
    // visibilitychange.
    expect([...calls].sort()).toEqual([
      "calendar_load_native_notification_window",
      "calendar_load_native_notification_window",
      "distractions_mobile_load_usage_projection",
      "distractions_mobile_update_copy",
      "focus_notification_copy",
      // The Focus presentation checks its stream, which also answers with the projection.
      "focus_renew_subscription",
      "mobile_notification_ensure_calendar_channel",
      "mobile_notification_ensure_quick_note_channel",
      "plugin:ganbaru-mobile-distractions|takeNotificationAction",
      "plugin:ganbaru-mobile-notifications|pendingCalendarNotifications",
      "plugin:ganbaru-mobile-notifications|pendingQuickNoteReminders",
      "plugin:ganbaru-mobile-notifications|reconcilePomodoroSchedule",
      "plugin:ganbaru-mobile-notifications|takeCalendarNotificationAction",
      "plugin:ganbaru-mobile-notifications|takeQuickNoteReminderAction",
      "quick_notes_purge_expired_trash",
      "quick_notes_purge_expired_trash",
      "quick_notes_upcoming_reminders",
      "sync_pairing_status",
      "sync_set_foreground",
    ]);
    expect(calls).toHaveLength(19);
    expect([...firstReturn].sort()).toEqual([...calls].sort());
  }, 30_000);
});
