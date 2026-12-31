import { describe, expect, it } from "vitest";
import { calendarFileName, mapCalendarFileExport } from "./calendar-export";

describe("mapCalendarFileExport", () => {
  it("maps whether the file was saved and whether its METHOD values were mixed", () => {
    expect(mapCalendarFileExport({ saved: true, mixedMethods: false })).toEqual({ saved: true, mixedMethods: false });
  });

  it("rejects malformed outcomes", () => {
    expect(() => mapCalendarFileExport({ saved: 1, mixedMethods: false })).toThrow("saved");
    expect(() => mapCalendarFileExport({ saved: true })).toThrow("mixedMethods");
    expect(() => mapCalendarFileExport(null)).toThrow("calendar file export");
  });
});

describe("calendarFileName", () => {
  it("replaces each run of unsafe characters with one underscore", () => {
    expect(calendarFileName("Work / Team: 2026.v1")).toBe("Work_Team_2026.v1.ics");
    expect(calendarFileName("../año")).toBe(".._a_o.ics");
  });
});
