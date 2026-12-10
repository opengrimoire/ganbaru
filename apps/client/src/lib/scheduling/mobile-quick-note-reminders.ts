import { invoke } from "@tauri-apps/api/core";
import { listUpcomingQuickNoteReminders } from "$lib/api/quick-notes";
import type { Translate } from "$lib/i18n/translator.svelte";
import type { QuickNoteUpcomingReminder } from "$lib/quick-notes/types";
import { listenForQuickNotesChanges, onLocalQuickNotesChange } from "$lib/quick-notes/window-sync";

/** Android notification ids for Quick note reminders, after the range Calendar notifications use. */
const QUICK_NOTE_REMINDER_ID_START = 1_400_000_000;
const QUICK_NOTE_REMINDER_ID_SPAN = 400_000_000;
const MAX_NATIVE_REMINDERS = 256;
/** A reminder this close to now is left out, because Android only accepts alarms still in the future. */
const MIN_FUTURE_SCHEDULE_MS = 750;
const MAX_TITLE_LENGTH = 160;
const MAX_BODY_LENGTH = 1_000;
const MAX_NOTE_ID_LENGTH = 128;

/** One Quick note reminder as Android schedules it. */
export interface NativeQuickNoteReminder {
  readonly id: number;
  readonly title: string;
  readonly body: string;
  readonly noteId: string;
  readonly scheduledAtEpochMs: number;
}

interface NativePendingReminder {
  readonly id: number;
  readonly title?: string;
  readonly body?: string;
  readonly noteId?: string;
  readonly scheduledAtEpochMs?: number;
}

/**
 * A deterministic Android notification id for one reminder of a note, inside the Quick note reminder range.
 *
 * @param noteId The note the reminder belongs to.
 * @param remindAtMs When the reminder fires.
 */
export function quickNoteReminderNativeId(noteId: string, remindAtMs: number): number {
  const key = `quick-note-reminder::${noteId}::${remindAtMs}`;
  let hash = 0x811c9dc5;
  for (let index = 0; index < key.length; index += 1) {
    hash ^= key.charCodeAt(index);
    hash = Math.imul(hash, 0x01000193);
  }
  return QUICK_NOTE_REMINDER_ID_START + ((hash >>> 0) % QUICK_NOTE_REMINDER_ID_SPAN);
}

function isQuickNoteReminderId(id: number): boolean {
  return Number.isInteger(id)
    && id >= QUICK_NOTE_REMINDER_ID_START
    && id < QUICK_NOTE_REMINDER_ID_START + QUICK_NOTE_REMINDER_ID_SPAN;
}

function truncate(value: string, maxLength: number): string {
  return value.length <= maxLength ? value : value.slice(0, maxLength);
}

/**
 * Turns upcoming reminders into the bounded, earliest-first list Android schedules. Reminders already due are left
 * out, and when two reminders hash to one id only the earlier one is kept, since a later reconcile reaches the other.
 *
 * @param reminders The upcoming reminders of notes outside Trash.
 * @param nowMs The current instant.
 * @param untitled The title of a reminder whose note has none.
 */
export function buildNativeQuickNoteReminders(
  reminders: readonly QuickNoteUpcomingReminder[],
  nowMs: number,
  untitled: string,
): NativeQuickNoteReminder[] {
  const byId = new Map<number, NativeQuickNoteReminder>();
  const sorted = [...reminders].sort((left, right) => left.remindAtMs - right.remindAtMs);
  for (const reminder of sorted) {
    if (reminder.remindAtMs < nowMs + MIN_FUTURE_SCHEDULE_MS) continue;
    if (reminder.noteId.length === 0 || reminder.noteId.length > MAX_NOTE_ID_LENGTH) continue;
    const id = quickNoteReminderNativeId(reminder.noteId, reminder.remindAtMs);
    if (byId.has(id)) continue;
    byId.set(id, {
      id,
      title: truncate(reminder.title.trim() || untitled, MAX_TITLE_LENGTH),
      body: truncate(reminder.preview, MAX_BODY_LENGTH),
      noteId: reminder.noteId,
      scheduledAtEpochMs: reminder.remindAtMs,
    });
    if (byId.size === MAX_NATIVE_REMINDERS) break;
  }
  return [...byId.values()];
}

function pendingMatches(pending: NativePendingReminder, desired: NativeQuickNoteReminder): boolean {
  return pending.title === desired.title
    && pending.body === desired.body
    && pending.noteId === desired.noteId
    && pending.scheduledAtEpochMs === desired.scheduledAtEpochMs;
}

/**
 * Splits the native schedule into the alarms to cancel and the reminders to schedule so it matches `desired`.
 *
 * @param pending The alarms Android holds now.
 * @param desired The reminders that should be scheduled.
 */
export function quickNoteReminderScheduleChanges(
  pending: readonly NativePendingReminder[],
  desired: readonly NativeQuickNoteReminder[],
): { cancelIds: number[]; schedule: NativeQuickNoteReminder[] } {
  const desiredById = new Map(desired.map((reminder) => [reminder.id, reminder]));
  const pendingById = new Map(
    pending.filter((reminder) => isQuickNoteReminderId(reminder.id)).map((reminder) => [reminder.id, reminder]),
  );
  const cancelIds: number[] = [];
  for (const [id, reminder] of pendingById) {
    const next = desiredById.get(id);
    if (!next || !pendingMatches(reminder, next)) cancelIds.push(id);
  }
  const schedule = desired.filter((reminder) => {
    const existing = pendingById.get(reminder.id);
    return !existing || !pendingMatches(existing, reminder);
  });
  return { cancelIds, schedule };
}

/**
 * Reads the note id of an untrusted native reminder action, or null when there is none.
 *
 * @param payload The response of `takeQuickNoteReminderAction`.
 */
export function quickNoteIdFromNativeAction(payload: unknown): string | null {
  if (typeof payload !== "object" || payload === null) return null;
  const noteId = (payload as Record<string, unknown>).noteId;
  if (typeof noteId !== "string") return null;
  return noteId.length > 0 && noteId.length <= MAX_NOTE_ID_LENGTH ? noteId : null;
}

/** Keeps Android's Quick note reminder alarms matching the vault, serializing runs and coalescing changes meanwhile. */
export class MobileQuickNoteReminderScheduler {
  private active: Promise<void> | null = null;
  private rerunRequested = false;

  constructor(private readonly t: Translate) {}

  /** Reconciles the native schedule, or queues one more run when a reconcile is already underway. */
  reconcile(): Promise<void> {
    if (this.active) {
      this.rerunRequested = true;
      return this.active;
    }
    this.active = this.run().finally(() => {
      this.active = null;
      if (this.rerunRequested) {
        this.rerunRequested = false;
        void this.reconcile().catch((error: unknown) => {
          console.error("[quick note reminders] Android reconcile failed:", error);
        });
      }
    });
    return this.active;
  }

  /** Takes the note of a reminder the user tapped since the last call, if any. */
  async takeAction(): Promise<string | null> {
    const payload = await invoke<unknown>("plugin:ganbaru-mobile-notifications|takeQuickNoteReminderAction");
    return quickNoteIdFromNativeAction(payload);
  }

  private async run(): Promise<void> {
    const nowMs = Date.now();
    const reminders = await listUpcomingQuickNoteReminders(nowMs);
    const desired = buildNativeQuickNoteReminders(reminders, Date.now(), this.t("quickNotes.reminder.untitled"));
    await invoke("mobile_notification_ensure_quick_note_channel", {
      name: this.t("quickNotes.reminder.channelName"),
      description: this.t("quickNotes.reminder.channelDescription"),
    });
    const pending = await invoke<NativePendingReminder[]>("plugin:ganbaru-mobile-notifications|pendingQuickNoteReminders");
    const { cancelIds, schedule } = quickNoteReminderScheduleChanges(pending, desired);
    if (cancelIds.length > 0) {
      await invoke("plugin:ganbaru-mobile-notifications|cancelQuickNoteReminders", { ids: cancelIds });
    }
    if (schedule.length > 0) {
      await invoke("plugin:ganbaru-mobile-notifications|scheduleQuickNoteReminders", {
        reminders: schedule.map((reminder) => ({ ...reminder })),
      });
    }
  }
}

/**
 * Calls `onChange` whenever Quick notes change in this window or arrive from another device, so the alarms follow
 * reminders added, removed, or trashed anywhere. Resolves with a function that stops watching.
 */
export async function watchQuickNoteChanges(onChange: () => void): Promise<() => void> {
  const stopLocal = onLocalQuickNotesChange(onChange);
  try {
    const stopRemote = await listenForQuickNotesChanges(onChange);
    return () => {
      stopLocal();
      stopRemote();
    };
  } catch (error: unknown) {
    stopLocal();
    throw error;
  }
}
