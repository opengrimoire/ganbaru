// @vitest-environment jsdom

/**
 * ME5 frontend idle ledger: what the frontend timer owners do in one simulated hour with no user input, on a
 * standalone vault (never synced, no limits, nothing playing, no Focus run).
 *
 * The desktop test mounts the owners an idle main window keeps alive: the Music player store, whose one second
 * observation loop runs only during browser playback or a retry, the Focus presentation, whose subscription renews every ten seconds only during a run, the sync devices control in the title
 * bar with its five second pairing status poll, and the Calendar week view with its one second now-line tick. Each runs
 * under fake timers for one hour visible, then one hour hidden; the week view, which issues no IPC, runs in its own
 * test, which samples ten minutes per visibility state one second at a time and scales to the hour. Each IPC call is attributed to its owner by
 * command name. A state write is a reactive update an observer outside the owner can see: a rerun of an effect that
 * reads the owner's public state (Music, Focus), a recomputation of the control's halt state, which reads the
 * pairing status it rewrites on every poll (sync control), or a DOM mutation batch (week view). The visible IPC sum is
 * scoreboard row 12.
 *
 * The mobile test runs the shared fifteen second collaboration refresh timer and the automatic backup status timer of
 * the Android bundle with the notifications store started, as the Android shell does at startup. They are not in row
 * 12, which counts the desktop window. Chat's collaboration subscriber joins the same timer only after a full Chat
 * load, which an idle start without an open channel does not do, so its channel reload is not in the mobile rows.
 *
 * Owners that do no work in an idle hour and so get no row: the update check (once per day after the startup checks),
 * the distraction usage scheduler (only while usage limits are enabled), Chat scheduled messages, notification
 * schedulers, the Quick notes trash purge, and Notes history (deadline driven, with no deadline on an idle vault), the
 * Focus visual clock (only while a run is active), and the timers of surfaces that are open only on request (Notes
 * editor activity clock, contacts list, notifications panel, sync settings and QR code, devices panel, connectivity
 * line, performance popover, Focus overlays, YouTube occlusion, the voice recorder, and the browser extension status
 * poll in distraction settings).
 */
import { afterAll, afterEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import { installCountingIpc, type CountingIpc, type IpcHandler } from "../bench-kit/ipc";
import { countReruns, type RerunCounter } from "../bench-kit/reruns.svelte";
import { createVaultConfigHandlers } from "../bench-kit/fixtures/quick-notes";
import { reportCount } from "../bench-kit/timer";
import { setActiveVaultIdentity } from "$lib/vault/active-vault";
import { flushConfig } from "$lib/vault/config";

const haltCalls = vi.hoisted(() => ({ count: 0 }));

vi.mock("$lib/sync/halt", async (importOriginal) => {
  const actual = await importOriginal<typeof import("$lib/sync/halt")>();
  return {
    ...actual,
    syncHalt: (...args: Parameters<typeof actual.syncHalt>) => {
      haltCalls.count += 1;
      return actual.syncHalt(...args);
    },
  };
});

const VAULT_ID = "bench-vault";
const HOUR_MS = 60 * 60 * 1_000;
/** Simulated time the week view test runs per visibility state before scaling to the hour; divides the hour. */
const WEEK_SAMPLE_MS = 10 * 60 * 1_000;
/** Mid-morning, so the simulated hours stay inside one day and one week. */
const START = new Date(2026, 11, 14, 10, 0, 0);

/** One owner's row in the ledger. */
interface LedgerRow {
  owner: string;
  visibleIpc: number;
  hiddenIpc: number;
  visibleWrites: number;
  hiddenWrites: number;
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

/** A pairing status of a device that never joined another. */
function standalonePairingStatus(): Record<string, unknown> {
  return {
    deviceId: "bench-device", enrolled: false, serverSync: false, devices: [], peerDeviceId: null,
    peerLabel: null, coordinatorEndpoint: null, vaultId: VAULT_ID, revokedByCoordinator: false,
    replicaReady: false, canInvite: false, untouchedStarterVault: false, identityLost: false,
  };
}

/** The sync status of a vault that never synced. */
function syncOffStatus(): Record<string, unknown> {
  return {
    state: "off", role: null, paused: false, lastExchangeAtMs: null, lastError: null, lastErrorCode: null,
    pendingLocalChanges: 0, waiting: 0, held: { newerFormat: 0, newerManifest: 0, invalid: 0 }, conflicts: [],
    recovery: [], clockAheadDevices: [], uncountedDevices: [], deviceAcknowledgements: [], connection: null,
    degraded: [], unconfirmed: 0, oldestUnconfirmedAtMs: null, displacedVersions: 0,
    anchorUnreachableSinceMs: null, relay: null,
    versions: { thisDevice: [], olderDevices: [], serverNeedsUpdate: false, relayNeedsUpdate: false },
    builds: { thisDevice: null, devices: [], relay: null },
  };
}

/** A Music session with nothing queued. */
function idleMusicSnapshot(): Record<string, unknown> {
  return {
    soundscapeVersion: null, sessionId: "session", revision: 1, generation: 1, queueRevision: 1, currentIndex: null,
    currentSource: null, backend: "browser", status: "idle", positionMs: 0, durationMs: null, volume: 0.5, muted: false,
    rate: 1, order: "in-order", repeatMode: "off", owner: "manual", context: null, playlistId: null, queueName: "",
    ad: false, tabPlayers: { youtube: "waiting", spotify: "waiting" }, canPrevious: false, canNext: false, issue: null, error: null, reviewCheckpointId: null, queue: [],
  };
}

/** Answers for every command the desktop owners issue. */
function desktopHandlers(): Record<string, IpcHandler> {
  const focusProjection = () => ({ vaultId: VAULT_ID, vaultGeneration: 1, snapshot: null, error: null });
  return {
    music_session_subscribe: () => null,
    music_session_host: () => null,
    music_session_command: () => idleMusicSnapshot(),
    music_session_observe: () => null,
    music_session_unsubscribe: () => null,
    music_retain_hosted_media: () => null,
    focus_subscribe: () => null,
    focus_snapshot: focusProjection,
    focus_renew_subscription: focusProjection,
    sync_pairing_status: () => standalonePairingStatus(),
    sync_suggested_device_name: () => "Bench computer",
    sync_subscribe: () => null,
    sync_unsubscribe: () => null,
    sync_status: () => syncOffStatus(),
    // The preferences store saves a first profile color when it loads; that write lands before the counted hours.
    ...createVaultConfigHandlers(),
  };
}

/** Owner of each command; a command missing here fails the test so a new caller is never silently attributed. */
const DESKTOP_OWNERS: Record<string, string> = {
  music_session_subscribe: "Music heartbeat",
  music_session_host: "Music heartbeat",
  music_session_command: "Music heartbeat",
  music_session_observe: "Music heartbeat",
  focus_subscribe: "Focus subscription renewal",
  focus_snapshot: "Focus subscription renewal",
  focus_renew_subscription: "Focus subscription renewal",
  sync_pairing_status: "Sync pairing status poll",
  sync_suggested_device_name: "Sync pairing status poll",
  sync_subscribe: "Sync pairing status poll",
  sync_status: "Sync pairing status poll",
};

const MOBILE_COLLABORATION = "Collaboration refresh timer (Android)";
const MOBILE_BACKUP = "Automatic backup status timer (Android)";
/** The notifications list recomputes from both timers' results; it issues no IPC of its own. */
const MOBILE_LIST = "Notifications list, recomputed by both (Android)";

/** Answers for every command the notifications store issues on an Android vault with nothing shared. */
function mobileHandlers(): Record<string, IpcHandler> {
  return {
    sync_subscribe: () => null,
    sync_unsubscribe: () => null,
    sync_status: () => syncOffStatus(),
    collaboration_invitations: () => [],
    collaboration_pending_approvals: () => [],
    collaboration_transfer_offers: () => [],
    contacts_list: () => ({ identity: null, contacts: [], requests: [] }),
    read_benchmark_state: () => null,
    select_database_target: () => "sqlite:ganbaru.sqlite",
    vault_automatic_backup_status: () => ({
      enabled: false, interval: "daily", folder: { label: "Downloads", custom: false },
      lastBackupAt: null, nextBackupAt: null, failure: null, running: false,
    }),
    updater_install_context: () => null,
    chat_list_personal_notices: () => [],
    chat_list_review_queue: () => ({ items: [], total: 0, failureCount: 0, truncated: false }),
    notes_list_recent_mentions: () => [],
  };
}

/** Owner of each command the Android notifications store issues after startup. */
const MOBILE_OWNERS: Record<string, string> = {
  contacts_list: MOBILE_COLLABORATION,
  collaboration_invitations: MOBILE_COLLABORATION,
  collaboration_pending_approvals: MOBILE_COLLABORATION,
  collaboration_transfer_offers: MOBILE_COLLABORATION,
  vault_automatic_backup_status: MOBILE_BACKUP,
};

/** IPC calls per owner since the last reset. */
function ipcByOwner(ipc: CountingIpc, owners: Record<string, string>): Map<string, number> {
  const byOwner = new Map<string, number>();
  for (const [command, count] of Object.entries(ipc.counts())) {
    const owner = owners[command];
    if (!owner) throw new Error(`no owner for ${command}`);
    byOwner.set(owner, (byOwner.get(owner) ?? 0) + count);
  }
  return byOwner;
}

/** Prints the ledger as one table and returns the visible IPC sum. */
function printLedger(title: string, rows: readonly LedgerRow[]): number {
  const header = "| Owner | Visible IPC | Hidden IPC | Visible state writes | Hidden state writes |";
  const lines = rows.map((row) =>
    `| ${row.owner} | ${row.visibleIpc} | ${row.hiddenIpc} | ${row.visibleWrites} | ${row.hiddenWrites} |`);
  const visibleIpc = rows.reduce((sum, row) => sum + row.visibleIpc, 0);
  const hiddenIpc = rows.reduce((sum, row) => sum + row.hiddenIpc, 0);
  const visibleWrites = rows.reduce((sum, row) => sum + row.visibleWrites, 0);
  const hiddenWrites = rows.reduce((sum, row) => sum + row.hiddenWrites, 0);
  const total = `| Total | ${visibleIpc} | ${hiddenIpc} | ${visibleWrites} | ${hiddenWrites} |`;
  console.log([`[bench] ${title}`, header, "| --- | --- | --- | --- | --- |", ...lines, total].join("\n"));
  return visibleIpc;
}

/** Defines the constants the Vite build injects, which Vitest leaves undefined. */
function stubBuildGlobals(platform: "linux" | "android"): void {
  vi.stubGlobal("__GANBARU_BUILD_PLATFORM__", platform);
  vi.stubGlobal("__GANBARU_BUILD_REF__", "0.0.0+bench");
  vi.stubGlobal("__GANBARU_GITHUB_REPOSITORY__", "bench/bench");
}

/** Lets mounts and IPC answers settle without moving simulated time. */
async function settleFake(): Promise<void> {
  for (let round = 0; round < 5; round += 1) await vi.advanceTimersByTimeAsync(0);
  flushSync();
}

describe("ME5 frontend idle ledger", () => {
  let ipc: CountingIpc | undefined;
  const cleanups: (() => void | Promise<void>)[] = [];
  const ledger: LedgerRow[] = [];

  afterAll(() => {
    if (ledger.length > 0) printLedger("ME5 frontend idle hour (standalone vault, no input)", ledger);
  });

  afterEach(async () => {
    for (const cleanup of cleanups.splice(0).reverse()) await cleanup();
    // Teardown may still answer commands; they land before the mock goes away.
    if (vi.isFakeTimers()) await settleFake();
    vi.useRealTimers();
    document.body.replaceChildren();
    ipc?.dispose();
    ipc = undefined;
    setActiveVaultIdentity(null);
    vi.unstubAllGlobals();
  });

  it("desktop window: owners live in an idle main window (row 12)", async () => {
    const wallStart = performance.now();
    stubBuildGlobals("linux");
    vi.useFakeTimers({ now: START, toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval", "Date"] });
    vi.stubGlobal("requestAnimationFrame", (callback: FrameRequestCallback) => setTimeout(() => callback(0), 16));
    vi.stubGlobal("cancelAnimationFrame", (handle: number) => clearTimeout(handle));
    vi.stubGlobal("ResizeObserver", class {
      observe(): void {}
      unobserve(): void {}
      disconnect(): void {}
    });
    const setVisibility = controlVisibility();
    const counting = installCountingIpc(desktopHandlers());
    ipc = counting;
    setActiveVaultIdentity(VAULT_ID);

    const { getMusicPlayer } = await import("$lib/stores/music-player.svelte");
    const { getPomodoro } = await import("$lib/stores/pomodoro.svelte");
    const { default: SyncDevicesControl } = await import("$lib/components/sync/devices/SyncDevicesControl.svelte");

    const player = getMusicPlayer();
    player.init();
    cleanups.push(() => player.destroy());
    const pomodoro = getPomodoro();

    const controlTarget = document.createElement("div");
    document.body.append(controlTarget);
    const control = mount(SyncDevicesControl, { target: controlTarget, props: { platform: "desktop", presentation: "desktop" } });
    cleanups.push(() => unmount(control));

    await settleFake();
    // The first profile color save is a debounced startup write, not idle work.
    await flushConfig();
    await settleFake();
    // Startup reads and subscribes once; the ledger counts the steady state after it.
    expect(counting.calls("music_session_subscribe")).toBe(1);
    expect(counting.calls("focus_subscribe")).toBe(1);
    expect(counting.calls("sync_pairing_status")).toBe(1);

    const watch = (): { music: RerunCounter<string>; focus: RerunCounter<unknown> } => ({
      music: countReruns(() => JSON.stringify([player.snapshot, player.playerError, player.currentSource, player.queue])),
      focus: countReruns(() => [pomodoro.phase, pomodoro.isActive, pomodoro.vaultContext]),
    });

    /** Runs one simulated hour and returns IPC per owner and state writes per owner. */
    const runHour = async (): Promise<{ ipc: Map<string, number>; writes: Map<string, number>; wallMs: number }> => {
      const watched = watch();
      counting.reset();
      haltCalls.count = 0;
      const hourStart = performance.now();
      await vi.advanceTimersByTimeAsync(HOUR_MS);
      const wallMs = Math.round(performance.now() - hourStart);
      flushSync();
      await Promise.resolve();
      const writes = new Map<string, number>([
        ["Music heartbeat", watched.music.reruns],
        ["Focus subscription renewal", watched.focus.reruns],
        ["Sync pairing status poll", haltCalls.count],
      ]);
      watched.music.dispose();
      watched.focus.dispose();
      return { ipc: ipcByOwner(counting, DESKTOP_OWNERS), writes, wallMs };
    };

    const visible = await runHour();
    setVisibility("hidden");
    document.dispatchEvent(new Event("visibilitychange"));
    await settleFake();
    const hidden = await runHour();
    expect(counting.unhandled()).toEqual([]);

    const owners = ["Music heartbeat", "Focus subscription renewal", "Sync pairing status poll"];
    const rows: LedgerRow[] = owners.map((owner) => ({
      owner,
      visibleIpc: visible.ipc.get(owner) ?? 0,
      hiddenIpc: hidden.ipc.get(owner) ?? 0,
      visibleWrites: visible.writes.get(owner) ?? 0,
      hiddenWrites: hidden.writes.get(owner) ?? 0,
    }));
    ledger.push(...rows);
    const rowTwelve = rows.reduce((sum, row) => sum + row.visibleIpc, 0);
    // The Calendar week view, the fourth desktop owner, issues no IPC (asserted in its own test), so this is the row.
    reportCount("row 12 frontend IPC calls per idle hour (desktop, visible, standalone)", { calls: rowTwelve });
    reportCount("ME5 desktop idle ledger wall time", { ms: Math.round(performance.now() - wallStart), visibleHourMs: visible.wallMs, hiddenHourMs: hidden.wallMs });

    // Music with nothing playing sends nothing, Focus renews only during a run, and the pairing status is not polled.
    expect(rows).toEqual([
      { owner: "Music heartbeat", visibleIpc: 0, hiddenIpc: 0, visibleWrites: 0, hiddenWrites: 0 },
      { owner: "Focus subscription renewal", visibleIpc: 0, hiddenIpc: 0, visibleWrites: 0, hiddenWrites: 0 },
      { owner: "Sync pairing status poll", visibleIpc: 0, hiddenIpc: 0, visibleWrites: 0, hiddenWrites: 0 },
    ]);
    expect(rowTwelve).toBe(0);
  }, 60_000);

  it("desktop window: Calendar week view now-line tick", async () => {
    const wallStart = performance.now();
    stubBuildGlobals("linux");
    vi.useFakeTimers({ now: START, toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval", "Date"] });
    vi.stubGlobal("requestAnimationFrame", (callback: FrameRequestCallback) => setTimeout(() => callback(0), 16));
    vi.stubGlobal("cancelAnimationFrame", (handle: number) => clearTimeout(handle));
    vi.stubGlobal("ResizeObserver", class {
      observe(): void {}
      unobserve(): void {}
      disconnect(): void {}
    });
    const setVisibility = controlVisibility();
    const counting = installCountingIpc(createVaultConfigHandlers());
    ipc = counting;
    const { default: WeekView } = await import("$lib/components/calendar/grid/WeekView.svelte");
    const { darkTheme } = await import("$lib/themes/definitions");

    const weekTarget = document.createElement("div");
    document.body.append(weekTarget);
    const monday = new Date(START.getFullYear(), START.getMonth(), START.getDate() - ((START.getDay() + 6) % 7));
    const days = Array.from({ length: 7 }, (_, index) => new Date(monday.getFullYear(), monday.getMonth(), monday.getDate() + index));
    const week = mount(WeekView, {
      target: weekTarget,
      props: {
        anchorDate: START, days, events: [], positionedTimedEventsByDay: new Map(), positionedAllDayEvents: [],
        theme: darkTheme, onEventClick: () => {}, onEventUpdate: () => {}, onEventCreate: () => {},
      },
    });
    cleanups.push(() => unmount(week));
    await settleFake();
    await flushConfig();
    await settleFake();
    const observer = new MutationObserver(() => {});
    observer.observe(weekTarget, { subtree: true, attributes: true, characterData: true, childList: true });
    cleanups.push(() => observer.disconnect());

    // The tick is a fixed one second interval with nothing hourly in it, so the ledger runs a sample of WEEK_SAMPLE_MS
    // one second at a time and scales it to the hour. A second that changed the DOM is one write; the day columns it
    // changed are counted to show that only today's column follows the clock.
    let widestWriteColumns = 0;
    const runHour = (): number => {
      observer.takeRecords();
      counting.reset();
      let writes = 0;
      for (let second = 0; second < WEEK_SAMPLE_MS / 1_000; second += 1) {
        vi.advanceTimersByTime(1_000);
        flushSync();
        const records = observer.takeRecords();
        if (records.length === 0) continue;
        writes += 1;
        const columns = new Set(records.map((record) => {
          const node = record.target instanceof Element ? record.target : record.target.parentElement;
          return node?.closest("[data-day-column-shell]") ?? null;
        }).filter((column) => column !== null));
        widestWriteColumns = Math.max(widestWriteColumns, columns.size);
      }
      expect(counting.log()).toEqual([]);
      return writes * (HOUR_MS / WEEK_SAMPLE_MS);
    };

    const visibleWrites = runHour();
    setVisibility("hidden");
    document.dispatchEvent(new Event("visibilitychange"));
    flushSync();
    const hiddenWrites = runHour();

    const row: LedgerRow = { owner: "Calendar now-line tick", visibleIpc: 0, hiddenIpc: 0, visibleWrites, hiddenWrites };
    ledger.push(row);
    reportCount("ME5 week view idle ledger wall time", { ms: Math.round(performance.now() - wallStart), widestWriteColumns });
    // The now-line moves once per drawn pixel, only in today's column, and the clock stops while the window is hidden.
    expect(row).toEqual({ owner: "Calendar now-line tick", visibleIpc: 0, hiddenIpc: 0, visibleWrites: 48, hiddenWrites: 0 });
    expect(widestWriteColumns).toBe(1);
  }, 30_000);

  it("Android bundle: collaboration and backup timers with notifications started", async () => {
    vi.resetModules();
    stubBuildGlobals("android");
    // Vitest resolves the desktop modules; the Android build aliases these two to their timer-driven variants.
    vi.doMock("$lib/api/collaboration-events", () => import("$lib/api/collaboration-events.mobile"));
    vi.doMock("$lib/vault/automatic-backup-events", () => import("$lib/vault/automatic-backup-events.mobile"));
    vi.useFakeTimers({ now: START, toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval", "Date"] });
    const setVisibility = controlVisibility();
    const counting = installCountingIpc(mobileHandlers());
    ipc = counting;
    // The module graph was reset, so the rerun counter must come from the same Svelte runtime as the stores.
    const reruns = await import("../bench-kit/reruns.svelte");
    const activeVault = await import("$lib/vault/active-vault");
    activeVault.setActiveVaultIdentity(VAULT_ID);
    cleanups.push(() => activeVault.setActiveVaultIdentity(null));
    // The backup list lives in a private PolledSource; its own state assignments are its writes.
    const { PolledSource } = await import("$lib/notifications/polled-source.svelte");
    const backupWrites = { count: 0 };
    const sourceProto = PolledSource.prototype as unknown as { apply: (this: { label: string }, event: unknown) => void };
    const originalApply = sourceProto.apply;
    sourceProto.apply = function (this: { label: string }, event: unknown) {
      if (this.label === "backup status") backupWrites.count += 1;
      originalApply.call(this, event);
    };
    cleanups.push(() => { sourceProto.apply = originalApply; });
    const { getNotifications } = await import("$lib/stores/notifications.svelte");
    const { getContacts } = await import("$lib/stores/contacts.svelte");
    const notifications = getNotifications();
    const contacts = getContacts();
    cleanups.push(notifications.start());
    await settleFake();
    // Startup read every list once, so the quiet refresh of the invitations inbox is armed.
    expect(counting.calls("collaboration_invitations")).toBe(1);
    expect(counting.calls("vault_automatic_backup_status")).toBe(1);

    const runHour = async (): Promise<{ ipc: Map<string, number>; writes: Map<string, number> }> => {
      const contactsRead = reruns.countReruns(() => [contacts.contacts, contacts.requests, contacts.identity, contacts.loading, contacts.error]);
      const listRead = reruns.countReruns(() => notifications.items);
      counting.reset();
      backupWrites.count = 0;
      await vi.advanceTimersByTimeAsync(HOUR_MS);
      flushSync();
      const writes = new Map<string, number>([
        [MOBILE_COLLABORATION, contactsRead.reruns],
        [MOBILE_BACKUP, backupWrites.count],
        [MOBILE_LIST, listRead.reruns],
      ]);
      contactsRead.dispose();
      listRead.dispose();
      return { ipc: ipcByOwner(counting, MOBILE_OWNERS), writes };
    };

    const visible = await runHour();
    setVisibility("hidden");
    document.dispatchEvent(new Event("visibilitychange"));
    await settleFake();
    const hidden = await runHour();
    expect(counting.unhandled()).toEqual([]);

    const rows: LedgerRow[] = [MOBILE_COLLABORATION, MOBILE_BACKUP, MOBILE_LIST].map((owner) => ({
      owner,
      visibleIpc: visible.ipc.get(owner) ?? 0,
      hiddenIpc: hidden.ipc.get(owner) ?? 0,
      visibleWrites: visible.writes.get(owner) ?? 0,
      hiddenWrites: hidden.writes.get(owner) ?? 0,
    }));
    // The collaboration refresh runs on sync notices and returns to visibility, so an idle visible hour makes no IPC;
    // the backup status timer still reads every 15 s while visible.
    expect(rows).toEqual([
      { owner: MOBILE_COLLABORATION, visibleIpc: 0, hiddenIpc: 0, visibleWrites: 0, hiddenWrites: 0 },
      { owner: MOBILE_BACKUP, visibleIpc: 240, hiddenIpc: 0, visibleWrites: 480, hiddenWrites: 0 },
      { owner: MOBILE_LIST, visibleIpc: 0, hiddenIpc: 0, visibleWrites: 480, hiddenWrites: 0 },
    ]);
  }, 30_000);
});
