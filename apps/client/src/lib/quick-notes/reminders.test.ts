import { describe, expect, it } from "vitest";
import { Temporal } from "@js-temporal/polyfill";
import {
  mergeQuickNoteReminders,
  normalizeQuickNoteReminders,
  quickNoteNotificationNoteId,
  quickNoteReminderAt,
  quickNoteReminderChanges,
  quickNoteReminderDay,
  quickNoteReminderPresets,
  quickNoteReminderWallTime,
  sameQuickNoteReminders,
  suggestedQuickNoteReminder,
  upcomingQuickNoteReminders,
} from "./reminders";

const ZONE = "America/Mexico_City";

function at(text: string, timeZone = ZONE): number {
  return Temporal.PlainDateTime.from(text).toZonedDateTime(timeZone).epochMilliseconds;
}

function presetTimes(nowText: string, timeZone = ZONE): Record<string, string> {
  return Object.fromEntries(
    quickNoteReminderPresets(at(nowText, timeZone), timeZone).map((preset) => [preset.kind, `${preset.date} ${preset.time}`]),
  );
}

describe("Quick note reminder presets", () => {
  it("offers this evening, tomorrow morning, and next Monday morning", () => {
    // 2026-12-10 is a Thursday.
    expect(presetTimes("2026-12-10T09:15")).toEqual({
      laterToday: "2026-12-10 18:00",
      tomorrow: "2026-12-11 08:00",
      nextWeek: "2026-12-14 08:00",
    });
    const presets = quickNoteReminderPresets(at("2026-12-10T09:15"), ZONE);
    expect(presets[0]?.atMs).toBe(at("2026-12-10T18:00"));
  });

  it("drops later today once the evening has come", () => {
    expect(presetTimes("2026-12-10T18:00")).toEqual({
      tomorrow: "2026-12-11 08:00",
      nextWeek: "2026-12-14 08:00",
    });
  });

  it("never offers tomorrow as next week", () => {
    // Sunday and Monday both move on to the Monday of the following week.
    expect(presetTimes("2026-12-13T10:00").nextWeek).toBe("2026-12-21 08:00");
    expect(presetTimes("2026-12-14T10:00").nextWeek).toBe("2026-12-21 08:00");
    expect(presetTimes("2026-12-12T10:00").nextWeek).toBe("2026-12-14 08:00");
  });

  it("reads the evening in the viewer's zone across a clock change", () => {
    const zone = "America/New_York";
    const presets = quickNoteReminderPresets(at("2026-03-07T12:00", zone), zone);
    const tomorrow = presets.find((preset) => preset.kind === "tomorrow");
    expect(tomorrow?.atMs).toBe(Date.parse("2026-03-08T12:00:00Z"));
  });
});

describe("Quick note reminder times", () => {
  it("turns a picked date and time into an instant and back", () => {
    const ms = quickNoteReminderAt({ date: "2026-12-25", time: "09:30" }, ZONE);
    expect(ms).toBe(at("2026-12-25T09:30"));
    expect(quickNoteReminderWallTime(ms ?? 0, ZONE)).toEqual({ date: "2026-12-25", time: "09:30" });
  });

  it("refuses text that is not a real date and time", () => {
    expect(quickNoteReminderAt({ date: "2026-02-30", time: "09:00" }, ZONE)).toBeNull();
    expect(quickNoteReminderAt({ date: "2026-12-25", time: "9:00" }, ZONE)).toBeNull();
    expect(quickNoteReminderAt({ date: "2026-12-25", time: "09:00" }, "Not/AZone")).toBeNull();
  });

  it("moves a skipped time forward past the gap", () => {
    const ms = quickNoteReminderAt({ date: "2026-03-08", time: "02:30" }, "America/New_York");
    expect(ms).toBe(Date.parse("2026-03-08T07:30:00Z"));
  });

  it("suggests the next half hour at least an hour ahead", () => {
    expect(suggestedQuickNoteReminder(at("2026-12-10T09:10"), ZONE)).toEqual({ date: "2026-12-10", time: "10:30" });
    expect(suggestedQuickNoteReminder(at("2026-12-10T09:30"), ZONE)).toEqual({ date: "2026-12-10", time: "10:30" });
    expect(suggestedQuickNoteReminder(at("2026-12-10T23:20"), ZONE)).toEqual({ date: "2026-12-11", time: "00:30" });
  });

  it("names today and tomorrow relative to now", () => {
    const now = at("2026-12-10T22:00");
    expect(quickNoteReminderDay(at("2026-12-10T23:59"), now, ZONE)).toBe("today");
    expect(quickNoteReminderDay(at("2026-12-11T00:00"), now, ZONE)).toBe("tomorrow");
    expect(quickNoteReminderDay(at("2026-12-12T08:00"), now, ZONE)).toBe("other");
  });
});

describe("Quick note reminder lists", () => {
  it("keeps one of each time, earliest first", () => {
    expect(normalizeQuickNoteReminders([3, 1, 3, 2])).toEqual([1, 2, 3]);
    expect(sameQuickNoteReminders([2, 1], [1, 2, 2])).toBe(true);
    expect(sameQuickNoteReminders([1], [1, 2])).toBe(false);
  });

  it("finds the times to add and remove", () => {
    expect(quickNoteReminderChanges([1, 2], [2, 3])).toEqual({ added: [3], removed: [1] });
  });

  it("keeps changes made while a save ran on top of what it stored", () => {
    // The save sent [1, 2]; meanwhile 3 was added and 1 removed; another device had added 9.
    expect(mergeQuickNoteReminders([1, 2], [2, 3], [1, 2, 9])).toEqual([2, 3, 9]);
  });

  it("keeps upcoming reminders only", () => {
    expect(upcomingQuickNoteReminders([5, 1, 3], 3)).toEqual([3, 5]);
  });
});

describe("quickNoteNotificationNoteId", () => {
  it("reads the note id and rejects other payloads", () => {
    expect(quickNoteNotificationNoteId({ noteId: "note-a" })).toBe("note-a");
    expect(quickNoteNotificationNoteId({ noteId: "" })).toBeNull();
    expect(quickNoteNotificationNoteId({ note_id: "note-a" })).toBeNull();
    expect(quickNoteNotificationNoteId(null)).toBeNull();
    expect(quickNoteNotificationNoteId("note-a")).toBeNull();
  });
});
