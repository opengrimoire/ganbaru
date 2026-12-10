import { describe, expect, it, vi } from "vitest";
import type { ProjectTaskReminder } from "$lib/api/project-task-reminders";
import type { CalendarEvent } from "$lib/calendar/types";
import type { NotesMentionNotification } from "$lib/notes/types";
import type { SchedulerClock, SchedulerTimeout } from "./lifecycle-scheduler";
import {
  createEventNotificationScheduler,
  createNotesNotificationScheduler,
  createProjectTaskReminderScheduler,
  createQuickNoteReminderScheduler,
  type NotificationSchedulerController,
  type QuickNoteReminderDelivery,
} from "./notification-schedulers";

class FakeSchedulerClock implements SchedulerClock {
  private nextId = 1;
  private timers = new Map<number, { at: number; callback: () => void }>();

  constructor(private nowMs: number) {}

  now(): number {
    return this.nowMs;
  }

  setTimeout(callback: () => void, delayMs: number): SchedulerTimeout {
    const id = this.nextId++;
    this.timers.set(id, { at: this.nowMs + Math.max(0, delayMs), callback });
    return id as unknown as SchedulerTimeout;
  }

  clearTimeout(timeout: SchedulerTimeout): void {
    this.timers.delete(timeout as unknown as number);
  }

  jumpTo(nowMs: number): void {
    this.nowMs = nowMs;
  }

  async advanceTo(nowMs: number): Promise<void> {
    while (true) {
      const next = [...this.timers.entries()]
        .filter(([, timer]) => timer.at <= nowMs)
        .sort((left, right) => left[1].at - right[1].at || left[0] - right[0])[0];
      if (!next) break;
      const [id, timer] = next;
      this.timers.delete(id);
      this.nowMs = timer.at;
      timer.callback();
      await settleScheduler();
    }
    this.nowMs = nowMs;
    await settleScheduler();
  }
}

async function settleScheduler(): Promise<void> {
  for (let index = 0; index < 10; index += 1) await Promise.resolve();
}

function taskReminder(overrides: Partial<ProjectTaskReminder>): ProjectTaskReminder {
  return {
    taskId: "task-a",
    projectId: "project-a",
    projectName: "Launch",
    title: "Ship",
    anchor: "due",
    date: "2026-10-12",
    time: null,
    minutesBefore: 0,
    ...overrides,
  };
}

function calendarEvent(start: string): CalendarEvent {
  return {
    id: "event-a",
    title: "Plan",
    start,
    end: start,
    timezone: "UTC",
    calendarId: "calendar-a",
    notifications: [0],
  };
}

const notesPreferences = {
  mentionNotificationsEnabled: true,
  reminderNotificationsEnabled: true,
  userMentionNotificationsEnabled: true,
  taskMentionNotificationsEnabled: true,
};

function notesNotification(createdTime: string): NotesMentionNotification {
  return {
    object: "mention_notification",
    id: "notification-a",
    source_type: "block",
    source_id: "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
    page_id: "11111111-1111-4111-8111-111111111111",
    page_title: "Inbox",
    block_id: "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
    comment_id: null,
    kind: "user_mention",
    target_type: "user",
    target_id: "12121212-1212-4212-8212-121212121212",
    trigger_at: null,
    remind_minutes_before: 0,
    plain_text: "Mention",
    source_plain_text: "Mention",
    status: "pending",
    delivered_at: null,
    suppressed: false,
    created_time: createdTime,
    last_edited_time: createdTime,
  };
}

describe("notification deadline schedulers", () => {
  it("delivers one calendar notification at its exact deadline", async () => {
    const nowMs = new Date(2026, 6, 11, 12, 0, 0).getTime();
    const clock = new FakeSchedulerClock(nowMs);
    const event = calendarEvent("2026-07-11 12:00:05");
    const deliver = vi.fn(async () => undefined);
    const scheduler = createEventNotificationScheduler({
      clock,
      getEvents: () => [event],
      deliver,
    });

    scheduler.setEnabled(true);
    await settleScheduler();
    expect(deliver).not.toHaveBeenCalled();
    await clock.advanceTo(nowMs + 5_000);
    expect(deliver).toHaveBeenCalledOnce();

    scheduler.resume();
    await settleScheduler();
    expect(deliver).toHaveBeenCalledOnce();
  });

  it("deduplicates repeated deadlines and retries a failed delivery once", async () => {
    const nowMs = new Date(2026, 6, 11, 12, 0, 0).getTime();
    const clock = new FakeSchedulerClock(nowMs);
    const event = calendarEvent("2026-07-11 12:00:05");
    event.notifications = [0, 0];
    const deliver = vi.fn()
      .mockRejectedValueOnce(new Error("notification unavailable"))
      .mockResolvedValue(undefined);
    const scheduler = createEventNotificationScheduler({
      clock,
      getEvents: () => [event],
      deliver,
    });

    scheduler.setEnabled(true);
    await settleScheduler();
    await clock.advanceTo(nowMs + 5_000);
    expect(deliver).toHaveBeenCalledOnce();

    await clock.advanceTo(nowMs + 65_000);
    expect(deliver).toHaveBeenCalledTimes(2);
    scheduler.resume();
    await settleScheduler();
    expect(deliver).toHaveBeenCalledTimes(2);
  });

  it("catches up exactly once after a suspended calendar clock jump", async () => {
    const nowMs = new Date(2026, 6, 11, 12, 0, 0).getTime();
    const clock = new FakeSchedulerClock(nowMs);
    const deliver = vi.fn(async () => undefined);
    const scheduler = createEventNotificationScheduler({
      clock,
      getEvents: () => [calendarEvent("2026-07-11 12:00:05")],
      deliver,
    });
    scheduler.setEnabled(true);
    await settleScheduler();

    clock.jumpTo(nowMs + 30_000);
    scheduler.resume();
    await settleScheduler();
    scheduler.resume();
    await settleScheduler();

    expect(deliver).toHaveBeenCalledOnce();
  });

  it("schedules pending Notes rows and does not redeliver stale pending data", async () => {
    const nowMs = Date.parse("2026-07-11T12:00:00.000Z");
    const clock = new FakeSchedulerClock(nowMs);
    const notification = notesNotification("2026-07-11T12:00:05.000Z");
    const deliver = vi.fn(async () => undefined);
    const scheduler = createNotesNotificationScheduler({
      clock,
      listPending: async () => [notification],
      getPreferences: () => notesPreferences,
      deliver,
      dismiss: vi.fn(async () => undefined),
    });

    scheduler.setEnabled(true);
    await settleScheduler();
    expect(deliver).not.toHaveBeenCalled();
    await clock.advanceTo(nowMs + 5_000);
    expect(deliver).toHaveBeenCalledOnce();

    scheduler.resume();
    await settleScheduler();
    expect(deliver).toHaveBeenCalledOnce();
  });

  it("cancels Notes deadlines while notification preferences are disabled", async () => {
    const nowMs = Date.parse("2026-07-11T12:00:00.000Z");
    const clock = new FakeSchedulerClock(nowMs);
    const deliver = vi.fn(async () => undefined);
    const scheduler = createNotesNotificationScheduler({
      clock,
      listPending: async () => [notesNotification("2026-07-11T12:00:05.000Z")],
      getPreferences: () => notesPreferences,
      deliver,
      dismiss: vi.fn(async () => undefined),
    });

    scheduler.setEnabled(true);
    await settleScheduler();
    scheduler.setEnabled(false);
    await clock.advanceTo(nowMs + 10_000);

    expect(deliver).not.toHaveBeenCalled();
  });

  it("retires muted Notes rows at their deadline without showing them", async () => {
    const nowMs = Date.parse("2026-07-11T12:00:00.000Z");
    const clock = new FakeSchedulerClock(nowMs);
    const muted = { ...notesNotification("2026-07-11T12:00:05.000Z"), suppressed: true };
    const deliver = vi.fn(async () => undefined);
    const dismiss = vi.fn(async () => undefined);
    const scheduler = createNotesNotificationScheduler({
      clock,
      listPending: async () => [muted],
      getPreferences: () => ({ ...notesPreferences, mentionNotificationsEnabled: false }),
      deliver,
      dismiss,
    });

    scheduler.setEnabled(true);
    await settleScheduler();
    expect(dismiss).not.toHaveBeenCalled();
    await clock.advanceTo(nowMs + 5_000);

    expect(dismiss).toHaveBeenCalledExactlyOnceWith(muted);
    expect(deliver).not.toHaveBeenCalled();
  });

  it("lists task reminders from the local day and delivers each once at its deadline", async () => {
    const nowMs = Date.parse("2026-10-11T23:30:00.000Z");
    const clock = new FakeSchedulerClock(nowMs);
    const timed = taskReminder({ date: "2026-10-12", time: "02:00", minutesBefore: 15 });
    const dateOnly = taskReminder({ taskId: "task-b", anchor: "start", date: "2026-10-13", minutesBefore: 1440 });
    const listUpcoming = vi.fn(async () => [timed, dateOnly]);
    const deliver = vi.fn(async () => undefined);
    const scheduler = createProjectTaskReminderScheduler({
      clock,
      listUpcoming,
      deliver,
      getTimeZone: () => "Europe/Madrid",
    });

    scheduler.setEnabled(true);
    await settleScheduler();
    expect(listUpcoming).toHaveBeenCalledExactlyOnceWith("2026-10-12");
    expect(deliver).not.toHaveBeenCalled();

    // Madrid is two hours ahead in October, so 15 minutes before 02:00 local is 23:45 UTC the day before.
    await clock.advanceTo(Date.parse("2026-10-11T23:45:00.000Z"));
    expect(deliver).toHaveBeenCalledExactlyOnceWith({
      reminder: timed,
      deadlineMs: Date.parse("2026-10-11T23:45:00.000Z"),
    });

    await clock.advanceTo(Date.parse("2026-10-12T07:00:00.000Z"));
    expect(deliver).toHaveBeenCalledTimes(2);
    expect(deliver).toHaveBeenLastCalledWith({
      reminder: dateOnly,
      deadlineMs: Date.parse("2026-10-12T07:00:00.000Z"),
    });

    scheduler.invalidate();
    await settleScheduler();
    expect(deliver).toHaveBeenCalledTimes(2);
  });

  it("skips task reminders that passed before it started and retries a failed delivery", async () => {
    const nowMs = Date.parse("2026-10-11T12:00:00.000Z");
    const clock = new FakeSchedulerClock(nowMs);
    const missed = taskReminder({ date: "2026-10-11", time: "11:00", minutesBefore: 0 });
    const upcoming = taskReminder({ taskId: "task-b", date: "2026-10-11", time: "12:10", minutesBefore: 10 });
    const deliver = vi.fn()
      .mockRejectedValueOnce(new Error("notification unavailable"))
      .mockResolvedValue(undefined);
    const scheduler = createProjectTaskReminderScheduler({
      clock,
      listUpcoming: async () => [missed, upcoming],
      deliver,
      getTimeZone: () => "UTC",
    });

    scheduler.setEnabled(true);
    await settleScheduler();
    expect(deliver).toHaveBeenCalledOnce();
    expect(deliver).toHaveBeenLastCalledWith({ reminder: upcoming, deadlineMs: nowMs });
    await clock.advanceTo(nowMs + 61_000);
    expect(deliver).toHaveBeenCalledTimes(2);
    expect(deliver).toHaveBeenLastCalledWith({ reminder: upcoming, deadlineMs: nowMs });
  });

  it("delivers each Quick note reminder once at its time, skipping missed ones and retrying a failure without delaying others", async () => {
    const nowMs = Date.parse("2026-12-10T12:00:00.000Z");
    const clock = new FakeSchedulerClock(nowMs);
    const reminder = (noteId: string, remindAtMs: number) => ({ noteId, remindAtMs, title: "Groceries", preview: "" });
    const missed = reminder("note-a", nowMs - 60_000);
    const soon = reminder("note-a", nowMs + 10_000);
    const later = reminder("note-b", nowMs + 20_000);
    const listUpcoming = vi.fn(async (fromMs: number) => [missed, soon, later].filter((item) => item.remindAtMs >= fromMs));
    const deliver = vi.fn<(delivery: QuickNoteReminderDelivery) => Promise<void>>()
      .mockRejectedValueOnce(new Error("notification unavailable"))
      .mockResolvedValue(undefined);
    const scheduler = createQuickNoteReminderScheduler({ clock, listUpcoming, deliver, onError: () => undefined });

    scheduler.setEnabled(true);
    await settleScheduler();
    expect(deliver).not.toHaveBeenCalled();

    await clock.advanceTo(nowMs + 10_000);
    expect(deliver).toHaveBeenCalledExactlyOnceWith({ reminder: soon, deadlineMs: soon.remindAtMs });

    // A failed delivery never delays the next reminder, and is retried with it.
    await clock.advanceTo(nowMs + 20_000);
    expect(deliver).toHaveBeenCalledTimes(3);
    expect(deliver.mock.calls.slice(1).map(([delivery]) => delivery.reminder)).toEqual([soon, later]);
    await clock.advanceTo(nowMs + 75_000);
    expect(deliver).toHaveBeenCalledTimes(3);
    expect(deliver.mock.calls.some(([delivery]) => delivery.reminder === missed)).toBe(false);

    scheduler.invalidate();
    await settleScheduler();
    expect(deliver).toHaveBeenCalledTimes(3);
  });

  it("delivers every Quick note reminder of one instant when a change interrupts the deliveries", async () => {
    const nowMs = Date.parse("2026-12-10T12:00:00.000Z");
    const clock = new FakeSchedulerClock(nowMs);
    const first = { noteId: "note-a", remindAtMs: nowMs + 10_000, title: "Groceries", preview: "" };
    const second = { noteId: "note-b", remindAtMs: nowMs + 10_000, title: "Call", preview: "" };
    let scheduler: NotificationSchedulerController | null = null;
    const deliver = vi.fn(async (delivery: QuickNoteReminderDelivery) => {
      if (delivery.reminder === first) scheduler?.invalidate();
    });
    scheduler = createQuickNoteReminderScheduler({ clock, listUpcoming: async () => [first, second], deliver });

    scheduler.setEnabled(true);
    await settleScheduler();
    await clock.advanceTo(nowMs + 10_000);
    await settleScheduler();
    expect(deliver.mock.calls.map(([delivery]) => delivery.reminder)).toEqual([first, second]);
  });

  it("retries a lone failed Quick note reminder after a minute and gives up after a quarter of an hour", async () => {
    const nowMs = Date.parse("2026-12-10T12:00:00.000Z");
    const clock = new FakeSchedulerClock(nowMs);
    const reminder = { noteId: "note-a", remindAtMs: nowMs + 10_000, title: "Groceries", preview: "" };
    const deliver = vi.fn<(delivery: QuickNoteReminderDelivery) => Promise<void>>()
      .mockRejectedValue(new Error("notification unavailable"));
    const scheduler = createQuickNoteReminderScheduler({
      clock,
      listUpcoming: async (fromMs) => (reminder.remindAtMs >= fromMs ? [reminder] : []),
      deliver,
      onError: () => undefined,
    });

    scheduler.setEnabled(true);
    await settleScheduler();
    await clock.advanceTo(nowMs + 10_000);
    expect(deliver).toHaveBeenCalledTimes(1);
    await clock.advanceTo(nowMs + 69_000);
    expect(deliver).toHaveBeenCalledTimes(1);
    await clock.advanceTo(nowMs + 70_000);
    expect(deliver).toHaveBeenCalledTimes(2);

    await clock.advanceTo(nowMs + 60 * 60_000);
    expect(deliver).toHaveBeenCalledTimes(16);
  });
});
