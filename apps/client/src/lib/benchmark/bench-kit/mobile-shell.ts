/**
 * Mounts the real Android shell, `MobileApp.svelte`, against the counting IPC mock for benches that drive the phone
 * shell after startup. It answers the commands the shell issues at startup the way the row 28 count bench does, with
 * native notification queues that keep what the shell scheduled.
 *
 * A bench file using it starts with `// @vitest-environment jsdom` and sets the Android build platform before any
 * import, in `vi.hoisted`: `globalThis.__GANBARU_BUILD_PLATFORM__ = "android"`.
 */
import { Temporal } from "@js-temporal/polyfill";
import { mount, unmount } from "svelte";
import { vi } from "vitest";
import { DEFAULT_DISTRACTIONS_CONFIG } from "$lib/distractions/rules";
import { setActiveVaultIdentity } from "$lib/vault/active-vault";
import { nativeCalendarWindowFixtureFromArgs } from "./fixtures/calendar";
import { installCountingIpc, settle, type CountingIpc, type IpcHandler } from "./ipc";

/** Vault identity the shell runs in. */
export const MOBILE_SHELL_VAULT_ID = "bench-vault";

/** A mounted shell; call {@link MobileShell.dispose} in `afterEach`. */
export interface MobileShell {
  ipc: CountingIpc;
  /** Unmount the shell, remove the IPC mock, and restore the stubbed globals. */
  dispose(): Promise<void>;
}

/** Native notification queues that keep what the app scheduled, as Android does. */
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

/** The usage projection of a device with no usage limits, for the current UTC day. */
function emptyUsageProjection(): Record<string, unknown> {
  const today = Temporal.Now.plainDateISO("UTC");
  return {
    vaultId: MOBILE_SHELL_VAULT_ID,
    localDate: today.toString(),
    weekStartLocalDate: today.subtract({ days: today.dayOfWeek - 1 }).toString(),
    updatedAt: `${today.toString()}T00:00:00.000Z`,
    totals: [],
    foregroundStatus: {
      available: false, appName: null, processName: null, processId: null, matchNames: [], reason: null,
    },
  };
}

/** Answers for every command the shell issues at startup. */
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
    focus_snapshot: () => ({ vaultId: MOBILE_SHELL_VAULT_ID, vaultGeneration: 1, snapshot: null, error: null }),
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
      peerLabel: null, coordinatorEndpoint: null, vaultId: MOBILE_SHELL_VAULT_ID, revokedByCoordinator: false,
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
    // Android back handling registers its listener on every layer change once a place is switched.
    "plugin:app|registerListener": () => null,
    "plugin:app|register_listener": () => null,
    "plugin:app|remove_listener": () => null,
    // The Projects section reads contacts, the open project's sharing, and its task agents.
    contacts_list: () => ({ identity: null, contacts: [], requests: [] }),
    collaboration_scope_access: () => ({
      sharing: "private", ownCapabilities: [], isOwner: false, members: [], invitations: [], shareBlock: null,
      channelFrozen: false,
    }),
    projects_task_agents: () => [],
    // The phone preloads Quick notes and soundscapes while the shell sits idle, and the Calendar panel reads Android
    // notification access; empty answers keep runs free of failed loads.
    quick_notes_list: () => ({ notes: [], nextCursor: null }),
    quick_notes_list_tags: () => [],
    music_library_soundscapes: () => [],
    music_library_soundscape_presets: () => [],
    "plugin:ganbaru-mobile-notifications|calendarChannelStatus": () => ({ exists: true, enabled: true, soundConfigured: true }),
    mobile_notification_exact_alarm_status: () => ({ apiLevel: 29, required: false, granted: true }),
  };
}

/**
 * Wait until no IPC call arrives for a quiet period, so work spanning timers and module loads finishes.
 *
 * @param ipc The mock to watch.
 * @param quietMs How long the log must stay unchanged.
 * @param limitMs When to give up with an error.
 */
export async function waitForQuietIpc(ipc: CountingIpc, quietMs = 300, limitMs = 8_000): Promise<void> {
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

/**
 * Mount `MobileApp.svelte` and wait until startup settles.
 *
 * Frame waits run on timers and resize observers do nothing, since jsdom has neither. Intervals of a second or more
 * are registered but never fire, so periodic polls stay out of what a bench counts.
 *
 * The shell warms up Projects, Settings, Notifications, Quick notes, Notes, Chat, and Music one after another in the
 * background, at the speed their modules load. Settings never finishes loading here, so the warm-up always stops after
 * Projects and what a bench counts does not depend on how far it got.
 *
 * @param extraHandlers Answers added to, or replacing, the startup answers, such as a Projects fixture's.
 * @returns The mounted shell with its IPC mock.
 */
export async function mountMobileShell(extraHandlers: Record<string, IpcHandler> = {}): Promise<MobileShell> {
  vi.stubGlobal("requestAnimationFrame", (callback: FrameRequestCallback) => setTimeout(() => callback(0), 0));
  vi.stubGlobal("cancelAnimationFrame", (handle: number) => clearTimeout(handle));
  vi.stubGlobal("ResizeObserver", class {
    observe(): void {}
    unobserve(): void {}
    disconnect(): void {}
  });
  // The Calendar panel cancels its running animations when it opens; jsdom has no animations to report.
  if (!("getAnimations" in Element.prototype)) {
    Object.defineProperty(Element.prototype, "getAnimations", { configurable: true, value: (): Animation[] => [] });
  }
  const realSetInterval = window.setInterval.bind(window);
  vi.stubGlobal("setInterval", (handler: TimerHandler, delay?: number, ...rest: unknown[]) => {
    if ((delay ?? 0) < 1_000) return realSetInterval(handler, delay, ...rest);
    return realSetInterval(() => {}, 2_147_483_647);
  });
  const queues: NativeQueues = { calendar: new Map(), quickNotes: new Map() };
  const ipc = installCountingIpc({ ...shellHandlers(queues), ...extraHandlers });
  const { mockWindows } = await import("@tauri-apps/api/mocks");
  mockWindows("main");
  document.body.innerHTML = '<div id="app"></div>';
  const target = document.getElementById("app");
  if (!target) throw new Error("bench shell target missing");

  vi.doMock("$lib/components/settings/SettingsModal.svelte", () => new Promise<never>(() => {}));

  // The Android bootstrap activates the vault identity before it imports the shell.
  setActiveVaultIdentity(MOBILE_SHELL_VAULT_ID);
  const { default: MobileApp } = await import("../../../MobileApp.svelte");
  const app = mount(MobileApp, { target });
  // The startup notification reconcile runs only after the shell reports its backend ready.
  await waitForCommand(ipc, "quick_notes_upcoming_reminders", 20_000);
  await waitForQuietIpc(ipc, 600, 15_000);

  return {
    ipc,
    async dispose() {
      await unmount(app);
      document.body.replaceChildren();
      await settle();
      ipc.dispose();
      setActiveVaultIdentity(null);
      vi.unstubAllGlobals();
    },
  };
}
