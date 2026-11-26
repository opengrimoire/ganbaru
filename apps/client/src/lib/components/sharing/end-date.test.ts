import { describe, expect, it } from "vitest";
import { earliestEndDate, endDateToDisplayMs, endDateToTimestamp, timestampToEndDate } from "./end-date";

describe("access end dates", () => {
  it("ends access at the start of the day after the chosen date in the given zone", () => {
    expect(endDateToTimestamp("2026-12-01", "UTC")).toBe("2026-12-02T00:00:00.000Z");
    expect(endDateToTimestamp("2026-12-01", "America/Mexico_City")).toBe("2026-12-02T06:00:00.000Z");
    expect(endDateToTimestamp("2026-12-01", "Asia/Tokyo")).toBe("2026-12-01T15:00:00.000Z");
  });

  it("handles the end of a month and a leap day", () => {
    expect(endDateToTimestamp("2026-12-31", "UTC")).toBe("2027-01-01T00:00:00.000Z");
    expect(endDateToTimestamp("2028-02-29", "UTC")).toBe("2028-03-01T00:00:00.000Z");
  });

  it("rejects text that is not a real date", () => {
    expect(endDateToTimestamp("", "UTC")).toBeNull();
    expect(endDateToTimestamp("2026-02-30", "UTC")).toBeNull();
    expect(endDateToTimestamp("12/01/2026", "UTC")).toBeNull();
    expect(endDateToTimestamp("2026-12-01", "Not/AZone")).toBeNull();
  });

  it("round trips through the zone", () => {
    for (const zone of ["UTC", "America/Mexico_City", "Asia/Tokyo", "Pacific/Auckland"]) {
      const stamp = endDateToTimestamp("2027-03-14", zone);
      expect(stamp).not.toBeNull();
      expect(timestampToEndDate(stamp ?? "", zone)).toBe("2027-03-14");
    }
  });

  it("keeps the chosen date across a clock change in either direction", () => {
    expect(endDateToTimestamp("2026-10-31", "America/New_York")).toBe("2026-11-01T04:00:00.000Z");
    expect(endDateToTimestamp("2026-11-01", "America/New_York")).toBe("2026-11-02T05:00:00.000Z");
    expect(endDateToTimestamp("2027-03-13", "America/New_York")).toBe("2027-03-14T05:00:00.000Z");
    expect(endDateToTimestamp("2027-03-14", "America/New_York")).toBe("2027-03-15T04:00:00.000Z");
    for (const date of ["2026-10-31", "2026-11-01", "2027-03-13", "2027-03-14"]) {
      expect(timestampToEndDate(endDateToTimestamp(date, "America/New_York") ?? "", "America/New_York")).toBe(date);
    }
  });

  it("reads a day that starts after midnight because the clock skips it", () => {
    const stamp = endDateToTimestamp("2027-03-13", "America/Havana");
    expect(stamp).toBe("2027-03-14T05:00:00.000Z");
    expect(timestampToEndDate(stamp ?? "", "America/Havana")).toBe("2027-03-13");
  });

  it("formats the last day, not the instant access ends", () => {
    const stamp = endDateToTimestamp("2026-12-04", "America/Mexico_City") ?? "";
    const lastDay = timestampToEndDate(stamp, "America/Mexico_City") ?? "";
    expect(lastDay).toBe("2026-12-04");
    const shown = new Intl.DateTimeFormat("en-US", { timeZone: "America/Mexico_City", dateStyle: "medium" });
    expect(shown.format(endDateToDisplayMs(lastDay, "America/Mexico_City") ?? 0)).toBe("Dec 4, 2026");
    expect(shown.format(Date.parse(stamp))).toBe("Dec 5, 2026");
    expect(endDateToDisplayMs("nope", "UTC")).toBeNull();
  });

  it("returns null when a stored timestamp cannot be read", () => {
    expect(timestampToEndDate("soon", "UTC")).toBeNull();
  });

  it("offers today in the viewer's zone as the earliest date", () => {
    const instant = Date.UTC(2026, 11, 1, 3, 0, 0);
    expect(earliestEndDate(instant, "UTC")).toBe("2026-12-01");
    expect(earliestEndDate(instant, "America/Mexico_City")).toBe("2026-11-30");
  });
});
