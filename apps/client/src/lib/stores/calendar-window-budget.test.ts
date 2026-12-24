import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { CalendarEvent, CalendarViewMode } from "$lib/calendar/types";
import { addDays, computeViewWindow } from "$lib/calendar/utils";
import { adjacentCalendarWindowRequests } from "$lib/stores/calendar/window-prefetch";
import {
  loadNativeCalendarWindow,
  type MappedNativeCalendarWindow,
} from "$lib/stores/calendar/native-window";
import { mark } from "./perf-log.svelte";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("$lib/stores/calendar/native-window", async (original) => ({
  ...await original<typeof import("$lib/stores/calendar/native-window")>(), loadNativeCalendarWindow: vi.fn(),
}));
vi.mock("$lib/stores/calendar/window-sync", () => ({ initCalendarWindowSync: vi.fn(), publishCalendarWindowSync: vi.fn() }));
vi.mock("./perf-log.svelte", () => ({ mark: vi.fn() }));
vi.mock("$lib/stores/preferences.svelte", () => ({ getPreferences: () => ({ calendarViewMode: "week" }) }));

/** Density of a busy year: single events a day, recurring series every window carries, and their occurrences a day. */
interface Density {
  singlesPerDay: number;
  series: number;
  seriesOccurrencesPerDay: number;
}
const BUSY_YEAR: Density = { singlesPerDay: 17, series: 40, seriesOccurrencesPerDay: 10 };
const TEN_YEARS: Density = { singlesPerDay: 17, series: 400, seriesOccurrencesPerDay: 60 };
const TODAY = new Date(2026, 5, 10, 12);

function rows(count: number, date: string): CalendarEvent[] {
  return Array.from({ length: count }, (_, index) => ({
    id: `${date}-${index}`, title: "Event", start: `${date} 09:00`, end: `${date} 10:00`,
    timezone: "UTC", calendarId: "calendar",
  }));
}

function windowOf(density: Density, request: { windowStartDate: string; windowEndDate: string }): MappedNativeCalendarWindow {
  const start = request.windowStartDate;
  const days = Math.round((Date.parse(request.windowEndDate) - Date.parse(start)) / 86_400_000) + 1;
  return {
    sourceEvents: rows(density.series + density.singlesPerDay * days, start),
    windowEvents: rows((density.singlesPerDay + density.seriesOccurrencesPerDay) * days, start),
    totalEventCount: null, diagnostics: [], omittedTemplateCount: 0,
  };
}

/** The rows every cached window held together after each load. */
function cachedRowCounts(): number[] {
  return vi.mocked(mark).mock.calls.flatMap(([name, values]) =>
    name === "window.cache-put" && typeof values?.cachedRows === "number" ? [values.cachedRows] : []);
}

function step(date: Date, mode: CalendarViewMode, direction: 1 | -1): Date {
  if (mode === "month") return new Date(date.getFullYear(), date.getMonth() + direction, 1, 12);
  return addDays(date, (mode === "week" ? 7 : 1) * direction);
}

describe("Calendar window cache during navigation", () => {
  beforeEach(() => {
    vi.resetModules();
    vi.clearAllMocks();
    vi.useFakeTimers({ toFake: ["Date"], now: TODAY });
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  /** Opens a date the way the view does: ready the window, show it, and prefetch the other views of that date. */
  async function navigator(density: Density) {
    vi.mocked(loadNativeCalendarWindow).mockImplementation(async (request) => windowOf(density, request));
    const { getCalendar, CALENDAR_WINDOW_ROW_BUDGET } = await import("./calendar.svelte");
    const store = getCalendar();
    async function open(date: Date, mode: CalendarViewMode): Promise<void> {
      const target = computeViewWindow(date, mode);
      await store.ensureWindowReady(target.start, target.end);
      await store.loadWindow(target.start, target.end);
      await settle();
      store.prefetchWindows((["day", "workweek", "week", "month"] as const).map((view) => computeViewWindow(date, view)));
      await settle();
    }
    async function settle(): Promise<void> {
      for (let round = 0; round < 8; round++) {
        await new Promise((resolve) => setTimeout(resolve, 0));
        await store.whenWindowIdle();
      }
    }
    return { store, open, budget: CALENDAR_WINDOW_ROW_BUDGET };
  }

  it("stays under the row budget over 60 steps and keeps the neighbours and today at hand", async () => {
    const { store, open, budget } = await navigator(BUSY_YEAR);
    let date = TODAY;
    await open(date, "week");
    const path: readonly [CalendarViewMode, 1 | -1, number][] = [
      ["week", 1, 20], ["month", 1, 15], ["month", -1, 10], ["day", 1, 15],
    ];
    for (const [mode, direction, steps] of path) {
      for (let index = 0; index < steps; index++) {
        date = step(date, mode, direction);
        await open(date, mode);
        const shown = computeViewWindow(date, mode);
        for (const neighbour of adjacentCalendarWindowRequests(shown.start, shown.end)) {
          expect(store.hasWindow(neighbour.start, neighbour.end)).toBe(true);
        }
        for (const view of ["day", "workweek", "week", "month"] as const) {
          const today = computeViewWindow(TODAY, view);
          expect(store.hasWindow(today.start, today.end)).toBe(true);
        }
      }
    }
    const most = Math.max(...cachedRowCounts());
    console.info(`[bench] CA6 rows cached over 60 steps: ${most}, loads ${vi.mocked(loadNativeCalendarWindow).mock.calls.length}`);
    expect(most).toBeLessThanOrEqual(budget);
  }, 30_000);

  it("loads no window twice while stepping one way, even when a month alone takes half the budget", async () => {
    const { open } = await navigator(TEN_YEARS);
    let date = TODAY;
    await open(date, "week");
    for (let index = 0; index < 12; index++) {
      date = step(date, "week", 1);
      await open(date, "week");
    }
    const requests = vi.mocked(loadNativeCalendarWindow).mock.calls.map(([request]) =>
      `${request.windowStartDate}..${request.windowEndDate}`);
    expect(new Set(requests).size).toBe(requests.length);
  }, 30_000);

  it("shows the window just left again without a read", async () => {
    const { open } = await navigator(BUSY_YEAR);
    const next = step(TODAY, "month", 1);
    await open(TODAY, "month");
    await open(next, "month");
    vi.mocked(loadNativeCalendarWindow).mockClear();
    await open(TODAY, "month");
    expect(loadNativeCalendarWindow).not.toHaveBeenCalled();
  });
});
