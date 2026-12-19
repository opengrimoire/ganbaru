/**
 * Answers for the native commands only Android has, for a mobile shell mounted where no Android
 * code runs: the counting benches under jsdom and the stability probe in a desktop web view.
 */
import { Temporal } from "@js-temporal/polyfill";
import type { IpcHandler } from "./ipc";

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
function emptyUsageProjection(vaultId: string): Record<string, unknown> {
  const today = Temporal.Now.plainDateISO("UTC");
  return {
    vaultId,
    localDate: today.toString(),
    weekStartLocalDate: today.subtract({ days: today.dayOfWeek - 1 }).toString(),
    updatedAt: `${today.toString()}T00:00:00.000Z`,
    totals: [],
    foregroundStatus: {
      available: false, appName: null, processName: null, processId: null, matchNames: [], reason: null,
    },
  };
}

/**
 * Handlers by command name. Scheduled notifications stay pending, as they do on a phone.
 *
 * @param vaultId Vault the usage projection belongs to.
 */
export function androidCommandHandlers(vaultId: string): Record<string, IpcHandler> {
  const queues: NativeQueues = { calendar: new Map(), quickNotes: new Map() };
  return {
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
    "plugin:ganbaru-mobile-notifications|reconcilePomodoroSchedule": () => null,
    distractions_mobile_update_copy: () => null,
    distractions_mobile_load_usage_projection: () => emptyUsageProjection(vaultId),
    "plugin:ganbaru-mobile-distractions|takeNotificationAction": () => ({ target: null }),
    // Android back handling registers its listener on every layer change once a place is switched.
    "plugin:app|registerListener": () => null,
    "plugin:app|register_listener": () => null,
    "plugin:app|remove_listener": () => null,
    "plugin:ganbaru-mobile-notifications|calendarChannelStatus": () => ({ exists: true, enabled: true, soundConfigured: true }),
    mobile_notification_exact_alarm_status: () => ({ apiLevel: 29, required: false, granted: true }),
  };
}
