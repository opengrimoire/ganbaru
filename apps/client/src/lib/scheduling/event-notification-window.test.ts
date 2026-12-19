import { Temporal } from "@js-temporal/polyfill";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { CalendarEvent } from "$lib/calendar/types";
import { parseCalendarDate } from "$lib/calendar/utils";
import type { MappedNativeCalendarWindow, NativeCalendarWindowRequest } from "$lib/stores/calendar/native-window";
import { createEventNotificationWindow } from "./event-notification-window";
import { createEventNotificationScheduler } from "./notification-schedulers";

const ZONE = "America/New_York";
const NOW = Temporal.ZonedDateTime.from("2026-12-15T08:50:00[America/New_York]");

function reminder(start: string): CalendarEvent {
  return {
    id: `event-${start}`,
    title: "Standup",
    start,
    end: start,
    timezone: ZONE,
    calendarId: "calendar",
    notifications: [5],
  };
}

function nativeRead(events: CalendarEvent[]) {
  return vi.fn(async (
    _request: NativeCalendarWindowRequest,
    _purpose?: string,
  ): Promise<MappedNativeCalendarWindow> => ({
    sourceEvents: events,
    windowEvents: events,
    totalEventCount: null,
    diagnostics: [],
    omittedTemplateCount: 0,
  }));
}

afterEach(() => {
  vi.useRealTimers();
});

describe("event notification window", () => {
  it("reads today's reminders natively whatever month the grid shows", async () => {
    // Event times are wall times of the process zone, so the clock follows the event.
    const start = "2026-12-15 12:00";
    const nowMs = parseCalendarDate(start).getTime() - 10 * 60_000;
    const today = Temporal.Instant.fromEpochMilliseconds(nowMs).toZonedDateTimeISO(ZONE).toPlainDate();
    vi.useFakeTimers({ now: nowMs });
    const load = nativeRead([reminder(start)]);
    const window = createEventNotificationWindow({ zone: () => ZONE, load });
    const deliver = vi.fn();
    const scheduler = createEventNotificationScheduler({
      getEvents: () => window.events(),
      nextRefreshMs: (nowMs) => window.nextRolloverMs(nowMs),
      deliver,
    });

    scheduler.setEnabled(true);
    await vi.advanceTimersByTimeAsync(0);
    expect(load).toHaveBeenCalledWith({
      windowStartDate: today.subtract({ days: 1 }).toString(),
      windowEndDate: today.add({ days: 7 }).toString(),
      renderZone: ZONE,
      includeTotalEventCount: false,
    }, "notifications");
    expect(deliver).not.toHaveBeenCalled();

    await vi.advanceTimersByTimeAsync(5 * 60_000);
    expect(deliver).toHaveBeenCalledOnce();
    scheduler.dispose();
  });

  it("reads again only after a Calendar change or a new day", async () => {
    vi.useFakeTimers({ now: NOW.epochMilliseconds });
    const load = nativeRead([]);
    const window = createEventNotificationWindow({ zone: () => ZONE, load });

    await window.events();
    await window.events();
    expect(load).toHaveBeenCalledOnce();

    window.invalidate();
    await window.events();
    expect(load).toHaveBeenCalledTimes(2);

    vi.setSystemTime(NOW.add({ days: 1 }).epochMilliseconds);
    await window.events();
    expect(load).toHaveBeenCalledTimes(3);
    expect(load.mock.lastCall?.[0].windowStartDate).toBe("2026-12-15");
  });

  it("reads again after a failed read", async () => {
    vi.useFakeTimers({ now: NOW.epochMilliseconds });
    const load = nativeRead([]);
    load.mockRejectedValueOnce(new Error("vault closed"));
    const window = createEventNotificationWindow({ zone: () => ZONE, load });

    await expect(window.events()).rejects.toThrow("vault closed");
    await expect(window.events()).resolves.toEqual([]);
    expect(load).toHaveBeenCalledTimes(2);
  });

  it("rolls over at the next local midnight", () => {
    const window = createEventNotificationWindow({ zone: () => ZONE, load: nativeRead([]) });
    expect(window.nextRolloverMs(NOW.epochMilliseconds)).toBe(
      Temporal.ZonedDateTime.from("2026-12-16T00:00:00[America/New_York]").epochMilliseconds,
    );
  });
});
