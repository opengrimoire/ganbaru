import { describe, expect, it } from "vitest";
import { dateTimeToTimestamp, earliestPickableDate, formatShortTimestamp, suggestedDateTime, timestampToDateTime } from "./end-date";

describe("picked end dates and times", () => {
  it("reads the date and time in the given zone", () => {
    expect(dateTimeToTimestamp({ date: "2026-12-01", time: "18:30" }, "UTC")).toBe("2026-12-01T18:30:00.000Z");
    expect(dateTimeToTimestamp({ date: "2026-12-01", time: "18:30" }, "America/Mexico_City")).toBe("2026-12-02T00:30:00.000Z");
    expect(dateTimeToTimestamp({ date: "2026-12-01", time: "06:00" }, "Asia/Tokyo")).toBe("2026-11-30T21:00:00.000Z");
  });

  it("rejects text that is not a real date and time", () => {
    expect(dateTimeToTimestamp({ date: "", time: "10:00" }, "UTC")).toBeNull();
    expect(dateTimeToTimestamp({ date: "2026-02-30", time: "10:00" }, "UTC")).toBeNull();
    expect(dateTimeToTimestamp({ date: "2026-12-01", time: "24:30" }, "UTC")).toBeNull();
    expect(dateTimeToTimestamp({ date: "2026-12-01", time: "9:00" }, "UTC")).toBeNull();
    expect(dateTimeToTimestamp({ date: "2026-12-01", time: "10:00" }, "Not/AZone")).toBeNull();
  });

  it("moves a skipped time past the gap and takes the earlier of a repeated one", () => {
    expect(dateTimeToTimestamp({ date: "2027-03-14", time: "02:30" }, "America/New_York")).toBe("2027-03-14T07:30:00.000Z");
    expect(dateTimeToTimestamp({ date: "2026-11-01", time: "01:30" }, "America/New_York")).toBe("2026-11-01T05:30:00.000Z");
  });

  it("round trips through the zone", () => {
    for (const zone of ["UTC", "America/Mexico_City", "Asia/Tokyo", "Pacific/Auckland"]) {
      const picked = { date: "2027-03-14", time: "09:30" };
      expect(timestampToDateTime(dateTimeToTimestamp(picked, zone) ?? "", zone)).toEqual(picked);
    }
    expect(timestampToDateTime("soon", "UTC")).toBeNull();
  });

  it("suggests a half hour slot the given days ahead", () => {
    const now = Date.UTC(2026, 11, 4, 10, 7, 30);
    expect(suggestedDateTime(now, "UTC", 7)).toEqual({ date: "2026-12-11", time: "10:30" });
    expect(suggestedDateTime(Date.UTC(2026, 11, 4, 10, 30, 0), "UTC", 1)).toEqual({ date: "2026-12-05", time: "10:30" });
    expect(suggestedDateTime(Date.UTC(2026, 11, 4, 23, 45, 0), "UTC", 0)).toEqual({ date: "2026-12-05", time: "00:00" });
  });

  it("offers today in the viewer's zone as the earliest date", () => {
    const instant = Date.UTC(2026, 11, 1, 3, 0, 0);
    expect(earliestPickableDate(instant, "UTC")).toBe("2026-12-01");
    expect(earliestPickableDate(instant, "America/Mexico_City")).toBe("2026-11-30");
  });
});

describe("short sharing timestamps", () => {
  it("writes the moment in 24-hour time in the viewer's zone", () => {
    expect(formatShortTimestamp("2026-12-11T06:23:45.000Z", "UTC")).toBe("2026-12-11 06:23");
    expect(formatShortTimestamp("2026-12-11T18:05:00.000Z", "UTC")).toBe("2026-12-11 18:05");
    expect(formatShortTimestamp("2026-12-11T03:00:00.000Z", "America/Mexico_City")).toBe("2026-12-10 21:00");
    expect(formatShortTimestamp("2026-12-31T23:30:00.000Z", "Asia/Tokyo")).toBe("2027-01-01 08:30");
  });

  it("writes nothing for a value or zone that is not valid", () => {
    expect(formatShortTimestamp("soon", "UTC")).toBeNull();
    expect(formatShortTimestamp("2026-12-11T06:23:00.000Z", "Not/AZone")).toBeNull();
  });
});
