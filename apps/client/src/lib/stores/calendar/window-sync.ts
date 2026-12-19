import { listenSyncApplied } from "$lib/api/sync";
import { listenForCalendarSyncChanges, touchesCalendar } from "$lib/calendar/sync-events";
import { coalesceRefresh } from "$lib/sync/refresh-coalescer";
import {
  createWindowSyncEnvelope,
  isForeignWindowSyncEnvelope,
  isWindowSyncEnvelope,
} from "$lib/windows/sync";
import {
  emitWindowSync,
  listenWindowSync,
} from "$lib/windows/sync-transport";

const CALENDAR_WINDOW_SYNC_EVENT = "calendar-window-sync";

interface CalendarWindowSyncPayload {
  kind: "data-changed";
}

let calendarSyncInitialized = false;

function isCalendarWindowSyncPayload(value: unknown): value is CalendarWindowSyncPayload {
  if (typeof value !== "object" || value === null) return false;
  const record = value as Record<string, unknown>;
  return record.kind === "data-changed";
}

export function publishCalendarWindowSync(): void {
  emitWindowSync(
    CALENDAR_WINDOW_SYNC_EVENT,
    createWindowSyncEnvelope<CalendarWindowSyncPayload>({ kind: "data-changed" }),
  ).catch((err) => console.warn("calendar window sync failed", err));
}

/** Reloads this window after another window or an enrolled device changes Calendar rows. */
export function initCalendarWindowSync(reloadCurrentWindow: () => Promise<void>): void {
  if (calendarSyncInitialized) return;
  calendarSyncInitialized = true;
  const reload = (): void => {
    reloadCurrentWindow().catch((err) => {
      console.warn("calendar window sync reload failed", err);
    });
  };
  listenWindowSync<unknown>(CALENDAR_WINDOW_SYNC_EVENT, (event) => {
    const envelope = event.payload;
    if (!isWindowSyncEnvelope(envelope, isCalendarWindowSyncPayload)) return;
    if (!isForeignWindowSyncEnvelope(envelope)) return;
    reload();
  }).catch((err) => console.warn("calendar window sync listener failed", err));
  // A catch-up applies a burst of notices; the first reloads at once and the rest fold into one more reload.
  const reloadReplicated = coalesceRefresh(reloadCurrentWindow, (err) => {
    console.warn("calendar window sync reload failed", err);
  });
  listenSyncApplied((tables) => {
    if (touchesCalendar(tables)) reloadReplicated();
  }).catch((err) => console.warn("calendar sync notice listener failed", err));
  listenForCalendarSyncChanges(reload)
    .catch((err) => console.warn("calendar listener for changes made outside it failed", err));
}
