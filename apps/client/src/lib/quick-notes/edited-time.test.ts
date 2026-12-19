import { Temporal } from "@js-temporal/polyfill";
import { describe, expect, it } from "vitest";
import { quickNoteEditedTime } from "./edited-time";

const now = Temporal.Instant.from("2026-12-07T15:30:00Z");

describe("quickNoteEditedTime", () => {
  it("shows only the time for an edit earlier today", () => {
    expect(quickNoteEditedTime("en", "2026-12-07T09:05:00Z", now, "UTC")).toBe("9:05 AM");
  });

  it("decides the day in the given time zone, not in UTC", () => {
    // 02:00 UTC on December 7 is still December 6 in New York.
    expect(quickNoteEditedTime("en", "2026-12-07T02:00:00Z", now, "America/New_York")).toBe("Dec 6");
  });

  it("shows the day and month for an earlier edit this year", () => {
    expect(quickNoteEditedTime("en", "2026-03-14T12:00:00Z", now, "UTC")).toBe("Mar 14");
  });

  it("adds the year for an edit from another year", () => {
    expect(quickNoteEditedTime("en", "2025-12-31T12:00:00Z", now, "UTC")).toBe("Dec 31, 2025");
  });

  it("writes the date the locale's way", () => {
    expect(quickNoteEditedTime("es", "2026-03-14T12:00:00Z", now, "UTC")).toBe("14 mar");
  });

  it("returns null for a timestamp that is not an instant", () => {
    expect(quickNoteEditedTime("en", "not a time", now, "UTC")).toBeNull();
  });
});
