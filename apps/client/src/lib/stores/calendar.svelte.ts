import { Temporal } from "@js-temporal/polyfill";
import { untrack } from "svelte";
import type {
  Calendar, CalendarEvent, CalendarViewMode,
} from "$lib/calendar/types";
import { computeViewWindow } from "$lib/calendar/utils";
import {
  localTimezone,
} from "$lib/stores/calendar/event-payloads";
import {
  loadNativeCalendarWindow,
  nativeCalendarEventsInWindow,
  type CalendarExpansionDiagnostic,
} from "$lib/stores/calendar/native-window";
import {
  adjacentCalendarWindowRequests,
  calendarWindowCovers,
  windowsAroundShown,
  type CalendarWindowRange,
} from "$lib/stores/calendar/window-prefetch";
import { WindowRowCache } from "$lib/stores/calendar/window-cache";
import {
  LatestWindowLoadCoordinator,
  type WindowLoadEvent,
  type WindowLoadOutcome,
} from "$lib/stores/calendar/window-load-coordinator";
import type { IcsImportSummary } from "$lib/calendar/ics/types";
import { mark as perfMark } from "./perf-log.svelte";
import { getPreferences } from "$lib/stores/preferences.svelte";
import { onCalendarSyncChanged } from "$lib/calendar/sync-events";
import { notifyCalendarDataChanged } from "$lib/calendar/changes";
import { calendarConflicts } from "$lib/stores/calendar-conflicts.svelte";
import {
  initCalendarWindowSync,
  publishCalendarWindowSync,
} from "$lib/stores/calendar/window-sync";
import {
  bulkImportCalendarEvents,
  exportCalendarAsIcs as exportCalendarIcs,
  type CalendarBulkImportOptions,
} from "$lib/stores/calendar/import-export";
import {
  clearPanelEventCache,
  loadFullEvent,
  loadPanelEvent,
  prefetchPanelEvent,
} from "$lib/stores/calendar/event-loaders";
import { calendarWindowIncludesGlobalCount } from "$lib/stores/calendar/window-count";
import {
  IDLE_CALENDAR_WINDOW,
  calendarWindowMarkedStale,
  calendarWindowReloadTarget,
  calendarWindowShown,
  calendarWindowShownFromCache,
  finishCalendarWindowLoad,
  isCalendarWindowBusy,
  isCalendarWindowFailed,
  isCalendarWindowLoaded,
  isCurrentCalendarWindowLoad,
  retainsStaleCalendarWindow,
  startCalendarWindowLoad,
  type CalendarWindowLoadMode as ForegroundWindowLoadMode,
  type CalendarWindowPhase,
} from "$lib/stores/calendar/window-state";
import { loadPomodoroSchedulerEventsFromDb } from "$lib/stores/calendar/pomodoro-window";
import type { WorkspacePaneScope } from "$lib/workspace-tabs/model";
import { getWorkspacePaneScope } from "$lib/workspace-tabs/pane-scope";
import { registerCalendarEventProjectAssignmentHandler } from "$lib/projects/calendar-assignments";
import { registerNotesMentionLabelSource } from "$lib/notes/rich-text/mention-labels";

/**
 * Event rows the cached windows may hold together, template rows and occurrences alike. A month of a busy calendar
 * (about 17 single events a day and 40 recurring series) holds about 2,000 rows and a week about 450. The budget
 * covers the windows month browsing always keeps, which are the shown month, both neighbours, and the current one,
 * or in week browsing the same months with several weeks around them.
 */
export const CALENDAR_WINDOW_ROW_BUDGET = 8_000;

/** Views whose windows are smaller than a month, so the cached current month serves them. */
const VIEWS_INSIDE_MONTH = ["day", "workweek", "week"] as const satisfies readonly CalendarViewMode[];

type CalendarWindowLoadMode = "apply" | "ensure" | "prefetch";

interface CalendarWindowSnapshot {
  key: string;
  renderZone: string;
  windowStart: Temporal.PlainDate;
  windowEnd: Temporal.PlainDate;
  sourceEvents: CalendarEvent[];
  windowEvents: CalendarEvent[];
  diagnostics: CalendarExpansionDiagnostic[];
  omittedTemplateCount: number;
  totalEventCount: number;
}

interface CalendarWindowLoadRequest {
  key: string;
  renderZone: string;
  windowStart: Temporal.PlainDate;
  windowEnd: Temporal.PlainDate;
  markBoot: boolean;
  force: boolean;
  mode: CalendarWindowLoadMode;
}

/** The part of a store that window-wide cache invalidation reaches, one per split pane scope. */
interface CalendarWindowPane {
  /** Drop queued loads and prefetches that read the cleared cache, keeping the shown window until its reload settles. */
  supersedePending(): void;
  /** Read the pane's current window again from the database, if it shows one. */
  reloadCurrentWindow(): Promise<void>;
  /** Read `windowStart` to `windowEnd` from the database and show it. */
  reloadWindow(windowStart: Temporal.PlainDate, windowEnd: Temporal.PlainDate): Promise<void>;
  /** The loaded window the pane draws from, if it shows one. */
  shownWindow(): (CalendarWindowRange & { renderZone: string }) | null;
}

/** Loaded windows every pane reads, so one pane's loads and prefetches serve the other too. */
const windowCache = new WindowRowCache<CalendarWindowSnapshot>({
  rowBudget: CALENDAR_WINDOW_ROW_BUDGET,
  rowsOf: (snapshot) => snapshot.sourceEvents.length + snapshot.windowEvents.length,
  protectedKeys: protectedWindowKeys,
});
let sourceVersion = 0;
let totalEventCount = $state(0);
const panes: CalendarWindowPane[] = [];

/**
 * Reactivity token. `eventsInWindow` reads it so any `$derived` / `$effect`
 * that depends on the visible-event set re-runs after a mutation. Bumped
 * by `invalidate()` and the other mutation paths. External callers that
 * need to react to mutations without forcing an expansion subscribe via
 * `void indexVersion`.
 */
let indexVersion = $state(0);

function calendarWindowKey(
  windowStart: Temporal.PlainDate,
  windowEnd: Temporal.PlainDate,
  renderZone: string,
): string {
  return `${renderZone}:${windowStart.toString()}:${windowEnd.toString()}`;
}

/** Cached windows that always stay: what each pane shows, the windows around it, and the ones holding today. */
function protectedWindowKeys(): ReadonlySet<string> {
  const keys = new Set<string>();
  for (const pane of panes) {
    const shown = pane.shownWindow();
    if (!shown) continue;
    for (const range of [shown, ...windowsAroundShown(shown)]) {
      keys.add(calendarWindowKey(range.start, range.end, shown.renderZone));
    }
  }
  const today = new Date();
  const todayKey = (mode: CalendarViewMode): string => {
    const range = computeViewWindow(today, mode);
    return calendarWindowKey(range.start, range.end, localTimezone());
  };
  const currentMonthKey = todayKey("month");
  keys.add(currentMonthKey);
  if (windowCache.has(currentMonthKey)) return keys;
  for (const mode of VIEWS_INSIDE_MONTH) keys.add(todayKey(mode));
  return keys;
}

function findCachedWindowCovering(
  windowStart: Temporal.PlainDate,
  windowEnd: Temporal.PlainDate,
  renderZone: string,
): CalendarWindowSnapshot | undefined {
  return windowCache.find((snapshot) =>
    snapshot.renderZone === renderZone
    && calendarWindowCovers(snapshot.windowStart, snapshot.windowEnd, windowStart, windowEnd)
  );
}

function windowQueueKey(mode: CalendarWindowLoadMode, key: string): string {
  return `${sourceVersion}:${mode}:${key}`;
}

function rememberWindowSnapshot(snapshot: CalendarWindowSnapshot, mode: CalendarWindowLoadMode): void {
  windowCache.set(snapshot.key, snapshot, { shown: mode !== "prefetch" });
  perfMark("window.cache-put", {
    rows: snapshot.sourceEvents.length,
    expanded: snapshot.windowEvents.length,
    size: windowCache.size,
    cachedRows: windowCache.rows,
  });
}

function adjacentWindowRequests(snapshot: CalendarWindowSnapshot): Array<{
  start: Temporal.PlainDate;
  end: Temporal.PlainDate;
}> {
  return adjacentCalendarWindowRequests(snapshot.windowStart, snapshot.windowEnd);
}

function clearWindowCache(): void {
  sourceVersion++;
  windowCache.clear();
  notifyCalendarDataChanged();
  for (const pane of panes) pane.supersedePending();
}

/**
 * Reload every pane's window from the database after a change: `origin` reads `window` when given and its current
 * window otherwise, while the other panes read their current windows. Only `origin`'s failure rejects.
 */
async function refreshPanes(
  origin: CalendarWindowPane,
  window?: { start: Temporal.PlainDate; end: Temporal.PlainDate },
): Promise<void> {
  clearWindowCache();
  const others = panes.filter((pane) => pane !== origin).map((pane) => pane.reloadCurrentWindow().catch((error: unknown) => {
    console.warn("[calendar] split pane window reload failed", error);
  }));
  await Promise.all([
    window ? origin.reloadWindow(window.start, window.end) : origin.reloadCurrentWindow(),
    ...others,
  ]);
}

interface CalendarWindowStoreOptions {
  /** Whether the app boots this store with `load()`; other stores load the first window a view asks for. */
  bootsWithApp: boolean;
}

function createCalendarWindowStore({ bootsWithApp }: CalendarWindowStoreOptions) {
  /**
   * DB-backed template events for the current render window plus recurring templates. Window rows are replaced and
   * never edited, so they stay plain objects shared with the cache.
   */
  let sourceEvents = $state.raw<CalendarEvent[]>([]);
  let windowEvents = $state.raw<CalendarEvent[]>([]);
  let expansionDiagnostics = $state.raw<CalendarExpansionDiagnostic[]>([]);
  let omittedTemplateCount = $state(0);
  // Whether a window is shown, stale, failed, or loading in the foreground. After a committed change clears the
  // cache, the last window stays on screen until its reload settles, so the grid never paints empty between
  // acceptance and the canonical read. A failed reload stops showing it.
  let windowPhase = $state.raw<CalendarWindowPhase>(IDLE_CALENDAR_WINDOW);
  let currentWindowKey: string | null = null;
  let currentWindowRenderZone: string | null = null;
  let currentWindowStart: Temporal.PlainDate | null = null;
  let currentWindowEnd: Temporal.PlainDate | null = null;
  let currentWindowSourceVersion = 0;
  let prefetchGeneration = 0;
  let foregroundWindowIdleWaiters: Array<() => void> = [];

  /**
   * The phase for the store's own decisions. Reading it untracked keeps an effect that starts a load from depending
   * on the phase that load writes; the public getters stay reactive.
   */
  function readWindowPhase(): CalendarWindowPhase {
    return untrack(() => windowPhase);
  }

  function setWindowPhase(next: CalendarWindowPhase): void {
    windowPhase = next;
    if (isCalendarWindowBusy(next)) return;
    const waiters = foregroundWindowIdleWaiters;
    foregroundWindowIdleWaiters = [];
    for (const resolve of waiters) resolve();
  }

  const pane: CalendarWindowPane = {
    supersedePending: () => {
      prefetchGeneration++;
      windowLoadCoordinator.supersedePending();
      setWindowPhase(calendarWindowMarkedStale(readWindowPhase()));
    },
    reloadCurrentWindow: async () => {
      const shown = currentWindowStart && currentWindowEnd ? { start: currentWindowStart, end: currentWindowEnd } : null;
      const target = calendarWindowReloadTarget(readWindowPhase(), shown);
      if (!target) {
        windowEvents = [];
        expansionDiagnostics = [];
        omittedTemplateCount = 0;
        return;
      }
      await loadWindowIntoState(target.start, target.end, false, true);
    },
    reloadWindow: (windowStart, windowEnd) => loadWindowIntoState(windowStart, windowEnd, false, true),
    shownWindow: () => currentWindowStart && currentWindowEnd && currentWindowRenderZone !== null
      ? { start: currentWindowStart, end: currentWindowEnd, renderZone: currentWindowRenderZone }
      : null,
  };
  panes.push(pane);

  /**
   * Refresh canonical occurrences after committed mutations without expanding local templates.
   */
  async function invalidate(): Promise<void> {
    clearPanelEventCache();
    indexVersion++;
    await refreshPanes(pane);
  }

  /**
   * Resolve an event to its DB-backed template.
   * For recurring instances returns the parent; for normal events returns itself.
   */
  function resolveToTemplate(event: CalendarEvent): CalendarEvent | undefined {
    const parentId = event.recurringParentId ?? event.id;
    return sourceEvents.find((b) => b.id === parentId);
  }

  function currentWindowCovers(
    windowStart: Temporal.PlainDate,
    windowEnd: Temporal.PlainDate,
    renderZone: string,
  ): boolean {
    return isCalendarWindowLoaded(readWindowPhase())
      && currentWindowSourceVersion === sourceVersion
      && currentWindowStart !== null
      && currentWindowEnd !== null
      && currentWindowRenderZone === renderZone
      && calendarWindowCovers(currentWindowStart, currentWindowEnd, windowStart, windowEnd);
  }

  function markWindowLoadEvent(event: WindowLoadEvent<CalendarWindowLoadRequest>): void {
    const request = "request" in event ? event.request : undefined;
    if (event.type === "start") {
      perfMark("window.load-start", {
        mode: request?.mode ?? "unknown",
        queued: windowLoadCoordinator.queuedKey ? 1 : 0,
      });
    } else if (event.type === "queue") {
      perfMark("window.load-queued", {
        mode: request?.mode ?? "unknown",
        replaced: event.replacedKey ? 1 : 0,
      });
    } else if (event.type === "drop") {
      perfMark("window.load-dropped", { reason: event.reason });
    } else if (event.type === "finish") {
      perfMark("window.load-finished", { outcome: event.outcome });
    } else {
      perfMark("window.load-error");
    }
  }

  function applyWindowSnapshot(snapshot: CalendarWindowSnapshot): void {
    sourceEvents = snapshot.sourceEvents;
    windowEvents = snapshot.windowEvents;
    expansionDiagnostics = snapshot.diagnostics;
    omittedTemplateCount = snapshot.omittedTemplateCount;
    totalEventCount = snapshot.totalEventCount;
    currentWindowKey = snapshot.key;
    currentWindowRenderZone = snapshot.renderZone;
    currentWindowStart = snapshot.windowStart;
    currentWindowEnd = snapshot.windowEnd;
    currentWindowSourceVersion = sourceVersion;
    windowCache.markShown(snapshot.key);
    setWindowPhase(calendarWindowShown(readWindowPhase()));
    clearPanelEventCache();
    indexVersion++;
    perfMark("window.applied", {
      rows: snapshot.sourceEvents.length,
      expanded: snapshot.windowEvents.length,
      cache: windowCache.size,
    });
  }

  /**
   * Run one foreground load under its own token. A load that a committed change or a cache warm-up superseded
   * requests again while no newer showing load took over, so a boot is never left without a window. A warm-up that
   * joins a showing load runs without a token.
   */
  async function runForegroundWindowLoad(
    mode: ForegroundWindowLoadMode,
    windowStart: Temporal.PlainDate,
    windowEnd: Temporal.PlainDate,
    request: () => Promise<WindowLoadOutcome>,
  ): Promise<void> {
    prefetchGeneration++;
    const started = startCalendarWindowLoad(readWindowPhase(), mode, { start: windowStart, end: windowEnd });
    const { token } = started;
    if (token === null) {
      await request();
      return;
    }
    setWindowPhase(started.phase);
    try {
      let outcome = await request();
      while (outcome === "superseded" && mode !== "ensure" && isCurrentCalendarWindowLoad(readWindowPhase(), token)) {
        perfMark("window.load-requested-again", { mode });
        outcome = await request();
      }
      setWindowPhase(finishCalendarWindowLoad(readWindowPhase(), token, { type: "settled" }));
    } catch (error) {
      setWindowPhase(finishCalendarWindowLoad(readWindowPhase(), token, { type: "failed", error }));
      throw error;
    }
  }

  async function waitForForegroundWindowIdle(): Promise<void> {
    if (!isCalendarWindowBusy(readWindowPhase())) return;
    await new Promise<void>((resolve) => {
      foregroundWindowIdleWaiters.push(resolve);
    });
  }

  async function runWindowLoadRequest(
    request: CalendarWindowLoadRequest,
    isSuperseded: () => boolean,
  ): Promise<WindowLoadOutcome> {
    const {
      key,
      renderZone,
      windowStart,
      windowEnd,
      markBoot,
      force,
      mode,
    } = request;
    const requestedSourceVersion = sourceVersion;
    const windowStartDate = windowStart.toString();
    const windowEndDate = windowEnd.toString();
    if (!force && !markBoot && mode !== "apply") {
      const cached = findCachedWindowCovering(windowStart, windowEnd, renderZone);
      if (cached || currentWindowCovers(windowStart, windowEnd, renderZone)) {
        perfMark("window.load-covered", { mode });
        return "applied";
      }
    }
    const mapped = await loadNativeCalendarWindow({
      windowStartDate,
      windowEndDate,
      renderZone,
      includeTotalEventCount: calendarWindowIncludesGlobalCount(markBoot) || force,
    });
    perfMark("window.rows-done", {
      mode,
      rows: mapped.sourceEvents.length,
      total: mapped.totalEventCount ?? totalEventCount,
    });

    if (requestedSourceVersion !== sourceVersion || isSuperseded()) {
      perfMark("window.load-superseded", { stage: "rows", mode });
      return "superseded";
    }

    if (markBoot) perfMark("boot.sql-main-done", { rows: mapped.sourceEvents.length, total: mapped.totalEventCount ?? totalEventCount });
    if (markBoot) perfMark("boot.maprow-done");
    perfMark("window.expand-done", {
      mode,
      rows: mapped.sourceEvents.length,
      expanded: mapped.windowEvents.length,
    });

    const snapshot: CalendarWindowSnapshot = {
      key,
      renderZone,
      windowStart,
      windowEnd,
      sourceEvents: mapped.sourceEvents,
      windowEvents: mapped.windowEvents,
      diagnostics: mapped.diagnostics,
      omittedTemplateCount: mapped.omittedTemplateCount,
      totalEventCount: mapped.totalEventCount ?? totalEventCount,
    };
    rememberWindowSnapshot(snapshot, mode);

    if (mode === "apply") {
      applyWindowSnapshot(snapshot);
      if (markBoot) {
        perfMark("boot.sql-children-done");
        perfMark("boot.rawblocks-set", { events: sourceEvents.length, total: totalEventCount });
      }
      scheduleAdjacentPrefetch(snapshot);
    }

    return "applied";
  }

  const windowLoadCoordinator = new LatestWindowLoadCoordinator<CalendarWindowLoadRequest>(
    runWindowLoadRequest,
    markWindowLoadEvent,
  );

  async function loadWindowIntoState(
    windowStart: Temporal.PlainDate,
    windowEnd: Temporal.PlainDate,
    markBoot: boolean,
    force = false,
  ): Promise<void> {
    const renderZone = localTimezone();
    const key = calendarWindowKey(windowStart, windowEnd, renderZone);
    if (!force && !markBoot && isCalendarWindowLoaded(readWindowPhase()) && currentWindowSourceVersion === sourceVersion
      && currentWindowKey === key) return;
    if (!force && !markBoot && currentWindowCovers(windowStart, windowEnd, renderZone)) return;
    if (!force && !markBoot) {
      const cached = windowCache.peek(key) ?? findCachedWindowCovering(windowStart, windowEnd, renderZone);
      if (cached) {
        prefetchGeneration++;
        windowLoadCoordinator.supersedePending();
        perfMark("window.cache-hit", {
          rows: cached.sourceEvents.length,
          expanded: cached.windowEvents.length,
          size: windowCache.size,
        });
        applyWindowSnapshot(cached);
        setWindowPhase(calendarWindowShownFromCache());
        scheduleAdjacentPrefetch(cached);
        return;
      }
    }

    await runForegroundWindowLoad(markBoot ? "boot" : "apply", windowStart, windowEnd, () =>
      windowLoadCoordinator.enqueue(windowQueueKey("apply", key), {
        key,
        renderZone,
        windowStart,
        windowEnd,
        markBoot,
        force,
        mode: "apply",
      }));
  }

  async function prefetchWindow(
    windowStart: Temporal.PlainDate,
    windowEnd: Temporal.PlainDate,
    generation: number,
  ): Promise<void> {
    if (generation !== prefetchGeneration || !isCalendarWindowLoaded(readWindowPhase())) return;
    const renderZone = localTimezone();
    const key = calendarWindowKey(windowStart, windowEnd, renderZone);
    if (currentWindowCovers(windowStart, windowEnd, renderZone)
      || findCachedWindowCovering(windowStart, windowEnd, renderZone)) return;

    await windowLoadCoordinator.enqueue(windowQueueKey("prefetch", key), {
      key,
      renderZone,
      windowStart,
      windowEnd,
      markBoot: false,
      force: false,
      mode: "prefetch",
    });
  }

  async function ensureWindowSnapshotReady(
    windowStart: Temporal.PlainDate,
    windowEnd: Temporal.PlainDate,
  ): Promise<void> {
    const renderZone = localTimezone();
    const key = calendarWindowKey(windowStart, windowEnd, renderZone);
    if (currentWindowCovers(windowStart, windowEnd, renderZone)
      || findCachedWindowCovering(windowStart, windowEnd, renderZone)) return;

    await runForegroundWindowLoad("ensure", windowStart, windowEnd, () =>
      windowLoadCoordinator.enqueue(windowQueueKey("ensure", key), {
        key,
        renderZone,
        windowStart,
        windowEnd,
        markBoot: false,
        force: false,
        mode: "ensure",
      }));
  }

  function scheduleAdjacentPrefetch(snapshot: CalendarWindowSnapshot): void {
    const requests = adjacentWindowRequests(snapshot);
    if (requests.length === 0) return;
    const generation = ++prefetchGeneration;

    void (async () => {
      for (const request of requests) {
        if (generation !== prefetchGeneration) return;
        await prefetchWindow(request.start, request.end, generation);
      }
    })().catch((error: unknown) => {
      console.warn("[calendar] adjacent window prefetch failed", error);
    });
  }

  function scheduleWindowPrefetches(requests: Array<{
    start: Temporal.PlainDate;
    end: Temporal.PlainDate;
  }>): void {
    if (requests.length === 0) return;
    const generation = prefetchGeneration;

    void (async () => {
      for (const request of requests) {
        if (generation !== prefetchGeneration) return;
        await prefetchWindow(request.start, request.end, generation);
      }
    })().catch((error: unknown) => {
      console.warn("[calendar] requested window prefetch failed", error);
    });
  }

  async function waitForWindowIdle(): Promise<void> {
    await windowLoadCoordinator.whenIdle();
  }

  const store = {
    /**
     * Select native occurrences from a loaded covering window. This bounded
     * projection never evaluates recurrence rules in the frontend.
     */
    eventsInWindow(
      windowStart: Temporal.PlainDate,
      windowEnd: Temporal.PlainDate,
    ): CalendarEvent[] {
      void indexVersion;
      const renderZone = localTimezone();
      const key = calendarWindowKey(windowStart, windowEnd, renderZone);
      if (currentWindowSourceVersion === sourceVersion && currentWindowKey === key) {
        return windowEvents;
      }
      if (currentWindowCovers(windowStart, windowEnd, renderZone)) {
        return nativeCalendarEventsInWindow(windowEvents, windowStart, windowEnd);
      }
      const cached = windowCache.peek(key);
      if (cached) return cached.windowEvents;
      const covering = findCachedWindowCovering(windowStart, windowEnd, renderZone);
      if (covering) {
        return nativeCalendarEventsInWindow(covering.windowEvents, windowStart, windowEnd);
      }
      if (retainsStaleCalendarWindow(windowPhase) && currentWindowKey === key) return windowEvents;
      if (retainsStaleCalendarWindow(windowPhase) && currentWindowStart && currentWindowEnd && currentWindowRenderZone === renderZone
        && calendarWindowCovers(currentWindowStart, currentWindowEnd, windowStart, windowEnd)) {
        return nativeCalendarEventsInWindow(windowEvents, windowStart, windowEnd);
      }
      return [];
    },

    /**
     * Reactivity token; consumers can `void store.indexVersion` inside an
     * `$effect` to re-run on any mutation without paying a wide-window
     * expansion just to subscribe.
     */
    get indexVersion(): number {
      return indexVersion;
    },

    get sourceEvents(): CalendarEvent[] {
      return sourceEvents;
    },

    /** Diagnostics for source events the native projection could not expand; their source rows stay loaded. */
    get expansionDiagnostics(): readonly CalendarExpansionDiagnostic[] {
      return expansionDiagnostics;
    },

    /** Events this window selected but left out to stay inside its bounds. */
    get omittedTemplateCount(): number {
      return omittedTemplateCount;
    },

    /** Whether the last foreground window load failed and no newer load is running, so the view offers a retry. */
    get windowLoadFailed(): boolean {
      return isCalendarWindowFailed(windowPhase);
    },

    get eventCount(): number {
      return totalEventCount;
    },

    get loaded(): boolean {
      return isCalendarWindowLoaded(windowPhase);
    },

    get windowLoadBusy(): boolean {
      return windowLoadCoordinator.busy;
    },

    get foregroundWindowLoadBusy(): boolean {
      return isCalendarWindowBusy(windowPhase);
    },

    /** Applies project assignments returned by a committed task-link mutation. */
    async applyProjectAssignments(assignments: readonly { eventId: string; projectId: string }[]): Promise<void> {
      if (assignments.length === 0) return;
      const projectIdByEventId = new Map(
        assignments.map((assignment) => [assignment.eventId, assignment.projectId]),
      );
      let changed = false;
      sourceEvents = sourceEvents.map((event) => {
        const projectId = projectIdByEventId.get(event.id);
        if (!projectId || event.projectId === projectId) return event;
        changed = true;
        return { ...event, projectId, projectGroupId: undefined };
      });
      if (changed) await invalidate();
    },

    isWindowCurrent(
      windowStart: Temporal.PlainDate,
      windowEnd: Temporal.PlainDate,
    ): boolean {
      return currentWindowSourceVersion === sourceVersion
        && currentWindowKey === calendarWindowKey(windowStart, windowEnd, localTimezone());
    },

    hasWindow(
      windowStart: Temporal.PlainDate,
      windowEnd: Temporal.PlainDate,
    ): boolean {
      const renderZone = localTimezone();
      return currentWindowCovers(windowStart, windowEnd, renderZone)
        || findCachedWindowCovering(windowStart, windowEnd, renderZone) !== undefined;
    },

    async ensureWindowReady(
      windowStart: Temporal.PlainDate,
      windowEnd: Temporal.PlainDate,
    ): Promise<void> {
      await ensureWindowSnapshotReady(windowStart, windowEnd);
    },

    prefetchWindows(requests: Array<{
      start: Temporal.PlainDate;
      end: Temporal.PlainDate;
    }>): void {
      scheduleWindowPrefetches(requests);
    },

    async whenWindowIdle(): Promise<void> {
      await waitForWindowIdle();
    },

    async whenForegroundWindowIdle(): Promise<void> {
      await waitForForegroundWindowIdle();
    },

    /** Boot the store on today's window and reload the windows other split panes show, as after a zone change. */
    async load(initialViewMode: CalendarViewMode = getPreferences().calendarViewMode) {
      perfMark("boot.sql-start");
      try {
        const initialWindow = computeViewWindow(new Date(), initialViewMode);
        for (const other of panes) {
          if (other === pane) continue;
          other.reloadCurrentWindow().catch((error: unknown) => {
            console.warn("[calendar] split pane window reload failed", error);
          });
        }
        await loadWindowIntoState(initialWindow.start, initialWindow.end, true);
      } catch (e) {
        console.error("[calendar] load() failed:", e);
        throw e;
      }
    },

    /**
     * Repeat the foreground load that failed: a failed boot boots again and any other load reads its window
     * afresh. The outcome is reported through `windowLoadFailed`, so this never rejects.
     */
    async retryWindow(): Promise<void> {
      const failed = readWindowPhase();
      if (!isCalendarWindowFailed(failed)) return;
      const { mode, target } = failed;
      try {
        if (mode === "boot") await store.load();
        else await loadWindowIntoState(target.start, target.end, false, true);
      } catch (error: unknown) {
        console.warn("[calendar] window retry failed", error);
      }
    },

    /**
     * Load the first window a view shows when the app does not boot this store, such as a split pane's. Does
     * nothing once the store shows a window or while one loads.
     */
    async loadInitialWindow(
      windowStart: Temporal.PlainDate,
      windowEnd: Temporal.PlainDate,
    ): Promise<void> {
      if (bootsWithApp || isCalendarWindowLoaded(readWindowPhase()) || isCalendarWindowBusy(readWindowPhase())) return;
      await loadWindowIntoState(windowStart, windowEnd, false);
    },

    async loadWindow(
      windowStart: Temporal.PlainDate,
      windowEnd: Temporal.PlainDate,
    ): Promise<void> {
      await loadWindowIntoState(windowStart, windowEnd, false);
    },

    /** Reload this store's current window, and those of other split panes, from the database. */
    async refreshCurrentWindow(): Promise<void> {
      await refreshPanes(pane);
    },

    /** Invalidate derived reads and notify other windows after a native Save receipt. */
    acceptNativeEdit(): void {
      clearPanelEventCache();
      clearWindowCache();
      indexVersion++;
      publishCalendarWindowSync();
    },

    /**
     * Drop every cached window, notify other windows, and reload the windows of both split panes after a
     * calendar-level write, such as removing a calendar together with its events.
     */
    async acceptCalendarChange(): Promise<void> {
      clearPanelEventCache();
      clearWindowCache();
      indexVersion++;
      publishCalendarWindowSync();
      await refreshPanes(pane);
    },

    /** Show `windowStart` to `windowEnd` freshly read from the database, and reload other split panes' windows. */
    async refreshWindow(
      windowStart: Temporal.PlainDate,
      windowEnd: Temporal.PlainDate,
    ): Promise<void> {
      await refreshPanes(pane, { start: windowStart, end: windowEnd });
    },

    async loadPomodoroSchedulerEvents(
      windowStart: Temporal.PlainDate,
      windowEnd: Temporal.PlainDate,
    ): Promise<CalendarEvent[]> {
      return loadPomodoroSchedulerEventsFromDb(windowStart, windowEnd, indexVersion);
    },

    /**
     * Fetch just the fields the event panel needs for first paint. This is
     * intentionally lighter than `loadFullEvent`: no alarms and no recurring
     * override mirrors. Results are cached until the next calendar mutation,
     * and event tiles prefetch this on pointer hover / pointer down.
     */
    async loadPanelEvent(id: string): Promise<CalendarEvent | undefined> {
      return loadPanelEvent(id);
    },

    prefetchPanelEvent(id: string): void {
      prefetchPanelEvent(id);
    },

    /**
     * Fetch the full DB row for one event id and return a fully populated
     * `CalendarEvent`. The render path holds only a slim subset of columns in
     * the current window. Heavy reads retain alarms and override mirrors;
     * export uses a consistent native snapshot and Undo uses a native preimage.
     */
    async loadFullEvent(id: string): Promise<CalendarEvent | undefined> {
      return loadFullEvent(id);
    },

    /**
     * Resolve an event (possibly a recurring instance) to its DB-backed template.
     * Returns the template event, or undefined if not found.
     */
    getTemplate(event: CalendarEvent): CalendarEvent | undefined {
      return resolveToTemplate(event);
    },

    /**
     * Insert or update a batch of events into a target calendar, deduplicated
     * by (calendar_id, source_uid). Newer revisions (higher SEQUENCE) win;
     * equal SEQUENCE counts as an update so re-importing the same file leaves
     * the DB clean. Child rows (attendees, alarms, overrides) are replaced.
     *
     * The whole batch ships as a typed payload to the Rust
     * `calendar_bulk_import` command. Rust deduplicates by UID, compares
     * SEQUENCE, replaces child rows, and commits once.
     */
    async bulkImport(
      events: CalendarEvent[],
      targetCalendarId: string,
      options: CalendarBulkImportOptions = {},
    ): Promise<IcsImportSummary> {
      const result = await bulkImportCalendarEvents(events, targetCalendarId, options);
      if (!result.applied) return result.summary;

      totalEventCount += result.added;
      if (result.refreshWindow) {
        await refreshPanes(pane);
      }
      publishCalendarWindowSync();
      return result.summary;
    },

    /**
     * Serialize every event of `calendar` into a `.ics` string ready to write
     * to disk. Rust reads the calendar, full events, and preservation in one
     * bounded SQLite snapshot; the frontend owns iCalendar serialization.
     */
    async exportCalendarAsIcs(calendar: Calendar): Promise<string> {
      return exportCalendarIcs(calendar);
    },

  };
  return store;
}

export type CalendarWindowStore = ReturnType<typeof createCalendarWindowStore>;

// Both exist from the start and share one window cache, so a change committed through either reloads both.
const stores: Record<WorkspacePaneScope, CalendarWindowStore> = {
  primary: createCalendarWindowStore({ bootsWithApp: true }),
  secondary: createCalendarWindowStore({ bootsWithApp: false }),
};

registerCalendarEventProjectAssignmentHandler((assignments) =>
  getCalendar().applyProjectAssignments(assignments));

// An event mention resolves its title from the events the primary window holds, so a rename shows when it renders.
registerNotesMentionLabelSource("calendar_event", (eventId) =>
  stores.primary.sourceEvents.find((event) => event.id === eventId)?.title);

// Sync recovery can restore events and calendars outside the Calendar, so the open windows reload.
onCalendarSyncChanged(() => {
  calendarConflicts.invalidate();
  stores.primary.acceptNativeEdit();
  stores.primary.refreshCurrentWindow().catch((error: unknown) => {
    console.warn("[calendar] reload after sync recovery failed", error);
  });
});

function storeFor(scope: WorkspacePaneScope): CalendarWindowStore {
  initCalendarWindowSync(() => {
    calendarConflicts.invalidate();
    return refreshPanes(panes[0]);
  });
  return stores[scope];
}

/**
 * The window's primary Calendar store, the one the app boots and every Calendar outside a split view shows
 * through. Changes committed through it reload the windows of both split panes.
 */
export function getCalendar(): CalendarWindowStore {
  return storeFor("primary");
}

/** The Calendar store a split pane scope shows through. */
export function getCalendarStore(scope: WorkspacePaneScope): CalendarWindowStore {
  return storeFor(scope);
}

/** The Calendar store of the calling view's split pane. Call during component initialization. */
export function useCalendar(): CalendarWindowStore {
  return storeFor(getWorkspacePaneScope());
}
