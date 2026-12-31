import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createPersistedPomodoroSegmentsController } from "./persisted-segments.svelte";
import { createPresetPomodoroConfig } from "$lib/pomodoro/rhythm";
import type { CalendarEvent } from "$lib/calendar/types";
import type { FocusActivitySegment, FocusOtherDeviceActivity } from "$lib/pomodoro/device-activity";

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  applied: [] as ((tables: string[]) => void)[],
  stop: vi.fn(),
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: mocks.invoke }));
vi.mock("$lib/api/sync", async (importOriginal) => ({
  ...await importOriginal<typeof import("$lib/api/sync")>(),
  listenSyncApplied: async (onApplied: (tables: string[]) => void) => {
    mocks.applied.push(onApplied);
    return mocks.stop;
  },
}));
vi.mock("$lib/api/db", () => ({ dbUrl: () => "sqlite:active", ensureDbUrl: async () => "sqlite:active" }));

const target = { mode: "week" as const, date: new Date(2026, 4, 4) };
const event: CalendarEvent = {
  id: "source::2026-05-04", title: "Focus", start: "2026-05-04 09:00", end: "2026-05-04 10:00",
  timezone: "UTC", calendarId: "local", pomodoroConfig: createPresetPomodoroConfig("deep"),
};
const row = {
  id: "segment", event_id: event.id, event_date: "2026-05-03", run_id: "run", rhythm_position: 1,
  phase: "focus", status: "completed", planned_start: "2026-05-04T09:00:00Z",
  planned_end: "2026-05-04T09:25:00Z", actual_start: "2026-05-04T09:00:00Z",
  actual_end: "2026-05-04T09:25:00Z", pauses: [],
};

function controller() {
  return createPersistedPomodoroSegmentsController({
    getSegmentVersion: () => 1,
    visibleStoreEventsForWindow: () => [event],
  });
}

beforeEach(() => {
  mocks.invoke.mockReset();
  mocks.stop.mockReset();
  mocks.applied.length = 0;
  vi.spyOn(console, "warn").mockImplementation(() => {});
});
afterEach(() => vi.restoreAllMocks());

describe("Calendar recorded Focus timeline", () => {
  it("allows navigation to an oversized history while showing its unavailable state", async () => {
    mocks.invoke.mockRejectedValueOnce(new Error("Focus Calendar segments exceed their row budget"))
      .mockResolvedValueOnce([row]);
    const history = controller();
    const failed = await history.ensureForTarget(target);
    history.applySnapshot(failed);
    expect(history.unavailable).toBe(true);
    expect(history.byEvent.size).toBe(0);

    const retried = await history.ensureForTarget(target);
    history.applySnapshot(retried);
    expect(history.unavailable).toBe(false);
    expect(history.byEvent.get(event.id)).toHaveLength(1);
    expect(mocks.invoke).toHaveBeenCalledTimes(2);
    expect(mocks.invoke).toHaveBeenCalledWith("pomodoro_load_segments_for_events", {
      dbUrl: "sqlite:active", eventIds: [event.id],
    });
  });

  it("treats malformed native history as unavailable rather than displaying inferred evidence", async () => {
    mocks.invoke.mockResolvedValueOnce([{ ...row, phase: "unknown" }]);
    const history = controller();
    history.applySnapshot(await history.ensureForTarget(target));
    expect(history.unavailable).toBe(true);
    expect(history.byEvent.size).toBe(0);
    history.applySnapshot(await history.ensureForTarget({ ...target, mode: "month" }));
    expect(history.unavailable).toBe(false);
    expect(mocks.invoke).toHaveBeenCalledOnce();
  });

  it("discards a failed older refresh after a newer target has loaded", async () => {
    let reject!: (error: Error) => void;
    mocks.invoke.mockImplementationOnce(() => new Promise<unknown>((_, fail) => { reject = fail; }))
      .mockResolvedValueOnce([row]);
    const history = controller();
    history.refreshForTarget(target);
    history.refreshForTarget({ ...target, mode: "day" });
    await vi.waitFor(() => expect(history.byEvent.get(event.id)).toHaveLength(1));
    reject(new Error("Old request failed"));
    await vi.waitFor(() => expect(console.warn).toHaveBeenCalledOnce());
    expect(history.unavailable).toBe(false);
    expect(history.byEvent.get(event.id)).toHaveLength(1);
  });

  it("reads history and the runs of other devices again when sync applies Focus changes", async () => {
    const segment: FocusActivitySegment = {
      id: "laptop-segment", eventDate: "2026-05-04", rhythmPosition: 1, phase: "focus", status: "active",
      plannedStartMs: 1_000, plannedEndMs: 61_000, actualStartMs: 1_000, actualEndMs: null,
      chosenDurationMs: 60_000, pauses: [],
    };
    const laptop: FocusOtherDeviceActivity = {
      device: { deviceId: "laptop", deviceLabel: "Laptop", ownDevice: false },
      state: "focus", occurrenceId: event.id, eventTitle: "Focus", phaseStartedAtMs: 1_000, phaseEndsAtMs: 61_000,
      expiresAtMs: 90_000, updatedAtMs: 1_000, runId: "run", segment, released: false,
    };
    const activityReads = [async () => [], async () => [laptop], async () => { throw new Error("Busy"); }];
    let segmentReads = 0;
    mocks.invoke.mockImplementation(async (command: string) => {
      if (command === "focus_device_activity") return activityReads.shift()?.();
      segmentReads += 1;
      return [row];
    });
    const timeline = [{
      id: event.id, startMs: 0, endMs: 3_600_000, startMinute: 540, endMinute: 600,
      config: createPresetPomodoroConfig("deep"),
    }];
    const history = controller();
    const drawnSegment = () => history.otherDeviceRun?.(timeline, 31_000)?.segments[0].id;
    const stop = history.followOtherDevices();
    await vi.waitFor(() => expect(history.otherDeviceRun).toBeDefined());
    expect(drawnSegment()).toBeUndefined();
    history.applySnapshot(await history.ensureForTarget(target));
    const version = history.historyVersion;

    mocks.applied[0](["calendar_events"]);
    expect(history.historyVersion).toBe(version);

    mocks.applied[0](["focus"]);
    expect(history.historyVersion).not.toBe(version);
    await vi.waitFor(() => expect(drawnSegment()).toBe("laptop-segment"));
    await history.ensureForTarget(target);
    expect(segmentReads).toBe(2);

    mocks.applied[0](["focus"]);
    await vi.waitFor(() => expect(drawnSegment()).toBeUndefined());

    const last = history.historyVersion;
    stop();
    mocks.applied[0](["focus"]);
    expect(history.historyVersion).toBe(last);
    expect(mocks.stop).toHaveBeenCalledOnce();
  });
});
