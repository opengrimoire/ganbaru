import { describe, expect, it } from "vitest";
import { earliestEndDate, endDateToTimestamp, timestampToEndDate } from "./end-date";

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

  it("returns null when a stored timestamp cannot be read", () => {
    expect(timestampToEndDate("soon", "UTC")).toBeNull();
  });

  it("offers today in the viewer's zone as the earliest date", () => {
    const instant = Date.UTC(2026, 11, 1, 3, 0, 0);
    expect(earliestEndDate(instant, "UTC")).toBe("2026-12-01");
    expect(earliestEndDate(instant, "America/Mexico_City")).toBe("2026-11-30");
  });
});
