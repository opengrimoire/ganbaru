/**
 * Mounts the real Android shell, `MobileApp.svelte`, against the counting IPC mock for benches that drive the phone
 * shell after startup. It answers the commands the shell issues at startup the way the row 28 count bench does, with
 * native notification queues that keep what the shell scheduled.
 *
 * A bench file using it starts with `// @vitest-environment jsdom` and sets the Android build platform before any
 * import, in `vi.hoisted`: `globalThis.__GANBARU_BUILD_PLATFORM__ = "android"`.
 */
import { mount, unmount } from "svelte";
import { vi } from "vitest";
import { DEFAULT_DISTRACTIONS_CONFIG } from "$lib/distractions/rules";
import { setActiveVaultIdentity } from "$lib/vault/active-vault";
import { androidCommandHandlers } from "./android-commands";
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

/** Answers for every command the shell issues at startup. */
function shellHandlers(): Record<string, IpcHandler> {
  return {
    ...androidCommandHandlers(MOBILE_SHELL_VAULT_ID),
    vault_read_config: () => JSON.stringify({}),
    vault_patch_config: () => null,
    vault_database_rollbacks: () => ({ restorable: [], unreadable: [] }),
    read_benchmark_state: () => null,
    select_database_target: () => "sqlite:ganbaru.sqlite",
    sync_subscribe: () => null,
    sync_set_foreground: () => ({ openNotifications: false }),
    notifications_save_phone_labels: () => null,
    focus_subscribe: () => null,
    focus_snapshot: () => ({ vaultId: MOBILE_SHELL_VAULT_ID, vaultGeneration: 1, snapshot: null, error: null }),
    // The Focus presentation checks its stream when the app resumes.
    focus_renew_subscription: () => ({ vaultId: MOBILE_SHELL_VAULT_ID, vaultGeneration: 1, snapshot: null, error: null }),
    focus_unsubscribe: () => null,
    "plugin:webview|set_webview_zoom": () => null,
    calendar_list_calendars: () => [],
    calendar_load_native_window: (args) => nativeCalendarWindowFixtureFromArgs(args),
    calendar_load_native_focus_window: (args) => nativeCalendarWindowFixtureFromArgs(args),
    calendar_load_native_notification_window: (args) => nativeCalendarWindowFixtureFromArgs(args),
    "plugin:notification|is_permission_granted": () => true,
    focus_notification_copy: () => null,
    quick_notes_upcoming_reminders: () => [],
    distractions_rules_load: () => DEFAULT_DISTRACTIONS_CONFIG,
    start_job_timers: () => null,
    focus_device_activity: () => [],
    collaboration_shared_scopes: () => [],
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
    // The Projects section reads contacts, the open project's sharing, and its task agents.
    contacts_list: () => ({ identity: null, contacts: [], requests: [] }),
    collaboration_scope_access: () => ({
      sharing: "private", ownCapabilities: [], isOwner: false, members: [], invitations: [], shareBlock: null, privateBlock: null, channelPrivacy: null,
      channelFrozen: false,
    }),
    projects_task_agents: () => [],
    // The phone preloads Quick notes and soundscapes while the shell sits idle, and the Calendar panel reads Android
    // notification access; empty answers keep runs free of failed loads.
    quick_notes_list: () => ({ notes: [], nextCursor: null }),
    quick_notes_list_tags: () => [],
    music_library_soundscapes: () => [],
    music_library_soundscape_presets: () => [],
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
 * Projects. Mounting waits for the Projects warm-up's workspace load, since its module imports issue no IPC and on a
 * busy machine can outlast the quiet wait; otherwise the first workspace load could land inside what a bench counts.
 *
 * @param extraHandlers Answers added to, or replacing, the startup answers, such as a Projects fixture's.
 * @returns The mounted shell with its IPC mock.
 */
export async function mountMobileShell(extraHandlers: Record<string, IpcHandler> = {}): Promise<MobileShell> {
  // The Vite build injects these; the updates module reads them when it loads.
  vi.stubGlobal("__GANBARU_BUILD_REF__", "0.0.0+bench");
  vi.stubGlobal("__GANBARU_GITHUB_REPOSITORY__", "bench/bench");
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
  const ipc = installCountingIpc({ ...shellHandlers(), ...extraHandlers });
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
  await waitForCommand(ipc, "projects_load_workspace", 20_000);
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
