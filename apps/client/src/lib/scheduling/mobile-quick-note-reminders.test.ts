import { describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

import {
  buildNativeQuickNoteReminders,
  quickNoteIdFromNativeAction,
  quickNoteReminderNativeId,
  quickNoteReminderScheduleChanges,
} from "./mobile-quick-note-reminders";

const NOW = Date.parse("2026-12-10T12:00:00.000Z");

function reminder(noteId: string, remindAtMs: number, title = "Groceries", preview = "Milk") {
  return { noteId, remindAtMs, title, preview };
}

describe("quickNoteReminderNativeId", () => {
  it("stays inside the Quick note range and depends on both the note and the time", () => {
    const id = quickNoteReminderNativeId("note-a", NOW);
    expect(id).toBeGreaterThanOrEqual(1_400_000_000);
    expect(id).toBeLessThan(1_800_000_000);
    expect(quickNoteReminderNativeId("note-a", NOW)).toBe(id);
    expect(quickNoteReminderNativeId("note-a", NOW + 60_000)).not.toBe(id);
    expect(quickNoteReminderNativeId("note-b", NOW)).not.toBe(id);
  });
});

describe("buildNativeQuickNoteReminders", () => {
  it("keeps future reminders earliest first and names untitled notes", () => {
    const built = buildNativeQuickNoteReminders([
      reminder("note-b", NOW + 120_000, "  "),
      reminder("note-a", NOW + 60_000),
      reminder("note-c", NOW - 1),
      reminder("note-d", NOW + 100),
    ], NOW, "Untitled note");
    expect(built.map((item) => [item.noteId, item.title])).toEqual([
      ["note-a", "Groceries"],
      ["note-b", "Untitled note"],
    ]);
    expect(built[0]).toMatchObject({ body: "Milk", scheduledAtEpochMs: NOW + 60_000 });
  });

  it("truncates long text and skips note ids Android would refuse", () => {
    const [built] = buildNativeQuickNoteReminders([
      reminder("x".repeat(129), NOW + 60_000),
      reminder("note-a", NOW + 60_000, "t".repeat(200), "b".repeat(1_200)),
    ], NOW, "Untitled note");
    expect(built.noteId).toBe("note-a");
    expect(built.title).toHaveLength(160);
    expect(built.body).toHaveLength(1_000);
  });

  it("schedules at most 256 reminders", () => {
    const many = Array.from({ length: 300 }, (_, index) => reminder(`note-${index}`, NOW + 60_000 + index));
    expect(buildNativeQuickNoteReminders(many, NOW, "Untitled note")).toHaveLength(256);
  });
});

describe("quickNoteReminderScheduleChanges", () => {
  it("cancels stale or changed alarms, schedules missing ones, and ignores other ranges", () => {
    const [kept, changed, added] = buildNativeQuickNoteReminders([
      reminder("note-a", NOW + 60_000),
      reminder("note-b", NOW + 120_000),
      reminder("note-c", NOW + 180_000),
    ], NOW, "Untitled note");
    const staleId = quickNoteReminderNativeId("note-z", NOW + 60_000);
    const { cancelIds, schedule } = quickNoteReminderScheduleChanges([
      { ...kept },
      { ...changed, body: "Old text" },
      { id: staleId, title: "Old", body: "", noteId: "note-z", scheduledAtEpochMs: NOW + 60_000 },
      { id: 1_000_000_001, title: "Calendar", body: "", scheduledAtEpochMs: NOW + 60_000 },
    ], [kept, changed, added]);
    expect(cancelIds.sort()).toEqual([changed.id, staleId].sort());
    expect(schedule).toEqual([changed, added]);
  });
});

describe("quickNoteIdFromNativeAction", () => {
  it("accepts a bounded note id only", () => {
    expect(quickNoteIdFromNativeAction({ noteId: "note-a" })).toBe("note-a");
    expect(quickNoteIdFromNativeAction({ noteId: null })).toBeNull();
    expect(quickNoteIdFromNativeAction({ noteId: "x".repeat(129) })).toBeNull();
    expect(quickNoteIdFromNativeAction(undefined)).toBeNull();
  });
});
