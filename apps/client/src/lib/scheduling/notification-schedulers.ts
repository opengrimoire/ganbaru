import { Temporal } from "@js-temporal/polyfill";
import type { ProjectTaskReminder } from "$lib/api/project-task-reminders";
import type { CalendarEvent } from "$lib/calendar/types";
import { parseCalendarDate } from "$lib/calendar/utils";
import {
  notesMentionNotificationDueAtMs,
  notesMentionNotificationIsDue,
  type NotesMentionNotificationPreferenceSnapshot,
} from "$lib/notes/collaboration/mention-notifications";
import type { NotesMentionNotification } from "$lib/notes/types";
import type { QuickNoteUpcomingReminder } from "$lib/quick-notes/types";
import { dateReminderDueAtMs } from "$lib/utils/date-reminders";
import {
  createLifecycleScheduler,
  systemSchedulerClock,
  type LifecycleScheduler,
  type SchedulerClock,
} from "./lifecycle-scheduler";

const EVENT_STARTUP_CATCH_UP_MS = 2_500;
const NOTES_DELIVERY_RETRY_MS = 60_000;
/** How long after its time a Quick note reminder whose delivery failed is still retried. */
const QUICK_NOTE_REMINDER_RETRY_WINDOW_MS = 15 * 60_000;

export type NotificationSchedulerController = LifecycleScheduler;

export interface EventNotificationDelivery {
  readonly event: CalendarEvent;
  readonly minutesBefore: number;
  readonly deadlineMs: number;
}

interface EventNotificationSchedulerOptions {
  readonly clock?: SchedulerClock;
  readonly getEvents: () => readonly CalendarEvent[] | Promise<readonly CalendarEvent[]>;
  /** When the occurrences `getEvents` returns go stale on their own, such as a window moving to the next day. */
  readonly nextRefreshMs?: (nowMs: number) => number | null;
  readonly deliver: (delivery: EventNotificationDelivery) => void | Promise<void>;
  readonly onError?: (error: unknown) => void;
}

function eventNotificationKey(event: CalendarEvent, minutesBefore: number): string {
  return `${event.id}::${event.start}::${minutesBefore}`;
}

/** Schedules calendar notifications at their exact next in-memory deadline. */
export function createEventNotificationScheduler(
  options: EventNotificationSchedulerOptions,
): NotificationSchedulerController {
  const clock = options.clock ?? systemSchedulerClock;
  const delivered = new Set<string>();
  const retry = new Set<string>();
  let lastCheckMs: number | null = null;

  return createLifecycleScheduler({
    clock,
    onError: options.onError,
    errorRetryMs: 60_000,
    run: async (context) => {
      const events = await options.getEvents();
      if (!context.isCurrent()) return null;
      const nowMs = clock.now();
      const previousCheckMs = lastCheckMs === null
        ? nowMs - EVENT_STARTUP_CATCH_UP_MS
        : Math.min(lastCheckMs, nowMs);
      lastCheckMs = nowMs;
      let nextDeadlineMs = options.nextRefreshMs?.(nowMs) ?? null;
      const due: EventNotificationDelivery[] = [];
      const dueKeys = new Set<string>();

      for (const event of events) {
        if (!event.notifications || event.notifications.length === 0) continue;
        const startMs = parseCalendarDate(event.start).getTime();
        if (!Number.isFinite(startMs)) continue;
        for (const minutesBefore of event.notifications) {
          const key = eventNotificationKey(event, minutesBefore);
          if (delivered.has(key) || dueKeys.has(key)) continue;
          const deadlineMs = startMs - minutesBefore * 60_000;
          if (deadlineMs <= nowMs && (deadlineMs > previousCheckMs || retry.has(key))) {
            dueKeys.add(key);
            due.push({ event, minutesBefore, deadlineMs });
          } else if (deadlineMs > nowMs) {
            nextDeadlineMs = nextDeadlineMs === null
              ? deadlineMs
              : Math.min(nextDeadlineMs, deadlineMs);
          }
        }
      }

      for (const delivery of due) {
        if (!context.isCurrent()) return null;
        const key = eventNotificationKey(delivery.event, delivery.minutesBefore);
        try {
          await options.deliver(delivery);
          delivered.add(key);
          retry.delete(key);
        } catch (error) {
          retry.add(key);
          throw error;
        }
      }
      return nextDeadlineMs;
    },
  });
}

interface NotesNotificationSchedulerOptions {
  readonly clock?: SchedulerClock;
  readonly listPending: () => Promise<readonly NotesMentionNotification[]>;
  readonly getPreferences: () => NotesMentionNotificationPreferenceSnapshot;
  readonly deliver: (notification: NotesMentionNotification) => Promise<void>;
  /** Retires a muted notification without showing it. */
  readonly dismiss: (notification: NotesMentionNotification) => Promise<void>;
  readonly onError?: (error: unknown) => void;
  readonly onDeliveryError?: (error: unknown) => void;
}

/** Schedules the next pending Notes notification without a polling interval. */
export function createNotesNotificationScheduler(
  options: NotesNotificationSchedulerOptions,
): NotificationSchedulerController {
  const clock = options.clock ?? systemSchedulerClock;
  const delivered = new Set<string>();

  return createLifecycleScheduler({
    clock,
    onError: options.onError,
    errorRetryMs: NOTES_DELIVERY_RETRY_MS,
    run: async (context) => {
      const pending = await options.listPending();
      if (!context.isCurrent()) return null;
      const pendingIds = new Set(pending.map((notification) => notification.id));
      for (const id of delivered) {
        if (!pendingIds.has(id)) delivered.delete(id);
      }

      const nowMs = clock.now();
      const preferences = options.getPreferences();
      let nextDeadlineMs: number | null = null;
      let retryRequired = false;

      for (const notification of pending) {
        if (delivered.has(notification.id)) continue;
        const dueAtMs = notesMentionNotificationDueAtMs(notification);
        if (dueAtMs === null) continue;
        // Muted pages and discussions retire their notifications when due, so unmuting later cannot replay them.
        const isDueAt = (atMs: number) => notification.suppressed
          ? dueAtMs <= atMs
          : notesMentionNotificationIsDue(notification, preferences, { nowMs: atMs });
        if (isDueAt(nowMs)) {
          if (!context.isCurrent()) return null;
          delivered.add(notification.id);
          try {
            await (notification.suppressed ? options.dismiss : options.deliver)(notification);
          } catch (error) {
            delivered.delete(notification.id);
            retryRequired = true;
            options.onDeliveryError?.(error);
          }
        } else if (dueAtMs > nowMs) {
          const enabledAtDeadline = isDueAt(dueAtMs);
          if (enabledAtDeadline) {
            nextDeadlineMs = nextDeadlineMs === null
              ? dueAtMs
              : Math.min(nextDeadlineMs, dueAtMs);
          }
        }
      }

      if (retryRequired) {
        const retryAtMs = nowMs + NOTES_DELIVERY_RETRY_MS;
        nextDeadlineMs = nextDeadlineMs === null
          ? retryAtMs
          : Math.min(nextDeadlineMs, retryAtMs);
      }
      return nextDeadlineMs;
    },
  });
}

export interface ProjectTaskReminderDelivery {
  readonly reminder: ProjectTaskReminder;
  readonly deadlineMs: number;
}

interface ProjectTaskReminderSchedulerOptions {
  readonly clock?: SchedulerClock;
  /** Lists the reminders of task dates on or after a `YYYY-MM-DD` day. */
  readonly listUpcoming: (fromDate: string) => Promise<readonly ProjectTaskReminder[]>;
  readonly deliver: (delivery: ProjectTaskReminderDelivery) => Promise<void>;
  readonly getTimeZone?: () => string;
  readonly onError?: (error: unknown) => void;
}

function systemTimeZone(): string {
  return Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC";
}

function projectTaskReminderKey(reminder: ProjectTaskReminder): string {
  return [reminder.taskId, reminder.anchor, reminder.date, reminder.time ?? "", reminder.minutesBefore].join("::");
}

/**
 * Schedules task date reminders at their exact next deadline. Like Calendar notifications, a reminder whose deadline
 * passed while the app was closed is not replayed.
 */
export function createProjectTaskReminderScheduler(
  options: ProjectTaskReminderSchedulerOptions,
): NotificationSchedulerController {
  const clock = options.clock ?? systemSchedulerClock;
  const getTimeZone = options.getTimeZone ?? systemTimeZone;
  const delivered = new Set<string>();
  const retry = new Set<string>();
  let lastCheckMs: number | null = null;

  return createLifecycleScheduler({
    clock,
    onError: options.onError,
    errorRetryMs: NOTES_DELIVERY_RETRY_MS,
    run: async (context) => {
      const timeZone = getTimeZone();
      const today = Temporal.Instant.fromEpochMilliseconds(clock.now()).toZonedDateTimeISO(timeZone).toPlainDate();
      const reminders = await options.listUpcoming(today.toString());
      if (!context.isCurrent()) return null;

      const nowMs = clock.now();
      const previousCheckMs = lastCheckMs === null
        ? nowMs - EVENT_STARTUP_CATCH_UP_MS
        : Math.min(lastCheckMs, nowMs);
      lastCheckMs = nowMs;
      const listedKeys = new Set(reminders.map(projectTaskReminderKey));
      for (const key of delivered) {
        if (!listedKeys.has(key)) delivered.delete(key);
      }
      for (const key of retry) {
        if (!listedKeys.has(key)) retry.delete(key);
      }

      let nextDeadlineMs: number | null = null;
      const due: ProjectTaskReminderDelivery[] = [];
      for (const reminder of reminders) {
        const key = projectTaskReminderKey(reminder);
        if (delivered.has(key)) continue;
        const deadlineMs = dateReminderDueAtMs(reminder.date, reminder.time, reminder.minutesBefore, timeZone);
        if (deadlineMs === null) continue;
        if (deadlineMs <= nowMs && (deadlineMs > previousCheckMs || retry.has(key))) {
          due.push({ reminder, deadlineMs });
        } else if (deadlineMs > nowMs) {
          nextDeadlineMs = nextDeadlineMs === null ? deadlineMs : Math.min(nextDeadlineMs, deadlineMs);
        }
      }

      for (const delivery of due) {
        if (!context.isCurrent()) return null;
        const key = projectTaskReminderKey(delivery.reminder);
        try {
          await options.deliver(delivery);
          delivered.add(key);
          retry.delete(key);
        } catch (error) {
          retry.add(key);
          throw error;
        }
      }

      return nextDeadlineMs;
    },
  });
}

export interface QuickNoteReminderDelivery {
  readonly reminder: QuickNoteUpcomingReminder;
  readonly deadlineMs: number;
}

interface QuickNoteReminderSchedulerOptions {
  readonly clock?: SchedulerClock;
  /** Lists the reminders of notes outside Trash at or after an instant, earliest first. */
  readonly listUpcoming: (fromMs: number) => Promise<readonly QuickNoteUpcomingReminder[]>;
  readonly deliver: (delivery: QuickNoteReminderDelivery) => Promise<void>;
  readonly onError?: (error: unknown) => void;
}

function quickNoteReminderKey(reminder: QuickNoteUpcomingReminder): string {
  return `${reminder.noteId}::${reminder.remindAtMs}`;
}

/**
 * Schedules Quick note reminders at their exact time. Like Calendar notifications, a reminder whose time passed while
 * the app was closed is not replayed, and one whose delivery fails is retried each minute for a quarter of an hour.
 */
export function createQuickNoteReminderScheduler(
  options: QuickNoteReminderSchedulerOptions,
): NotificationSchedulerController {
  const clock = options.clock ?? systemSchedulerClock;
  const delivered = new Set<string>();
  /** Reminders found due but not delivered yet, by key, with their time, so the next run still reaches them. */
  const retry = new Map<string, number>();
  let lastCheckMs: number | null = null;

  return createLifecycleScheduler({
    clock,
    onError: options.onError,
    errorRetryMs: NOTES_DELIVERY_RETRY_MS,
    run: async (context) => {
      const startMs = clock.now();
      const previousCheckMs = lastCheckMs === null
        ? startMs - EVENT_STARTUP_CATCH_UP_MS
        : Math.min(lastCheckMs, startMs);
      const fromMs = Math.min(previousCheckMs, ...retry.values());
      const reminders = await options.listUpcoming(Math.max(1, fromMs));
      if (!context.isCurrent()) return null;

      const nowMs = clock.now();
      lastCheckMs = nowMs;
      const listedKeys = new Set(reminders.map(quickNoteReminderKey));
      for (const key of delivered) {
        if (!listedKeys.has(key)) delivered.delete(key);
      }
      for (const [key, remindAtMs] of retry) {
        if (!listedKeys.has(key) || nowMs - remindAtMs > QUICK_NOTE_REMINDER_RETRY_WINDOW_MS) retry.delete(key);
      }

      let nextDeadlineMs: number | null = null;
      const due: QuickNoteReminderDelivery[] = [];
      for (const reminder of reminders) {
        const key = quickNoteReminderKey(reminder);
        if (delivered.has(key)) continue;
        const deadlineMs = reminder.remindAtMs;
        if (deadlineMs <= nowMs && (deadlineMs > previousCheckMs || retry.has(key))) {
          due.push({ reminder, deadlineMs });
        } else if (deadlineMs > nowMs) {
          nextDeadlineMs = nextDeadlineMs === null ? deadlineMs : Math.min(nextDeadlineMs, deadlineMs);
        }
      }

      // Every due reminder stays held until it is delivered, so a run superseded midway leaves the rest to the next one.
      for (const delivery of due) retry.set(quickNoteReminderKey(delivery.reminder), delivery.deadlineMs);
      // A failed delivery waits for its own retry, so it never holds back the reminders after it.
      for (const delivery of due) {
        if (!context.isCurrent()) return null;
        const key = quickNoteReminderKey(delivery.reminder);
        try {
          await options.deliver(delivery);
          delivered.add(key);
          retry.delete(key);
        } catch (error) {
          options.onError?.(error);
          const retryAtMs = clock.now() + NOTES_DELIVERY_RETRY_MS;
          if (retryAtMs - delivery.deadlineMs > QUICK_NOTE_REMINDER_RETRY_WINDOW_MS) {
            retry.delete(key);
          } else {
            nextDeadlineMs = nextDeadlineMs === null ? retryAtMs : Math.min(nextDeadlineMs, retryAtMs);
          }
        }
      }

      return nextDeadlineMs;
    },
  });
}
