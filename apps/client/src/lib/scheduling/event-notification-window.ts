import { Temporal } from "@js-temporal/polyfill";
import type { CalendarEvent } from "$lib/calendar/types";
import { localTimezone } from "$lib/stores/calendar/event-payloads";
import { loadNativeCalendarWindow } from "$lib/stores/calendar/native-window";

/** Days before today the desktop reminder window starts, so a reminder due at startup is still caught. */
const DAYS_BEFORE_TODAY = 1;
/** Days after today the desktop reminder window ends. */
const DAYS_AFTER_TODAY = 7;

/** Reads the occurrences desktop event reminders schedule from, independent of what the grid shows. */
export interface EventNotificationWindow {
  /** The occurrences from yesterday through a week ahead, read again only after a Calendar change or a new day. */
  events(): Promise<readonly CalendarEvent[]>;
  /** Drop the read occurrences after a Calendar change. */
  invalidate(): void;
  /** The instant the window moves to the next day, as epoch milliseconds. */
  nextRolloverMs(nowMs: number): number;
}

interface EventNotificationWindowOptions {
  readonly zone?: () => string;
  readonly load?: typeof loadNativeCalendarWindow;
}

/**
 * Create the native Notifications read behind the desktop event reminder scheduler.
 *
 * @param options Test seams for the zone and the native read.
 */
export function createEventNotificationWindow(
  options: EventNotificationWindowOptions = {},
): EventNotificationWindow {
  const zone = options.zone ?? localTimezone;
  const load = options.load ?? loadNativeCalendarWindow;
  let cached: { key: string; promise: Promise<readonly CalendarEvent[]> } | null = null;

  function events(): Promise<readonly CalendarEvent[]> {
    const renderZone = zone();
    const today = Temporal.Now.plainDateISO(renderZone);
    const start = today.subtract({ days: DAYS_BEFORE_TODAY }).toString();
    const end = today.add({ days: DAYS_AFTER_TODAY }).toString();
    const key = `${renderZone}:${start}:${end}`;
    if (cached?.key === key) return cached.promise;
    const promise = load({
      windowStartDate: start,
      windowEndDate: end,
      renderZone,
      includeTotalEventCount: false,
    }, "notifications").then((snapshot) => snapshot.windowEvents);
    const entry = { key, promise };
    cached = entry;
    promise.catch(() => {
      if (cached === entry) cached = null;
    });
    return promise;
  }

  function nextRolloverMs(nowMs: number): number {
    const renderZone = zone();
    const now = Temporal.Instant.fromEpochMilliseconds(nowMs).toZonedDateTimeISO(renderZone);
    return now.toPlainDate().add({ days: 1 }).toZonedDateTime(renderZone).epochMilliseconds;
  }

  return {
    events,
    invalidate: () => {
      cached = null;
    },
    nextRolloverMs,
  };
}
