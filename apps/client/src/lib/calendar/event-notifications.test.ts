import { describe, expect, it } from "vitest";
import {
  formatEventNotificationBody,
  formatNotificationOffset,
  type EventNotificationFormatOptions,
} from "./event-notifications";
import { translate } from "$lib/i18n/translator.svelte";

describe("formatEventNotificationBody", () => {
  const now = new Date(2026, 4, 22, 9, 0);
  const options: EventNotificationFormatOptions = { t: translate, locale: "en-US", timeFormat: "24h" };

  it("shows the time range and location of an event today", () => {
    expect(formatEventNotificationBody(
      { start: "2026-05-22 09:30", end: "2026-05-22 10:00", location: "Office" },
      now,
      options,
    )).toBe("09:30 - 10:00\nOffice");
  });

  it("shows the time range when the event starts as the notification fires", () => {
    expect(formatEventNotificationBody({ start: "2026-05-22 09:00", end: "2026-05-22 09:45" }, now, options))
      .toBe("09:00 - 09:45");
  });

  it("follows the 12-hour time format", () => {
    expect(formatEventNotificationBody(
      { start: "2026-05-22 09:30", end: "2026-05-22 10:00" },
      now,
      { ...options, timeFormat: "12h" },
    )).toBe("9:30 - 10am");
  });

  it("adds the date for an event on another day of the same year", () => {
    expect(formatEventNotificationBody({ start: "2026-05-23 11:00", end: "2026-05-23 12:00" }, now, options))
      .toBe("May 23 11:00 - 12:00");
  });

  it("adds the year for an event in another year", () => {
    expect(formatEventNotificationBody({ start: "2027-01-04 11:00", end: "2027-01-04 12:00" }, now, options))
      .toBe("Jan 4, 2027 11:00 - 12:00");
  });

  it("keeps an event that ends at the next midnight on one day", () => {
    expect(formatEventNotificationBody({ start: "2026-05-22 22:00", end: "2026-05-23 00:00" }, now, options))
      .toBe("22:00 - 00:00");
  });

  it("shows both dates and times for an event spanning days", () => {
    expect(formatEventNotificationBody({ start: "2026-05-22 22:00", end: "2026-05-24 02:00" }, now, options))
      .toBe("May 22, 22:00 - May 24, 02:00");
  });

  it("shows both years for an event spanning the new year", () => {
    expect(formatEventNotificationBody(
      { start: "2026-12-31 22:00", end: "2027-01-01 02:00" },
      new Date(2026, 11, 31, 21, 0),
      options,
    )).toBe("Dec 31, 2026, 22:00 - Jan 1, 2027, 02:00");
  });

  it("formats single all-day events today and on other days", () => {
    expect(formatEventNotificationBody({ start: "2026-05-22", end: "2026-05-22", allDay: true }, now, options))
      .toBe("All day");
    expect(formatEventNotificationBody({ start: "2026-05-25", end: "2026-05-25", allDay: true }, now, options))
      .toBe("All day on May 25");
  });

  it("shows the inclusive date range of an all-day event spanning days", () => {
    expect(formatEventNotificationBody({ start: "2026-05-22", end: "2026-05-24", allDay: true }, now, options))
      .toBe("May 22 - May 24");
    expect(formatEventNotificationBody({ start: "2026-12-30", end: "2027-01-02", allDay: true }, now, options))
      .toBe("Dec 30, 2026 - Jan 2, 2027");
  });

  it("formats dates in the given locale", () => {
    expect(formatEventNotificationBody(
      { start: "2026-05-23", end: "2026-05-23", allDay: true },
      now,
      { ...options, locale: "es" },
    )).toBe("All day on 23 may");
  });

  it("normalizes multiline locations", () => {
    expect(formatEventNotificationBody(
      { start: "2026-05-22 09:10", end: "2026-05-22 09:20", location: "Room 1\nSecond floor" },
      now,
      options,
    )).toBe("09:10 - 09:20\nRoom 1 Second floor");
  });
});

describe("formatNotificationOffset", () => {
  it("names each offset by its largest whole unit", () => {
    expect([0, 5, 60, 90, 1440, 1500, 2880, 10080, 20160].map((minutes) => formatNotificationOffset(minutes, translate)))
      .toEqual([
        "At start",
        "5 minutes before",
        "1 hour before",
        "1h 30m before",
        "1 day before",
        "1d 1h before",
        "2 days before",
        "1 week before",
        "2 weeks before",
      ]);
  });
});
